//! The connection to VELIS as one explicit state machine: one `enum State`, one transition
//! function ([`step`]) that returns the effects to run and performs none of them, and every
//! completion arriving as an [`Event`]. Illegal states are unrepresentable: a token exists only
//! in `Ready` and `Refreshing`, a password only in the `PostLogin` effect, never in the state.
//!
//! ```text
//!   Offline ──Server──▶ Offline(base) ──Login──▶ LoggingIn ──LoginDone(cookie)──▶ SigningIn
//!     ▲                                        ▲                                   │ TokenDone(token)
//!     │                                        │                                   ▼
//!     │  Logout / Revoke / AccountDisabled     └── LoginDone(Err) / TokenDone(Err) ──▶ Ready ──SessionDone──▶ Ready(info)
//!     │                                                                                   │
//!     │                       SessionDone(Err: auth) / Unauthorized (a call answered 401)  ▼
//!     ◀── RefreshDone(Err: token gone) ──────────────────────────────────────────── Refreshing(before)
//!     │                                                                                   │ RefreshDone(Ok: new cookie)
//!     │  Logout ──────────────────────────────▶ Offline ◀── Retry + Ready(renewed) ◀─────┘
//!     └── Terminated ──▶ Ended
//! ```

use crate::error::Error;
use crate::types::SessionInfo;

/// A signed-in client: what every request needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// The server's origin, `https://velis.itbg.ru`, without a trailing slash.
    pub base: String,
    /// The client token (`Authorization: Bearer`), 30 days sliding and 90 absolute.
    pub token: String,
    /// The signed `session` cookie's value (8 h): the cookie-only endpoints read it.
    pub cookie: Option<String>,
    /// When the token expires, as the server wrote it.
    pub expires_at: Option<String>,
    /// `GET /api/client-bridge/session`, once read.
    pub info: Option<SessionInfo>,
}

/// Why a session ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The user signed out; the token was revoked.
    LoggedOut,
    /// The server no longer knows the token (`invalid_token`).
    Revoked,
    /// The domain account is disabled; the server revoked the token.
    AccountDisabled,
    /// An administrator ended the session or blocked the user.
    Terminated,
}

impl Ended {
    fn of(error: &Error) -> Ended {
        match error {
            Error::AccountDisabled => Ended::AccountDisabled,
            _ => Ended::Revoked,
        }
    }
}

/// Where the connection is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No session. The server may be known already.
    Offline { base: Option<String> },
    /// `POST /login` is in flight. The password is in the effect, not here.
    LoggingIn { base: String, username: String },
    /// The cookie came; the token is being issued for it.
    SigningIn { base: String, cookie: String },
    /// Signed in.
    Ready(Session),
    /// A call answered 401: the cookie is being renewed with the token. `before` is the session
    /// to return to when the server simply does not answer.
    Refreshing { base: String, token: String, before: Session },
    /// The session is over until the user signs in again.
    Ended { base: Option<String>, why: Ended },
}

impl State {
    /// The signed-in session, when there is one.
    pub fn session(&self) -> Option<&Session> {
        match self {
            State::Ready(session) => Some(session),
            _ => None,
        }
    }

    /// The server, when one is known.
    pub fn base(&self) -> Option<&str> {
        match self {
            State::Offline { base } | State::Ended { base, .. } => base.as_deref(),
            State::LoggingIn { base, .. } | State::SigningIn { base, .. } | State::Refreshing { base, .. } => Some(base.as_str()),
            State::Ready(session) => Some(session.base.as_str()),
        }
    }

    /// A request may be sent in this state.
    pub fn is_ready(&self) -> bool {
        matches!(self, State::Ready(_))
    }
}

/// A token as `POST /api/client-bridge/token` and `/token/refresh` answer it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub token: String,
    pub expires_at: Option<String>,
    /// The cookie `/token/refresh` set (the issue endpoint leaves the caller's cookie as it is).
    pub cookie: Option<String>,
}

/// What happened, to the machine.
#[derive(Debug)]
pub enum Event {
    /// The server to talk to (an origin, `https://…`).
    Server(String),
    /// Sign in with a login and a password.
    Login { username: String, password: String },
    /// `POST /login`: the `session` cookie, or why not.
    LoginDone(Result<String, Error>),
    /// `POST /api/client-bridge/token`.
    TokenDone(Result<Token, Error>),
    /// A session read back from the secret store at start-up.
    Restore(Session),
    /// `GET /api/client-bridge/session`.
    SessionDone(Result<SessionInfo, Error>),
    /// A call answered 401.
    Unauthorized,
    /// `POST /api/client-bridge/token/refresh`.
    RefreshDone(Result<Token, Error>),
    /// A call answered 403 `{"terminated": true}`.
    Terminated,
    /// Sign out.
    Logout,
}

/// What the caller runs, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// `POST /login` as a form.
    PostLogin { base: String, username: String, password: String },
    /// `POST /api/client-bridge/token` with the cookie.
    IssueToken { base: String, cookie: String },
    /// `GET /api/client-bridge/session` with the session.
    FetchSession { session: Session },
    /// `POST /api/client-bridge/token/refresh` with the token, no cookie.
    Refresh { base: String, token: String },
    /// `POST /api/client-bridge/token/revoke` with the session; its answer does not matter.
    Revoke { session: Session },
    /// Keep the server, and the session when there is one, or forget the session.
    Persist { base: Option<String>, session: Option<Session> },
    /// The call that answered 401 again: the cookie is renewed.
    Retry,
    /// Something did not work out and the caller should know; the state says whether it changed.
    Failed(Error),
}

