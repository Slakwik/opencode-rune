//! The client side of the VELIS core API (`velis/velis-core`, the `client-bridge` protocol 1):
//! signing in, the client token, the session, model access through the LiteLLM proxy, the skill
//! catalog, the notification feed and the client's telemetry, usage and audit uploads. vcode is a
//! client of the OpenCode server for the agent; this crate is its other half, the one that talks
//! to VELIS as the desktop client VELIS Code does.
//!
//! Two halves, kept apart on purpose:
//!
//! - [`machine`] is the explicit state machine of the connection — `Offline`, `LoggingIn`,
//!   `SigningIn`, `Ready`, `Refreshing`, `Ended` — with one transition function,
//!   [`machine::step`], that returns the effects to run ([`machine::Effect`]: the requests to
//!   make, the secrets to keep or forget) and never performs them. Timers and completions arrive
//!   as [`machine::Event`]s. A feature that drives the client from the UI holds the [`State`] and
//!   polls it; nothing here encodes state in flags.
//! - [`http`] performs a request and [`Velis`] runs the effects in order, feeding each result back
//!   into the machine, so the imperative API (`login`, `session`, `skills`, …) is a thin loop over
//!   `step`.
//!
//! How VELIS authenticates a client (`velis-core` `app/deps.py`, `app/routers/client_bridge.py`):
//! `POST /login` is a form that answers `302` and a signed `session` cookie (8 h); the client
//! then trades the cookie for a long-lived bearer token (`POST /api/client-bridge/token`, 30 days
//! sliding, 90 absolute) and renews the cookie without a password through
//! `POST /api/client-bridge/token/refresh`. Most `client-bridge` endpoints take the token as
//! `Authorization: Bearer`, but the ones a client needs every day — `model-access`, `models`,
//! `skills`, `usage/me`, the notification feed, the uploads — read the cookie alone, so the
//! client keeps both and renews the cookie whenever one of them answers 401 (`Refreshing`).
//!
//! Secrets (the token, the cookie, the server) are kept by a [`secrets::SecretStore`] the host
//! supplies: an OS keyring in the app, [`secrets::Ephemeral`] for a session that persists nothing.
#![forbid(unsafe_code)]

pub mod client;
pub mod error;
pub mod http;
pub mod machine;
pub mod secrets;
pub mod types;

pub use client::Velis;
pub use error::Error;
pub use machine::{Effect, Event, State, step};
pub use secrets::SecretStore;
pub use types::{
    Accepted, Counts, Model, ModelAccess, Models, ModuleInfo, Notification, NotificationsPage, Policy, RoleInfo, SessionInfo,
    Skill, Usage,
};

/// The client-bridge protocol this client speaks (`protocol` in every answer; `GET /api/client-bridge/session`).
pub const PROTOCOL: u64 = 1;