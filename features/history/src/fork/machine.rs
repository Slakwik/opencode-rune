//! Thin adapter binding `vcode_runtime::machines::fork` to [`crate::rewind::SavedDraft`].

use crate::rewind::SavedDraft;

pub use vcode_runtime::machines::fork::{Surface, TIMEOUT_SECS, Target};

pub type Boundary = vcode_runtime::machines::fork::Boundary<SavedDraft>;
pub type State = vcode_runtime::machines::fork::State<SavedDraft>;
pub type Fork = vcode_runtime::machines::fork::Fork<SavedDraft>;
pub type Event = vcode_runtime::machines::fork::Event<SavedDraft>;
pub type Effect = vcode_runtime::machines::fork::Effect<SavedDraft>;
