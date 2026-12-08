use crate::zapret::{build::Result, worker};
use serde::Serialize;
use std::{
    ffi::OsStr,
    mem::{size_of, MaybeUninit},
    os::windows::{ffi::OsStrExt, io::FromRawHandle},
    path::{Path, PathBuf},
};
use windows::Win32::{
    Foundation::VARIANT_FALSE,
    System::{
        Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        TaskScheduler::*,
        Variant::VARIANT,
    },
};
use windows_core::{Interface, BSTR};
use windows_sys::Win32::{
    Foundation::{LocalFree, WAIT_OBJECT_0},
    Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenUser, TOKEN_USER},
    System::{
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
    },
    UI::{
        Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
        WindowsAndMessaging::SW_HIDE,
    },
};

const AUTHORIZE_ARG: &str = "--authorize-zapret-startup";
const UNINSTALL_ARG: &str = "--uninstall-zapret-startup";
const MIGRATE_ARG: &str = "--migrate-zapret-startup";
const REPAIR_ARG: &str = "--repair-zapret-startup";
const COMPONENT_DIR: &str = "Obhod Startup";
const WORKER_EXE: &str = "Obhod.ZapretStartup.exe";
const REPAIR_EXE: &str = "Obhod.ZapretRepair.exe";
const TASK_NAME_PREFIX: &str = "Obhod zapret ";
pub(crate) const WORKER_ARG: &str = "--zapret-startup-worker";
const TASK_ARGS: &str = "--zapret-startup-worker $(Arg0)";
const APPROVAL_REQUIRED: &str = "zapret_startup_approval_required";

pub(crate) fn protected_dir() -> Result<PathBuf> {
    let root = worker::protected_root()?;
    let expected = root.join(COMPONENT_DIR);
    let protected = root
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join(COMPONENT_DIR);
    if expected.is_dir() && expected.canonicalize().is_ok_and(|path| path == protected) {
        Ok(expected)
    } else {
        Err("zapret_startup_install_required".into())
    }
}

fn protected_component(filename: &str) -> Result<PathBuf> {
    let dir = protected_dir()?;
    let expected = dir.join(filename);
    let canonical = dir
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join(filename);
    if expected.is_file() && expected.canonicalize().is_ok_and(|path| path == canonical) {
        Ok(expected)
    } else {
        Err("zapret_startup_install_required".into())
    }
}

fn protected_worker() -> Result<PathBuf> {
    protected_component(WORKER_EXE)
}

fn is_current_component(filename: &str) -> bool {
    std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .ok()
        .zip(
            protected_component(filename)
                .and_then(|path| path.canonicalize().map_err(|e| e.to_string()))
                .ok(),
        )
        .is_some_and(|(current, protected)| current == protected)
}

pub(crate) fn is_protected_worker() -> bool {
    is_current_component(WORKER_EXE)
}

fn restore_worker() -> Result<()> {
    let source = protected_component(REPAIR_EXE)?;
    let target = protected_dir()?.join(WORKER_EXE);
    restore_executable(&source, &target).map_err(|error| error.to_string())?;
    protected_worker().map(|_| ())
}

fn restore_executable(source: &Path, target: &Path) -> std::io::Result<()> {
    let mut image = std::fs::File::open(source)?;
    let mut temporary = tempfile::NamedTempFile::new_in(target.parent().unwrap())?;
    std::io::copy(&mut image, &mut temporary)?;
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(target) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.error),
    }
}

fn user_sid() -> Result<String> {
    // GetCurrentProcessToken's pseudo-handle, which does not need closing.
    let token = -4isize as windows_sys::Win32::Foundation::HANDLE;
    let mut bytes = 0;
    unsafe {
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut bytes);
        let mut buffer =
            vec![MaybeUninit::<usize>::uninit(); (bytes as usize).div_ceil(size_of::<usize>())];
        if GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mut value = std::ptr::null_mut();
        if ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut value) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let sid = windows_core::PWSTR(value)
            .to_string()
            .map_err(|e| e.to_string());
        LocalFree(value.cast());
        sid
    }
}

