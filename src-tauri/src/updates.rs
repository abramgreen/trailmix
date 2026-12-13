use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;

// Keep the checked URL and signature in Rust. Serialize across window reopens
// so another window can't start a second installer during a download.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Option<String> {
    if !app.config().plugins.0.contains_key("updater") {
        return None;
    }
    let pending = app.state::<Pending>();
    let mut slot = pending.0.lock().await;
    *slot = None;
    let check = async {
        app.updater_builder()
            // The NSIS hook reopens the window without replaying --background.
            .restart_after_install(false)
            .build()?
            .check()
            .await
    };
    match tokio::time::timeout(Duration::from_secs(4), check).await {
        Ok(Ok(update)) => *slot = update,
        Ok(Err(e)) => log::warn!("Update check failed: {e}"),
        Err(_) => log::info!("Update check timed out"),
    }
    slot.as_ref().map(|update| update.version.clone())
}

#[tauri::command]
pub async fn install_update(
    pending: State<'_, Pending>,
    core: super::Shared<'_>,
) -> Result<(), String> {
    let mut slot = pending.0.try_lock().map_err(|_| "Update in progress")?;
    let update = slot.as_mut().ok_or("No pending update")?;
    if core.pending_save_count() != 0 {
        return Err("Videos are still saving".into());
    }
    update.timeout = Some(Duration::from_secs(900));
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| {
            log::error!("Update failed: {e}");
            e.to_string()
        })
}
