pub mod build;
mod driver;
pub mod filters;
use filters::{Filters, IpMode};
use sha2::{Digest, Sha256};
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
    crate::blocking(move || package(&app)?.info()).await
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Choice {
    strategy: String,
    auto_start: bool,
    lists: BTreeMap<String, String>,
    filters: Filters,
}
#[derive(Default, Serialize, Clone)]
pub struct Status {
    pub phase: String,
    filters: Filters,
    revision: String,
    database: String,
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
    active: Option<Launch>,
}
#[derive(Default)]
pub struct Engine(pub Mutex<Runtime>);
fn prefs(app: &AppHandle) -> Result<Choice> {
    let path = data(app)?.join("zapret.json");
    if !path.try_exists().map_err(|e| e.to_string())? {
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
    if stored.get("filters").is_none() {
        if let Some(value) = choice.lists.get(filters::FILE) {
            choice.filters.ipset = match value.trim() {
                "" => IpMode::Any,
                filters::NONE => IpMode::None,
                _ => IpMode::Personal,
            };
            if choice.filters.ipset != IpMode::Personal {
                choice.lists.remove(filters::FILE);
            }
        }
    }
    Ok(choice)
}
#[derive(Serialize)]
pub struct Loaded {
    choice: Choice,
    revision: String,
}

#[tauri::command]
pub async fn engine_preferences(app: AppHandle) -> Result<Loaded> {
    crate::blocking(move || {
        let choice = prefs(&app)?;
        validate(&choice)?;
        Ok(Loaded {
            revision: revision(&choice)?,
            choice,
        })
    })
    .await
}

#[tauri::command]
pub async fn engine_reset_preferences(app: AppHandle) -> Result<()> {
    crate::blocking(move || reset_preferences(&data(&app)?.join("zapret.json"))).await
}

fn reset_preferences(path: &Path) -> Result<()> {
    if path.try_exists().map_err(|e| e.to_string())? {
        let backup = path.with_file_name(format!("zapret-{}.bak", Uuid::new_v4()));
        fs::copy(path, backup).map_err(|e| e.to_string())?;
    }
    atomic(path, b"{}")
}

#[tauri::command]
pub async fn engine_configure(
    app: AppHandle,
    choice: Choice,
    check_ipset: Option<bool>,
) -> Result<String> {
    crate::blocking(move || configure(app, choice, check_ipset)).await
}

fn validate(choice: &Choice) -> Result<()> {
    choice.filters.validate()?;
    if choice.lists.len() > 4
        || choice
            .lists
            .iter()
            .any(|(k, v)| !USERS.contains(&k.as_str()) || v.len() > 4 * 1024 * 1024)
    {
        return Err("Invalid user lists".into());
    }
    Ok(())
}

fn configure(app: AppHandle, choice: Choice, check_ipset: Option<bool>) -> Result<String> {
    validate(&choice)?;
    if check_ipset.unwrap_or(false) {
        let value = choice
            .lists
            .get(filters::FILE)
            .map(String::as_str)
            .unwrap_or_default();
        if filters::count(value)? == 0 && choice.filters.ipset == IpMode::Personal {
            return Err("Empty personal IPSet".into());
        }
    }
    atomic(
        &data(&app)?.join("zapret.json"),
        &serde_json::to_vec(&choice).map_err(|e| e.to_string())?,
    )?;
    revision(&choice)
}
fn revision(choice: &Choice) -> Result<String> {
    let bytes = serde_json::to_vec(&(&choice.filters, &choice.lists)).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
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
    strategy: String,
    plan: Option<probes::Plan>,
    automatic: bool,
    p: Package,
) -> Result<()> {
    let payload = serde_json::to_vec(&worker::Request {
        package: p,
        strategy,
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
            crate::journal::record(app, "diagnostics", &format!("{strategy}: {error}"));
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
            crate::journal::record(
                app,
                if plan.is_some() {
                    "diagnostics"
                } else {
                    "zapret"
                },
                text,
            )
        }
    }
    if engine.0.lock().unwrap().status.phase != "stopping" {
        return Err("Worker disconnected".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn engine_start(app: AppHandle, stop_current: Option<bool>) -> Result<()> {
    crate::blocking(move || {
        let choice = prefs(&app)?;
        start(app, choice, None, false, stop_current.unwrap_or(false))
    })
    .await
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
pub async fn engine_diagnose(app: AppHandle, plan: probes::Plan, stop_current: bool) -> Result<()> {
    crate::blocking(move || {
        if !plan.valid() {
            return Err("diagnostic_bad_input".into());
        }
        let choice = prefs(&app)?;
        start(app, choice, Some(plan), false, stop_current)
    })
    .await
}

#[derive(Clone)]
pub(crate) struct Launch {
    choice: Choice,
    revision: String,
    database: String,
    automatic: bool,
}

fn start(
    app: AppHandle,
    mut choice: Choice,
    plan: Option<probes::Plan>,
    automatic: bool,
    stop_current: bool,
) -> Result<()> {
    validate(&choice)?;
    let revision = revision(&choice)?;
    let database = if choice.filters.ipset == IpMode::Loaded {
        filters::database(&app)?
    } else {
        filters::Database::default()
    };
    let personal = choice
        .lists
        .get(filters::FILE)
        .map(String::as_str)
        .unwrap_or_default();
    let effective = choice.filters.effective(personal, &database.text)?;
    choice.lists.insert(filters::FILE.into(), effective);
    if choice.strategy.is_empty() {
        choice.strategy = "general.bat".into();
    }
    let launch = Launch {
        choice,
        revision,
        database: database.hash,
        automatic,
    };
    launch.run(app, plan, stop_current)
}

impl Launch {
    pub(crate) fn run(
        self,
        app: AppHandle,
        plan: Option<probes::Plan>,
        stop_current: bool,
    ) -> Result<()> {
        let engine = app.state::<Engine>();
        let generation = engine.0.lock().unwrap().generation;
        let mut bundle = if self.automatic {
            Package::default()
        } else {
            package(&app)?
        };
        apply_lists(&mut bundle, &self.choice);
        let f = &self.choice.filters;
        bundle.files.insert(
            "utils/game_filter.enabled".into(),
            STANDARD.encode(format!("mode={}\ntcp={}\nudp={}", f.game, f.tcp, f.udp)),
        );
        if !self.automatic {
            for file in USERS {
                bundle.files.entry(format!("lists/{file}")).or_default();
            }
            if let Some(plan) = &plan {
                for profile in &plan.strategies {
                    worker::validate_profile(&bundle, profile)?;
                }
            } else {
                worker::validate_profile(&bundle, &self.choice.strategy)?;
            }
        }
        if stop_current {
            let mut s = engine.0.lock().unwrap();
            if s.generation != generation || s.status.diagnostic || s.status.phase != "running" {
                return Err("zapret state changed".into());
            }
            stop_locked(&app, &mut s);
            drop(s);
            let deadline = Instant::now() + Duration::from_secs(12);
            loop {
                let s = engine.0.lock().unwrap();
                if s.generation != generation {
                    return Err("zapret state changed".into());
                }
                if s.status.phase == "failed" {
                    return Err(s.status.error.clone());
                }
                if s.status.phase == "stopped" {
                    break;
                }
                drop(s);
                if Instant::now() >= deadline {
                    return Err("Worker stop timeout".into());
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        let mut s = engine.0.lock().unwrap();
        if s.generation != generation {
            return Err("zapret state changed".into());
        }
        crate::updates::allow_start(&app).map_err(|_| "Update installation in progress")?;
        if matches!(s.status.phase.as_str(), "starting" | "running" | "stopping") {
            return Err("zapret is active".into());
        }
        s.generation += 1;
        let id = s.generation;
        let strategy = self.choice.strategy.clone();
        let automatic = self.automatic;
        s.status = Status {
            phase: "starting".into(),
            filters: self.choice.filters.clone(),
            revision: self.revision.clone(),
            database: self.database.clone(),
            strategy: strategy.clone(),
            error: String::new(),
            diagnostic: plan.is_some(),
            driver_conflict: None,
        };
        s.active = plan.is_none().then_some(self);
        notify(&app, &s.status);
        drop(s);
        thread::spawn(move || {
            let diagnostic = plan.is_some();
            let source = if diagnostic { "diagnostics" } else { "zapret" };
            if diagnostic {
                crate::journal::record(&app, source, "started");
            }
            let result = supervise(&app, id, strategy, plan, automatic, bundle);
            let engine = app.state::<Engine>();
            let mut s = engine.0.lock().unwrap();
            s.socket = None;
            s.active = None;
            let cancelled = s.status.phase == "stopping";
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
                source,
                &format!(
                    "{} {}",
                    if diagnostic && cancelled && s.status.error.is_empty() {
                        "cancelled"
                    } else {
                        &s.status.phase
                    },
                    s.status.error
                ),
            );
            notify(&app, &s.status);
        });
        Ok(())
    }
}
#[tauri::command]
pub fn engine_stop(app: AppHandle) {
    stop_for_update(&app);
}

pub(crate) fn stop_for_update(app: &AppHandle) -> Option<Launch> {
    let e = app.state::<Engine>();
    let mut s = e.0.lock().unwrap();
    let active = if matches!(s.status.phase.as_str(), "starting" | "running") {
        s.active.take()
    } else {
        None
    };
    stop_locked(app, &mut s);
    active
}

fn stop_locked(app: &AppHandle, s: &mut Runtime) {
    if matches!(s.status.phase.as_str(), "starting" | "running") {
        s.status.phase = "stopping".into();
        s.status.driver_conflict = None;
        if let Some(sock) = &s.socket {
            let _ = sock.shutdown(Shutdown::Write);
        }
        notify(app, &s.status);
    }
}
pub fn on_launch(app: &AppHandle) {
    match prefs(app) {
        Ok(p) if p.auto_start => {
            if let Err(e) = start(app.clone(), p, None, true, false) {
                crate::journal::record(app, "zapret", &e)
            }
        }
        Err(e) => crate::journal::record(app, "zapret", &e),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reset_preserves_broken_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("zapret.json");
        std::fs::write(&path, b"{invalid").unwrap();
        super::reset_preferences(&path).unwrap();
        let backup = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .find(|e| e.path() != path)
            .unwrap();
        assert_eq!(std::fs::read(backup.path()).unwrap(), b"{invalid");
        assert_eq!(std::fs::read(path).unwrap(), b"{}");
    }

    #[test]
    fn migrate_ipset_modes() {
        for (value, mode) in [
            ("", super::IpMode::Any),
            ("203.0.113.113/32\r\n", super::IpMode::None),
            ("192.0.2.1", super::IpMode::Personal),
        ] {
            let choice =
                super::decode_preferences(serde_json::json!({"lists":{"ipset-all.txt":value}}))
                    .unwrap();
            assert_eq!(choice.filters.ipset, mode);
            assert_eq!(
                choice.lists.contains_key("ipset-all.txt"),
                mode == super::IpMode::Personal
            );
        }
    }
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
