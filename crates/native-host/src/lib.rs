//! Native-messaging host + browser registration. Owned by browser-ext-dev.
//! CONTRACT: see docs/plan/CONTRACTS.md ("Browser bridge").

/// Host name registered with browsers.
pub const HOST_NAME: &str = "com.dm.host";

/// Write/repair the native-messaging manifests for every installed browser (Chrome, Edge,
/// Brave, Chromium, Vivaldi, Firefox). Called by the app on every start. Idempotent.
pub fn register(host_exe: &std::path::Path) -> std::io::Result<()> {
    let _ = host_exe;
    todo!("browser-ext-dev")
}

/// Remove every manifest `register` wrote.
pub fn unregister() -> std::io::Result<()> {
    todo!("browser-ext-dev")
}
