//! The VELIS models in the OpenCode server's configuration: after a sign-in, the user's LiteLLM
//! key and the chat models it opens are written as the provider `velis` of the server's global
//! `opencode.json`, the way a custom OpenAI-compatible provider is declared for OpenCode
//! (`{baseURL}/v1` is the proxy the key is good for). Everything else in the file is kept.
//!
//! The key is the user's own (`GET /api/client-bridge/model-access`, the one the VELIS profile
//! shows) and it is written as plain `apiKey`, which is where OpenCode reads provider keys from;
//! it changes only with the user's personal token, and every sign-in writes it again.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};
use vcode_velis_client::Velis;

use crate::Reply;

/// The provider's id in `opencode.json` (`provider.velis`).
pub const PROVIDER_ID: &str = "velis";

/// Writes the provider for the signed-in user into `config_path` (`opencode.json`).
pub fn sync<S: vcode_velis_client::SecretStore>(velis: &mut Velis<S>, config_path: &Path) -> Result<Reply, String> {
    let access = velis.model_access().map_err(|e| e.to_string())?;
    let catalog = velis.models().map_err(|e| e.to_string())?;
    let mut models = BTreeMap::new();
    for m in &catalog.models {
        let mut entry = json!({ "name": m.label.clone().unwrap_or_else(|| m.id.clone()), "tool_call": m.supports_tools, "reasoning": m.supports_reasoning });
        let mut limit = json!({ "context": m.context_window });
        if let Some(output) = m.max_output_tokens {
            limit["output"] = json!(output);
        }
        entry["limit"] = limit;
        entry["attachment"] = json!({ "image": m.supports_images });
        models.insert(m.id.clone(), entry);
    }
    let count = models.len();
    let base_url = format!("{}/v1", access.base_url.trim_end_matches('/'));
    let provider = json!({
        "npm": "@ai-sdk/openai-compatible",
        "name": "VELIS",
        "options": { "baseURL": base_url, "apiKey": access.api_key },
        "models": models,
    });
    write_provider(config_path, provider)?;
    Ok(Reply::Json {
        ok: true,
        status: 200,
        json: Some(json!({ "ok": true, "provider": PROVIDER_ID, "models": count, "baseUrl": base_url, "config": config_path.display().to_string() })),
    })
}

/// Reads `opencode.json` (plain JSON, or JSONC with comments and trailing commas), sets
/// `provider.velis`, and writes it back as plain JSON, creating the folder when needed.
fn write_provider(config_path: &Path, provider: Value) -> Result<(), String> {
    let mut doc: Value = match std::fs::read_to_string(config_path) {
        Ok(raw) => read_jsonc(&raw)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(format!("{}: {e}", config_path.display())),
    };
    if !doc.is_object() {
        return Err(format!("{} is not a JSON object; not touched", config_path.display()));
    }
    if !doc.get("provider").is_some_and(Value::is_object) {
        doc["provider"] = json!({});
    }
    doc["provider"][PROVIDER_ID] = provider;
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())? + "\n";
    std::fs::write(config_path, text).map_err(|e| format!("{}: {e}", config_path.display()))
}

/// A JSON document, or the same with `//` and `/* */` comments and trailing commas removed.
fn read_jsonc(raw: &str) -> Result<Value, String> {
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        return Ok(v);
    }
    let stripped = strip_jsonc(raw);
    serde_json::from_str::<Value>(&stripped).map_err(|e| format!("opencode.json is not JSON or JSONC: {e}"))
}

/// Strips `//` and `/* … */` comments and the comma before a closing `}` or `]`, outside strings.
fn strip_jsonc(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                for d in chars.by_ref() {
                    if d == '\n' {
                        out.push(d);
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for d in chars.by_ref() {
                    if prev == '*' && d == '/' {
                        break;
                    }
                    prev = d;
                }
            }
            ',' => {
                // A comma before a closing brace is dropped: JSONC allows it, JSON does not.
                let closing = chars.clone().find(|d| !d.is_whitespace()).is_some_and(|d| d == '}' || d == ']');
                if !closing {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}