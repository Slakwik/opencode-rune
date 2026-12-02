//! What a call to VELIS fails with, and which of those the state machine acts on.

use std::fmt;

/// Why a request did not give what it was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The server address is not one this client can call (not `http://` or `https://`).
    InvalidServer(String),
    /// No answer arrived: TLS, DNS, a timeout, a connection the server closed.
    Transport(String),
    /// The server answered with a status the call does not handle; `body` is what it sent.
    Status { code: u16, body: String },
    /// 401 at `POST /login`: wrong login or password.
    InvalidCredentials,
    /// 403 at `POST /login`: an administrator blocked the user.
    Blacklisted,
    /// 401 anywhere else: no session, an expired cookie, a token the server does not know
    /// (`{"error": "invalid_token"}`). The machine renews the cookie on it (`Refreshing`).
    Unauthorized { code: Option<String> },
    /// 403 `{"terminated": true}`: an administrator ended the session or blocked the user since.
    Terminated,
    /// 403 `{"error": "account_disabled"}` at token refresh: the domain account is off, and the
    /// server revoked the token.
    AccountDisabled,
    /// 404 `{"error": "no_personal_token"}`: the user has no LiteLLM key, or personal tokens are off.
    NoPersonalToken,
    /// 409 `{"error": "personal_token_not_retrievable"}`: a key exists but the server only knows its mask.
    TokenNotRetrievable { masked: Option<String>, expires_at: Option<String> },
    /// 403 with the server's own reason: `skill_not_allowed`, `module_forbidden`, …
    Forbidden { code: String, detail: String },
    /// The server answered with something this client could not read as what it expected.
    Protocol(String),
}

impl Error {
    /// The error a reply stands for, from its status and body (`error`, `detail` and `terminated`
    /// are the three keys the server explains itself with).
    pub fn from_status(status: u16, body: &str) -> Error {
        let v: serde_json::Value = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
        let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_owned);
        match status {
            401 => Error::Unauthorized { code: text("error").or_else(|| text("detail")) },
            403 if v.get("terminated").and_then(|t| t.as_bool()) == Some(true) => Error::Terminated,
            403 => match text("error").as_deref() {
                Some("account_disabled") => Error::AccountDisabled,
                Some(code) => Error::Forbidden { code: code.to_owned(), detail: text("detail").unwrap_or_default() },
                None => Error::Forbidden { code: "forbidden".into(), detail: text("detail").unwrap_or_else(|| body.into()) },
            },
            404 if text("error").as_deref() == Some("no_personal_token") => Error::NoPersonalToken,
            409 if text("error").as_deref() == Some("personal_token_not_retrievable") => Error::TokenNotRetrievable {
                masked: text("maskedKey"),
                expires_at: text("expiresAt"),
            },
            _ => Error::Status { code: status, body: body.chars().take(400).collect() },
        }
    }

    /// 401 or 403 terminated: the session is not good enough for this call as it is.
    pub fn is_auth(&self) -> bool {
        matches!(self, Error::Unauthorized { .. } | Error::Terminated)
    }

    /// The machine ends the session on it: the token is gone or the account is off.
    pub fn is_final(&self) -> bool {
        matches!(self, Error::AccountDisabled | Error::Terminated)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidServer(why) => write!(f, "invalid VELIS server address: {why}"),
            Error::Transport(why) => write!(f, "VELIS did not answer: {why}"),
            Error::Status { code, body } => write!(f, "VELIS answered {code}: {body}"),
            Error::InvalidCredentials => f.write_str("wrong login or password"),
            Error::Blacklisted => f.write_str("an administrator blocked this user"),
            Error::Unauthorized { code } => write!(f, "not signed in to VELIS{}", code.as_deref().map(|c| format!(" ({c})")).unwrap_or_default()),
            Error::Terminated => f.write_str("the VELIS session was ended by an administrator"),
            Error::AccountDisabled => f.write_str("the domain account is disabled"),
            Error::NoPersonalToken => f.write_str("no personal token for models: get one in the VELIS profile"),
            Error::TokenNotRetrievable { masked, .. } => write!(f, "the personal token exists but only its mask is known{}", masked.as_deref().map(|m| format!(" ({m})")).unwrap_or_default()),
            Error::Forbidden { code, detail } => write!(f, "VELIS refused: {code}{}", if detail.is_empty() { String::new() } else { format!(": {detail}") }),
            Error::Protocol(why) => write!(f, "VELIS answered in a shape this client does not know: {why}"),
        }
    }
}

impl std::error::Error for Error {}