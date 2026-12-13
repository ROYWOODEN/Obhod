use super::build::Result;
use std::{
    io,
    path::{Path, PathBuf},
    ptr, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_NO_MORE_FILES, ERROR_SERVICE_DOES_NOT_EXIST,
        ERROR_SERVICE_MARKED_FOR_DELETE, ERROR_SERVICE_NOT_ACTIVE, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Services::*,
        Threading::{
            OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        },
    },
};

pub const STAGED_PREFIX: &str = "Obhod-run-";
pub const STAGED_RANDOM_LEN: usize = 6;

struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}
struct KernelHandle(HANDLE);
impl Drop for KernelHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn open(name: &str, access: u32) -> Result<Option<Handle>> {
    unsafe {
        let scm = Handle(OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT));
        if scm.0.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        let service = OpenServiceW(scm.0, wide(name).as_ptr(), access);
        if !service.is_null() {
            return Ok(Some(Handle(service)));
        }
        if GetLastError() == ERROR_SERVICE_DOES_NOT_EXIST {
            return Ok(None);
        }
        Err(format!("{name} service: {}", io::Error::last_os_error()))
    }
}
fn service_config(service: &Handle) -> Result<(u32, String)> {
    unsafe {
        let mut bytes = 0;
        QueryServiceConfigW(service.0, ptr::null_mut(), 0, &mut bytes);
        if bytes == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        let mut buffer = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        if QueryServiceConfigW(service.0, config, bytes, &mut bytes) == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        let path = (*config).lpBinaryPathName;
        let mut n = 0;
        while *path.add(n) != 0 {
            n += 1
        }
        Ok((
            (*config).dwServiceType,
            String::from_utf16_lossy(std::slice::from_raw_parts(path, n)),
        ))
    }
}
fn image(service: &Handle) -> Result<String> {
    let (kind, path) = service_config(service)?;
    if kind != SERVICE_KERNEL_DRIVER {
        return Err("The WinDivert service is not a kernel driver".into());
    }
    Ok(path)
}

