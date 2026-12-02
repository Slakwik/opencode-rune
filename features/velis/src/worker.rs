//! The worker thread that owns the VELIS client: every request to the server is blocking
//! (`ureq`), so it runs here, and the window hears back through `messages` and its `waker`.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use rune::Waker;
use serde_json::Value;

use vcode_velis_client::{SecretStore, Velis};

use super::{Reply, View, view_of};

/// What the window asks the worker.
pub enum Job {
    SetServer { server: String, id: u64 },
    Login { username: String, password: String, id: u64 },
    Logout { id: u64 },
    Restore { id: u64 },
    Session { id: u64 },
    Request { method: String, path: String, body: Option<Value>, id: u64 },
    /// Writes the models into the OpenCode server's configuration (crate::provider).
    SyncProvider { config_path: PathBuf, id: u64 },
}

/// What the worker tells the window: the state as it stands now, then the answer to a job.
pub enum Message {
    View(View),
    Reply { id: u64, answer: Result<Reply, String> },
}

/// How the worker names itself to the server.
pub struct Identity {
    pub version: String,
    pub platform: String,
    pub device: String,
}

/// Starts the worker with the host's secret store. It serves until the window drops `jobs`.
pub fn start(secrets: Box<dyn SecretStore + Send>, identity: Identity, waker: Option<Waker>) -> (Sender<Job>, Receiver<Message>) {
    let (jobs, job_rx) = std::sync::mpsc::channel::<Job>();
    let (msg_tx, messages) = std::sync::mpsc::channel::<Message>();
    std::thread::Builder::new()
        .name("vcode-velis".into())
        .spawn(move || run(secrets, identity, job_rx, msg_tx, waker))
        .ok();
    (jobs, messages)
}

fn run(secrets: Box<dyn SecretStore + Send>, identity: Identity, jobs: Receiver<Job>, messages: Sender<Message>, waker: Option<Waker>) {
    let mut velis = Velis::new(secrets).with_timeout(vcode_velis_client::client::TIMEOUT);
    velis.identify(&identity.version, &identity.platform).device(&identity.device);
    while let Ok(job) = jobs.recv() {
        // A request's answer is its own; every other job's answer is the state it settled on.
        let (id, outcome): (u64, Result<Option<Reply>, String>) = match job {
            Job::SetServer { server, id } => (id, velis.set_server(&server).map(|_| None).map_err(|e| e.to_string())),
            Job::Login { username, password, id } => (id, velis.login(&username, &password).map(|_| None).map_err(|e| e.to_string())),
            Job::Logout { id } => {
                velis.logout();
                (id, Ok(None))
            }
            Job::Restore { id } => (id, velis.restore().map(|_| None).map_err(|e| e.to_string())),
            Job::Session { id } => (id, velis.session_info().map(|_| None).map_err(|e| e.to_string())),
            Job::Request { method, path, body, id } => (id, request(&mut velis, &method, &path, body.as_ref()).map(Some)),
            Job::SyncProvider { config_path, id } => (id, crate::provider::sync(&mut velis, &config_path).map(Some)),
        };
        let view = view_of(velis.state());
        let error = outcome.as_ref().err().cloned().or(view.error.clone());
        let view = View { error, ..view };
        let answer = match outcome {
            Ok(Some(reply)) => Ok(reply),
            Ok(None) => Ok(Reply::State(view.clone())),
            Err(why) => Err(why),
        };
        // The window is gone when either send fails: the loop ends on the next `recv`.
        messages.send(Message::View(view)).ok();
        messages.send(Message::Reply { id, answer }).ok();
        if let Some(waker) = &waker {
            waker();
        }
    }
}

fn request(velis: &mut Velis<Box<dyn SecretStore + Send>>, method: &str, path: &str, body: Option<&Value>) -> Result<Reply, String> {
    velis.request_json(method, path, body.cloned()).map(|(status, json)| Reply::Json { ok: (200..300).contains(&status), status, json }).map_err(|e| e.to_string())
}