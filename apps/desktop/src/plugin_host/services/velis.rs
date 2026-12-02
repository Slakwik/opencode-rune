//! `Velis`: the VELIS session (`crate::velis`), as the VELIS plugin draws it: where it stands,
//! signing in and out, the kept session, and a request to the VELIS API as the signed-in user.

use std::rc::Rc;

use mlua::{Lua, MultiValue, Table, Value as LuaValue};
use rune_luau::{Completer, Host};
use serde_json::Value;

use super::{async_method, lazy_signals, method, with_app};
use crate::plugin_host::plugin::Half;
use crate::plugin_host::vm::Vmx;

pub fn build(lua: &Lua, vmx: &Rc<Vmx>, t: &Table) -> mlua::Result<()> {
    method(lua, t, "State", |lua, ()| with_app("Velis:State", |app| mlua::IntoLua::into_lua(crate::velis::state_data(app), lua)))?;
    for name in ["LoginAsync", "LogoutAsync", "RestoreAsync", "SessionAsync", "SetServerAsync", "SyncProviderAsync", "RequestAsync"] {
        async_method(lua, vmx, t, name, &format!("Velis.{name}"))?;
    }
    lazy_signals(lua, vmx, t, "Velis", &["StateChanged"])
}

pub fn asyncs(host: &Host<'_>, t: &Table, _half: &Rc<Half>) -> mlua::Result<()> {
    let complete = |done: Completer| move |reply: Result<crate::velis::Reply, String>| done.complete(crate::velis::reply_data(reply));
    t.raw_set("Velis.LoginAsync", host.async_function("Velis:LoginAsync", move |lua, a, done| {
        let (username, password): (String, String) = mlua::FromLuaMulti::from_lua_multi(a, lua)?;
        with_app("Velis:LoginAsync", |app| {
            crate::velis::login(app, &username, &password, complete(done));
            Ok(())
        })
    })?)?;
    t.raw_set("Velis.LogoutAsync", host.async_function("Velis:LogoutAsync", move |_, _: MultiValue, done| {
        with_app("Velis:LogoutAsync", |app| {
            crate::velis::logout(app, complete(done));
            Ok(())
        })
    })?)?;
    t.raw_set("Velis.RestoreAsync", host.async_function("Velis:RestoreAsync", move |_, _: MultiValue, done| {
        with_app("Velis:RestoreAsync", |app| {
            crate::velis::restore(app, complete(done));
            Ok(())
        })
    })?)?;
    t.raw_set("Velis.SessionAsync", host.async_function("Velis:SessionAsync", move |_, _: MultiValue, done| {
        with_app("Velis:SessionAsync", |app| {
            crate::velis::session(app, complete(done));
            Ok(())
        })
    })?)?;
    t.raw_set("Velis.SetServerAsync", host.async_function("Velis:SetServerAsync", move |lua, a, done| {
        let (server,): (String,) = mlua::FromLuaMulti::from_lua_multi(a, lua)?;
        with_app("Velis:SetServerAsync", |app| {
            crate::velis::set_server(app, &server, complete(done));
            Ok(())
        })
    })?)?;
    t.raw_set("Velis.SyncProviderAsync", host.async_function("Velis:SyncProviderAsync", move |_, _: MultiValue, done| {
        with_app("Velis:SyncProviderAsync", |app| {
            crate::velis::sync_provider(app, move |reply| done.complete(crate::velis::reply_data(reply)));
            Ok(())
        })
    })?)?;
    t.raw_set(
        "Velis.RequestAsync",
        host.async_function("Velis:RequestAsync", move |lua, a, done| {
            let (method, path, body): (String, String, mlua::Value) = mlua::FromLuaMulti::from_lua_multi(a, lua)?;
            let body = lua_json(body);
                with_app("Velis:RequestAsync", |app| {
                crate::velis::request(app, &method, &path, body, complete(done));
                Ok(())
            })
        })?,
    )
}
/// A Luau value as JSON: a table whose keys are `1..=n` is an array, any other table an object.
fn lua_json(v: LuaValue) -> Option<Value> {
    match v {
        LuaValue::Nil => None,
        LuaValue::Boolean(b) => Some(Value::Bool(b)),
        LuaValue::Integer(i) => Some(Value::from(i)),
        LuaValue::Number(n) => Some(serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)),
        LuaValue::String(s) => Some(Value::String(s.to_str().ok()?.to_owned())),
        LuaValue::Table(t) => {
            let len = t.raw_len();
            let array = if len > 0 { (1..=len).all(|i| t.raw_get::<Option<LuaValue>>(i).ok().flatten().is_some()) } else { false };
            if array {
                let mut items = Vec::with_capacity(len);
                for i in 1..=len {
                    items.push(lua_json(t.raw_get(i).ok()?)?);
                }
                Some(Value::Array(items))
            } else {
                let mut object = serde_json::Map::new();
                for pair in t.pairs::<LuaValue, LuaValue>() {
                    let (k, v) = pair.ok()?;
                    let key = match k {
                        LuaValue::String(s) => s.to_str().ok()?.to_owned(),
                        other => other.to_string().ok()?,
                    };
                    object.insert(key, lua_json(v)?);
                }
                Some(Value::Object(object))
            }
        }
        _ => None,
    }
}
