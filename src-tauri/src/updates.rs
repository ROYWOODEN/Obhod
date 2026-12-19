use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};
#[derive(Default)]
pub struct Pending {
    update: Mutex<Option<Update>>,
    updating: AtomicBool,
    installing: AtomicBool,
    #[cfg(windows)]
    restore: Mutex<Restore>,
}

pub(crate) fn update_in_progress(app: &AppHandle) -> bool {
    app.state::<Pending>().updating.load(Ordering::Acquire)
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
#[derive(Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum UpdateProgress {
    Downloading { downloaded: u64, total: Option<u64> },
    Installing,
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
pub async fn update_install(
    app: AppHandle,
    pending: State<'_, Pending>,
    progress: Channel<UpdateProgress>,
) -> Result<(), String> {
    if pending.updating.swap(true, Ordering::AcqRel) {
        return Err("Update already in progress".into());
    }
    let result = download_and_install(&app, &pending, progress).await;
    if result.is_ok() {
        // On Windows the updater has already handed off to the installer and exited.
        app.restart();
    }
    pending.installing.store(false, Ordering::Release);
    pending.updating.store(false, Ordering::Release);
    result
}

async fn download_and_install(
    app: &AppHandle,
    pending: &Pending,
    progress: Channel<UpdateProgress>,
) -> Result<(), String> {
    let update = pending
        .update
        .lock()
        .unwrap()
        .clone()
        .ok_or("Check for updates first")?;
    let mut received = 0u64;
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                let _ = progress.send(UpdateProgress::Downloading {
                    downloaded: received,
                    total,
                });
            },
            || {},
        )
        .await
        .map_err(|e| {
            crate::journal::record(app, "app", &e.to_string());
            e.to_string()
        })?;
    pending.installing.store(true, Ordering::Release);
    let _ = progress.send(UpdateProgress::Installing);
    install(app, update, bytes).await
}

#[cfg(windows)]
#[derive(Default)]
struct Restore {
    zapret: Option<crate::zapret::Launch>,
    telegram: bool,
}

#[cfg(windows)]
#[tauri::command]
pub fn update_can_restore(pending: State<'_, Pending>) -> bool {
    let restore = pending.restore.lock().unwrap();
    restore.telegram || restore.zapret.is_some()
}

#[cfg(windows)]
#[tauri::command]
pub fn update_discard_restore(pending: State<'_, Pending>) {
    if !pending.updating.load(Ordering::Acquire) {
        *pending.restore.lock().unwrap() = Restore::default();
    }
}

#[cfg(windows)]
#[tauri::command]
pub async fn update_restore(app: AppHandle) -> Result<(), String> {
    crate::blocking(move || {
        let pending = app.state::<Pending>();
        let mut restore = pending.restore.lock().unwrap();
        if pending.updating.load(Ordering::Acquire) {
            return Err("Update in progress".into());
        }
        let mut errors = Vec::new();
        if restore.telegram {
            match app.state::<crate::telegram_proxy::Proxy>().start(&app) {
                Ok(_) => restore.telegram = false,
                Err(e) => errors.push(format!("Telegram: {e}")),
            }
        }
        if let Some(launch) = restore.zapret.clone() {
            let status = crate::zapret::engine_status(app.state());
            if matches!(status.phase.as_str(), "running" | "starting") {
                restore.zapret = None;
            } else if let Err(e) = launch.run(app.clone(), None, false) {
                errors.push(format!("zapret: {e}"));
            } else {
                restore.zapret = None;
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join(", "))
        }
    })
    .await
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
            let zapret = crate::zapret::stop_for_update(&app);
            let telegram = app.state::<crate::telegram_proxy::Proxy>().should_restore();
            let pending = app.state::<Pending>();
            let mut restore = pending.restore.lock().unwrap();
            if zapret.is_some() {
                restore.zapret = zapret;
            }
            restore.telegram |= telegram;
            drop(restore);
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
