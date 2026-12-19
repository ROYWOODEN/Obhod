use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

const HOST: Ipv4Addr = Ipv4Addr::LOCALHOST;
const DEFAULT_PORT: u16 = 1443;
const START_TIMEOUT: Duration = Duration::from_secs(25);
const POLL_INTERVAL: Duration = Duration::from_millis(150);

type ProxyResult<T> = Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    port: u16,
    // The previous autoStart key could be set by default, without opt-in.
    #[serde(default, rename = "startWithObhod")]
    auto_start: bool,
    default_domains: bool,
    secret: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preferences {
    port: u16,
    auto_start: bool,
    default_domains: bool,
    rotate_secret: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    revision: u32,
    phase: Phase,
    failure: Option<&'static str>,
    port: u16,
    auto_start: bool,
    default_domains: bool,
    version: Option<String>,
    connection_revision: u32,
}

#[derive(Serialize)]
pub(crate) struct Connection {
    server: String,
    port: u16,
    secret: String,
    link: String,
}

struct Process {
    child: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    id: u32,
    deadline: Instant,
    announced: bool,
}

struct Runtime {
    path: Option<PathBuf>,
    settings: Option<Settings>,
    phase: Phase,
    failure: Option<&'static str>,
    process: Option<Process>,
    restart: bool,
    closing: bool,
    revision: u32,
    version: Option<String>,
    connection_revision: u32,
}

impl Runtime {
    fn port(&self) -> u16 {
        self.settings.as_ref().map_or(DEFAULT_PORT, |s| s.port)
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            phase: self.phase,
            failure: self.failure,
            port: self.port(),
            auto_start: self.settings.as_ref().is_some_and(|s| s.auto_start),
            default_domains: self.settings.as_ref().is_none_or(|s| s.default_domains),
            version: self.version.clone(),
            connection_revision: self.connection_revision,
        }
    }

    fn broadcast(&mut self, app: &AppHandle, event: &'static str, detail: Option<String>) {
        crate::journal::record(
            app,
            "telegram",
            &format!("{} {}", event, detail.as_deref().unwrap_or("")),
        );
        self.revision += 1;
        let _ = app.emit("telegram-proxy:changed", self.snapshot());
    }

    fn fail(&mut self, app: &AppHandle, reason: &'static str) {
        self.phase = Phase::Failed;
        self.failure = Some(reason);
        self.broadcast(app, reason, None);
    }
}

#[derive(Clone)]
pub(crate) struct Proxy(Arc<Mutex<Runtime>>);

impl Proxy {
    pub(crate) fn load(path: Option<PathBuf>) -> Self {
        let (settings, failure) = match path
            .as_deref()
            .ok_or("settings_unavailable")
            .and_then(load_settings)
        {
            Ok(settings) => (Some(settings), None),
            Err(error) => (None, Some(error)),
        };
        Self(Arc::new(Mutex::new(Runtime {
            path,
            settings,
            phase: if failure.is_some() {
                Phase::Failed
            } else {
                Phase::Stopped
            },
            failure,
            process: None,
            restart: false,
            closing: false,
            revision: 0,
            version: None,
            connection_revision: 0,
        })))
    }

    pub(crate) fn start_on_launch(&self, app: &AppHandle) {
        if self
            .0
            .lock()
            .unwrap()
            .settings
            .as_ref()
            .is_some_and(|s| s.auto_start)
        {
            let _ = self.start(app);
        }
    }

    pub(crate) fn start(&self, app: &AppHandle) -> ProxyResult<Snapshot> {
        let mut state = self.0.lock().unwrap();
        self.start_locked(app, &mut state)?;
        Ok(state.snapshot())
    }

    fn start_locked(&self, app: &AppHandle, state: &mut Runtime) -> ProxyResult<()> {
        crate::updates::allow_start(app)?;
        if state.closing || state.phase == Phase::Stopping {
            return Err("proxy_busy");
        }
        if state.process.is_some() {
            return Ok(());
        }
        let settings = state.settings.as_ref().ok_or("settings_unavailable")?;
        let (mut process, stdout, stderr) = match spawn(settings) {
            Ok(value) => value,
            Err(error) => {
                state.fail(app, error);
                return Err(error);
            }
        };
        let id = state.revision + 1;
        process.id = id;
        state.process = Some(process);
        state.phase = Phase::Starting;
        state.failure = None;
        state.restart = false;
        state.broadcast(app, "starting", None);

        let (proxy, handle) = (self.clone(), app.clone());
        thread::spawn(move || proxy.read_output(&handle, id, stderr));
        let (proxy, handle) = (self.clone(), app.clone());
        thread::spawn(move || proxy.read_output(&handle, id, stdout));
        let (proxy, handle) = (self.clone(), app.clone());
        thread::spawn(move || proxy.monitor(&handle, id));
        Ok(())
    }

