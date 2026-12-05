//! Tauri commands: thin wrappers over dm_core::Core (CONTRACTS.md), plus shell-only ones.
//! Args/results are camelCase JSON (Tauri renames `delete_file` -> `deleteFile`); errors are strings.

use std::path::Path;
use std::sync::Arc;

use dm_core::{
    AddRequest, CaptureRequest, Core, Download, Id, ProbeInfo, Queue, Result, Settings, Status,
};
use dm_media::{AudioFormat, MediaInfo, ToolStatus, UpdateReport};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::PendingCaptures;

type CoreState<'a> = State<'a, Arc<Core>>;

#[tauri::command]
pub async fn list_downloads(core: CoreState<'_>) -> Result<Vec<Download>> {
    core.list().await
}
#[tauri::command]
pub async fn get_download(core: CoreState<'_>, id: Id) -> Result<Download> {
    core.get(id).await
}
#[tauri::command]
pub async fn probe_url(core: CoreState<'_>, url: String) -> Result<ProbeInfo> {
    core.probe(&url, Vec::new()).await
}
#[tauri::command]
pub async fn add_download(core: CoreState<'_>, req: AddRequest) -> Result<Download> {
    core.add(req).await
}
#[tauri::command]
pub async fn pause(core: CoreState<'_>, id: Id) -> Result<()> {
    core.pause(id).await
}
#[tauri::command]
pub async fn resume(core: CoreState<'_>, id: Id) -> Result<()> {
    core.resume(id).await
}
#[tauri::command]
pub async fn remove(core: CoreState<'_>, id: Id, delete_file: bool) -> Result<()> {
    core.remove(id, delete_file).await
}
#[tauri::command]
pub async fn pause_all(core: CoreState<'_>) -> Result<()> {
    core.pause_all().await
}
#[tauri::command]
pub async fn resume_all(core: CoreState<'_>) -> Result<()> {
    core.resume_all().await
}
#[tauri::command]
pub async fn change_url(core: CoreState<'_>, id: Id, url: String) -> Result<()> {
    core.change_url(id, url).await
}
#[tauri::command]
pub async fn set_download_limit(
    core: CoreState<'_>,
    id: Id,
    bytes_per_sec: Option<u64>,
) -> Result<()> {
    core.set_download_limit(id, bytes_per_sec).await
}
#[tauri::command]
pub async fn set_connections(core: CoreState<'_>, id: Id, n: u32) -> Result<()> {
    core.set_connections(id, n).await
}
#[tauri::command]
pub async fn get_settings(core: CoreState<'_>) -> Result<Settings> {
    core.settings().await
}
#[tauri::command]
pub async fn set_settings(core: CoreState<'_>, settings: Settings) -> Result<Settings> {
    core.set_settings(settings).await
}
#[tauri::command]
pub async fn list_queues(core: CoreState<'_>) -> Result<Vec<Queue>> {
    core.queues().await
}
#[tauri::command]
pub async fn save_queue(core: CoreState<'_>, queue: Queue) -> Result<Queue> {
    core.save_queue(queue).await
}
#[tauri::command]
pub async fn start_queue(core: CoreState<'_>, id: Id) -> Result<()> {
    core.start_queue(id).await
}
#[tauri::command]
pub async fn stop_queue(core: CoreState<'_>, id: Id) -> Result<()> {
    core.stop_queue(id).await
}
#[tauri::command]
pub async fn cancel_after_done(core: CoreState<'_>) -> Result<()> {
    core.cancel_after_done().await
}
#[tauri::command]
pub async fn media_inspect(
    core: CoreState<'_>,
    url: String,
    cookie: Option<String>,
) -> Result<MediaInfo> {
    core.media_inspect(&url, cookie.as_deref()).await
}
#[tauri::command]
pub async fn convert_file(
    core: CoreState<'_>,
    path: String,
    format: AudioFormat,
    kbps: u32,
) -> Result<Download> {
    core.convert(Path::new(&path), format, kbps).await
}
#[tauri::command]
pub fn tools_status(core: CoreState<'_>) -> Vec<ToolStatus> {
    core.tools_status()
}
#[tauri::command]
pub async fn update_tools(core: CoreState<'_>) -> Result<UpdateReport> {
    core.update_tools().await
}
#[tauri::command]
pub async fn reset_tools(core: CoreState<'_>) -> Result<Vec<ToolStatus>> {
    core.reset_tools().await
}
#[tauri::command]
pub async fn answer_capture(
    core: CoreState<'_>,
    pending: State<'_, PendingCaptures>,
    request_id: String,
    accepted: bool,
) -> Result<()> {
    pending.0.lock().unwrap().remove(&request_id);
    core.answer_capture(&request_id, accepted).await
}

/// The capture a `capture-<id>` / `video` window was opened for (None once answered).
// shortcut: entries for captures that time out unanswered stay until restart; add a Core
// "capture expired" event if that ever matters.
#[tauri::command]
pub fn get_capture(
    pending: State<'_, PendingCaptures>,
    request_id: String,
) -> Option<CaptureRequest> {
    pending.0.lock().unwrap().get(&request_id).cloned()
}

// ---- shell-only ----

