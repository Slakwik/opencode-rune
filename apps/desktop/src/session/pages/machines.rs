//! Thin adapter binding `vcode_runtime::machines::pages` to the desktop [`crate::Route`].

pub use vcode_runtime::machines::pages::{
    BRIDGE, Bridge, BridgeEffect, BridgeEvent, HOLD, Histories, History, HistoryEffect, HistoryEvent, Key, LATEST, OpenEvent, Stall,
};

pub type Opening = vcode_runtime::machines::pages::Opening<crate::Route>;