    fn stop(&self, app: &AppHandle, restart: bool) -> ProxyResult<Snapshot> {
        let mut state = self.0.lock().unwrap();
        if restart {
            crate::updates::allow_start(app)?;
        }
        if state.phase == Phase::Stopping {
            if restart {
                return Err("proxy_busy");
            }
            state.restart = false;
        } else if let Some(process) = &mut state.process {
            terminate(&mut process.child)?;
            state.restart = restart;
            state.phase = Phase::Stopping;
            state.broadcast(app, "stopping", None);
        } else if restart {
            self.start_locked(app, &mut state)?;
        }
        Ok(state.snapshot())
    }

    pub(crate) fn should_restore(&self) -> bool {
        let s = self.0.lock().unwrap();
        matches!(s.phase, Phase::Running | Phase::Starting) || s.restart
    }

    pub(crate) fn has_process(&self) -> bool {
        self.0.lock().unwrap().process.is_some()
    }
    pub(crate) fn shutdown(&self) {
        let mut state = self.0.lock().unwrap();
        state.closing = true;
        if let Some(mut process) = state.process.take() {
            let _ = process.child.kill();
        }
    }

    fn read_output(&self, app: &AppHandle, id: u32, output: impl Read) {
        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let lower = line.to_ascii_lowercase();
            let mut state = self.0.lock().unwrap();
            let endpoint = format!("{HOST}:{}", state.port());
            let Some(process) = state.process.as_mut().filter(|p| p.id == id) else {
                break;
            };
            if let Some((_, address)) = line.split_once("Listening on") {
                process.announced = address.trim() == endpoint;
            }
            if let Some(version) = line
                .trim()
                .strip_prefix("Flowseal v")
                .filter(|version| version.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            {
                state.version = Some(version.chars().take(32).collect());
                state.revision += 1;
                let _ = app.emit("telegram-proxy:changed", state.snapshot());
            }
            if lower.contains("secret") || lower.contains("tg://") || lower.contains("t.me/proxy") {
                continue;
            }
            let secret = &state.settings.as_ref().unwrap().secret;
            let text = line
                .trim()
                .replace(secret, "[redacted]")
                .replace(&secret.to_ascii_uppercase(), "[redacted]");
            if !text.is_empty() && !text.ends_with("====") {
                drop(state);
                crate::journal::record(
                    app,
                    "telegram",
                    &format!("output {}", text.chars().take(500).collect::<String>()),
                );
            }
        }
    }

    fn monitor(&self, app: &AppHandle, id: u32) {
        loop {
            thread::sleep(POLL_INTERVAL);
            let mut state = self.0.lock().unwrap();
            let address = SocketAddr::from((HOST, state.port()));
            let phase = state.phase;
            let Some(process) = state.process.as_mut().filter(|p| p.id == id) else {
                return;
            };
            match process.child.try_wait() {
                Ok(Some(exit)) => {
                    state.process.take();
                    let restart = std::mem::take(&mut state.restart);
                    if let Some(reason) = state.failure {
                        state.fail(app, reason);
                    } else if phase == Phase::Stopping {
                        state.phase = Phase::Stopped;
                        state.broadcast(app, "stopped", None);
                        if restart {
                            let _ = self.start_locked(app, &mut state);
                        }
                    } else {
                        state.phase = Phase::Failed;
                        state.failure = Some("process_exited");
                        state.broadcast(app, "process_exited", Some(exit.to_string()));
                    }
                    return;
                }
                Ok(None) => {}
                Err(_) => {
                    let _ = process.child.kill();
                    state.process.take();
                    state.fail(app, "process_unavailable");
                    return;
                }
            }
            if phase != Phase::Starting {
                continue;
            }
            if process.announced && TcpStream::connect_timeout(&address, POLL_INTERVAL).is_ok() {
                state.phase = Phase::Running;
                state.broadcast(app, "running", None);
            } else if Instant::now() >= process.deadline {
                if terminate(&mut process.child).is_err() {
                    state.process.take();
                    state.fail(app, "process_unavailable");
                    return;
                }
                state.phase = Phase::Stopping;
                state.failure = Some("startup_timeout");
            }
        }
    }
}

fn terminate(child: &mut Child) -> ProxyResult<()> {
    match child.try_wait() {
        Ok(Some(_)) => Ok(()),
        _ => child.kill().map_err(|_| "stop_failed"),
    }
}

