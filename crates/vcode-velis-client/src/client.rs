//! The imperative API over [`machine`]: each method feeds one event in, runs the effects the
//! machine returns (the requests, the secret store writes) in order, feeds each completion back,
//! and returns what the call asked for. A call that answers 401 renews the cookie through the
//! machine (`Unauthorized` → `Refreshing` → `Retry`) and is sent once more with the new cookie;
//! a `terminated` answer ends the session. Nothing here decides anything the machine decides.

use std::collections::VecDeque;
use std::time::Duration;

use serde_json::{Value, json};

use crate::error::Error;
use crate::http::{Body, Http, Method, Reply, Request, form, session_cookie};
use crate::machine::{Effect, Event, Session, State, Token, step};
use crate::secrets::{KEYS, SecretStore};
use crate::types::{Accepted, Counts, ModelAccess, Models, NotificationsPage, SessionInfo, Skill, Usage};

/// How a request authenticates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Auth {
    /// `Cookie: session=…`: the endpoints that read the cookie alone (`model-access`, `models`,
    /// `skills`, `usage/me`, the feed, the uploads).
    Cookie,
    /// The cookie when there is one and `Authorization: Bearer <token>` (`session`, `token/revoke`).
    Bearer,
}

/// The default timeout of one request.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// What one drive of the machine came to.
#[derive(Default)]
struct Drive {
    error: Option<Error>,
    /// The machine renewed the cookie: the call that answered 401 goes again.
    retried: bool,
    /// The session was read once more after a renewal, so a renewal never loops.
    reread: bool,
}

pub struct Velis<S: SecretStore> {
    secrets: S,
    http: Http,
    state: State,
    device: Option<String>,
    version: Option<String>,
    platform: Option<String>,
}

