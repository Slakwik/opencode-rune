//! Thin adapter binding `vcode_runtime::machines::rewind` to [`SavedDraft`].

use super::SavedDraft;

pub use vcode_runtime::machines::rewind::{DOUBT_SECS, TIMEOUT_SECS};

pub type Rollback = vcode_runtime::machines::rewind::Rollback<SavedDraft>;
pub type Operation = vcode_runtime::machines::rewind::Operation<SavedDraft>;
pub type Doubt = vcode_runtime::machines::rewind::Doubt<SavedDraft>;
pub type State = vcode_runtime::machines::rewind::State<SavedDraft>;
pub type SessionRevert = vcode_runtime::machines::rewind::SessionRevert<SavedDraft>;
pub type Event = vcode_runtime::machines::rewind::Event<SavedDraft>;
pub type Effect = vcode_runtime::machines::rewind::Effect<SavedDraft>;