fn new_secret() -> ProxyResult<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "secret_unavailable")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn load_settings(path: &Path) -> ProxyResult<Settings> {
    match fs::read(path) {
        Ok(bytes) => {
            let settings: Settings =
                serde_json::from_slice(&bytes).map_err(|_| "settings_invalid")?;
            let valid = settings.port > 0
                && settings.secret.len() == 32
                && settings.secret.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then_some(settings).ok_or("settings_invalid")
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let settings = Settings {
                port: DEFAULT_PORT,
                auto_start: false,
                default_domains: true,
                secret: new_secret()?,
            };
            save_settings(path, &settings)?;
            Ok(settings)
        }
        Err(_) => Err("settings_unavailable"),
    }
}

fn prepare_settings(path: &Path, settings: &Settings) -> ProxyResult<tempfile::NamedTempFile> {
    let bytes = serde_json::to_vec_pretty(settings).map_err(|_| "settings_save_failed")?;
    let parent = path.parent().ok_or("settings_save_failed")?;
    (|| -> io::Result<_> {
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        Ok(file)
    })()
    .map_err(|_| "settings_save_failed")
}

fn save_settings(path: &Path, settings: &Settings) -> ProxyResult<()> {
    prepare_settings(path, settings)?
        .persist(path)
        .map_err(|_| "settings_save_failed")?;
    Ok(())
}

fn spawn(
    settings: &Settings,
) -> ProxyResult<(
    Process,
    std::process::ChildStdout,
    std::process::ChildStderr,
)> {
    let reserved = TcpListener::bind((HOST, settings.port)).map_err(|error| {
        if error.kind() == io::ErrorKind::AddrInUse {
            "port_in_use"
        } else {
            "port_unavailable"
        }
    })?;
    let executable = std::env::current_exe().map_err(|_| "sidecar_missing")?;
    let executable = executable
        .parent()
        .ok_or("sidecar_missing")?
        .join(if cfg!(windows) {
            "tg-ws-proxy.exe"
        } else {
            "tg-ws-proxy"
        });
    if !executable.is_file() {
        return Err("sidecar_missing");
    }
    let mut command = Command::new(executable);
    command
        .args(["--host", "127.0.0.1", "--port", &settings.port.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("PYTHON")
        {
            command.env_remove(key);
        }
    }
    command
        .env("OBHOD_PROXY_SECRET", &settings.secret)
        .env("PYINSTALLER_RESET_ENVIRONMENT", "1")
        .env("PYTHONUTF8", "1");
    if !settings.default_domains {
        command.arg("--no-cfproxy");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    drop(reserved);
    let mut child = command.spawn().map_err(|_| "spawn_failed")?;
    #[cfg(windows)]
    let job = match process_job(&child) {
        Ok(job) => job,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("spawn_failed");
        }
    };
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    Ok((
        Process {
            child,
            #[cfg(windows)]
            _job: job,
            id: 0,
            deadline: Instant::now() + START_TIMEOUT,
            announced: false,
        },
        stdout,
        stderr,
    ))
}

#[cfg(windows)]
pub(crate) fn process_job(child: &Child) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;

    // Closing this handle kills the child even if the desktop app crashes.
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let configured = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    };
    if configured == 0
        || unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

#[tauri::command]
pub(crate) fn proxy_snapshot(proxy: State<'_, Proxy>) -> Snapshot {
    proxy.0.lock().unwrap().snapshot()
}

#[tauri::command]
pub(crate) async fn proxy_start(app: AppHandle, proxy: State<'_, Proxy>) -> ProxyResult<Snapshot> {
    let proxy = proxy.inner().clone();
    tauri::async_runtime::spawn_blocking(move || proxy.start(&app))
        .await
        .map_err(|_| "spawn_failed")?
}

#[tauri::command]
pub(crate) fn proxy_stop(app: AppHandle, proxy: State<'_, Proxy>) -> ProxyResult<Snapshot> {
    proxy.stop(&app, false)
}

#[tauri::command]
pub(crate) async fn proxy_restart(
    app: AppHandle,
    proxy: State<'_, Proxy>,
) -> ProxyResult<Snapshot> {
    let proxy = proxy.inner().clone();
    tauri::async_runtime::spawn_blocking(move || proxy.stop(&app, true))
        .await
        .map_err(|_| "spawn_failed")?
}

#[tauri::command]
pub(crate) async fn proxy_configure(
    app: AppHandle,
    proxy: State<'_, Proxy>,
    preferences: Preferences,
) -> ProxyResult<Snapshot> {
    let proxy = proxy.inner().clone();
    tauri::async_runtime::spawn_blocking(move || configure(&app, &proxy, preferences))
        .await
        .map_err(|_| "settings_save_failed")?
}

