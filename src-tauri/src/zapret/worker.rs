use super::build::{profile, supported, Package, Result, LIMIT};
use super::driver;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    os::windows::{
        ffi::OsStringExt,
        io::{FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS},
    System::{Com::CoTaskMemFree, Threading::CreateMutexW},
    UI::{
        Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, ShellExecuteW},
        WindowsAndMessaging::SW_HIDE,
    },
};

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub package: Package,
    pub strategy: String,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}
pub const UNLOAD_DRIVER: u8 = b'U';
pub const CANCEL_START: u8 = b'C';

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn elevate(port: u16, nonce: &str) -> Result<()> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide("runas").as_ptr(),
            wide(exe.to_str().ok_or("Invalid executable path")?).as_ptr(),
            wide(&format!("--zapret-worker {port} {nonce}")).as_ptr(),
            std::ptr::null(),
            SW_HIDE,
        )
    };
    if result as usize <= 32 {
        Err(format!("Windows UAC: {}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

pub(crate) fn protected_root() -> Result<PathBuf> {
    let mut ptr = std::ptr::null_mut();
    if unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut ptr) }
        < 0
    {
        return Err("Cannot locate Program Files".into());
    }
    let path = unsafe {
        let mut len = 0;
        while *ptr.add(len) != 0 {
            len += 1
        }
        let s = OsString::from_wide(std::slice::from_raw_parts(ptr, len));
        CoTaskMemFree(ptr.cast());
        PathBuf::from(s)
    };
    Ok(path)
}
fn known(name: &str) -> &str {
    match name {
        "winws.exe" => "affb4f69d2ea302a7abccd5325d81826e140ddae014f1e070bc4a6c0dd555188",
        "cygwin1.dll" => "103104a52e5293ce418944725df19e2bf81ad9269b9a120d71d39028e821499b",
        "windivert.dll" => "c1e060ee19444a259b2162f8af0f3fe8c4428a1c6f694dce20de194ac8d7d9a2",
        "windivert64.sys" => "8da085332782708d8767bcace5327a6ec7283c17cfb85e40b03cd2323a90ddc2",
        _ => "",
    }
}
fn game_ranges(p: &Package) -> Result<(String, String)> {
    let config = p.text("utils/game_filter.enabled").unwrap_or_default();
    let (mut mode, mut tcp, mut udp) = ("disabled", "1024-65535", "1024-65535");
    for line in config.lines().map(str::trim) {
        match line.split_once('=') {
            Some(("mode", v)) => mode = v,
            Some(("tcp", v)) => tcp = v,
            Some(("udp", v)) => udp = v,
            None => mode = line,
            _ => {}
        }
    }
    for r in [tcp, udp] {
        if !super::filters::valid_ports(r) {
            return Err("Invalid game filter port".into());
        }
    }
    Ok((
        if matches!(mode, "tcp" | "all") {
            tcp
        } else {
            "12"
        }
        .into(),
        if matches!(mode, "udp" | "all") {
            udp
        } else {
            "12"
        }
        .into(),
    ))
}
pub(super) fn validate_profile(p: &Package, strategy: &str) -> Result<()> {
    if !strategy.ends_with(".bat") || strategy == "service.bat" {
        return Err("diagnostic_bad_input".into());
    }
    let (exe, _) = arguments(p, strategy, Path::new(""))?;
    if !p
        .files
        .contains_key(&exe.to_string_lossy().replace('\\', "/"))
    {
        return Err("Missing winws executable".into());
    }
    Ok(())
}
fn arguments(p: &Package, strategy: &str, root: &Path) -> Result<(PathBuf, Vec<String>)> {
    let script = p.text(strategy)?;
    let (exe, args) = profile(&script)?;
    let (tcp, udp) = game_ranges(p)?;
    let mut out = Vec::new();
    for arg in args {
        if arg == "--new" {
            out.push(arg);
            continue;
        }
        let (k, v) = arg
            .split_once('=')
            .ok_or_else(|| format!("Unsupported option {arg}"))?;
        let v = v
            .replace("%GameFilterTCP%", &tcp)
            .replace("%GameFilterUDP%", &udp)
            .replace("%GameFilter%", &tcp)
            .replace("^!", "!");
        let path = if let Some(n) = v.strip_prefix("%BIN%") {
            Some(("bin", n, ".bin"))
        } else {
            v.strip_prefix("%LISTS%").map(|n| ("lists", n, ".txt"))
        };
        let value = if let Some((dir, n, ext)) = path {
            let key = format!("{dir}/{}", n.to_ascii_lowercase());
            let list_option = matches!(
                k,
                "--hostlist" | "--hostlist-exclude" | "--ipset" | "--ipset-exclude"
            );
            let data_option = matches!(
                k,
                "--dpi-desync-fake-quic"
                    | "--dpi-desync-fake-tls"
                    | "--dpi-desync-fake-http"
                    | "--dpi-desync-fake-unknown"
                    | "--dpi-desync-fake-unknown-udp"
                    | "--dpi-desync-fake-stun"
                    | "--dpi-desync-fake-discord"
                    | "--dpi-desync-split-seqovl-pattern"
                    | "--dpi-desync-fakedsplit-pattern"
            );
            if !((dir == "lists" && list_option) || (dir == "bin" && data_option))
                || !supported(&key)
                || !key.ends_with(ext)
                || !p.files.contains_key(&key)
            {
                return Err(format!("Unsupported or missing file: {key}"));
            }
            root.join(key).to_string_lossy().into_owned()
        } else {
            if !matches!(
                k,
                "--wf-tcp"
                    | "--wf-udp"
                    | "--filter-l3"
                    | "--filter-l7"
                    | "--filter-tcp"
                    | "--filter-udp"
                    | "--hostlist-domains"
                    | "--hostlist-exclude-domains"
                    | "--ip-id"
                    | "--dpi-desync"
                    | "--dpi-desync-any-protocol"
                    | "--dpi-desync-badseq-increment"
                    | "--dpi-desync-cutoff"
                    | "--dpi-desync-fake-tls-mod"
                    | "--dpi-desync-fooling"
                    | "--dpi-desync-hostfakesplit-mod"
                    | "--dpi-desync-repeats"
                    | "--dpi-desync-split-pos"
                    | "--dpi-desync-split-seqovl"
                    | "--dpi-desync-fake-tls"
                    | "--dpi-desync-fake-unknown"
                    | "--dpi-desync-fakedsplit-pattern"
            ) || !v
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-,.+=!".contains(&b))
                || v.contains("..")
            {
                return Err(format!("Unsupported strategy option: {arg}"));
            }
            if matches!(
                k,
                "--dpi-desync-fake-tls"
                    | "--dpi-desync-fake-unknown"
                    | "--dpi-desync-fakedsplit-pattern"
            ) && v != "!"
                && !v
                    .strip_prefix("0x")
                    .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err("Unsupported payload".into());
            }
            v
        };
        out.push(format!("{k}={value}"));
    }
    Ok((root.join("bin").join(exe), out))
}
fn private_directory(path: &Path) -> Result<()> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SetFileSecurityW,
            DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        },
    };
    let mut descriptor = std::ptr::null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide("O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)").as_ptr(),
            1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let ok = SetFileSecurityW(
            wide(path.to_str().ok_or("Invalid path")?).as_ptr(),
            DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION
                | windows_sys::Win32::Security::OWNER_SECURITY_INFORMATION,
            descriptor,
        );
        let error = std::io::Error::last_os_error();
        LocalFree(descriptor);
        if ok == 0 {
            return Err(error.to_string());
        }
    }
    Ok(())
}
fn system_root() -> Result<PathBuf> {
    let mut buf = [0u16; 32768];
    let n = unsafe {
        windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW(
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } as usize;
    if n == 0 || n >= buf.len() {
        return Err("Cannot locate Windows directory".into());
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..n])))
}
fn worker_lock(name: &str) -> Result<OwnedHandle> {
    // The global object's lifetime covers driver inspection through final cleanup.
    let name = wide(name);
    let raw = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    let error = unsafe { GetLastError() };
    let busy = "zapret is already running";
    if raw.is_null() {
        return Err(if error == ERROR_ACCESS_DENIED {
            busy.into()
        } else {
            format!(
                "Cannot lock zapret: {}",
                std::io::Error::from_raw_os_error(error as i32)
            )
        });
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    if error == ERROR_ALREADY_EXISTS {
        return Err(busy.into());
    }
    Ok(handle)
}

fn prepare_package(mut request: Request, automatic: bool) -> Request {
    if automatic {
        // Only user lists and validated game ranges may override installed resources.
        let mut bundled = startup_bundle();
        for file in super::build::USERS {
            let key = format!("lists/{file}");
            if let Some(value) = request.package.files.remove(&key) {
                bundled.files.insert(key, value);
            }
        }
        let key = "utils/game_filter.enabled";
        if let Some(value) = request.package.files.remove(key) {
            bundled.files.insert(key.into(), value);
        }
        request.package = bundled;
        request.diagnostics.clear();
    }
    for file in super::build::USERS {
        request
            .package
            .files
            .entry(format!("lists/{file}"))
            .or_default();
    }
    request
}

fn run(request: Request, stream: &TcpStream, automatic: bool) -> Result<()> {
    let _lock = worker_lock(r"Global\Obhod.Zapret.Worker")?;
    let request = prepare_package(request, automatic);
    let program_files = protected_root()?;
    let runtime_root =
        crate::startup_task::protected_dir().unwrap_or_else(|_| program_files.clone());
    if let Some(path) = driver::registered_image()? {
        if driver::is_staged_image(&path, &runtime_root)
            || driver::is_staged_image(&path, &program_files)
        {
            driver::unload_conflict(&path).map_err(|error| {
                format!(
                    "Could not release Obhod WinDivert ({}): {error}",
                    driver::display_path(&path)
                )
            })?;
        } else if automatic || !request.diagnostics.is_empty() {
            return Err(format!("WinDivert already registered: {path}"));
        } else if !resolve_driver_conflict(stream, &path)? {
            return Ok(());
        }
    }
    let package = request.package;
    let temp = tempfile::Builder::new()
        .prefix(driver::STAGED_PREFIX)
        .rand_bytes(driver::STAGED_RANDOM_LEN)
        .tempdir_in(runtime_root)
        .map_err(|e| e.to_string())?;
    let result = run_staged(
        package,
        &request.strategy,
        &request.diagnostics,
        stream,
        temp.path(),
    );
    let cleanup = driver::release(temp.path());
    let path = temp.keep();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let removed = loop {
        match fs::remove_dir_all(&path) {
            Ok(()) => break Ok(()),
            Err(_) if std::time::Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(100))
            }
            Err(e) => break Err(format!("Cleanup {}: {e}", path.display())),
        }
    };
    result.and(cleanup).and(removed)
}

