//! Deterministic fixture transcripts for read-only session timeline stories and tests (`p255`).

use opencode_kit::model::{Transcript, parse_messages};
use serde_json::json;

pub const SESSION_ID: &str = "ses_embed_demo";

/// A multi-turn transcript exercising user bubbles, folded long prompts, tool groups, reasoning,
/// Markdown + code + `genui` + Mermaid diagram, subagent cards, and turn actions.
pub fn transcript(now_ms: i64, streaming: bool) -> Transcript {
    let completed = (!streaming).then_some(now_ms - 5_000);
    let long_prompt = (1..=15)
        .map(|i| format!("Line {i}: move the session timeline into crates/session-view with zero motion regressions."))
        .collect::<Vec<_>>()
        .join("\n");
    let messages = parse_messages(&json!({
        "data": [
            {
                "id": "msg_sv_1",
                "type": "user",
                "time": { "created": now_ms - 240_000 },
                "text": "Can another Rune app render an OpenCode session directly from crates/session-view?"
            },
            {
                "id": "msg_sv_2",
                "type": "assistant",
                "time": { "created": now_ms - 235_000, "completed": now_ms - 180_000 },
                "content": [
                    {
                        "type": "reasoning",
                        "text": "Check how apps/sketch/src/session_view feeds opencode_kit::model::Transcript and keep TimelineHost defaults minimal.",
                        "time": { "start": now_ms - 235_000, "end": now_ms - 232_000 }
                    },
                    {
                        "type": "tool",
                        "id": "prt_sv_1",
                        "name": "read",
                        "state": {
                            "status": "completed",
                            "input": { "filePath": "apps/sketch/src/session_view.rs" }
                        }
                    },
                    {
                        "type": "tool",
                        "id": "prt_sv_2",
                        "name": "grep",
                        "state": {
                            "status": "completed",
                            "input": { "pattern": "TimelineHost" }
                        }
                    },
                    {
                        "type": "text",
                        "text": "Yes — `TimelineHost::with_transcript` borrows the transcript in place so virtual rows mount without cloning:\n\n```rust\nsession_view::read_only(s, &pal, id, transcript)\n```"
                    }
                ]
            },
            {
                "id": "msg_sv_3",
                "type": "user",
                "time": { "created": now_ms - 120_000 },
                "text": long_prompt
            },
            {
                "id": "msg_sv_4",
                "type": "assistant",
                "time": { "created": now_ms - 110_000, "completed": completed },
                "content": [
                    {
                        "type": "tool",
                        "id": "prt_sv_sub",
                        "name": "subagent",
                        "state": {
                            "status": if streaming { "running" } else { "completed" },
                            "title": "Verify motion audit scenarios",
                            "input": { "agent": "general", "description": "Verify motion audit scenarios" },
                            "metadata": { "sessionId": "ses_sv_child" }
                        }
                    },
                    {
                        "type": "text",
                        "text": "Long prompts fold to 8 lines with **Read more**, subagent calls group into a card, and diagrams open full-size:\n\n```mermaid\ngraph LR\n  Kit[opencode-kit] --> View[session-view]\n  View --> Desktop[opencode-desktop]\n  View --> Embed[embedder-app]\n```"
                    }
                ]
            }
        ]
    }));
    Transcript { session: SESSION_ID.to_owned(), messages }
}

/// The motion story's start: a prompt and a reply that has just begun streaming after two tool
/// calls (`c-prt_m1`, `t-msg_m2-0`).
pub fn motion(now_ms: i64) -> Transcript {
    let messages = parse_messages(&json!({"data": [
        {"id": "msg_m1", "type": "user", "time": {"created": now_ms - 20_000}, "text": "Why doesn't the timeline move in the embedder?"},
        {"id": "msg_m2", "type": "assistant", "time": {"created": now_ms - 18_000}, "content": [
            {"type": "tool", "id": "prt_m1", "name": "read", "state": {"status": "completed", "input": {"filePath": "crates/session-view/src/lib.rs"}}},
            {"type": "tool", "id": "prt_m2", "name": "grep", "state": {"status": "completed", "input": {"pattern": "fn poll"}}},
            {"type": "text", "text": "The motion lives in the shared crate."},
        ]},
    ]}));
    Transcript { session: SESSION_ID.to_owned(), messages }
}

/// What the motion story's reply streams, a chunk at a time.
pub const MOTION_STREAM: &[&str] = &[
    " Every host that mounts `read_only` and runs `poll` gets it.",
    "\n\nA streamed line opens over a few frames instead of landing at once,",
    " and the view follows the bottom while it grows.",
    "\n\nFolds glide open and shut, and a new row eases in.",
];


/// A Code Mode turn for the `full_codemode` flag (`opencode#66509`, `#66650`): a read beside a
/// script that read, searched, ran a command and edited a file (one change in `metadata.files`),
/// then a fan-out script of a dozen MCP calls that stays a `Script` row. Flag off, the script's
/// change neither shows nor counts and each script counts as one command; flag on, its change
/// draws as a card and the group counts the scripts' steps.
pub fn codemode(now_ms: i64) -> Transcript {
    let patch = "@@ -1,3 +1,4 @@\n pub fn read_only() {\n+    flags::sync();\n     render();\n }\n";
    let step = |tool: &str, input: serde_json::Value| json!({ "tool": tool, "status": "completed", "input": input });
    let fan_out: Vec<_> = (0..12).map(|i| step("anomaly_slack.slack_read_thread", json!({ "thread": format!("t{i}") }))).collect();
    let messages = parse_messages(&json!({"data": [
        {"id": "msg_cm_1", "type": "user", "time": {"created": now_ms - 60_000}, "text": "Wire the server's flags into the read-only view."},
        {"id": "msg_cm_2", "type": "assistant", "time": {"created": now_ms - 58_000, "completed": now_ms - 30_000}, "content": [
            {"type": "tool", "id": "prt_cm_read", "name": "read", "state": {"status": "completed", "input": {"filePath": "crates/session-view/src/lib.rs"}}},
            {"type": "tool", "id": "prt_cm_exec", "name": "execute", "state": {
                "status": "completed",
                "input": {"code": "const src = await tools.read({ path: \"src/story.rs\" })\nawait tools.grep({ pattern: \"full_codemode\" })\nawait tools.shell({ command: \"cargo check -p session-view\" })\nawait tools.edit({ path: \"src/story.rs\" })\nreturn \"updated story.rs\""},
                "metadata": {
                    "output": "updated story.rs\nchecked session-view",
                    "toolCalls": [
                        step("read", json!({"path": "src/story.rs"})),
                        step("grep", json!({"pattern": "full_codemode"})),
                        step("shell", json!({"command": "cargo check -p session-view"})),
                        step("edit", json!({"path": "src/story.rs"})),
                    ],
                    "files": [{"file": "src/story.rs", "status": "modified", "additions": 1, "deletions": 0, "patch": patch}],
                },
            }},
            {"type": "tool", "id": "prt_cm_fan", "name": "execute", "state": {
                "status": "completed",
                "input": {"code": "for (const t of threads) await tools.anomaly_slack.slack_read_thread({ thread: t })"},
                "metadata": {"toolCalls": fan_out, "output": "read 12 threads"},
            }},
            {"type": "text", "text": "The view reads `full_codemode` from the host's flags."},
        ]},
    ]}));
    Transcript { session: SESSION_ID.to_owned(), messages }
}
