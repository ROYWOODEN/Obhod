use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Listener, Manager, Window, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;

pub(crate) const WINDOWS_STARTUP_ARG: &str = "--windows-startup";
const TRAY_ID: &str = "obhod-tray";
const MAIN_WINDOW: &str = "main";
const OPEN: &str = "obhod-tray-open";
const EXIT: &str = "obhod-tray-exit";

fn tray_preference(app: &AppHandle) -> crate::zapret::build::Result<std::path::PathBuf> {
    Ok(crate::zapret::data(app)?.join("start-in-tray"))
}

#[tauri::command]
pub(crate) fn get_start_in_tray(app: AppHandle) -> Result<bool, String> {
    tray_preference(&app)?
        .try_exists()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn set_start_in_tray(app: AppHandle, enabled: bool) -> Result<(), String> {
    let path = tray_preference(&app)?;
    if enabled {
        // Refresh entries from older versions so they pass the startup argument.
        if app.autolaunch().is_enabled().map_err(|e| e.to_string())? {
            app.autolaunch().enable().map_err(|e| e.to_string())?;
        }
        crate::zapret::atomic(&path, b"")
    } else {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

pub(crate) fn start_in_tray(app: &AppHandle) -> bool {
    std::env::args_os().any(|arg| arg == WINDOWS_STARTUP_ARG)
        && get_start_in_tray(app.clone())
            .inspect_err(|error| crate::journal::record(app, "app", error))
            .unwrap_or(false)
}

#[derive(Default)]
struct TrayState(std::sync::Mutex<(String, String, bool)>);

fn refresh(app: &AppHandle) {
    let state = app.state::<TrayState>();
    let (z, t, en) = state.0.lock().unwrap().clone();
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = menu(app, en) {
            let _ = tray.set_menu(Some(menu));
        }
        let label = |s: &str| match (en, s) {
            (true, "running") => "running",
            (false, "running") => "работает",
            (true, "failed") => "error",
            (false, "failed") => "ошибка",
            (true, "starting" | "stopping") => "busy",
            (false, "starting" | "stopping") => "переход",
            (true, _) => "stopped",
            _ => "остановлен",
        };
        let _ = tray.set_tooltip(Some(format!(
            "zapret · {}\nTelegram Proxy · {}",
            label(&z),
            label(&t)
        )));
    }
}
fn menu(app: &AppHandle, english: bool) -> tauri::Result<Menu<tauri::Wry>> {
    let (z, t, _) = app.state::<TrayState>().0.lock().unwrap().clone();
    let active = |p: &str| matches!(p, "running" | "starting" | "stopping");
    let (open, exit) = if english {
        ("Open Obhod", "Quit")
    } else {
        ("Открыть Obhod", "Выход")
    };
    let open = MenuItem::with_id(app, OPEN, open, true, None::<&str>)?;
    let exit = MenuItem::with_id(app, EXIT, exit, true, None::<&str>)?;
    let start = MenuItem::with_id(
        app,
        "engine-start",
        if english {
            "Start zapret"
        } else {
            "Запустить zapret"
        },
        !active(&z),
        None::<&str>,
    )?;
    let stop = MenuItem::with_id(
        app,
        "engine-stop",
        if english {
            "Stop zapret"
        } else {
            "Остановить zapret"
        },
        active(&z) && z != "stopping",
        None::<&str>,
    )?;
    let proxy_start = MenuItem::with_id(
        app,
        "proxy-start",
        if english {
            "Start Telegram Proxy"
        } else {
            "Запустить Telegram Proxy"
        },
        !active(&t),
        None::<&str>,
    )?;
    let proxy_stop = MenuItem::with_id(
        app,
        "proxy-stop",
        if english {
            "Stop Telegram Proxy"
        } else {
            "Остановить Telegram Proxy"
        },
        active(&t) && t != "stopping",
        None::<&str>,
    )?;
    let sep = tauri::menu::PredefinedMenuItem::separator(app)?;
    let end = tauri::menu::PredefinedMenuItem::separator(app)?;
    Menu::with_items(
        app,
        &[
            &open,
            &sep,
            &start,
            &stop,
            &proxy_start,
            &proxy_stop,
            &end,
            &exit,
        ],
    )
}

pub(crate) fn disable_browser_shortcuts(app: &AppHandle) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
    use windows_core::Interface;
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let handle = app.clone();
        let _ = window.with_webview(move |webview| {
            let result = unsafe {
                webview
                    .controller()
                    .CoreWebView2()
                    .and_then(|view| view.Settings())
                    .and_then(|settings| settings.cast::<ICoreWebView2Settings3>())
                    .and_then(|settings| settings.SetAreBrowserAcceleratorKeysEnabled(false))
            };
            if let Err(error) = result {
                crate::journal::record(&handle, "app", &error.to_string())
            }
        });
    }
}
pub(crate) fn install_tray(app: &AppHandle) -> tauri::Result<()> {
    app.manage(TrayState::default());
    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Obhod")
        .menu(&menu(app, false)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => show_main_window(app),
            "engine-start" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = crate::zapret::engine_start(app.clone(), None).await {
                        crate::journal::record(&app, "zapret", &e);
                        show_main_window(&app);
                    }
                });
            }
            "engine-stop" => crate::zapret::engine_stop(app.clone()),
            "proxy-start" => {
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Err(e) = app.state::<crate::telegram_proxy::Proxy>().start(&app) {
                        crate::journal::record(&app, "telegram", e);
                        show_main_window(&app);
                    }
                });
            }
            "proxy-stop" => {
                if let Err(e) = crate::telegram_proxy::proxy_stop(app.clone(), app.state()) {
                    crate::journal::record(app, "telegram", e);
                }
            }
            EXIT if crate::updates::update_in_progress(app) => show_main_window(app),
            EXIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    for (event, is_zapret) in [("engine-changed", true), ("telegram-proxy:changed", false)] {
        let handle = app.clone();
        app.listen(event, move |e| {
            #[derive(serde::Deserialize)]
            struct Phase {
                phase: String,
            }
            let Ok(new) = serde_json::from_str::<Phase>(e.payload()) else {
                return;
            };
            let state = handle.state::<TrayState>();
            let mut s = state.0.lock().unwrap();
            let phase = if is_zapret { &mut s.0 } else { &mut s.1 };
            if *phase == new.phase {
                return;
            }
            *phase = new.phase;
            drop(s);
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || refresh(&app));
        });
    }
    refresh(app);
    Ok(())
}

pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub(crate) fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == MAIN_WINDOW
            && (crate::updates::update_in_progress(window.app_handle())
                || (window.app_handle().tray_by_id(TRAY_ID).is_some() && window.hide().is_ok()))
        {
            api.prevent_close();
        }
    }
}

#[tauri::command]
pub(crate) fn set_tray_language(app: AppHandle, english: bool) -> Result<(), String> {
    if let Some(s) = app.try_state::<TrayState>() {
        s.0.lock().unwrap().2 = english;
        refresh(&app);
    }
    Ok(())
}
