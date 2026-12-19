#[cfg(windows)]
mod desktop;
mod journal;
#[cfg(windows)]
mod startup_task;
mod telegram_proxy;
mod updates;
#[cfg(windows)]
mod zapret;

use tauri::{Manager, RunEvent};
use telegram_proxy::Proxy;

async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| e.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    if startup_task::entry() || zapret::worker::entry() {
        return;
    }
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _| {
            #[cfg(windows)]
            if !_args.iter().any(|arg| arg == desktop::WINDOWS_STARTUP_ARG) {
                desktop::show_main_window(app);
            }
            #[cfg(not(windows))]
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args(["--windows-startup"])
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Pending::default());
    #[cfg(windows)]
    let builder = builder
        .manage(zapret::Engine::default())
        .on_window_event(desktop::on_window_event);
    builder
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(windows)]
            {
                let tray_ready = desktop::install_tray(app.handle())
                    .inspect_err(|error| journal::record(app.handle(), "app", &error.to_string()))
                    .is_ok();
                desktop::disable_browser_shortcuts(app.handle());
                if !tray_ready || !desktop::start_in_tray(app.handle()) {
                    desktop::show_main_window(app.handle());
                }
            }
            #[cfg(not(windows))]
            if let Some(window) = app.get_webview_window("main") {
                window.show()?;
            }
            let path = app
                .path()
                .app_local_data_dir()
                .ok()
                .map(|dir| dir.join("telegram-proxy.json"));
            let proxy = Proxy::load(path);
            app.manage(proxy.clone());
            proxy.start_on_launch(app.handle());
            #[cfg(windows)]
            zapret::on_launch(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            journal::journal_ui_error,
            journal::journal_entries,
            journal::journal_folder,
            updates::update_check,
            updates::update_install,
            #[cfg(windows)]
            updates::update_can_restore,
            #[cfg(windows)]
            updates::update_restore,
            #[cfg(windows)]
            updates::update_discard_restore,
            #[cfg(windows)]
            zapret::engine_build,
            #[cfg(windows)]
            zapret::filters::engine_ipset,
            #[cfg(windows)]
            zapret::engine_status,
            #[cfg(windows)]
            zapret::engine_start,
            #[cfg(windows)]
            zapret::engine_resolve_driver,
            #[cfg(windows)]
            zapret::engine_diagnose,
            #[cfg(windows)]
            zapret::engine_stop,
            #[cfg(windows)]
            zapret::engine_preferences,
            #[cfg(windows)]
            zapret::engine_reset_preferences,
            #[cfg(windows)]
            zapret::engine_configure,
            telegram_proxy::proxy_snapshot,
            telegram_proxy::proxy_start,
            telegram_proxy::proxy_stop,
            telegram_proxy::proxy_restart,
            telegram_proxy::proxy_configure,
            telegram_proxy::proxy_rotate_secret,
            telegram_proxy::proxy_connection,
            telegram_proxy::proxy_open_telegram,
            #[cfg(windows)]
            desktop::get_start_in_tray,
            #[cfg(windows)]
            desktop::set_start_in_tray,
            #[cfg(windows)]
            startup_task::zapret_startup_status,
            #[cfg(windows)]
            startup_task::authorize_zapret_startup,
            #[cfg(windows)]
            startup_task::revoke_zapret_startup,
            #[cfg(windows)]
            startup_task::repair_zapret_startup,
            #[cfg(windows)]
            desktop::set_tray_language
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if matches!(event, RunEvent::Exit) {
                #[cfg(windows)]
                zapret::engine_stop(app.clone());
                app.state::<Proxy>().shutdown();
            }
        });
}
