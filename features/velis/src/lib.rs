//! The VELIS session of vcode (`features/velis`): signing in and out, the token and cookie the
//! OS keyring keeps, and requests to the VELIS API as the signed-in user. The client itself is
//! `vcode-velis-client`; this crate is its window-side half — a worker thread that owns the
//! client (every request is blocking), the per-window view of the session that plugins draw, and
//! the completions Luau resumes with.
//!
//! Keep the host boundary object-safe (`dyn VelisHost`) so `apps/desktop` does not
//! re-monomorphize this crate's codegen, and keep per-window state in `vcode_kernel::StateSlots`
//! instead of adding fields to `struct App`. Desktop wires `VelisHost` and `Feature<App>` in
//! `apps/desktop/src/surfaces/velis.rs`.

#![forbid(unsafe_code)]

mod provider;
mod worker;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use rune::Tx;
use serde_json::Value;
use vcode_velis_client::SecretStore;

pub use worker::{Identity, Job, Message};

/// Where the VELIS session stands, as a plugin draws it (`VelisPhase` of the contract).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// No session; a server may be set.
    #[default]
    Offline,
    /// A sign-in is under way.
    SigningIn,
    /// Signed in.
    Ready,
    /// Over until the user signs in again (`View::error` says why).
    Ended,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Offline => "offline",
            Phase::SigningIn => "signing-in",
            Phase::Ready => "ready",
            Phase::Ended => "ended",
        }
    }
}

/// The session as the window sees it (`VelisState` of the contract).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub phase: Phase,
    pub server: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub groups: Vec<String>,
    /// A request is under way.
    pub busy: bool,
    /// Why the last request failed, in words for the user.
    pub error: Option<String>,
}

/// What a request resumes with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The session moved: the state as it stands now.
    State(View),
    /// A request's answer: the status, and the body when it was JSON.
    Json { ok: bool, status: u16, json: Option<Value> },
}

/// The view of the client's state.
pub fn view_of(state: &vcode_velis_client::State) -> View {
    let (phase, session) = match state {
        vcode_velis_client::State::Offline { .. } => (Phase::Offline, None),
        vcode_velis_client::State::LoggingIn { .. } | vcode_velis_client::State::SigningIn { .. } | vcode_velis_client::State::Refreshing { .. } => (Phase::SigningIn, None),
        vcode_velis_client::State::Ready(session) => (Phase::Ready, Some(session)),
        vcode_velis_client::State::Ended { .. } => (Phase::Ended, None),
    };
    let server = state.base().map(str::to_owned);
    let mut view = View { phase, server, username: None, display_name: None, groups: Vec::new(), busy: false, error: None };
    match (session, state) {
        (Some(session), _) => {
            view.username = Some(session.info.as_ref().map_or(String::new(), |i| i.username.clone()));
            view.display_name = session.info.as_ref().map(|i| i.display_name.clone());
            view.groups = session.info.as_ref().map(|i| i.groups.clone()).unwrap_or_default();
        }
        (None, vcode_velis_client::State::Ended { why, .. }) => {
            view.error = Some(match why {
                vcode_velis_client::machine::Ended::LoggedOut => "signed out".to_owned(),
                vcode_velis_client::machine::Ended::Revoked => "the token is no longer known".to_owned(),
                vcode_velis_client::machine::Ended::AccountDisabled => "the domain account is disabled".to_owned(),
                vcode_velis_client::machine::Ended::Terminated => "the session was ended by an administrator".to_owned(),
            });
        }
        (None, _) => {}
    }
    view
}

/// What resumes when a job's answer arrives: a Luau completer in the desktop adapter.
type Completion = Box<dyn FnOnce(Result<Reply, String>)>;

#[derive(Default)]
struct Inner {
    jobs: Option<Sender<Job>>,
    messages: Option<Receiver<Message>>,
    pending: HashMap<u64, Completion>,
    view: View,
    revision: u64,
    next: u64,
}

/// Per-window tracked state stored in `vcode_kernel::StateSlots`.
#[derive(Default)]
pub struct VelisState {
    inner: Rc<RefCell<Inner>>,
}

impl std::fmt::Debug for VelisState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VelisState").field("view", &self.inner.borrow().view).field("revision", &self.inner.borrow().revision).finish()
    }
}

/// Object-safe host boundary implemented by the desktop adapter (`apps/desktop/src/surfaces/velis.rs`).
pub trait VelisHost: vcode_kernel::AppEnv + vcode_kernel::AppFeedback + vcode_kernel::AppOverlays {
    fn state(&self) -> &VelisState;
    fn state_mut(&mut self) -> &mut VelisState;
    /// Where the token and the cookie are kept: the OS keyring in the app.
    fn secrets(&self) -> Box<dyn SecretStore + Send>;
    /// How the client names itself to the server.
    fn identity(&self) -> Identity;
    /// The OpenCode server's global configuration (`~/.config/opencode/opencode.json`), where
    /// the VELIS models are written as a provider. `None` when this host has no such file.
    fn opencode_config(&self) -> Option<PathBuf> {
        None
    }
}