/// Opens a finished download with the OS default app. Takes an id, never a path.
#[tauri::command]
pub async fn open_file(
    app: AppHandle,
    core: CoreState<'_>,
    id: Id,
) -> std::result::Result<(), String> {
    let d = core.get(id).await.map_err(|e| e.to_string())?;
    let path = d
        .path
        .filter(|_| d.status == Status::Completed)
        .ok_or("download is not finished")?;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Reveals the file in Explorer/Finder, or opens its folder if not finished yet.
#[tauri::command]
pub async fn show_in_folder(
    app: AppHandle,
    core: CoreState<'_>,
    id: Id,
) -> std::result::Result<(), String> {
    let d = core.get(id).await.map_err(|e| e.to_string())?;
    match d.path.filter(|p| Path::new(p).exists()) {
        Some(p) => app.opener().reveal_item_in_dir(p),
        None => app.opener().open_path(d.dir, None::<&str>),
    }
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_window(app: AppHandle, label: String) -> std::result::Result<(), String> {
    let route = route_for(&label).ok_or_else(|| format!("unknown window: {label}"))?;
    show_window(&app, &label, &route).map_err(|e| e.to_string())
}

/// Hash route for a window label; None for labels the UI may not open.
fn route_for(label: &str) -> Option<String> {
    let id_ok = |id: &str| {
        !id.is_empty()
            && id.len() <= 64
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    match label {
        "main" | "video" | "settings" | "mini" | "dropzone" => Some(label.to_string()),
        _ => {
            if let Some(id) = label.strip_prefix("progress-") {
                id.parse::<Id>().ok().map(|id| format!("progress/{id}"))
            } else {
                label
                    .strip_prefix("capture-")
                    .filter(|id| id_ok(id))
                    .map(|id| format!("capture/{id}"))
            }
        }
    }
}

/// Focus the window if it exists, else create it on `index.html#/<route>`.
pub fn show_window(app: &AppHandle, label: &str, route: &str) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(label) {
        crate::focus(&w);
        return Ok(());
    }
    let (w, h) = match label.split('-').next().unwrap_or(label) {
        "progress" => (760.0, 560.0),
        "capture" => (680.0, 540.0),
        "video" => (1040.0, 660.0),
        "settings" => (1040.0, 680.0),
        "mini" => (312.0, 260.0),
        "dropzone" => (96.0, 96.0),
        _ => (1280.0, 800.0),
    };
    let url = WebviewUrl::App(format!("index.html#/{route}").into());
    let b = WebviewWindowBuilder::new(app, label, url)
        .title("Download Manager")
        .inner_size(w, h)
        .decorations(false)
        // The UI handles HTML5 drops itself (links onto the main window and the dropzone).
        .disable_drag_drop_handler()
        .zoom_hotkeys_enabled(true)
        .focused(true);
    match label {
        "mini" => b.always_on_top(true).resizable(false),
        "dropzone" => b
            .always_on_top(true)
            .resizable(false)
            .transparent(true)
            .shadow(false)
            .skip_taskbar(true),
        _ => b.center(),
    }
    .build()?;
    Ok(())
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

#[tauri::command]
pub async fn pick_files(app: AppHandle) -> Vec<String> {
    let files = app
        .dialog()
        .file()
        .blocking_pick_files()
        .unwrap_or_default();
    files.into_iter().map(|p| p.to_string()).collect()
}

/// Clipboard text, or None when it holds no text.
#[tauri::command]
pub fn read_clipboard(app: AppHandle) -> Option<String> {
    app.clipboard().read_text().ok()
}

#[derive(Serialize)]
pub struct BrowserStatus {
    registered: bool,
    browsers: Vec<&'static str>,
}

#[tauri::command]
pub async fn browser_status() -> BrowserStatus {
    let browsers = dm_native_host::registered_browsers();
    BrowserStatus {
        registered: !browsers.is_empty(),
        browsers,
    }
}

/// "Connect browser" / repair: rewrite the native-messaging manifests for the sidecar host.
#[tauri::command]
pub async fn repair_browser() -> std::result::Result<BrowserStatus, String> {
    crate::register_browser_host().map_err(|e| e.to_string())?;
    Ok(browser_status().await)
}

/// Saves the log files as one text file where the user picks, then reveals it.
/// Returns the saved path, or None if the user cancelled.
#[tauri::command]
pub async fn export_logs(
    app: AppHandle,
    dir: State<'_, crate::logs::LogDir>,
) -> std::result::Result<Option<String>, String> {
    let Some(to) = app
        .dialog()
        .file()
        .set_file_name("download-manager-logs.txt")
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let to = to.into_path().map_err(|e| e.to_string())?;
    let version = app.package_info().version.to_string();
    crate::logs::export(&dir.0, &version, &to).map_err(|e| e.to_string())?;
    let _ = app.opener().reveal_item_in_dir(&to);
    Ok(Some(to.display().to_string()))
}

#[cfg(test)]
mod tests {
    use super::route_for;

    #[test]
    fn routes_only_for_known_labels() {
        assert_eq!(route_for("progress-42").as_deref(), Some("progress/42"));
        assert_eq!(
            route_for("capture-ab12-cd").as_deref(),
            Some("capture/ab12-cd")
        );
        assert_eq!(route_for("mini").as_deref(), Some("mini"));
        assert_eq!(route_for("progress-x"), None);
        assert_eq!(route_for("capture-../x"), None);
        assert_eq!(route_for("capture-"), None);
        assert_eq!(route_for("evil"), None);
    }
}