fn with_scheduler<T>(
    f: impl FnOnce(ITaskService, ITaskFolder) -> windows_core::Result<T>,
) -> Result<T> {
    struct ComApartment;
    impl Drop for ComApartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let _apartment = ComApartment;
        (|| {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            let root = service.GetFolder(&BSTR::from("\\"))?;
            f(service, root)
        })()
        .map_err(|error: windows_core::Error| error.to_string())
    }
}

fn task_name(sid: &str) -> BSTR {
    BSTR::from(format!("{TASK_NAME_PREFIX}{sid}"))
}

fn approved_task(
    root: &ITaskFolder,
    sid: &str,
    exe: &OsStr,
) -> windows_core::Result<Option<IRegisteredTask>> {
    unsafe {
        let task = match root.GetTask(&task_name(sid)) {
            Ok(task) => task,
            Err(error) if error.code().0 as u32 == 0x80070002 => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok((task.Enabled()? != VARIANT_FALSE && uses_worker(&task, exe)?).then_some(task))
    }
}

fn uses_worker(task: &IRegisteredTask, exe: &OsStr) -> windows_core::Result<bool> {
    unsafe {
        let definition = task.Definition()?;
        let actions = definition.Actions()?;
        let mut count = 0;
        actions.Count(&mut count)?;
        if count != 1 {
            return Ok(false);
        }
        let Ok(action) = actions.get_Item(1)?.cast::<IExecAction>() else {
            return Ok(false);
        };
        let mut path = BSTR::new();
        let mut arguments = BSTR::new();
        action.Path(&mut path)?;
        action.Arguments(&mut arguments)?;
        let mut level = TASK_RUNLEVEL_LUA;
        definition.Principal()?.RunLevel(&mut level)?;
        let expected_path = BSTR::from_wide(&exe.encode_wide().collect::<Vec<_>>());
        Ok(path == expected_path && arguments == TASK_ARGS && level == TASK_RUNLEVEL_HIGHEST)
    }
}

fn register(sid: &str) -> Result<()> {
    let exe = protected_worker()?;
    if user_sid()? != sid {
        return Err("zapret_startup_account_required".into());
    }
    let path = BSTR::from_wide(&exe.as_os_str().encode_wide().collect::<Vec<_>>());
    let working_dir = BSTR::from_wide(
        &exe.parent()
            .unwrap()
            .as_os_str()
            .encode_wide()
            .collect::<Vec<_>>(),
    );
    with_scheduler(|service, root| unsafe {
        let task = service.NewTask(0)?;
        let principal = task.Principal()?;
        principal.SetUserId(&BSTR::from(sid))?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;

        let settings = task.Settings()?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;

        let action: IExecAction = task.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        action.SetPath(&path)?;
        action.SetArguments(&BSTR::from(TASK_ARGS))?;
        action.SetWorkingDirectory(&working_dir)?;
        // The consenting account can run, inspect and remove the task. Only admins can edit it.
        let acl = format!("O:BAD:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGXSD;;;{sid})");
        root.RegisterTaskDefinition(
            &task_name(sid),
            &task,
            TASK_CREATE_OR_UPDATE.0 | TASK_DONT_ADD_PRINCIPAL_ACE.0,
            &VARIANT::from(sid),
            &VARIANT::default(),
            TASK_LOGON_INTERACTIVE_TOKEN,
            &VARIANT::from(acl.as_str()),
        )?;
        Ok(())
    })
}

fn uninstall_tasks() -> Result<()> {
    let exe = protected_dir()?.join(WORKER_EXE);
    with_scheduler(|_, root| unsafe {
        let tasks = root.GetTasks(TASK_ENUM_HIDDEN.0)?;
        for index in (1..=tasks.Count()?).rev() {
            let task = tasks.get_Item(&VARIANT::from(index))?;
            let name = task.Name()?;
            if name.to_string().starts_with(TASK_NAME_PREFIX)
                && uses_worker(&task, exe.as_os_str())?
            {
                root.DeleteTask(&name, 0)?;
            }
        }
        Ok(())
    })
}

fn migrate_tasks() -> Result<()> {
    let exe = protected_worker()?;
    let root_path = worker::protected_root()?;
    let legacy = [
        root_path.join(WORKER_EXE),
        root_path.join("Obhod/Obhod.exe"),
    ];
    with_scheduler(|_, root| unsafe {
        let tasks = root.GetTasks(TASK_ENUM_HIDDEN.0)?;
        for index in 1..=tasks.Count()? {
            let task = tasks.get_Item(&VARIANT::from(index))?;
            let name = task.Name()?;
            let name_text = name.to_string();
            let Some(sid) = name_text.strip_prefix(TASK_NAME_PREFIX) else {
                continue;
            };
            if !sid.strip_prefix("S-1-").is_some_and(|body| {
                !body.is_empty() && body.bytes().all(|c| c.is_ascii_digit() || c == b'-')
            }) || (!uses_worker(&task, legacy[0].as_os_str())?
                && !uses_worker(&task, legacy[1].as_os_str())?)
            {
                continue;
            }
            let definition = task.Definition()?;
            let action: IExecAction = definition.Actions()?.get_Item(1)?.cast()?;
            action.SetPath(&BSTR::from_wide(
                &exe.as_os_str().encode_wide().collect::<Vec<_>>(),
            ))?;
            let directory = exe
                .parent()
                .unwrap()
                .as_os_str()
                .encode_wide()
                .collect::<Vec<_>>();
            action.SetWorkingDirectory(&BSTR::from_wide(&directory))?;
            let sddl = task.GetSecurityDescriptor(5)?.to_string(); // Owner and DACL.
            root.RegisterTaskDefinition(
                &name,
                &definition,
                TASK_UPDATE.0 | TASK_DONT_ADD_PRINCIPAL_ACE.0,
                &VARIANT::from(sid),
                &VARIANT::default(),
                TASK_LOGON_INTERACTIVE_TOKEN,
                &VARIANT::from(sddl.as_str()),
            )?;
        }
        Ok(())
    })
}

pub(crate) fn entry() -> bool {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let command = command.as_deref().and_then(OsStr::to_str);
    match command {
        Some(REPAIR_ARG) => std::process::exit(i32::from(
            !is_current_component(REPAIR_EXE) || restore_worker().is_err(),
        )),
        Some(AUTHORIZE_ARG | MIGRATE_ARG) if !is_protected_worker() => std::process::exit(1),
        Some(UNINSTALL_ARG) if !is_protected_worker() && !is_current_component(REPAIR_EXE) => {
            std::process::exit(1)
        }
        Some(UNINSTALL_ARG) => std::process::exit(i32::from(uninstall_tasks().is_err())),
        Some(MIGRATE_ARG) => std::process::exit(i32::from(migrate_tasks().is_err())),
        Some(AUTHORIZE_ARG) => {}
        _ => return false,
    }
    let result = args.next().and_then(|sid| sid.into_string().ok());
    let code = match result.as_deref() {
        Some(sid) if register(sid).is_ok() => 0,
        Some(sid) if user_sid().is_ok_and(|current| current != sid) => 2,
        _ => 1,
    };
    std::process::exit(code)
}

pub(crate) fn run_worker(port: u16, nonce: &str) -> Result<()> {
    let exe = protected_worker()?;
    let sid = user_sid()?;
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let started = with_scheduler(|_, root| unsafe {
        let Some(task) = approved_task(&root, &sid, exe.as_os_str())? else {
            return Ok(false);
        };
        let parameter = format!("{port},{nonce}");
        task.RunEx(
            &VARIANT::from(parameter.as_str()),
            TASK_RUN_USE_SESSION_ID.0,
            session as i32,
            &BSTR::new(),
        )?;
        Ok(true)
    })?;
    if started {
        Ok(())
    } else {
        Err(APPROVAL_REQUIRED.into())
    }
}

#[derive(Serialize)]
pub(crate) struct Approval {
    available: bool,
    authorized: bool,
    repairable: bool,
}

#[tauri::command]
pub(crate) async fn zapret_startup_status() -> Result<Approval> {
    tauri::async_runtime::spawn_blocking(|| {
        let Ok(exe) = protected_worker() else {
            return Ok(Approval {
                available: false,
                authorized: false,
                repairable: protected_component(REPAIR_EXE).is_ok(),
            });
        };
        let sid = user_sid()?;
        let authorized =
            with_scheduler(|_, root| Ok(approved_task(&root, &sid, exe.as_os_str())?.is_some()))?;
        Ok(Approval {
            available: true,
            authorized,
            repairable: false,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn authorize_zapret_startup() -> Result<Approval> {
    tauri::async_runtime::spawn_blocking(|| {
        let exe = protected_worker()?;
        let sid = user_sid()?;
        if with_scheduler(|_, root| Ok(approved_task(&root, &sid, exe.as_os_str())?.is_some()))? {
            return Ok(());
        }
        run_elevated(
            &exe,
            &format!("{AUTHORIZE_ARG} {sid}"),
            "zapret_startup_registration_failed",
        )
    })
    .await
    .map_err(|e| e.to_string())??;
    zapret_startup_status().await
}

fn run_elevated(exe: &Path, arguments: &str, failure: &str) -> Result<()> {
    let wide = |s: &OsStr| s.encode_wide().chain([0]).collect::<Vec<_>>();
    let file = wide(exe.as_os_str());
    let directory = wide(exe.parent().unwrap().as_os_str());
    let verb = wide(OsStr::new("runas"));
    let args = wide(OsStr::new(arguments));
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: args.as_ptr(),
        lpDirectory: directory.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut launch) == 0 || launch.hProcess.is_null() {
            return Err(format!("Windows UAC: {}", std::io::Error::last_os_error()));
        }
        let _handle = std::os::windows::io::OwnedHandle::from_raw_handle(launch.hProcess);
        let mut code = 0;
        if WaitForSingleObject(launch.hProcess, INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(launch.hProcess, &mut code) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        match code {
            0 => Ok(()),
            2 => Err("zapret_startup_account_required".into()),
            _ => Err(failure.into()),
        }
    }
}

#[tauri::command]
pub(crate) async fn repair_zapret_startup() -> Result<Approval> {
    tauri::async_runtime::spawn_blocking(|| {
        if protected_worker().is_ok() {
            return Ok(());
        }
        run_elevated(
            &protected_component(REPAIR_EXE)?,
            REPAIR_ARG,
            "zapret_startup_repair_failed",
        )
    })
    .await
    .map_err(|e| e.to_string())??;
    zapret_startup_status().await
}

#[tauri::command]
pub(crate) async fn revoke_zapret_startup() -> Result<Approval> {
    tauri::async_runtime::spawn_blocking(|| {
        let exe = protected_worker()?;
        let sid = user_sid()?;
        with_scheduler(|_, root| unsafe {
            if approved_task(&root, &sid, exe.as_os_str())?.is_some() {
                root.DeleteTask(&task_name(&sid), 0)?;
            }
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    zapret_startup_status().await
}

#[cfg(test)]
mod tests {
    use super::restore_executable;
    use std::fs;

    #[test]
    fn repairs_missing_worker_without_overwriting_an_existing_one() {
        let directory = tempfile::tempdir().unwrap();
        let backup = directory.path().join("backup.exe");
        let worker = directory.path().join("worker.exe");
        fs::write(&backup, b"repair image").unwrap();
        restore_executable(&backup, &worker).unwrap();
        assert_eq!(fs::read(&worker).unwrap(), b"repair image");

        fs::write(&worker, b"updated worker").unwrap();
        restore_executable(&backup, &worker).unwrap();
        assert_eq!(fs::read(&worker).unwrap(), b"updated worker");
    }
}
