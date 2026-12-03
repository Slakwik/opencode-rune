//! Desktop host adapter for `vcode-feature-velis` (`features/velis`): the state slot, the OS
//! keyring behind the client's secret store, the `Velis` Luau service's data, and the kernel
//! registration (the poll that resumes Luau, and the restore at start-up).

pub use vcode_feature_velis::*;

use rune_luau::Data;
use vcode_kernel::{Feature, KernelBuilder, Slot};
use vcode_plugin_runtime::luau::{json_to_data, map};

use crate::App;

static VELIS: Slot<VelisState> = Slot::new();

/// The token and the cookie, in the OS keyring under the plugin runtime's `velis` namespace
/// (`opencode.plugin.velis`): fail-closed, never a plaintext file.
struct Keyring;

impl vcode_velis_client::SecretStore for Keyring {
    fn get(&self, key: &str) -> Option<String> {
        vcode_plugin_runtime::secrets::get("velis", key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        vcode_plugin_runtime::secrets::set("velis", key, value)
            .then_some(())
            .ok_or_else(|| "the OS keyring refused or is unavailable".to_owned())
    }

    fn delete(&self, key: &str) {
        vcode_plugin_runtime::secrets::delete("velis", key);
    }
}

impl VelisHost for App {
    fn state(&self) -> &VelisState {
        self.kernel.slots.get(&VELIS)
    }

    fn state_mut(&mut self) -> &mut VelisState {
        self.kernel.slots.get_mut(&VELIS)
    }

    fn secrets(&self) -> Box<dyn vcode_velis_client::SecretStore + Send> {
        Box::new(Keyring)
    }

    fn identity(&self) -> Identity {
        let version = format!("vcode {}", env!("CARGO_PKG_VERSION"));
        Identity {
            version: version.clone(),
            platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
            device: version,
        }
    }

    /// vcode's OpenCode server configuration (`<vcode config>/opencode/opencode.json`, where
    /// `sidecar/shell_env.rs` points the server's `OPENCODE_CONFIG_DIR`); with
    /// `VCODE_DESKTOP_REUSE_SERVER`, `OPENCODE_CONFIG_DIR` or `~/.config/opencode` as before.
    fn opencode_config(&self) -> Option<std::path::PathBuf> {
        let shared = std::env::var_os("VCODE_DESKTOP_REUSE_SERVER").is_some_and(|v| v == "1");
        if !shared && let Some(config) = crate::dirs::config() {
            return Some(config.join("opencode").join("opencode.json"));
        }
        let dir = match std::env::var_os("OPENCODE_CONFIG_DIR").filter(|v| !v.is_empty()) {
            Some(dir) => std::path::PathBuf::from(dir),
            None => {
                let home = crate::dirs::home();
                (!home.is_empty()).then(|| std::path::PathBuf::from(home).join(".config").join("opencode"))?
            }
        };
        Some(dir.join("opencode.json"))
    }
}

/// The session as the `VelisState` Luau record.
pub fn state_data(app: &App) -> Data {
    view_to_data(&view(app))
}

/// Grows whenever the state changed: what `Velis.StateChanged` follows.
pub fn revision(app: &App) -> u64 {
    vcode_feature_velis::revision(app)
}

/// What a `Velis:*Async` resumes with: the `VelisState` record, or the `VelisResponse` of a
/// request; an error string when nothing came back.
pub fn reply_data(reply: Result<Reply, String>) -> Data {
    match reply {
        Ok(Reply::State(view)) => view_to_data(&view),
        Ok(Reply::Json { ok, status, json }) => map([
            ("ok", Data::Bool(ok)),
            ("status", Data::Integer(i64::from(status))),
            ("json", json.as_ref().map(json_to_data).unwrap_or(Data::Nil)),
        ]),
        Err(why) => map([("ok", Data::Bool(false)), ("error", Data::String(why))]),
    }
}

fn view_to_data(view: &View) -> Data {
    let mut fields = vec![("phase", Data::String(view.phase.as_str().to_owned())), ("busy", Data::Bool(view.busy))];
    if let Some(server) = &view.server {
        fields.push(("server", Data::String(server.clone())));
    }
    if let Some(username) = &view.username {
        fields.push(("username", Data::String(username.clone())));
    }
    if let Some(name) = &view.display_name {
        fields.push(("displayName", Data::String(name.clone())));
    }
    if !view.groups.is_empty() {
        fields.push(("groups", Data::List(view.groups.iter().map(|g| Data::String(g.clone())).collect())));
    }
    if let Some(error) = &view.error {
        fields.push(("error", Data::String(error.clone())));
    }
    map(fields)
}

/// Kernel feature registration for Velis.
pub struct VelisFeature;

impl Feature<App> for VelisFeature {
    fn id(&self) -> &'static str {
        "feature.velis"
    }

    fn register(&self, builder: &mut KernelBuilder<App>) {
        builder.register_slot(&VELIS);
        builder.schedule(crate::tick::stage::INGEST_LOCAL, "velis.poll", |s, _, tx| poll(s, tx));
        // The worker starts with the window, and the kept session is read back at once; the
        // answer arrives through the poll.
        builder.add_setup("velis.restore", |s, _| {
            start(s);
            restore(s, |_| {});
        });
    }
}