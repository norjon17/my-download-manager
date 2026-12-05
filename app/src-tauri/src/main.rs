// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod logs;
mod tray;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use dm_core::{AddRequest, CaptureRequest, Config, Core, CoreEvent, Status};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_notification::NotificationExt;
use tokio::sync::broadcast::error::RecvError;

/// Captures waiting for the user, so a capture/video window opened after the event can load it.
#[derive(Default)]
pub struct PendingCaptures(pub Mutex<HashMap<String, CaptureRequest>>);

fn main() {
    let background = std::env::args().any(|a| a == "--background");

    tauri::Builder::default()
        // Must be the first plugin.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--background") {
                show_main(app);
            }
            add_urls(app, &args);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .manage(PendingCaptures::default())
        .setup(move |app| {
            let handle = app.handle().clone();
            let portable = portable_data_dir();
            let data_dir = match &portable {
                Some(dir) => dir.clone(),
                None => handle.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&data_dir)?;
            app.manage(logs::LogDir(logs::init(&data_dir)));
            tracing::info!(
                version = %app.package_info().version,
                os = std::env::consts::OS,
                portable = portable.is_some(),
                "started"
            );
            let download_dir = dirs::download_dir()
                .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
                .unwrap_or_else(|| data_dir.join("Downloads"));
            let core = tauri::async_runtime::block_on(Core::open(Config {
                data_dir,
                download_dir,
                ipc: true,
                tool_updates: true,
            }))?;
            app.manage(core.clone());
            tray::create(&handle)?;
            forward_events(handle.clone(), core.clone());

            let h = handle.clone();
            tauri::async_runtime::spawn(async move {
                let settings = core.settings().await;
                if let Ok(s) = &settings {
                    tray::set_limit(&h, s.speed_limit);
                }
                // Portable builds touch the registry/manifests only on "Connect browser".
                let integrate = settings.map(|s| s.browser_integration).unwrap_or(true);
                if portable.is_none()
                    && integrate
                    && let Err(e) = register_browser_host()
                {
                    tracing::warn!("native host registration failed: {e}");
                }
            });

            if !background {
                show_main(&handle);
            }
            add_urls(&handle, &std::env::args().collect::<Vec<_>>());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window hides it to the tray; Quit is in the tray menu.
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_downloads,
            commands::get_download,
            commands::probe_url,
            commands::add_download,
            commands::pause,
            commands::resume,
            commands::remove,
            commands::pause_all,
            commands::resume_all,
            commands::change_url,
            commands::set_download_limit,
            commands::set_connections,
            commands::get_settings,
            commands::set_settings,
            commands::list_queues,
            commands::save_queue,
            commands::start_queue,
            commands::stop_queue,
            commands::cancel_after_done,
            commands::media_inspect,
            commands::convert_file,
            commands::tools_status,
            commands::update_tools,
            commands::reset_tools,
            commands::answer_capture,
            commands::get_capture,
            commands::open_file,
            commands::show_in_folder,
            commands::open_window,
            commands::pick_folder,
            commands::pick_files,
            commands::read_clipboard,
            commands::browser_status,
            commands::repair_browser,
            commands::export_logs,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build the Tauri app")
        .run(|app, event| match event {
            RunEvent::Exit => {
                if let Some(core) = app.try_state::<Arc<Core>>() {
                    tauri::async_runtime::block_on(core.shutdown());
                }
            }
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => show_main(app),
            _ => {}
        });
}

/// `<root>/data` when a `portable` marker sits in the portable root.
fn portable_data_dir() -> Option<PathBuf> {
    // An AppImage runs from a temporary mount; $APPIMAGE is the real file.
    let exe = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let exe = exe.map_or_else(std::env::current_exe, Ok).ok()?;
    let root = dm_native_host::portable_root(exe.parent()?);
    root.join("portable").exists().then(|| root.join("data"))
}

/// The sidecar sits next to the app binary (Tauri strips the target-triple suffix).
fn host_exe() -> std::io::Result<PathBuf> {
    let name = format!("dm-native-host{}", std::env::consts::EXE_SUFFIX);
    Ok(std::env::current_exe()?.with_file_name(name))
}

fn register_browser_host() -> std::io::Result<()> {
    dm_native_host::register(&host_exe()?)
}

pub fn focus(w: &WebviewWindow) {
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        focus(&w);
    }
}

/// URLs / magnets passed on the command line (first or second launch) are added at once.
fn add_urls(app: &AppHandle, args: &[String]) {
    let Some(core) = app.try_state::<Arc<Core>>() else {
        return;
    };
    let schemes = ["http://", "https://", "ftp://", "magnet:"];
    for url in args
        .iter()
        .skip(1)
        .filter(|a| schemes.iter().any(|s| a.starts_with(s)))
    {
        let (core, url) = (core.inner().clone(), url.clone());
        tauri::async_runtime::spawn(async move {
            let req = AddRequest {
                url,
                start: true,
                ..Default::default()
            };
            if let Err(e) = core.add(req).await {
                tracing::warn!("add from command line failed: {e}");
            }
        });
    }
}

/// Every CoreEvent goes to every window as "dm://event"; the shell reacts to a few.
fn forward_events(app: AppHandle, core: Arc<Core>) {
    let mut rx = core.subscribe();
    tauri::async_runtime::spawn(async move {
        let mut notified = HashSet::new();
        loop {
            let ev = match rx.recv().await {
                Ok(ev) => ev,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            let _ = app.emit("dm://event", &ev);
            match ev {
                CoreEvent::Capture { request } => {
                    let id = request.request_id.clone();
                    let (label, route) = if request.media {
                        ("video".to_string(), format!("video/{id}"))
                    } else {
                        (format!("capture-{id}"), format!("capture/{id}"))
                    };
                    app.state::<PendingCaptures>()
                        .0
                        .lock()
                        .unwrap()
                        .insert(id, request);
                    if let Err(e) = commands::show_window(&app, &label, &route) {
                        tracing::warn!("cannot open {label}: {e}");
                    }
                }
                CoreEvent::Updated { download } if download.status == Status::Completed => {
                    if notified.insert(download.id)
                        && core.settings().await.is_ok_and(|s| s.notify_on_complete)
                    {
                        let _ = app
                            .notification()
                            .builder()
                            .title("Download finished")
                            .body(format!("{} finished", download.file_name))
                            .show();
                    }
                }
                CoreEvent::Progress { total_speed, .. } => tray::set_speed(&app, total_speed),
                CoreEvent::SettingsChanged { settings } => {
                    tray::set_limit(&app, settings.speed_limit)
                }
                _ => {}
            }
        }
    });
}