/// Starts the worker: the keyring, the identity and the waker come from the host. Nothing to do
/// once it runs. Called from the window's setup, and again from the first poll for a window
/// that had no setup.
pub fn start(host: &dyn VelisHost) -> bool {
    let state = host.state();
    let mut inner = state.inner.borrow_mut();
    if inner.jobs.is_some() {
        return true;
    }
    let waker = host.waker();
    let (jobs, messages) = worker::start(host.secrets(), host.identity(), waker);
    inner.jobs = Some(jobs);
    inner.messages = Some(messages);
    true
}

/// The session as it stands.
pub fn view(host: &dyn VelisHost) -> View {
    host.state().inner.borrow().view.clone()
}

/// Grows whenever [`view`] changed: what `Velis.StateChanged` follows.
pub fn revision(host: &dyn VelisHost) -> u64 {
    host.state().inner.borrow().revision
}

/// Per-frame poll: takes the worker's messages, updates the view, and resumes the completions.
/// Returns `true` when the window should redraw.
pub fn poll(host: &mut dyn VelisHost, tx: &mut Tx) -> bool {
    if !start(host) {
        return false;
    }
    let state = host.state();
    let mut changed = false;
    {
        let mut inner = state.inner.borrow_mut();
        let messages = inner.messages.take();
        if let Some(messages) = &messages {
            loop {
                match messages.try_recv() {
                    Ok(Message::View(view)) => {
                        let next = View { busy: !inner.pending.is_empty(), ..view };
                        if inner.view != next {
                            inner.view = next;
                            inner.revision += 1;
                            changed = true;
                        }
                    }
                    Ok(Message::Reply { id, answer }) => {
                        if let Some(done) = inner.pending.remove(&id) {
                            done(answer);
                        }
                        let busy = !inner.pending.is_empty();
                        if inner.view.busy != busy {
                            inner.view.busy = busy;
                            inner.revision += 1;
                            changed = true;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        inner.jobs = None;
                        break;
                    }
                }
            }
        }
        inner.messages = messages;
    }
    if changed {
        tx.instant();
    }
    changed
}

fn submit(host: &dyn VelisHost, job: impl FnOnce(u64) -> Job, done: Completion) {
    let state = host.state();
    let mut inner = state.inner.borrow_mut();
    let Some(jobs) = inner.jobs.clone() else {
        // No worker to run it: the caller hears it now rather than waiting for nothing.
        done(Err("the VELIS client is not running".into()));
        return;
    };
    let id = inner.next;
    inner.next += 1;
    inner.pending.insert(id, done);
    if jobs.send(job(id)).is_err() {
        inner.pending.remove(&id);
        return;
    }
    if !inner.view.busy {
        inner.view.busy = true;
        inner.revision += 1;
    }
}

/// `Velis:LoginAsync`: signs in; resumes with the state it settled on.
pub fn login(host: &dyn VelisHost, username: &str, password: &str, done: impl FnOnce(Result<Reply, String>) + 'static) {
    submit(host, |id| Job::Login { username: username.to_owned(), password: password.to_owned(), id }, Box::new(done));
}

/// `Velis:LogoutAsync`: revokes the token and forgets it here.
pub fn logout(host: &dyn VelisHost, done: impl FnOnce(Result<Reply, String>) + 'static) {
    submit(host, |id| Job::Logout { id }, Box::new(done));
}

/// `Velis:RestoreAsync`: the kept session, read back.
pub fn restore(host: &dyn VelisHost, done: impl FnOnce(Result<Reply, String>) + 'static) {
    submit(host, |id| Job::Restore { id }, Box::new(done));
}

/// `Velis:SessionAsync`: the session, read again.
pub fn session(host: &dyn VelisHost, done: impl FnOnce(Result<Reply, String>) + 'static) {
    submit(host, |id| Job::Session { id }, Box::new(done));
}

/// `Velis:SetServerAsync`: the server to talk to.
pub fn set_server(host: &dyn VelisHost, server: &str, done: impl FnOnce(Result<Reply, String>) + 'static) {
    submit(host, |id| Job::SetServer { server: server.to_owned(), id }, Box::new(done));
}

/// `Velis:SyncProviderAsync`: the models as the OpenCode server's `velis` provider.
pub fn sync_provider(host: &dyn VelisHost, done: impl FnOnce(Result<Reply, String>) + 'static) {
    let Some(config_path) = host.opencode_config() else {
        done(Err("this host has no OpenCode configuration to write".into()));
        return;
    };
    submit(host, move |id| Job::SyncProvider { config_path, id }, Box::new(done));
}

/// `Velis:RequestAsync`: a request to the VELIS API as the signed-in user.
pub fn request(host: &dyn VelisHost, method: &str, path: &str, body: Option<Value>, done: impl FnOnce(Result<Reply, String>) + 'static) {
    submit(host, |id| Job::Request { method: method.to_owned(), path: path.to_owned(), body, id }, Box::new(done));
}