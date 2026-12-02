//! One request to VELIS, performed. The transport of the state machine's effects: no decisions
//! live here, only the agent every HTTPS request of the app starts from (`net_trust`), the
//! timeouts, and the three things a reply carries that the client reads — its status, its body,
//! and the cookies it sets.

use std::time::Duration;

use crate::error::Error;

#[cfg(target_arch = "wasm32")]
extern crate ureq_web as ureq;

/// The body a request carries, already encoded.
pub enum Body {
    None,
    /// `application/json`.
    Json(String),
    /// `application/x-www-form-urlencoded` (see [`form`]).
    Form(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// A request as the client has it ready: the full URL, the headers in the order they are set,
/// and the body. The caller adds the authentication (`Cookie`, `Authorization`) itself.
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Request {
        Request { method, url: url.into(), headers: Vec::new(), body: Body::None }
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Request {
        self.headers.push((name, value.into()));
        self
    }

    pub fn body(mut self, body: Body) -> Request {
        self.body = body;
        self
    }
}

/// What a reply carries that the client reads.
pub struct Reply {
    pub status: u16,
    pub body: String,
    /// Every `Set-Cookie` header, whole. A page's browser keeps its cookies itself, so this is
    /// empty on `wasm32` and the session is carried by the browser.
    pub cookies: Vec<String>,
}

/// Performs requests with one timeout for each.
pub struct Http {
    timeout: Duration,
}

impl Http {
    pub fn new(timeout: Duration) -> Http {
        Http { timeout }
    }

    pub fn send(&self, request: &Request) -> Result<Reply, Error> {
        send(self.timeout, request)
    }
}

/// The `session` cookie's value among a reply's `Set-Cookie` headers (`session=<value>; …`).
pub fn session_cookie(cookies: &[String]) -> Option<String> {
    cookies.iter().find_map(|line| {
        let pair = line.split(';').next()?.trim();
        let (name, value) = pair.split_once('=')?;
        (name == "session" && !value.is_empty()).then(|| value.to_owned())
    })
}

/// `application/x-www-form-urlencoded`: every byte outside the unreserved set as `%XX`, which the
/// server decodes as `+` would be (`app/routers/auth.py` reads the form with Starlette).
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", percent(k), percent(v))).collect::<Vec<_>>().join("&")
}

fn percent(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn send(timeout: Duration, request: &Request) -> Result<Reply, Error> {
    // No redirect is followed: `POST /login` answers `302` and the cookie, and a redirect the
    // client followed would drop the cookie on the way.
    let agent: ureq::Agent = net_trust::agent_config_for(&request.url)
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .into();
    let url = request.url.as_str();
    let response = match (request.method, &request.body) {
        (Method::Get, _) => headers(agent.get(url), &request.headers).call(),
        (Method::Delete, _) => headers(agent.delete(url), &request.headers).call(),
        (Method::Post, Body::None) => headers(agent.post(url), &request.headers).send(()),
        (Method::Post, Body::Json(json)) => headers(agent.post(url), &request.headers).header("content-type", "application/json").send(json.as_str()),
        (Method::Post, Body::Form(form)) => headers(agent.post(url), &request.headers).header("content-type", "application/x-www-form-urlencoded").send(form.as_str()),
        (Method::Put, Body::None) => headers(agent.put(url), &request.headers).send(()),
        (Method::Put, Body::Json(json)) => headers(agent.put(url), &request.headers).header("content-type", "application/json").send(json.as_str()),
        (Method::Put, Body::Form(form)) => headers(agent.put(url), &request.headers).header("content-type", "application/x-www-form-urlencoded").send(form.as_str()),
        (Method::Patch, Body::None) => headers(agent.patch(url), &request.headers).send(()),
        (Method::Patch, Body::Json(json)) => headers(agent.patch(url), &request.headers).header("content-type", "application/json").send(json.as_str()),
        (Method::Patch, Body::Form(form)) => headers(agent.patch(url), &request.headers).header("content-type", "application/x-www-form-urlencoded").send(form.as_str()),
    };
    let mut response = response.map_err(|e| Error::Transport(e.to_string()))?;
    let cookies = response.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok().map(str::to_owned)).collect();
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().map_err(|e| Error::Transport(e.to_string()))?;
    Ok(Reply { status, body, cookies })
}

#[cfg(not(target_arch = "wasm32"))]
fn headers<B>(builder: ureq::RequestBuilder<B>, list: &[(&'static str, String)]) -> ureq::RequestBuilder<B> {
    list.iter().fold(builder, |b, (name, value)| b.header(*name, value.as_str()))
}

#[cfg(target_arch = "wasm32")]
fn send(timeout: Duration, request: &Request) -> Result<Reply, Error> {
    let agent: ureq::Agent = net_trust::agent_config_for(&request.url).timeout_global(Some(timeout)).http_status_as_error(false).build().into();
    let url = request.url.as_str();
    let with = |b: ureq::RequestBuilder<ureq::WithoutBody>| request.headers.iter().fold(b, |b, (n, v)| b.header(*n, v.as_str()));
    let with_body = |b: ureq::RequestBuilder<ureq::WithBody>| request.headers.iter().fold(b, |b, (n, v)| b.header(*n, v.as_str()));
    let mut response = match (request.method, &request.body) {
        (Method::Get, _) => with(agent.get(url)).call(),
        (Method::Delete, _) => with(agent.delete(url)).call(),
        (Method::Post, Body::None) => with_body(agent.post(url)).send(()),
        (Method::Post, Body::Json(json)) => with_body(agent.post(url)).header("content-type", "application/json").send(json.as_str()),
        (Method::Post, Body::Form(form)) => with_body(agent.post(url)).header("content-type", "application/x-www-form-urlencoded").send(form.as_str()),
        (Method::Put, Body::None) => with_body(agent.put(url)).send(()),
        (Method::Put, Body::Json(json)) => with_body(agent.put(url)).header("content-type", "application/json").send(json.as_str()),
        (Method::Put, Body::Form(form)) => with_body(agent.put(url)).header("content-type", "application/x-www-form-urlencoded").send(form.as_str()),
        (Method::Patch, Body::None) => with_body(agent.patch(url)).send(()),
        (Method::Patch, Body::Json(json)) => with_body(agent.patch(url)).header("content-type", "application/json").send(json.as_str()),
        (Method::Patch, Body::Form(form)) => with_body(agent.patch(url)).header("content-type", "application/x-www-form-urlencoded").send(form.as_str()),
    }
    .map_err(|e| Error::Transport(e.to_string()))?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().map_err(|e| Error::Transport(e.to_string()))?;
    Ok(Reply { status, body, cookies: Vec::new() })
}