/// The one transition function. A completion for a state that has moved on (a late `LoginDone`
/// after `Logout`) changes nothing and runs nothing.
pub fn step(state: &mut State, event: Event) -> Vec<Effect> {
    let before = std::mem::replace(state, State::Offline { base: None });
    let (after, effects) = advance(before, event);
    *state = after;
    effects
}

fn advance(state: State, event: Event) -> (State, Vec<Effect>) {
    use Effect::*;
    let server = |base: &str| Persist { base: Some(base.to_owned()), session: None };
    let keep = |session: &Session| Persist { base: Some(session.base.clone()), session: Some(session.clone()) };
    let forget = || Persist { base: None, session: None };
    match (state, event) {
        // The server: known again, or changed (a change forgets the session).
        (State::Offline { .. }, Event::Server(base)) => (State::Offline { base: Some(base.clone()) }, vec![server(&base)]),
        (State::Ready(s), Event::Server(base)) if base == s.base => (State::Ready(s), Vec::new()),
        (State::Ready(_) | State::LoggingIn { .. } | State::SigningIn { .. } | State::Refreshing { .. } | State::Ended { .. }, Event::Server(base)) => {
            (State::Offline { base: Some(base.clone()) }, vec![server(&base)])
        }

        // Signing in: the session before it, if any, is forgotten and its token revoked.
        (State::Offline { base: Some(base) }, Event::Login { username, password }) => {
            (State::LoggingIn { base: base.clone(), username: username.clone() }, vec![server(&base), PostLogin { base, username, password }])
        }
        (State::Ended { base: Some(base), .. }, Event::Login { username, password }) => {
            (State::LoggingIn { base: base.clone(), username: username.clone() }, vec![server(&base), PostLogin { base, username, password }])
        }
        (State::Ready(s), Event::Login { username, password }) => {
            (State::LoggingIn { base: s.base.clone(), username: username.clone() }, vec![Revoke { session: s.clone() }, server(&s.base), PostLogin { base: s.base, username, password }])
        }
        (state @ (State::Offline { base: None } | State::Ended { base: None, .. }), Event::Login { .. }) => (state, vec![Failed(Error::InvalidServer("no server".into()))]),

        (State::LoggingIn { base, .. }, Event::LoginDone(Ok(cookie))) => (State::SigningIn { base: base.clone(), cookie: cookie.clone() }, vec![IssueToken { base, cookie }]),
        (State::LoggingIn { base, .. }, Event::LoginDone(Err(e))) => (State::Offline { base: Some(base) }, vec![Failed(e)]),
        (State::SigningIn { base, cookie }, Event::TokenDone(Ok(token))) => {
            let session = Session { base, token: token.token, cookie: token.cookie.or(Some(cookie)), expires_at: token.expires_at, info: None };
            let effects = vec![keep(&session), FetchSession { session: session.clone() }];
            (State::Ready(session), effects)
        }
        (State::SigningIn { base, .. }, Event::TokenDone(Err(e))) => (State::Offline { base: Some(base) }, vec![forget(), Failed(e)]),

        // A session from the store: the token is only good at its own server, which wins.
        (State::Offline { .. }, Event::Restore(session)) => {
            let effects = vec![keep(&session), FetchSession { session: session.clone() }];
            (State::Ready(session), effects)
        }

        // The session, read.
        (State::Ready(mut s), Event::SessionDone(Ok(info))) => {
            s.info = Some(info);
            let effects = vec![keep(&s)];
            (State::Ready(s), effects)
        }
        (State::Ready(s), Event::SessionDone(Err(e))) if e.is_auth() => {
            let effects = vec![Refresh { base: s.base.clone(), token: s.token.clone() }];
            (State::Refreshing { base: s.base.clone(), token: s.token.clone(), before: s }, effects)
        }
        (State::Ready(s), Event::SessionDone(Err(e))) => (State::Ready(s), vec![Failed(e)]),

        // A call answered 401: renew the cookie with the token.
        (State::Ready(s), Event::Unauthorized) => {
            let effects = vec![Refresh { base: s.base.clone(), token: s.token.clone() }];
            (State::Refreshing { base: s.base.clone(), token: s.token.clone(), before: s }, effects)
        }
        (State::Refreshing { base, before, .. }, Event::RefreshDone(Ok(token))) => {
            let session = Session {
                base,
                token: token.token,
                cookie: token.cookie.or(before.cookie),
                expires_at: token.expires_at.or(before.expires_at),
                info: before.info,
            };
            let effects = vec![keep(&session), Retry];
            (State::Ready(session), effects)
        }
        // The server did not answer: the old session still stands, the caller shows the failure.
        (State::Refreshing { before, .. }, Event::RefreshDone(Err(e))) if !e.is_auth() && !e.is_final() => (State::Ready(before), vec![Failed(e)]),
        // The token is gone: over until the user signs in again.
        (State::Refreshing { base, .. }, Event::RefreshDone(Err(e))) => (State::Ended { base: Some(base), why: Ended::of(&e) }, vec![forget(), Failed(e)]),
        (state @ State::Refreshing { .. }, Event::Unauthorized) => (state, Vec::new()),

        (State::Ready(s), Event::Terminated) => (State::Ended { base: Some(s.base), why: Ended::Terminated }, vec![forget()]),

        // Signing out.
        (State::Ready(s), Event::Logout) => (State::Offline { base: Some(s.base.clone()) }, vec![Revoke { session: s }, forget()]),
        (State::Ended { base, .. }, Event::Logout) => (State::Offline { base }, Vec::new()),
        (State::LoggingIn { base, .. } | State::SigningIn { base, .. } | State::Refreshing { base, .. }, Event::Logout) => (State::Offline { base: Some(base) }, vec![forget()]),

        // Everything else is a completion for a state that has moved on.
        (state, _) => (state, Vec::new()),
    }
}