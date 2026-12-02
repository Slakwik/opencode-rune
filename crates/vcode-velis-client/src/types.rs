//! What VELIS answers, read into typed values. Every reader is tolerant of what it does not know
//! (a missing key is `None` or the type's default) and fails only on what it cannot do without,
//! so an older or newer server still talks to this client (`velis-core` `contracts/*.md`: the
//! client-bridge protocol is additive in 1.x).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::Error;

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn owned(v: &Value, key: &str) -> Option<String> {
    text(v, key).map(str::to_owned)
}

fn number(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

fn flag(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

fn object<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key).filter(|x| x.is_object())
}

fn protocol(what: &str) -> Error {
    Error::Protocol(format!("{what} is missing or not what the client-bridge protocol promises"))
}

fn parse(body: &str) -> Result<Value, Error> {
    serde_json::from_str(body).map_err(|e| Error::Protocol(format!("not JSON: {e}")))
}

/// `GET /api/client-bridge/session`: who the server sees, what this client may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub username: String,
    pub display_name: String,
    /// Ids of the user's groups (`/api/groups`, velis-core 7.93).
    pub groups: Vec<String>,
    /// The capabilities the server set (`capabilities` of the protocol), by name.
    pub capabilities: Vec<String>,
    /// Module availability and access flags, by module id.
    pub modules: BTreeMap<String, ModuleInfo>,
    pub policy: Policy,
    /// The whole answer, for what this struct does not name (`clientPolicy`, `impersonation`).
    pub raw: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    pub available: bool,
    pub status: String,
    pub reason: String,
    pub title: String,
    /// `access.allowed`, when the module reports access.
    pub allowed: Option<bool>,
    /// The signed UI package's version the module publishes for clients (`client.version`).
    pub client_version: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    /// Whether external model providers are allowed for this user (`policy.externalProviders`).
    pub external_providers: Option<bool>,
    /// Whether the client sends telemetry (`policy.telemetry`).
    pub telemetry: Option<bool>,
}

impl SessionInfo {
    pub fn from_value(v: Value) -> Result<SessionInfo, Error> {
        let Some(username) = text(&v, "username").map(str::to_owned) else { return Err(protocol("session.username")) };
        let display_name = owned(&v, "displayName").unwrap_or_else(|| username.clone());
        let mut modules = BTreeMap::new();
        if let Some(serde_json::Value::Object(map)) = object(&v, "modules") {
            for (id, m) in map {
                let allowed = object(m, "access").and_then(|a| flag(a, "allowed"));
                let client_version = object(m, "client").and_then(|c| owned(c, "version"));
                modules.insert(
                    id.clone(),
                    ModuleInfo {
                        available: flag(m, "available").unwrap_or(false),
                        status: owned(m, "status").unwrap_or_default(),
                        reason: owned(m, "reason").unwrap_or_default(),
                        title: owned(m, "title").unwrap_or_else(|| id.clone()),
                        allowed,
                        client_version,
                    },
                );
            }
        }
        let policy = Policy {
            external_providers: object(&v, "policy").and_then(|p| flag(p, "externalProviders")),
            telemetry: object(&v, "policy").and_then(|p| flag(p, "telemetry")),
        };
        Ok(SessionInfo {
            username,
            display_name,
            groups: strings(&v, "groups"),
            capabilities: object(&v, "capabilities").and_then(Value::as_object).map(|c| c.iter().filter(|(_, v)| v.as_bool() == Some(true)).map(|(k, _)| k.clone()).collect()).unwrap_or_default(),
            modules,
            policy,
            raw: v,
        })
    }

    /// Whether the server offers a capability (`capabilities` of `GET /api/client-bridge/session`).
    pub fn can(&self, name: &str) -> bool {
        self.capabilities.iter().any(|c| c == name)
    }

    pub fn from_body(body: &str) -> Result<SessionInfo, Error> {
        SessionInfo::from_value(parse(body)?)
    }
}

/// `GET /api/client-bridge/model-access`: the user's own LiteLLM key and the chat models it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelAccess {
    /// The OpenAI-compatible base the client adds `/v1` to (`…/api/client-bridge/llm`).
    pub base_url: String,
    pub api_key: String,
    /// `(id, label)` of every chat model the key may use.
    pub models: Vec<(String, String)>,
}