fn configure(app: &AppHandle, proxy: &Proxy, preferences: Preferences) -> ProxyResult<Snapshot> {
    if preferences.port == 0 {
        return Err("invalid_port");
    }
    let mut state = proxy.0.lock().unwrap();
    let current = state.settings.as_ref();
    if state.process.is_some()
        && current.is_some_and(|s| {
            preferences.rotate_secret
                || preferences.port != s.port
                || preferences.default_domains != s.default_domains
        })
    {
        return Err("stop_to_save");
    }
    let secret = match current {
        Some(settings) if !preferences.rotate_secret => settings.secret.clone(),
        _ => new_secret()?,
    };
    let settings = Settings {
        port: preferences.port,
        auto_start: preferences.auto_start,
        default_domains: preferences.default_domains,
        secret,
    };
    save_settings(
        state.path.as_deref().ok_or("settings_unavailable")?,
        &settings,
    )?;
    if current.is_none_or(|old| old.port != settings.port || old.secret != settings.secret) {
        state.connection_revision += 1;
    }
    state.settings = Some(settings);
    if state.process.is_none() {
        state.phase = Phase::Stopped;
        state.failure = None;
    }
    state.broadcast(app, "settings_saved", None);
    Ok(state.snapshot())
}

fn connection(state: &Runtime) -> ProxyResult<Connection> {
    let settings = state.settings.as_ref().ok_or("settings_unavailable")?;
    let port = settings.port;
    let secret = format!("dd{}", settings.secret);
    let link = format!("tg://proxy?server={HOST}&port={port}&secret={secret}");
    Ok(Connection {
        server: HOST.to_string(),
        port,
        secret,
        link,
    })
}

#[tauri::command]
pub(crate) async fn proxy_rotate_secret(
    app: AppHandle,
    proxy: State<'_, Proxy>,
) -> ProxyResult<Snapshot> {
    let proxy = proxy.inner().clone();
    tauri::async_runtime::spawn_blocking(move || rotate(app, proxy))
        .await
        .map_err(|_| "settings_save_failed")?
}

fn rotate(app: AppHandle, proxy: Proxy) -> ProxyResult<Snapshot> {
    let mut state = proxy.0.lock().unwrap();
    if state.phase == Phase::Stopping || state.phase == Phase::Starting {
        return Err("proxy_busy");
    }
    let mut settings = state
        .settings
        .as_ref()
        .ok_or("settings_unavailable")?
        .clone();
    settings.secret = new_secret()?;
    let path = state.path.clone().ok_or("settings_unavailable")?;
    let prepared = prepare_settings(&path, &settings)?;
    let restart = state.process.is_some();
    if let Some(process) = &mut state.process {
        crate::updates::allow_start(&app)?;
        terminate(&mut process.child)?;
        process.child.wait().map_err(|_| "stop_failed")?;
        state.process.take();
        state.phase = Phase::Stopped;
        state.failure = None;
        state.broadcast(&app, "stopped", None);
    }
    if prepared.persist(&path).is_err() {
        if restart {
            let _ = proxy.start_locked(&app, &mut state);
        }
        return Err("settings_save_failed");
    }
    state.connection_revision += 1;
    state.settings = Some(settings);
    state.broadcast(&app, "secret_rotated", None);
    if restart {
        if let Err(reason) = proxy.start_locked(&app, &mut state) {
            if state.phase != Phase::Failed {
                state.fail(&app, reason);
            }
        }
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub(crate) fn proxy_connection(proxy: State<'_, Proxy>) -> ProxyResult<Connection> {
    connection(&proxy.0.lock().unwrap())
}

#[tauri::command]
pub(crate) fn proxy_open_telegram(app: AppHandle, proxy: State<'_, Proxy>) -> ProxyResult<()> {
    let link = connection(&proxy.0.lock().unwrap())?.link;
    app.opener()
        .open_url(link, None::<&str>)
        .map_err(|_| "telegram_open_failed")
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_settings_leave_current_key_intact_until_commit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("telegram-proxy.json");
        let current = load_settings(&path).unwrap();
        let mut next = current.clone();
        next.secret = new_secret().unwrap();
        let staged = prepare_settings(&path, &next).unwrap();
        assert_eq!(load_settings(&path).unwrap().secret, current.secret);
        drop(staged);
        assert_eq!(load_settings(&path).unwrap().secret, current.secret);
        prepare_settings(&path, &next)
            .unwrap()
            .persist(&path)
            .unwrap();
        assert_eq!(load_settings(&path).unwrap().secret, next.secret);
    }
}
