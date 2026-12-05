//! Tray / menu-bar icon and menu (Desktop mockup). macOS shows the live total speed as title.

use std::sync::Arc;

use dm_core::Core;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

const MB: u64 = 1024 * 1024;
const LIMITS: [(&str, &str, Option<u64>); 4] = [
    ("limit-off", "Off", None),
    ("limit-1", "1 MB/s", Some(MB)),
    ("limit-5", "5 MB/s", Some(5 * MB)),
    ("limit-10", "10 MB/s", Some(10 * MB)),
];
const CUSTOM: &str = "limit-custom";

/// Speed-limit check items, kept to re-sync the ticks when settings change.
struct LimitItems(Vec<(Option<u64>, CheckMenuItem<Wry>)>, CheckMenuItem<Wry>);

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item =
        |id: &str, text: &str, accel: Option<&str>| MenuItem::with_id(app, id, text, true, accel);
    let check =
        |id: &str, text: &str| CheckMenuItem::with_id(app, id, text, true, false, None::<&str>);
    let sep = || PredefinedMenuItem::separator(app);

    let presets = LIMITS
        .iter()
        .map(|(id, text, v)| Ok((*v, check(id, text)?)))
        .collect::<tauri::Result<Vec<_>>>()?;
    let custom = check(CUSTOM, "Custom…")?;
    let mut limit_refs: Vec<&dyn IsMenuItem<Wry>> = presets.iter().map(|(_, c)| c as _).collect();
    limit_refs.push(&custom);
    let limit = Submenu::with_items(app, "Speed limit", true, &limit_refs)?;

    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Open Download Manager", None)?,
            &item("add-url", "Add URL…", Some("CmdOrCtrl+N"))?,
            &sep()?,
            &item("pause-all", "Pause all", Some("CmdOrCtrl+Shift+P"))?,
            &item("resume-all", "Resume all", Some("CmdOrCtrl+Shift+R"))?,
            &limit,
            &sep()?,
            &item("mini", "Mini window", Some("CmdOrCtrl+M"))?,
            &item("dropzone", "Dropzone", None)?,
            &sep()?,
            &item("quit", "Quit", cfg!(target_os = "macos").then_some("Cmd+Q"))?,
        ],
    )?;
    app.manage(LimitItems(presets, custom));

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Download Manager")
        .menu(&menu)
        // macOS convention: click opens the menu. Windows/Linux: left click opens the app.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, ev| on_menu(app, ev.id().as_ref()))
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
                && !cfg!(target_os = "macos")
            {
                crate::show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn on_menu(app: &AppHandle, id: &str) {
    let core = app.state::<Arc<Core>>().inner().clone();
    match id {
        "open" => crate::show_main(app),
        "add-url" => shell_action(app, "addUrl"),
        "pause-all" => spawn_logged(async move { core.pause_all().await }),
        "resume-all" => spawn_logged(async move { core.resume_all().await }),
        "mini" | "dropzone" => {
            if let Err(e) = crate::commands::show_window(app, id, id) {
                tracing::warn!("cannot open {id}: {e}");
            }
        }
        "quit" => app.exit(0), // RunEvent::Exit runs core.shutdown()
        CUSTOM => {
            // The click toggled the tick; put it back until the UI sets a value.
            let app2 = app.clone();
            spawn_logged(async move {
                set_limit(&app2, core.settings().await?.speed_limit);
                Ok(())
            });
            shell_action(app, "customSpeedLimit");
        }
        _ => {
            let Some(&(_, _, limit)) = LIMITS.iter().find(|(lid, ..)| *lid == id) else {
                return;
            };
            let app = app.clone();
            spawn_logged(async move {
                let mut s = core.settings().await?;
                s.speed_limit = limit;
                let s = core.set_settings(s).await?;
                set_limit(&app, s.speed_limit);
                Ok(())
            });
        }
    }
}

/// Opens the main window and asks the UI to do something: event "dm://shell", payload =
/// "addUrl" (open the command bar on Add URL) or "customSpeedLimit".
fn shell_action(app: &AppHandle, action: &str) {
    crate::show_main(app);
    let _ = app.emit_to("main", "dm://shell", action);
}

fn spawn_logged(f: impl Future<Output = dm_core::Result<()>> + Send + 'static) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = f.await {
            tracing::warn!("tray action failed: {e}");
        }
    });
}

/// Tick the preset matching the global limit, or Custom… for any other value.
pub fn set_limit(app: &AppHandle, limit: Option<u64>) {
    let Some(items) = app.try_state::<LimitItems>() else {
        return;
    };
    let mut matched = false;
    for (v, item) in &items.0 {
        matched |= *v == limit;
        let _ = item.set_checked(*v == limit);
    }
    let _ = items.1.set_checked(!matched);
}

pub fn set_speed(app: &AppHandle, bytes_per_sec: u64) {
    let Some(tray) = app.tray_by_id("main") else {
        return;
    };
    let text = (bytes_per_sec > 0).then(|| fmt_speed(bytes_per_sec));
    #[cfg(target_os = "macos")]
    let _ = tray.set_title(text.as_deref());
    let tip = text.map_or("Download Manager".into(), |t| {
        format!("Download Manager · {t}")
    });
    let _ = tray.set_tooltip(Some(tip));
}

fn fmt_speed(bps: u64) -> String {
    if bps >= MB {
        format!("{:.1} MB/s", bps as f64 / MB as f64)
    } else {
        format!("{} KB/s", bps / 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::{MB, fmt_speed};

    #[test]
    fn speed_text() {
        assert_eq!(fmt_speed(MB * 486 / 10), "48.6 MB/s");
        assert_eq!(fmt_speed(500 * 1024), "500 KB/s");
    }
}