impl ModelAccess {
    pub fn from_body(body: &str) -> Result<ModelAccess, Error> {
        let v = parse(body)?;
        let base_url = owned(&v, "baseUrl").ok_or_else(|| protocol("model-access.baseUrl"))?;
        let api_key = owned(&v, "apiKey").ok_or_else(|| protocol("model-access.apiKey"))?;
        let models = v
            .get("models")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|m| (owned(m, "id").unwrap_or_default(), owned(m, "label").unwrap_or_default())).collect())
            .unwrap_or_default();
        Ok(ModelAccess { base_url, api_key, models })
    }
}

/// One model of `GET /api/client-bridge/models`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub label: Option<String>,
    pub context_window: u64,
    pub max_output_tokens: Option<u64>,
    pub supports_tools: bool,
    pub supports_reasoning: bool,
    pub supports_images: bool,
    pub base_model: Option<String>,
    /// The server's reasoning rule for the model (`contracts/code-reasoning-policy.md`), whole.
    pub reasoning_policy: Value,
    pub source: Option<String>,
}

/// How a role is configured (`contracts/code-system-prompts.md`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleInfo {
    pub id: String,
    pub configuration: String,
    pub persona: String,
    pub description: String,
}

/// `GET /api/client-bridge/models`: the catalog and the assistant roles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Models {
    pub default_context_window: u64,
    pub models: Vec<Model>,
    pub roles: Vec<RoleInfo>,
}

impl Models {
    pub fn from_body(body: &str) -> Result<Models, Error> {
        let v = parse(body)?;
        let default_context_window = number(&v, "defaultContextWindow").unwrap_or(1_000_000);
        let models = v
            .get("models")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|m| Model {
                        id: owned(m, "id").unwrap_or_default(),
                        label: owned(m, "label"),
                        context_window: number(m, "contextWindow").unwrap_or(default_context_window),
                        max_output_tokens: number(m, "maxOutputTokens"),
                        supports_tools: flag(m, "supportsTools").unwrap_or(true),
                        supports_reasoning: flag(m, "supportsReasoning").unwrap_or(false),
                        supports_images: flag(m, "supportsImages").unwrap_or(false),
                        base_model: owned(m, "baseModel"),
                        reasoning_policy: m.get("reasoningPolicy").cloned().unwrap_or(Value::Null),
                        source: owned(m, "source"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let roles = v
            .as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(id, r)| {
                        let configuration = owned(r, "configuration")?;
                        Some(RoleInfo { id: id.clone(), configuration, persona: owned(r, "persona").unwrap_or_default(), description: owned(r, "description").unwrap_or_default() })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Models { default_context_window, models, roles })
    }
}

/// One skill of `GET /api/client-bridge/skills`, executable through `POST …/skills/execute`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub title: String,
    pub category: String,
    pub usage: String,
    pub requires: String,
    pub available: bool,
    pub unavailable_reason: String,
    pub description: String,
    /// The JSON schema of `args`.
    pub parameters: Value,
}

impl Skill {
    pub fn from_value(v: &Value) -> Skill {
        Skill {
            name: owned(v, "name").unwrap_or_default(),
            title: owned(v, "title").unwrap_or_default(),
            category: owned(v, "category").unwrap_or_default(),
            usage: owned(v, "usage").unwrap_or_default(),
            requires: owned(v, "requires").unwrap_or_default(),
            available: flag(v, "available").unwrap_or(false),
            unavailable_reason: owned(v, "unavailableReason").unwrap_or_default(),
            description: owned(v, "description").unwrap_or_default(),
            parameters: v.get("parameters").cloned().unwrap_or(Value::Null),
        }
    }
}

/// `GET /api/client-bridge/skills`.
pub fn skills_from_body(body: &str) -> Result<Vec<Skill>, Error> {
    let v = parse(body)?;
    Ok(v.get("skills").and_then(Value::as_array).map(|a| a.iter().map(Skill::from_value).collect()).unwrap_or_default())
}

/// Tokens used against a period's limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub used: u64,
    /// `0` when no limit applies.
    pub limit: u64,
    pub remaining: Option<u64>,
}

/// `GET /api/client-bridge/usage/me`: the user's quotas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub username: String,
    pub day: Part,
    pub month: Part,
    pub exceeded: bool,
    pub soft: bool,
    pub enforce: bool,
    pub custom: Value,
    /// The LiteLLM 5-hour window (`fiveHour`), whole.
    pub five_hour: Value,
    pub soft_percent: Option<u64>,
    pub enabled: Option<bool>,
}

