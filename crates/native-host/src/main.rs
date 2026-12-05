//! dm-native-host: stdio native-messaging loop (see docs/plan/CONTRACTS.md "Browser bridge").
//!
//! Browsers start it with their own arguments (Chrome: the caller origin; Firefox: the
//! manifest path and add-on ID), which are ignored. `--register` / `--unregister` exist for
//! development without the app (the app calls `register` itself on every start).

use std::io;

use dm_native_host::{FrameError, Host, read_message, write_message};

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--register") => {
            return report(std::env::current_exe().and_then(|exe| dm_native_host::register(&exe)));
        }
        Some("--unregister") => return report(dm_native_host::unregister()),
        _ => {}
    }
    let host = Host::from_env();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let reply = match read_message(&mut input) {
            Ok(Some(raw)) => host.handle(&raw),
            Ok(None) | Err(FrameError::Io(_)) => break,
            Err(e @ FrameError::TooLarge(_)) => {
                serde_json::json!({"ok": false, "error": e.to_string()})
            }
        };
        if write_message(&mut output, &reply).is_err() {
            break;
        }
    }
}

fn report(r: io::Result<()>) {
    match r {
        Ok(()) => eprintln!("ok: {:?}", dm_native_host::registered_browsers()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
