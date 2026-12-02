//! Signs in to a VELIS server and prints what it answers, for looking at the client against a
//! real server:
//!
//! ```sh
//! VELIS_SERVER=https://velis-test.itbg.ru VELIS_USER=<login> VELIS_PASS=<password> \
//!   cargo run -p vcode-velis-client --example sign_in
//! ```
//!
//! Without `VELIS_USER` it only asks for the session of whatever is stored in the ephemeral store
//! (nothing), so it shows the 401 path; with a wrong password, the 401 of `POST /login`.

use std::time::Duration;

use vcode_velis_client::{Error, Velis, secrets::Ephemeral};

// An example reads its inputs from the process environment: this `main` is its one boundary.
#[allow(clippy::disallowed_methods)]
fn main() {
    let server = std::env::var("VELIS_SERVER").unwrap_or_else(|_| "https://velis-test.itbg.ru".to_owned());
    let user = std::env::var("VELIS_USER").ok();
    let pass = std::env::var("VELIS_PASS").unwrap_or_default();
    let mut velis = Velis::new(Ephemeral::new()).with_timeout(Duration::from_secs(15));
    velis.identify(&format!("vcode {}", env!("CARGO_PKG_VERSION")), std::env::consts::OS).device("sign_in example");
    if let Err(e) = velis.set_server(&server) {
        println!("server: {e}");
        return;
    }
    println!("server: {}", server.trim_end_matches('/'));
    let Some(user) = user.filter(|u| !u.is_empty()) else {
        println!("no VELIS_USER: asking for the session without one → {:?}", velis.session_info().map(|_| "()").map_err(shorten));
        return;
    };
    match velis.login(&user, &pass) {
        Ok(info) => {
            println!("signed in as {} ({})", info.username, info.display_name);
            println!("  groups: {:?}  capabilities: {}  modules: {:?}", info.groups, info.capabilities.len(), info.modules.keys().collect::<Vec<_>>());
            println!("  policy: {:?}", info.policy);
            println!("  state: {:?}", velis.state());
            match velis.usage() {
                Ok(usage) => println!("  usage today: {} / {} tokens (exceeded: {})", usage.day.used, usage.day.limit, usage.exceeded),
                Err(e) => println!("  usage: {}", shorten(e)),
            }
            match velis.skills() {
                Ok(skills) => println!("  skills: {}", skills.iter().map(|s| if s.available { s.name.clone() } else { format!("{}✗", s.name) }).collect::<Vec<_>>().join(", ")),
                Err(e) => println!("  skills: {}", shorten(e)),
            }
            match velis.notifications_count() {
                Ok(c) => println!("  notifications: {} unread, {} need action", c.unread, c.action_required),
                Err(e) => println!("  notifications: {}", shorten(e)),
            }
            velis.logout();
            println!("after logout: {:?}", velis.state());
        }
        Err(e) => println!("login {user}: {}  (state: {:?})", shorten(e), velis.state()),
    }
}

fn shorten(e: Error) -> String {
    match e {
        Error::Transport(why) => Error::Transport(why.chars().take(160).collect()).to_string(),
        other => other.to_string(),
    }
}