//! The server's UI feature flags for what a view shows (`GET /api/experimental/flag`,
//! `packages/session-ui/src/context/data.tsx`'s `flags` and `flag(key)`, `anomalyco/opencode#66469`).

use std::collections::BTreeMap;

/// Code Mode's full timeline (`packages/schema/src/config/flag.ts`'s `ui`): a script's steps
/// draw flat and count in group labels, and its file changes show and count.
pub const FULL_CODEMODE: &str = "full_codemode";

/// Flags by name. An unknown flag, or one not loaded, reads as off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flags(BTreeMap<String, bool>);

impl Flags {
    /// Whether flag `name` is on: off when it isn't listed.
    pub fn on(&self, name: &str) -> bool {
        self.0.get(name).copied().unwrap_or(false)
    }

    pub fn set(&mut self, name: impl Into<String>, on: bool) {
        self.0.insert(name.into(), on);
    }
}