fn startup_bundle() -> Package {
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    const FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/zapret_startup_bundle.rs"));
    Package {
        files: FILES
            .iter()
            .map(|(key, bytes)| ((*key).to_owned(), STANDARD.encode(bytes)))
            .collect(),
    }
}
fn run_staged(
    package: Package,
    strategy: &str,
    diagnostics: &[String],
    stream: &TcpStream,
    root: &Path,
) -> Result<()> {
    private_directory(root)?;
    for dir in ["lists", "bin"] {
        fs::create_dir(root.join(dir)).map_err(|e| e.to_string())?;
    }
    for key in package.files.keys() {
        if !supported(key) {
            return Err("Unexpected package path".into());
        }
        if !key.starts_with("bin/") && !key.starts_with("lists/") {
            continue;
        }
        let bytes = package.bytes(key)?;
        if key.ends_with(".dll") || key.ends_with(".sys") || key.ends_with(".exe") {
            let hash = format!("{:x}", Sha256::digest(&bytes));
            if known(&key[4..]) != hash {
                return Err(format!("Unexpected bundled executable: {key}"));
            }
        }
        fs::write(root.join(key), bytes).map_err(|e| e.to_string())?;
    }
    if diagnostics.is_empty() {
        return run_profile(&package, strategy, stream, root, false).map(|_| ());
    }
    for (index, strategy) in diagnostics.iter().enumerate() {
        if index >= 64 {
            return Err("Too many diagnostic profiles".into());
        }
        if let Some(path) = driver::registered_image()? {
            return Err(format!("WinDivert already registered: {path}"));
        }
        let result = run_profile(&package, strategy, stream, root, true);
        driver::release(root)?;
        match result {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(error) => {
                if !error.starts_with("profile: ") {
                    return Err(error);
                }
                let mut stream = stream;
                let data = serde_json::to_string(&(strategy, error)).map_err(|e| e.to_string())?;
                writeln!(stream, "PROBE_ERROR {data}").map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

fn resolve_driver_conflict(mut stream: &TcpStream, path: &str) -> Result<bool> {
    let data = serde_json::to_string(driver::display_path(path)).map_err(|e| e.to_string())?;
    stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    writeln!(stream, "DRIVER_CONFLICT {data}").map_err(|e| e.to_string())?;
    if !driver_unload_confirmed(stream)? {
        return Ok(false);
    }
    driver::unload_conflict(path).map_err(|e| format!("WinDivert unload failed: {e}"))?;
    Ok(true)
}

fn driver_unload_confirmed(mut reader: impl Read) -> Result<bool> {
    let mut decision = [0];
    match (
        reader.read(&mut decision).map_err(|e| e.to_string())?,
        decision[0],
    ) {
        (0, _) | (1, CANCEL_START) => Ok(false),
        (1, UNLOAD_DRIVER) => Ok(true),
        _ => Err("Invalid WinDivert conflict response".into()),
    }
}

fn run_profile(
    package: &Package,
    strategy: &str,
    stream: &TcpStream,
    root: &Path,
    diagnostic: bool,
) -> Result<bool> {
    let (exe, args) = arguments(package, strategy, root).map_err(|e| format!("profile: {e}"))?;
    let system = system_root()?;
    let mut child = Command::new(exe)
        .env_clear()
        .env("SystemRoot", &system)
        .env("WINDIR", &system)
        .env("PATH", system.join("System32"))
        .env("TEMP", root)
        .env("TMP", root)
        .args(args)
        .current_dir(root.join("bin"))
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let _job = crate::telegram_proxy::process_job(&child).map_err(|e| {
        let _ = child.kill();
        e.to_string()
    })?;
    let writer = Arc::new(Mutex::new(stream.try_clone().map_err(|e| e.to_string())?));
    fn output(r: impl Read + Send + 'static, w: Arc<Mutex<TcpStream>>) {
        thread::spawn(move || {
            for line in BufReader::new(r).lines().map_while(std::result::Result::ok) {
                let msg = line.chars().take(1000).collect::<String>();
                if writeln!(w.lock().unwrap(), "LOG {msg}").is_err() {
                    break;
                }
            }
        });
    }
    output(child.stdout.take().unwrap(), writer.clone());
    output(child.stderr.take().unwrap(), writer.clone());
    stream
        .set_read_timeout(Some(Duration::from_millis(200)))
        .map_err(|e| e.to_string())?;
    let mut conn = stream;
    let mut b = [0];
    let mut ready = false;
    let started = std::time::Instant::now();
    let next = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!(
                "{}winws exited: {s}",
                if diagnostic && !ready {
                    "profile: "
                } else {
                    ""
                }
            ));
        }
        if !ready && started.elapsed() > Duration::from_secs(1) {
            if diagnostic {
                let key = serde_json::to_string(strategy).map_err(|e| e.to_string())?;
                writeln!(writer.lock().unwrap(), "PROBE {key}").map_err(|e| e.to_string())?;
            } else {
                writeln!(writer.lock().unwrap(), "RUNNING").map_err(|e| e.to_string())?;
            }
            ready = true
        }
        match conn.read(&mut b) {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            result => break matches!(result, Ok(1)) && b[0] == 1,
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    Ok(next)
}
pub fn entry() -> bool {
    let mut args = std::env::args().skip(1);
    let automatic = match args.next().as_deref() {
        Some(crate::startup_task::WORKER_ARG) => {
            if !crate::startup_task::is_protected_worker() {
                return true;
            }
            true
        }
        Some("--zapret-worker") => false,
        _ => return false,
    };
    let endpoint = if automatic {
        args.next().and_then(|arg| {
            let (port, nonce) = arg.split_once(',')?;
            Some((port.parse::<u16>().ok()?, nonce.to_owned()))
        })
    } else {
        args.next()
            .and_then(|port| Some((port.parse::<u16>().ok()?, args.next()?)))
    };
    if let Some((port, nonce)) = endpoint.filter(|_| args.next().is_none()) {
        if uuid::Uuid::parse_str(&nonce).is_ok() {
            if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
                let result = (|| -> Result<()> {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(30)))
                        .map_err(|e| e.to_string())?;
                    writeln!(stream, "{nonce}").map_err(|e| e.to_string())?;
                    let mut size = [0; 4];
                    stream.read_exact(&mut size).map_err(|e| e.to_string())?;
                    let size = u32::from_le_bytes(size) as usize;
                    if size > LIMIT * 2 {
                        return Err("Build exceeds transfer limit".into());
                    }
                    let mut bytes = vec![0; size];
                    stream.read_exact(&mut bytes).map_err(|e| e.to_string())?;
                    run(
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
                        &stream,
                        automatic,
                    )
                })();
                match result {
                    Err(e) => {
                        let _ = writeln!(stream, "ERROR {e}");
                    }
                    Ok(()) => {
                        let _ = writeln!(stream, "DONE");
                    }
                }
            }
        }
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_unload_requires_explicit_confirmation() {
        assert!(driver_unload_confirmed(&[UNLOAD_DRIVER][..]).unwrap());
        assert!(!driver_unload_confirmed(&[CANCEL_START][..]).unwrap());
        assert!(!driver_unload_confirmed(&[][..]).unwrap());
        assert!(driver_unload_confirmed(&[1][..]).is_err());
    }

    #[test]
    fn check_packaged_executables() {
        let bin = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources/zapret")
            .join(super::super::build::BUNDLED)
            .join("bin");
        for name in [
            "winws.exe",
            "WinDivert.dll",
            "cygwin1.dll",
            "WinDivert64.sys",
        ] {
            assert_eq!(
                format!("{:x}", Sha256::digest(fs::read(bin.join(name)).unwrap())),
                known(&name.to_lowercase())
            );
        }
    }
    #[test]
    fn translate_every_bundled_strategy() {
        let mut p = Package::from_folder(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources/zapret")
                .join(super::super::build::BUNDLED),
        )
        .unwrap();
        for f in super::super::build::USERS {
            p.files.entry(format!("lists/{f}")).or_default();
        }
        for k in p
            .files
            .keys()
            .filter(|s| s.ends_with(".bat") && *s != "service.bat")
        {
            validate_profile(&p, k).unwrap();
            arguments(&p, k, Path::new("C:/QA path")).unwrap_or_else(|e| panic!("{k}: {e}"));
        }
    }

    #[test]
    fn worker_lock_excludes_a_second_worker_until_drop() {
        let name = format!(r"Global\Obhod.Test.{}", uuid::Uuid::new_v4());
        let first = worker_lock(&name).unwrap();
        assert_eq!(worker_lock(&name).unwrap_err(), "zapret is already running");
        drop(first);
        assert!(worker_lock(&name).is_ok());
    }

    #[test]
    fn ipset_distinguishes_missing_and_empty_in_both_launch_modes() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let key = "lists/ipset-all.txt";
        let original = startup_bundle().files[key].clone();
        assert!(!original.is_empty());
        for automatic in [false, true] {
            for empty in [false, true] {
                let mut package = if automatic {
                    Package::default()
                } else {
                    startup_bundle()
                };
                let mut choice = super::super::Choice::default();
                if empty {
                    choice.lists.insert("ipset-all.txt".into(), String::new());
                }
                super::super::apply_lists(&mut package, &choice);
                package.files.insert(
                    "utils/game_filter.enabled".into(),
                    STANDARD.encode("mode=udp\ntcp=42\nudp=53,500-502"),
                );
                let request = prepare_package(
                    Request {
                        package,
                        strategy: String::new(),
                        diagnostics: vec![],
                    },
                    automatic,
                );
                assert_eq!(
                    game_ranges(&request.package).unwrap(),
                    ("12".into(), "53,500-502".into())
                );
                assert_eq!(
                    request.package.files[key],
                    if empty { "" } else { &original }
                );
            }
        }
    }

    #[test]
    fn startup_bundle_matches_installed_profiles_and_binaries() {
        let installed = Package::from_folder(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources/zapret")
                .join(super::super::build::BUNDLED),
        )
        .unwrap();
        let startup = startup_bundle();
        assert!(installed.files.keys().eq(startup.files.keys()));
        for (path, value) in installed.files {
            assert!(startup.files.get(&path) == Some(&value), "{path}");
        }
    }
}