impl Usage {
    pub fn from_body(body: &str) -> Result<Usage, Error> {
        let v = parse(body)?;
        let part = |key: &str| -> Part {
            let p = v.get(key);
            Part { used: p.and_then(|p| number(p, "used")).unwrap_or(0), limit: p.and_then(|p| number(p, "limit")).unwrap_or(0), remaining: p.and_then(|p| number(p, "remaining")) }
        };
        Ok(Usage {
            username: owned(&v, "username").unwrap_or_default(),
            day: part("day"),
            month: part("month"),
            exceeded: flag(&v, "exceeded").unwrap_or(false),
            soft: flag(&v, "soft").unwrap_or(false),
            enforce: flag(&v, "enforce").unwrap_or(false),
            custom: v.get("custom").cloned().unwrap_or(Value::Null),
            five_hour: v.get("fiveHour").cloned().unwrap_or(Value::Null),
            soft_percent: number(&v, "softPercent"),
            enabled: flag(&v, "enabled"),
        })
    }
}

/// One item of the notification feed (`docs/api/external-projects.md` §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: i64,
    pub source: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    /// `/open/<module>/<kind>/<id>`, to open the object in the client.
    pub link: Option<String>,
    pub severity: String,
    pub entity: Option<(String, String)>,
    pub actions: Value,
    pub created_at: String,
    pub read_at: Option<String>,
    pub resolved_at: Option<String>,
    pub resolution: Option<String>,
    pub expires_at: Option<String>,
    pub meta: Value,
}

impl Notification {
    fn from_value(v: &Value) -> Notification {
        let entity = object(v, "entity").and_then(|e| Some((owned(e, "type")?, owned(e, "id")?)));
        Notification {
            id: v.get("id").and_then(Value::as_i64).unwrap_or(0),
            source: owned(v, "source").unwrap_or_default(),
            kind: owned(v, "kind").unwrap_or_default(),
            title: owned(v, "title").unwrap_or_default(),
            body: owned(v, "body").unwrap_or_default(),
            link: owned(v, "link"),
            severity: owned(v, "severity").unwrap_or_else(|| "info".into()),
            entity,
            actions: v.get("actions").cloned().unwrap_or(Value::Null),
            created_at: owned(v, "createdAt").unwrap_or_default(),
            read_at: owned(v, "readAt"),
            resolved_at: owned(v, "resolvedAt"),
            resolution: owned(v, "resolution"),
            expires_at: owned(v, "expiresAt"),
            meta: v.get("meta").cloned().unwrap_or(Value::Null),
        }
    }
}

/// The feed's counters (`GET /api/notifications/count`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub unread: u64,
    pub action_required: u64,
    pub badge: u64,
}

impl Counts {
    pub fn from_body(body: &str) -> Result<Counts, Error> {
        let v = parse(body)?;
        Ok(Counts { unread: number(&v, "unread").unwrap_or(0), action_required: number(&v, "actionRequired").unwrap_or(0), badge: number(&v, "badge").unwrap_or(0) })
    }
}

/// A page of `GET /api/notifications`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationsPage {
    pub items: Vec<Notification>,
    /// The `before` of the next page, when there is one.
    pub next_before: Option<i64>,
    pub counts: Option<Counts>,
}

impl NotificationsPage {
    pub fn from_body(body: &str) -> Result<NotificationsPage, Error> {
        let v = parse(body)?;
        let items = v.get("items").and_then(Value::as_array).map(|a| a.iter().map(Notification::from_value).collect()).unwrap_or_default();
        let counts = if v.get("unread").is_some() { Some(Counts { unread: number(&v, "unread").unwrap_or(0), action_required: number(&v, "actionRequired").unwrap_or(0), badge: number(&v, "badge").unwrap_or(0) }) } else { None };
        Ok(NotificationsPage { items, next_before: v.get("nextBefore").and_then(Value::as_i64), counts })
    }
}

/// What the upload endpoints answer (`telemetry`, `usage`, `audit`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accepted {
    pub accepted: u64,
    /// The server has that channel off and kept nothing.
    pub disabled: bool,
}

impl Accepted {
    pub fn from_body(body: &str) -> Result<Accepted, Error> {
        let v = parse(body)?;
        Ok(Accepted { accepted: number(&v, "accepted").unwrap_or(0), disabled: flag(&v, "disabled").unwrap_or(false) })
    }
}

/// Reads `{"revoked": bool}`.
pub fn revoked_from_body(body: &str) -> Result<bool, Error> {
    Ok(flag(&parse(body)?, "revoked").unwrap_or(false))
}