pub fn display_path(path: &str) -> &str {
    let path = path.trim_matches('"');
    let unprefixed = path
        .strip_prefix(r"\??\")
        .or_else(|| path.strip_prefix(r"\\?\"))
        .unwrap_or(path);
    if matches!(unprefixed.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic()) {
        unprefixed
    } else {
        path
    }
}

fn normalized(path: &str) -> String {
    display_path(path).replace('/', r"\").to_lowercase()
}

pub fn is_staged_image(path: &str, root: &Path) -> bool {
    let path = normalized(path);
    let root = normalized(&root.to_string_lossy());
    let Ok(relative) = Path::new(&path).strip_prefix(&root) else {
        return false;
    };
    let mut parts = relative.components();
    let Some(std::path::Component::Normal(directory)) = parts.next() else {
        return false;
    };
    let prefix = STAGED_PREFIX.to_ascii_lowercase();
    let valid_directory = directory
        .to_str()
        .and_then(|name| name.strip_prefix(&prefix))
        .is_some_and(|suffix| {
            suffix.len() == STAGED_RANDOM_LEN
                && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
    valid_directory && parts.as_path() == Path::new(r"bin\windivert64.sys")
}

pub fn registered_image() -> Result<Option<String>> {
    let Some(service) = open("WinDivert", SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)? else {
        return Ok(None);
    };
    // Refresh SCM's state after a pending driver unload before treating the path as occupied.
    let mut state = SERVICE_STATUS::default();
    if unsafe { QueryServiceStatus(service.0, &mut state) } == 0 {
        return Err(format!("WinDivert status: {}", io::Error::last_os_error()));
    }
    image(&service).map(Some)
}

fn open_for_stop() -> Result<Option<Handle>> {
    open(
        "WinDivert",
        SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS | SERVICE_STOP | 0x10000,
    )
}

pub fn unload_conflict(expected: &str) -> Result<()> {
    let Some(service) = open_for_stop()? else {
        return Ok(());
    };
    let path =
        image(&service).map_err(|error| format!("Could not read the WinDivert path: {error}"))?;
    if normalized(&path) != normalized(expected) {
        return Err("The registered WinDivert driver changed during confirmation".into());
    }
    let mut zapret_stop_error = None;
    if let Some(winws) = expected_winws(&path) {
        // A copy launched from a BAT has no SCM service to stop.
        zapret_stop_error = stop_matching_zapret(&winws).err();
        stop_matching_processes(&winws)?;
    }
    stop_and_delete(&service).map_err(|error| match zapret_stop_error {
        Some(service_error) => format!("{service_error}; {error}"),
        None => error,
    })?;
    drop(service);
    wait_for_removal(&path)
}

fn wait_for_removal(expected: &str) -> Result<()> {
    let expected = normalized(expected);
    let deadline = Instant::now() + Duration::from_secs(3);
    while let Some(registered) = registered_image()? {
        if normalized(&registered) != expected {
            return Err(format!(
                "Another WinDivert driver was registered: {registered}"
            ));
        }
        if Instant::now() >= deadline {
            return Err("WinDivert is still registered".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn expected_winws(driver: &str) -> Option<PathBuf> {
    let driver = normalized(driver);
    let driver = Path::new(&driver);
    if !driver.is_absolute()
        || !matches!(
            driver.file_name().and_then(|name| name.to_str()),
            Some("windivert64.sys" | "windivert32.sys")
        )
    {
        return None;
    }
    driver.parent().map(|directory| directory.join("winws.exe"))
}

fn stop_matching_zapret(expected: &Path) -> Result<()> {
    let Some(service) = open("zapret", SERVICE_QUERY_STATUS | SERVICE_STOP)? else {
        return Ok(());
    };
    let mut state = SERVICE_STATUS_PROCESS::default();
    let mut needed = 0;
    let ok = unsafe {
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            (&mut state as *mut SERVICE_STATUS_PROCESS).cast(),
            size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return Err(format!(
            "Could not query the zapret service: {}",
            io::Error::last_os_error()
        ));
    }
    if state.dwServiceType != SERVICE_WIN32_OWN_PROCESS || state.dwCurrentState != SERVICE_RUNNING {
        return Ok(());
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, state.dwProcessId) };
    if !process.is_null() && matches_process_image(&KernelHandle(process), expected) {
        stop_service(&service)
            .map_err(|error| format!("Could not stop the zapret service: {error}"))?;
    }
    Ok(())
}

fn stop_matching_processes(expected: &Path) -> Result<()> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(format!(
            "Could not list winws processes: {}",
            io::Error::last_os_error()
        ));
    }
    let snapshot = KernelHandle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while found != 0 {
        let name = String::from_utf16_lossy(&entry.szExeFile);
        if name
            .trim_end_matches('\0')
            .eq_ignore_ascii_case("winws.exe")
        {
            stop_matching_process(entry.th32ProcessID, expected)?;
        }
        found = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    let error = unsafe { GetLastError() };
    if error != ERROR_NO_MORE_FILES {
        return Err(format!(
            "Could not list winws processes: {}",
            io::Error::from_raw_os_error(error as i32)
        ));
    }
    Ok(())
}

fn stop_matching_process(pid: u32, expected: &Path) -> Result<()> {
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if process.is_null() {
        return Ok(());
    }
    let process = KernelHandle(process);
    if !matches_process_image(&process, expected) {
        return Ok(());
    }
    // Keep using the verified handle so PID reuse cannot target another process.
    if unsafe { TerminateProcess(process.0, 1) } == 0 {
        let error = io::Error::last_os_error();
        if unsafe { WaitForSingleObject(process.0, 0) } != WAIT_OBJECT_0 {
            return Err(format!("Could not close winws (PID {pid}): {error}"));
        }
    }
    match unsafe { WaitForSingleObject(process.0, 5000) } {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => Err(format!("winws (PID {pid}) did not exit")),
        _ => Err(format!(
            "Could not wait for winws (PID {pid}): {}",
            io::Error::last_os_error()
        )),
    }
}

fn matches_process_image(process: &KernelHandle, expected: &Path) -> bool {
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    (unsafe { QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut size) }) != 0
        && matches_executable(
            &String::from_utf16_lossy(&buffer[..size as usize]),
            expected,
        )
}

fn matches_executable(path: &str, expected: &Path) -> bool {
    Path::new(&normalized(path)) == expected
}

pub fn release(root: &Path) -> Result<()> {
    let Some(service) = open_for_stop()? else {
        return Ok(());
    };
    let path = image(&service)?;
    if normalized(&path) != normalized(&root.join("bin/windivert64.sys").to_string_lossy()) {
        return Err(format!("Another WinDivert driver was registered: {path}"));
    }
    stop_and_delete(&service)?;
    drop(service);
    wait_for_removal(&path)
}

fn stop_and_delete(service: &Handle) -> Result<()> {
    stop_service(service).map_err(|error| format!("Could not stop WinDivert: {error}"))?;
    unsafe {
        if DeleteService(service.0) == 0 && GetLastError() != ERROR_SERVICE_MARKED_FOR_DELETE {
            return Err(format!(
                "Could not remove the WinDivert registration: {}",
                io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

fn stop_service(service: &Handle) -> Result<()> {
    unsafe {
        let mut state = SERVICE_STATUS::default();
        if QueryServiceStatus(service.0, &mut state) == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        if !matches!(state.dwCurrentState, SERVICE_STOPPED | SERVICE_STOP_PENDING)
            && ControlService(service.0, SERVICE_CONTROL_STOP, &mut state) == 0
        {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_SERVICE_NOT_ACTIVE as i32)
                && (QueryServiceStatus(service.0, &mut state) == 0
                    || !matches!(state.dwCurrentState, SERVICE_STOPPED | SERVICE_STOP_PENDING))
            {
                return Err(error.to_string());
            }
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if QueryServiceStatus(service.0, &mut state) == 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            if state.dwCurrentState == SERVICE_STOPPED {
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "Service did not stop (state {})",
                    state.dwCurrentState
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_local_driver_path_without_native_prefix() {
        assert_eq!(
            display_path(r"\??\C:\Zapret\WinDivert64.sys"),
            r"C:\Zapret\WinDivert64.sys"
        );
        assert_eq!(
            display_path(r"\\?\D:\ZAPRET\WinDivert64.sys"),
            r"D:\ZAPRET\WinDivert64.sys"
        );
        assert_eq!(
            display_path(r"\SystemRoot\WinDivert64.sys"),
            r"\SystemRoot\WinDivert64.sys"
        );
    }

    #[test]
    fn only_matches_winws_from_the_driver_directory() {
        let winws = expected_winws(r"\??\C:\My Zapret\bin\WinDivert64.sys").unwrap();
        assert!(matches_executable(r"c:\MY ZAPRET\bin\winws.exe", &winws));
        assert!(matches_executable(
            r"C:\Zapret\bin\winws.exe",
            &expected_winws(r"C:\Zapret\bin\WinDivert64.sys").unwrap()
        ));
        assert!(!matches_executable(
            r"C:\Other Zapret\bin\winws.exe",
            &winws
        ));
        assert!(!matches_executable(r"C:\My Zapret\bin\other.exe", &winws));
        assert!(!matches_executable("winws.exe", &winws));
        assert!(expected_winws(r"C:\My Zapret\bin\other.sys").is_none());
    }

    #[test]
    fn recognizes_only_staged_obhod_driver_paths() {
        let installed = Path::new(r"C:\Program Files\Obhod Startup");
        let program_files = Path::new(r"C:\Program Files");
        assert!(is_staged_image(
            r"\??\C:\PROGRAM FILES\Obhod Startup\Obhod-run-4XyRqB\bin\WinDivert64.sys",
            installed
        ));
        assert!(is_staged_image(
            r"\\?\C:\Program Files\Obhod-run-aB12Cd\bin\WinDivert64.sys",
            program_files
        ));
        for path in [
            r"C:\Program Files\Other App\Obhod-run-4XyRqB\bin\WinDivert64.sys",
            r"C:\Program Files\Obhod Startup Backup\Obhod-run-4XyRqB\bin\WinDivert64.sys",
            r"C:\Program Files\Obhod Startup\Obhod-run-old\bin\WinDivert64.sys",
            r"C:\Program Files\Obhod Startup\Obhod-run-4XyRqB\..\bin\WinDivert64.sys",
            r"C:\Program Files\Obhod Startup\Obhod-run-4XyRqB\bin\Another.sys",
        ] {
            assert!(!is_staged_image(path, installed), "{path}");
            assert!(!is_staged_image(path, program_files), "{path}");
        }
    }
}