impl<S: SecretStore> Velis<S> {
    pub fn new(secrets: S) -> Velis<S> {
        Velis { secrets, http: Http::new(TIMEOUT), state: State::Offline { base: None }, device: None, version: None, platform: None }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Velis<S> {
        self.http = Http::new(timeout);
        self
    }

    /// Names the client to the server's telemetry (`X-Velis-Code-Version`, `X-Velis-Code-Platform`).
    pub fn identify(&mut self, version: &str, platform: &str) -> &mut Velis<S> {
        self.version = Some(version.chars().take(40).collect());
        self.platform = Some(platform.chars().take(80).collect());
        self
    }

    /// The device name the token is issued for.
    pub fn device(&mut self, name: &str) -> &mut Velis<S> {
        self.device = Some(name.chars().take(120).collect());
        self
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn session(&self) -> Option<&Session> {
        self.state.session()
    }

    pub fn server(&self) -> Option<&str> {
        self.state.base()
    }

    /// The server to talk to: an origin such as `https://velis.itbg.ru`. Changing it forgets the session.
    pub fn set_server(&mut self, base: &str) -> Result<(), Error> {
        let base = normalize(base)?;
        self.apply(Event::Server(base));
        Ok(())
    }

    /// The session from the secret store, if one was kept: it is read back (`GET /api/client-bridge/session`),
    /// renewed once when the cookie expired, and `None` when nothing was stored or it is over.
    pub fn restore(&mut self) -> Result<Option<SessionInfo>, Error> {
        let (Some(token), Some(base)) = (self.secrets.get(KEYS.token), self.secrets.get(KEYS.base)) else { return Ok(None) };
        if token.is_empty() || base.is_empty() {
            return Ok(None);
        }
        let session = Session { base, token, cookie: self.secrets.get(KEYS.cookie).filter(|c| !c.is_empty()), expires_at: self.secrets.get(KEYS.expires), info: None };
        if self.device.is_none() {
            self.device = self.secrets.get(KEYS.device).filter(|d| !d.is_empty());
        }
        let drive = self.apply(Event::Restore(session));
        if !self.state.is_ready() {
            return Ok(None);
        }
        match self.state.session().and_then(|s| s.info.clone()) {
            Some(info) => Ok(Some(info)),
            None => Err(drive.error.unwrap_or_else(|| Error::Protocol("the session was not read".into()))),
        }
    }

    /// `POST /login` with a login and a password, then the token, then the session.
    pub fn login(&mut self, username: &str, password: &str) -> Result<SessionInfo, Error> {
        let drive = self.apply(Event::Login { username: username.trim().to_owned(), password: password.to_owned() });
        self.signed_in(drive)
    }

    /// Signs out: the token is revoked on the server and forgotten here.
    pub fn logout(&mut self) {
        self.apply(Event::Logout);
    }

    /// `GET /api/client-bridge/session`, read again.
    pub fn session_info(&mut self) -> Result<SessionInfo, Error> {
        let reply = self.get("/api/client-bridge/session", Auth::Bearer)?;
        let read = SessionInfo::from_body(&reply.body);
        match read {
            Ok(info) => {
                self.apply(Event::SessionDone(Ok(info.clone())));
                Ok(info)
            }
            Err(e) => {
                self.apply(Event::SessionDone(Err(e.clone())));
                Err(e)
            }
        }
    }

    /// `GET /api/client-bridge/model-access`: the user's LiteLLM key and chat models (the cookie alone).
    pub fn model_access(&mut self) -> Result<ModelAccess, Error> {
        let reply = self.get("/api/client-bridge/model-access", Auth::Cookie)?;
        ModelAccess::from_body(&reply.body)
    }

    /// `GET /api/client-bridge/models`: the catalog with the reasoning policy, and the roles.
    pub fn models(&mut self) -> Result<Models, Error> {
        let reply = self.get("/api/client-bridge/models", Auth::Cookie)?;
        Models::from_body(&reply.body)
    }

    /// `GET /api/client-bridge/skills`: the skill catalog as this user may use it.
    pub fn skills(&mut self) -> Result<Vec<Skill>, Error> {
        let reply = self.get("/api/client-bridge/skills", Auth::Cookie)?;
        crate::types::skills_from_body(&reply.body)
    }

    /// `POST /api/client-bridge/skills/execute`: runs one skill; the answer is its `result`.
    pub fn skill_execute(&mut self, name: &str, args: Value, conversation_id: Option<&str>, instance_id: Option<&str>, kb_project_id: Option<i64>) -> Result<Value, Error> {
        let mut body = json!({ "name": name, "args": args });
        if let Some(id) = conversation_id.filter(|s| !s.is_empty()) {
            body["conversation_id"] = json!(id.chars().take(128).collect::<String>());
        }
        if let Some(id) = instance_id.filter(|s| !s.is_empty()) {
            body["instance_id"] = json!(id);
        }
        if let Some(id) = kb_project_id {
            body["kb_project_id"] = json!(id);
        }
        let reply = self.post_json("/api/client-bridge/skills/execute", body, Auth::Cookie)?;
        let v: Value = serde_json::from_str(&reply.body).map_err(|e| Error::Protocol(format!("not JSON: {e}")))?;
        Ok(v.get("result").cloned().unwrap_or(v))
    }

    /// `GET /api/client-bridge/usage/me`: the user's quotas.
    pub fn usage(&mut self) -> Result<Usage, Error> {
        let reply = self.get("/api/client-bridge/usage/me", Auth::Cookie)?;
        Usage::from_body(&reply.body)
    }

    /// `GET /api/notifications?status=&limit=&before=`: a page of the feed (`all`, `unread`, `action`).
    pub fn notifications(&mut self, status: &str, limit: u32, before: Option<i64>) -> Result<NotificationsPage, Error> {
        let status = match status { "unread" | "action" => status, _ => "all" };
        let mut path = format!("/api/notifications?status={status}&limit={}", limit.clamp(1, 200));
        if let Some(before) = before {
            path.push_str(&format!("&before={before}"));
        }
        let reply = self.get(&path, Auth::Cookie)?;
        NotificationsPage::from_body(&reply.body)
    }

    /// `GET /api/notifications/count`.
    pub fn notifications_count(&mut self) -> Result<Counts, Error> {
        let reply = self.get("/api/notifications/count", Auth::Cookie)?;
        Counts::from_body(&reply.body)
    }

    /// `POST /api/client-bridge/telemetry` with a batch of events.
    pub fn telemetry(&mut self, events: Vec<Value>) -> Result<Accepted, Error> {
        self.upload("/api/client-bridge/telemetry", "events", events)
    }

    /// `POST /api/client-bridge/audit` with a batch of events.
    pub fn audit(&mut self, events: Vec<Value>) -> Result<Accepted, Error> {
        self.upload("/api/client-bridge/audit", "events", events)
    }

    /// `POST /api/client-bridge/usage` with a batch of token-usage records.
    pub fn usage_report(&mut self, records: Vec<Value>) -> Result<Accepted, Error> {
        self.upload("/api/client-bridge/usage", "records", records)
    }

    /// A request to the VELIS API as the signed-in user: `method` (`GET`, `POST`, …), `path`
    /// from the server's origin (`/api/tasks`, `/api/pm/board`, …) and a JSON `body` when given.
    /// The module API through the gateway takes the same credentials. The status comes back as
    /// the server sent it, with the body when it was JSON; a 401 renews the cookie as everywhere.
    pub fn request_json(&mut self, method: &str, path: &str, body: Option<Value>) -> Result<(u16, Option<Value>), Error> {
        let method = match method.to_ascii_uppercase().as_str() {
            "GET" => Method::Get,
            "POST" => Method::Post,
            "PUT" => Method::Put,
            "PATCH" => Method::Patch,
            "DELETE" => Method::Delete,
            other => return Err(Error::Protocol(format!("unknown HTTP method {other:?}"))),
        };
        let base = self.state.base().ok_or_else(|| Error::InvalidServer("no server".into()))?.to_owned();
        let request = Request::new(method, format!("{base}{path}")).body(body.map_or(Body::None, |b| Body::Json(b.to_string())));
        let request = self.authenticate(request, Auth::Bearer, None)?;
        let reply = self.request(request, Auth::Bearer)?;
        let trimmed = reply.body.trim_start();
        let json = if trimmed.starts_with('{') || trimmed.starts_with('[') { serde_json::from_str(&reply.body).ok() } else { None };
        Ok((reply.status, json))
    }

    fn upload(&mut self, path: &str, key: &str, batch: Vec<Value>) -> Result<Accepted, Error> {
        let reply = self.post_json(path, json!({ key: batch }), Auth::Cookie)?;
        Accepted::from_body(&reply.body)
    }

    fn signed_in(&self, drive: Drive) -> Result<SessionInfo, Error> {
        match self.state.session().and_then(|s| s.info.clone()) {
            Some(info) => Ok(info),
            None => Err(drive.error.unwrap_or_else(|| Error::Protocol("the session was not read after signing in".into()))),
        }
    }

    // ── The machine, driven ────────────────────────────────────────────────

    /// Feeds one event in and runs every effect it leads to, in order, feeding each completion
    /// back, until the machine is at rest.
    fn apply(&mut self, event: Event) -> Drive {
        let mut drive = Drive::default();
        let mut queue = VecDeque::from([event]);
        let mut rounds = 0;
        while let Some(event) = queue.pop_front() {
            rounds += 1;
            if rounds > 32 {
                drive.error = Some(Error::Protocol("the session state machine did not come to rest".into()));
                break;
            }
            for effect in step(&mut self.state, event) {
                if let Some(next) = self.run(effect, &mut drive) {
                    queue.push_back(next);
                }
            }
        }
        drive
    }

    fn run(&mut self, effect: Effect, drive: &mut Drive) -> Option<Event> {
        match effect {
            Effect::PostLogin { base, username, password } => Some(Event::LoginDone(self.post_login(&base, &username, &password))),
            Effect::IssueToken { base, cookie } => Some(Event::TokenDone(self.issue_token(&base, &cookie))),
            Effect::FetchSession { session } => Some(Event::SessionDone(self.fetch_session(&session))),
            Effect::Refresh { base, token } => Some(Event::RefreshDone(self.refresh(&base, &token))),
            Effect::Revoke { session } => {
                // Its answer does not matter: the token is forgotten here either way.
                self.revoke(&session).ok();
                None
            }
            Effect::Persist { base, session } => {
                self.persist(base.as_deref(), session.as_ref());
                None
            }
            Effect::Retry => {
                drive.retried = true;
                // A renewal during sign-in or restore has no call of its own to retry: the session
                // is what was being read, so it is read again, once.
                match self.state.session().filter(|s| s.info.is_none()).cloned() {
                    Some(session) if !drive.reread => {
                        drive.reread = true;
                        Some(Event::SessionDone(self.fetch_session(&session)))
                    }
                    _ => None,
                }
            }
            Effect::Failed(e) => {
                drive.error = Some(e);
                None
            }
        }
    }

    fn post_login(&mut self, base: &str, username: &str, password: &str) -> Result<String, Error> {
        let request = Request::new(Method::Post, format!("{base}/login")).body(Body::Form(form(&[("username", username), ("password", password)])));
        let reply = self.send(request)?;
        match reply.status {
            302 | 303 => session_cookie(&reply.cookies).ok_or_else(|| Error::Protocol("login answered 302 without a session cookie".into())),
            401 => Err(Error::InvalidCredentials),
            403 => Err(Error::Blacklisted),
            _ => Err(Error::from_status(reply.status, &reply.body)),
        }
    }

    fn issue_token(&mut self, base: &str, cookie: &str) -> Result<Token, Error> {
        let request = Request::new(Method::Post, format!("{base}/api/client-bridge/token"))
            .header("cookie", format!("session={cookie}"))
            .body(Body::Json(json!({ "device": self.device.clone().unwrap_or_default() }).to_string()));
        let reply = self.send(request)?;
        if !(200..300).contains(&reply.status) {
            return Err(Error::from_status(reply.status, &reply.body));
        }
        let v: Value = serde_json::from_str(&reply.body).map_err(|e| Error::Protocol(format!("not JSON: {e}")))?;
        Ok(Token { token: text(&v, "token").ok_or_else(|| Error::Protocol("token answer without token".into()))?, expires_at: v.get("expiresAt").and_then(Value::as_str).map(str::to_owned), cookie: session_cookie(&reply.cookies) })
    }

    fn fetch_session(&mut self, session: &Session) -> Result<SessionInfo, Error> {
        let request = self.authenticate(Request::new(Method::Get, format!("{}/api/client-bridge/session", session.base)), Auth::Bearer, Some(session))?;
        let reply = self.send(request)?;
        if !(200..300).contains(&reply.status) {
            return Err(Error::from_status(reply.status, &reply.body));
        }
        SessionInfo::from_body(&reply.body)
    }

    fn refresh(&mut self, base: &str, token: &str) -> Result<Token, Error> {
        let request = Request::new(Method::Post, format!("{base}/api/client-bridge/token/refresh")).body(Body::Json(json!({ "token": token }).to_string()));
        let reply = self.send(request)?;
        if !(200..300).contains(&reply.status) {
            return Err(Error::from_status(reply.status, &reply.body));
        }
        let v: Value = serde_json::from_str(&reply.body).map_err(|e| Error::Protocol(format!("not JSON: {e}")))?;
        Ok(Token { token: token.to_owned(), expires_at: v.get("expiresAt").and_then(Value::as_str).map(str::to_owned), cookie: session_cookie(&reply.cookies) })
    }

    fn revoke(&mut self, session: &Session) -> Result<bool, Error> {
        let request = self.authenticate(Request::new(Method::Post, format!("{}/api/client-bridge/token/revoke", session.base)).body(Body::Json(json!({ "token": session.token }).to_string())), Auth::Bearer, Some(session))?;
        let reply = self.send(request)?;
        if !(200..300).contains(&reply.status) {
            return Err(Error::from_status(reply.status, &reply.body));
        }
        crate::types::revoked_from_body(&reply.body)
    }

    fn persist(&mut self, base: Option<&str>, session: Option<&Session>) {
        match (base, session) {
            (Some(base), Some(session)) => {
                self.secrets.set(KEYS.base, base).ok();
                self.secrets.set(KEYS.token, &session.token).ok();
                self.secrets.set(KEYS.expires, session.expires_at.as_deref().unwrap_or("")).ok();
                if let Some(cookie) = &session.cookie {
                    self.secrets.set(KEYS.cookie, cookie).ok();
                } else {
                    self.secrets.delete(KEYS.cookie);
                }
                if let Some(device) = &self.device {
                    self.secrets.set(KEYS.device, device).ok();
                }
            }
            (Some(base), None) => {
                self.secrets.set(KEYS.base, base).ok();
                self.forget();
            }
            (None, _) => self.forget(),
        }
    }

    fn forget(&mut self) {
        for key in [KEYS.token, KEYS.cookie, KEYS.expires] {
            self.secrets.delete(key);
        }
    }

    // ── Requests ───────────────────────────────────────────────────────────

    fn get(&mut self, path: &str, auth: Auth) -> Result<Reply, Error> {
        let base = self.state.base().ok_or_else(|| Error::InvalidServer("no server".into()))?.to_owned();
        let request = self.authenticate(Request::new(Method::Get, format!("{base}{path}")), auth, None)?;
        self.request(request, auth)
    }

    fn post_json(&mut self, path: &str, body: Value, auth: Auth) -> Result<Reply, Error> {
        let base = self.state.base().ok_or_else(|| Error::InvalidServer("no server".into()))?.to_owned();
        let request = self.authenticate(Request::new(Method::Post, format!("{base}{path}")).body(Body::Json(body.to_string())), auth, None)?;
        self.request(request, auth)
    }

    /// Sends, and once more with a renewed cookie when the answer is 401 and the machine renewed it.
    fn request(&mut self, request: Request, auth: Auth) -> Result<Reply, Error> {
        let again = request.clone_for_retry();
        let reply = self.send(request)?;
        if reply.status == 401 {
            let drive = self.apply(Event::Unauthorized);
            if drive.retried && self.state.is_ready() {
                let again = self.authenticate(again, auth, self.state.session())?;
                return self.send(again);
            }
            return Err(drive.error.unwrap_or_else(|| Error::from_status(401, &reply.body)));
        }
        if reply.status == 403 && serde_json::from_str::<Value>(&reply.body).ok().and_then(|v| v.get("terminated").and_then(Value::as_bool)) == Some(true) {
            self.apply(Event::Terminated);
            return Err(Error::Terminated);
        }
        Ok(reply)
    }

    /// Adds the session's credentials to a request: the cookie, and the bearer token where the
    /// endpoint takes one. On `wasm32` the browser carries the cookie itself.
    fn authenticate(&self, mut request: Request, auth: Auth, session: Option<&Session>) -> Result<Request, Error> {
        let session = session.or_else(|| self.state.session());
        let Some(session) = session else { return Err(Error::Unauthorized { code: None }) };
        match auth {
            Auth::Cookie => {
                if let Some(cookie) = &session.cookie {
                    request = request.header("cookie", format!("session={cookie}"));
                }
            }
            Auth::Bearer => {
                if let Some(cookie) = &session.cookie {
                    request = request.header("cookie", format!("session={cookie}"));
                }
                request = request.header("authorization", format!("Bearer {}", session.token));
            }
        }
        Ok(request)
    }

    fn send(&self, mut request: Request) -> Result<Reply, Error> {
        request = request.header("accept", "application/json").header("user-agent", format!("vcode-velis-client/{}", env!("CARGO_PKG_VERSION")));
        if let Some(version) = &self.version {
            request = request.header("x-velis-code-version", version.clone());
        }
        if let Some(platform) = &self.platform {
            request = request.header("x-velis-code-platform", platform.clone());
        }
        self.http.send(&request)
    }
}

impl Request {
    /// The same request without credentials, to authenticate again after a renewal.
    fn clone_for_retry(&self) -> Request {
        Request { method: self.method, url: self.url.clone(), headers: Vec::new(), body: match &self.body { Body::None => Body::None, Body::Json(j) => Body::Json(j.clone()), Body::Form(f) => Body::Form(f.clone()) } }
    }
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// An origin: `http://` or `https://`, a host, nothing after a path's end, no query or fragment,
/// no trailing slash.
pub fn normalize(base: &str) -> Result<String, Error> {
    let base = base.trim().trim_end_matches('/');
    let (scheme, rest) = base.split_once("://").ok_or_else(|| Error::InvalidServer(format!("{base:?} is not an origin (expected https://…)")))?;
    if !matches!(scheme, "http" | "https") || rest.is_empty() || rest.contains(['?', '#', ' ']) {
        return Err(Error::InvalidServer(format!("{base:?} is not an origin (expected https://host[:port])")));
    }
    Ok(base.to_owned())
}