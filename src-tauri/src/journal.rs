use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
static LOCK: Mutex<()> = Mutex::new(());
#[derive(Serialize, Deserialize)]
pub struct Entry {
    time: u64,
    source: String,
    message: String,
}
pub fn record(app: &AppHandle, source: &str, message: &str) {
    let Ok(dir) = app.path().app_local_data_dir().map(|p| p.join("logs")) else {
        return;
    };
    let _guard = LOCK.lock().unwrap();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("obhod.jsonl");
    if fs::metadata(&path).is_ok_and(|m| m.len() > 2_000_000) {
        let _ = fs::rename(&path, dir.join("previous.jsonl"));
    }
    let entry = Entry {
        time: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        source: source.into(),
        message: message.chars().take(1500).collect(),
    };
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        if let Ok(s) = serde_json::to_string(&entry) {
            let _ = writeln!(f, "{s}");
        }
    }
}
#[tauri::command]
pub fn journal_ui_error(app: AppHandle, message: String) {
    record(&app, "app", &message)
}
#[tauri::command]
pub fn journal_entries(app: AppHandle) -> Result<Vec<Entry>, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("logs");
    let _guard = LOCK.lock().unwrap();
    let mut entries = std::collections::VecDeque::new();
    for name in ["previous.jsonl", "obhod.jsonl"] {
        let Ok(f) = fs::File::open(dir.join(name)) else {
            continue;
        };
        for line in BufReader::new(f).lines().map_while(Result::ok) {
            if let Ok(entry) = serde_json::from_str(&line) {
                if entries.len() == 1500 {
                    entries.pop_front();
                }
                entries.push_back(entry);
            }
        }
    }
    Ok(entries.into())
}
#[tauri::command]
pub fn journal_folder(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("logs");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| e.to_string())
}
