pub mod build;
mod driver;
mod probes;
pub mod worker;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use build::{Info, Package, Result, BUNDLED, BUNDLED_ID, USERS};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

pub fn data(app: &AppHandle) -> Result<PathBuf> {
    app.path().app_local_data_dir().map_err(|e| e.to_string())
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("Invalid location")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
fn package(app: &AppHandle) -> Result<Package> {
    let root = app.path().resource_dir().map_err(|e| e.to_string())?;
    Package::from_folder(&root.join("resources/zapret").join(BUNDLED))
}

#[tauri::command]
pub async fn engine_build(app: AppHandle) -> Result<Info> {
    package(&app)?.info()
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Choice {
    strategy: String,
    auto_start: bool,
    lists: BTreeMap<String, String>,
}
#[derive(Default, Serialize, Clone)]
pub struct Status {
    pub phase: String,
    pub strategy: String,
    pub error: String,
    pub diagnostic: bool,
    pub driver_conflict: Option<String>,
}
#[derive(Default)]
pub struct Runtime {
    status: Status,
    socket: Option<TcpStream>,
    generation: u64,
}
#[derive(Default)]
pub struct Engine(pub Mutex<Runtime>);
fn prefs(app: &AppHandle) -> Result<Choice> {
    let path = data(app)?.join("zapret.json");
    if !path.exists() {
        return Ok(Choice::default());
    }
    let stored: serde_json::Value =
        serde_json::from_reader(fs::File::open(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    decode_preferences(stored)
}

fn decode_preferences(stored: serde_json::Value) -> Result<Choice> {
    let mut choice: Choice = serde_json::from_value(stored.clone()).map_err(|e| e.to_string())?;
    // A previous release also saved a selected build. Recover the bundled settings
    // from its workspace when the active build was a user import.
    if stored["build"].as_str().is_some_and(|id| id != BUNDLED_ID) {
        let workspace = &stored["workspace"];
        choice.strategy = workspace["selected"][BUNDLED_ID]
            .as_str()
            .unwrap_or("")
            .into();
        choice.lists.clear();
        for file in USERS {
            let source = if file != "ipset-all.txt" && workspace["scope"][BUNDLED_ID] == "global" {
                &workspace["global"]
            } else {
                &workspace["perVersion"][BUNDLED_ID]
            };
            if let Some(value) = source[file].as_str() {
                choice.lists.insert(file.into(), value.into());
            }
        }
    }
    Ok(choice)
}
#[tauri::command]
pub fn engine_preferences(app: AppHandle) -> Result<Choice> {
    prefs(&app)
}
#[tauri::command]
pub fn engine_configure(app: AppHandle, choice: Choice) -> Result<()> {
    if choice.lists.len() > 4
        || choice
            .lists
            .iter()
            .any(|(k, v)| !USERS.contains(&k.as_str()) || v.len() > 4 * 1024 * 1024)
    {
        return Err("Invalid user lists".into());
    }
    atomic(
        &data(&app)?.join("zapret.json"),
        &serde_json::to_vec(&choice).map_err(|e| e.to_string())?,
    )
}
#[tauri::command]
pub fn engine_status(engine: State<'_, Engine>) -> Status {
    engine.0.lock().unwrap().status.clone()
}
fn notify(app: &AppHandle, s: &Status) {
    let _ = app.emit("engine-changed", s);
}
fn apply_lists(package: &mut Package, choice: &Choice) {
    for file in USERS {
        if let Some(value) = choice.lists.get(file) {
            package
                .files
                .insert(format!("lists/{file}"), STANDARD.encode(value));
        }
    }
}

fn supervise(
    app: &AppHandle,
    id: u64,
    choice: Choice,
    plan: Option<probes::Plan>,
    automatic: bool,
) -> Result<()> {
    let mut p = if automatic {
        Package::default()
    } else {
        package(app)?
    };
    apply_lists(&mut p, &choice);
    let payload = serde_json::to_vec(&worker::Request {
        package: p,
        strategy: choice.strategy,
        diagnostics: plan
            .as_ref()
            .map(|plan| plan.strategies.clone())
            .unwrap_or_default(),
    })
    .map_err(|e| e.to_string())?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let nonce = Uuid::new_v4().to_string();
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    if automatic {
        crate::startup_task::run_worker(port, &nonce)?;
    } else {
        worker::elevate(port, &nonce)?;
    }
    let deadline = Instant::now() + Duration::from_secs(45);
    let engine = app.state::<Engine>();
    let mut stream = loop {
        if deadline < Instant::now() {
            return Err("Worker connection timeout".into());
        }
        if engine.0.lock().unwrap().status.phase != "starting" {
            return Ok(());
        }
        if let Ok((s, _)) = listener.accept() {
            // Winsock inherits FIONBIO from the listening socket.
            s.set_nonblocking(false).map_err(|e| e.to_string())?;
            s.set_read_timeout(Some(Duration::from_secs(2)))
                .map_err(|e| e.to_string())?;
            let mut hello = [0u8; 37];
            if (&s).read_exact(&mut hello).is_ok() && &hello[..36] == nonce.as_bytes() {
                break s;
            }
        }
        thread::sleep(Duration::from_millis(50));
    };
    stream
        .set_write_timeout(Some(Duration::from_secs(15)))
        .map_err(|e| e.to_string())?;
    stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    {
        let mut s = engine.0.lock().unwrap();
        if s.status.phase != "starting" {
            return Ok(());
        }
        s.socket = Some(stream.try_clone().map_err(|e| e.to_string())?);
    }
    stream
        .write_all(&(payload.len() as u32).to_le_bytes())
        .and_then(|_| stream.write_all(&payload))
        .map_err(|e| e.to_string())?;
    let mut writer = stream.try_clone().map_err(|e| e.to_string())?;
    for line in BufReader::new(stream).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Some(e) = line.strip_prefix("ERROR ") {
            return Err(e.into());
        }
        if line == "DONE" {
            return Ok(());
        }
        if let Some(path) = line.strip_prefix("DRIVER_CONFLICT ") {
            let path = serde_json::from_str(path).map_err(|e| e.to_string())?;
            let mut s = engine.0.lock().unwrap();
            if s.generation == id && s.status.phase == "starting" {
                s.status.driver_conflict = Some(path);
                notify(app, &s.status);
                drop(s);
                crate::desktop::show_main_window(app);
            }
        } else if let (Some(plan), Some(key)) = (&plan, line.strip_prefix("PROBE ")) {
            let strategy: String = serde_json::from_str(key).map_err(|e| e.to_string())?;
            {
                let mut s = engine.0.lock().unwrap();
                if s.status.phase == "stopping" {
                    continue;
                }
                s.status.phase = "running".into();
                s.status.strategy = strategy.clone();
                notify(app, &s.status);
            }
            let rows = plan.run(|| engine.0.lock().unwrap().status.phase == "stopping");
            if engine.0.lock().unwrap().status.phase != "stopping" {
                let _ = app.emit(
                    "engine-diagnostic-result",
                    serde_json::json!({"strategy":strategy,"rows":rows}),
                );
                let _ = writer.write_all(&[1]);
            }
        } else if let Some(detail) = line.strip_prefix("PROBE_ERROR ") {
            let (strategy, error): (String, String) =
                serde_json::from_str(detail).map_err(|e| e.to_string())?;
            crate::journal::record(app, "zapret", &format!("{strategy}: {error}"));
            let _ = app.emit(
                "engine-diagnostic-result",
                serde_json::json!({"strategy":strategy,"error":error,"rows":[]}),
            );
        } else if line == "RUNNING" {
            let mut s = engine.0.lock().unwrap();
            if s.generation == id && s.status.phase == "starting" {
                s.status.phase = "running".into();
                notify(app, &s.status);
                crate::journal::record(app, "zapret", "winws running");
            }
        } else if let Some(text) = line.strip_prefix("LOG ") {
            crate::journal::record(app, "zapret", text)
        }
    }
    if engine.0.lock().unwrap().status.phase != "stopping" {
        return Err("Worker disconnected".into());
    }
    Ok(())
}
#[tauri::command]
pub fn engine_start(app: AppHandle) -> Result<()> {
    start(app, prefs, None, false)
}

#[tauri::command]
pub fn engine_resolve_driver(app: AppHandle, unload: bool) -> Result<()> {
    let engine = app.state::<Engine>();
    let mut s = engine.0.lock().unwrap();
    if s.status.phase != "starting" || s.status.driver_conflict.is_none() {
        return Ok(());
    }
    let mut socket = s.socket.as_ref().ok_or("Worker disconnected")?;
    let decision = if unload {
        worker::UNLOAD_DRIVER
    } else {
        worker::CANCEL_START
    };
    socket.write_all(&[decision]).map_err(|e| e.to_string())?;
    s.status.driver_conflict = None;
    if !unload {
        s.status.phase = "stopping".into();
    }
    notify(&app, &s.status);
    Ok(())
}

#[tauri::command]
pub fn engine_diagnose(app: AppHandle, choice: Choice, plan: probes::Plan) -> Result<()> {
    if !plan.valid() {
        return Err("diagnostic_bad_input".into());
    }
    start(app, |_| Ok(choice), Some(plan), false)
}

fn start(
    app: AppHandle,
    get_choice: impl FnOnce(&AppHandle) -> Result<Choice>,
    plan: Option<probes::Plan>,
    automatic: bool,
) -> Result<()> {
    let mut choice = get_choice(&app)?;
    if choice.strategy.is_empty() {
        choice.strategy = "general.bat".into();
    }
    let engine = app.state::<Engine>();
    let mut s = engine.0.lock().unwrap();
    crate::updates::allow_start(&app).map_err(|_| "Update installation in progress")?;
    if matches!(s.status.phase.as_str(), "starting" | "running" | "stopping") {
        return Err("zapret is active".into());
    }
    s.generation += 1;
    let id = s.generation;
    s.status = Status {
        phase: "starting".into(),
        strategy: choice.strategy.clone(),
        error: String::new(),
        diagnostic: plan.is_some(),
        driver_conflict: None,
    };
    notify(&app, &s.status);
    drop(s);
    thread::spawn(move || {
        let result = supervise(&app, id, choice, plan, automatic);
        let engine = app.state::<Engine>();
        let mut s = engine.0.lock().unwrap();
        s.socket = None;
        let error = result.err().unwrap_or_default();
        s.status.phase = if error.is_empty() {
            "stopped"
        } else {
            "failed"
        }
        .into();
        s.status.error = error;
        s.status.driver_conflict = None;
        crate::journal::record(
            &app,
            "zapret",
            &format!("{} {}", s.status.phase, s.status.error),
        );
        notify(&app, &s.status);
    });
    Ok(())
}
#[tauri::command]
pub fn engine_stop(app: AppHandle) {
    let e = app.state::<Engine>();
    let mut s = e.0.lock().unwrap();
    if matches!(s.status.phase.as_str(), "starting" | "running") {
        s.status.phase = "stopping".into();
        s.status.driver_conflict = None;
        if let Some(sock) = &s.socket {
            let _ = sock.shutdown(Shutdown::Write);
        }
        notify(&app, &s.status);
    }
}
pub fn on_launch(app: &AppHandle) {
    match prefs(app) {
        Ok(p) if p.auto_start => {
            if let Err(e) = start(app.clone(), |_| Ok(p), None, true) {
                crate::journal::record(app, "zapret", &e)
            }
        }
        Err(e) => crate::journal::record(app, "zapret", &e),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn former_import_keeps_bundled_preferences_only() {
        let choice = decode_preferences(json!({
            "build":"removed-build",
            "strategy":"custom.bat",
            "autoStart":true,
            "lists":{"list-general-user.txt":"foreign"},
            "workspace":{
                "selected":{"bundled-flowseal":"general (alt).bat"},
                "scope":{"bundled-flowseal":"global"},
                "global":{"list-general-user.txt":"shared"},
                "perVersion":{"bundled-flowseal":{"ipset-all.txt":"192.0.2.0/24"}}
            }
        }))
        .unwrap();
        assert_eq!(choice.strategy, "general (alt).bat");
        assert_eq!(choice.lists["list-general-user.txt"], "shared");
        assert_eq!(choice.lists["ipset-all.txt"], "192.0.2.0/24");
        assert!(choice.auto_start);
    }
}
