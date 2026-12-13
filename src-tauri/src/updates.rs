use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};
#[derive(Default)]
pub struct Pending {
    update: Mutex<Option<Update>>,
    installing: AtomicBool,
}

// Check under the component's state lock, which the installer takes again to stop it.
pub(crate) fn allow_start(app: &AppHandle) -> Result<(), &'static str> {
    if app.state::<Pending>().installing.load(Ordering::Acquire) {
        Err("update_installing")
    } else {
        Ok(())
    }
}
#[derive(Serialize)]
pub struct Release {
    version: String,
    notes: String,
}
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    pending: State<'_, Pending>,
) -> Result<Option<Release>, String> {
    let result = async {
        let updater = app
            .updater_builder()
            .timeout(std::time::Duration::from_secs(45))
            .build()
            .map_err(|e| e.to_string())?;
        let update = updater.check().await.map_err(|e| e.to_string())?;
        let version = update.as_ref().map(|u| Release {
            version: u.version.clone(),
            notes: u.body.clone().unwrap_or_default(),
        });
        *pending.update.lock().unwrap() = update;
        Ok(version)
    }
    .await;
    if let Err(e) = &result {
        crate::journal::record(&app, "app", &format!("Update check: {e}"))
    }
    result
}
#[tauri::command]
pub async fn update_install(app: AppHandle, pending: State<'_, Pending>) -> Result<(), String> {
    let update = pending
        .update
        .lock()
        .unwrap()
        .take()
        .ok_or("Check for updates first")?;
    let mut received = 0u64;
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                let _ = app.emit("update-progress", (received, total));
            },
            || {},
        )
        .await
        .map_err(|e| {
            crate::journal::record(&app, "app", &e.to_string());
            e.to_string()
        })?;
    if pending.installing.swap(true, Ordering::AcqRel) {
        return Err("Update installation already in progress".into());
    }
    let result = install(&app, update, bytes).await;
    if result.is_err() {
        pending.installing.store(false, Ordering::Release);
    }
    result
}

async fn install(app: &AppHandle, update: Update, bytes: Vec<u8>) -> Result<(), String> {
    #[cfg(windows)]
    {
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
            let app = handle;
            let was_active = matches!(
                crate::zapret::engine_status(app.state()).phase.as_str(),
                "starting" | "running" | "stopping"
            );
            crate::zapret::engine_stop(app.clone());
            crate::telegram_proxy::proxy_stop(app.clone(), app.state()).map_err(str::to_owned)?;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(12);
            loop {
                let s = crate::zapret::engine_status(app.state());
                if was_active && s.phase == "failed" {
                    return Err(s.error);
                }
                if !matches!(s.phase.as_str(), "running" | "starting" | "stopping")
                    && !app.state::<crate::telegram_proxy::Proxy>().has_process()
                {
                    return Ok(());
                }
                if std::time::Instant::now() >= until {
                    return Err("Could not stop components before update".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        })
        .await
        .map_err(|e| e.to_string())?
        .inspect_err(|e| crate::journal::record(app, "app", e))?;
    }
    update.install(bytes).map_err(|e| {
        crate::journal::record(app, "app", &e.to_string());
        e.to_string()
    })
}
