//! Hands a file to Windows: the default app for its type (`ShellExecuteW`), the "Open with"
//! chooser (`SHOpenWithDialog`), or Explorer with the file selected.

use std::path::Path;

use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{
    OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SHOpenWithDialog,
    ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::windows_open::{
    com_should_uninitialize, explorer_select_arg, native_wide_path, open_with_result,
    shell_execute_result,
};

struct ComGuard(bool);

impl ComGuard {
    fn enter() -> Result<Self, String> {
        let flags = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
        // SAFETY: standard COM STA initialization for the blocking worker thread.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), flags) };
        Ok(Self(com_should_uninitialize(hr)?))
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: pairs with the successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Opens `path` in the default app for its type; `ask` shows the "Open with" chooser.
pub async fn open_file(path: &Path, ask: bool) -> Result<(), String> {
    let wide = native_wide_path(path)?;
    tokio::task::spawn_blocking(move || {
        let _com = ComGuard::enter()?;
        if ask {
            let info = OPENASINFO {
                pcszFile: wide.as_ptr(),
                pcszClass: std::ptr::null(),
                oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC,
            };
            // SAFETY: `wide` is NUL-terminated UTF-16 and stays alive for the call; COM is active.
            let hr = unsafe { SHOpenWithDialog(std::ptr::null_mut(), &info) };
            open_with_result(hr)
        } else {
            // SAFETY: `wide` is NUL-terminated UTF-16; NULL operation invokes the default verb.
            let result = unsafe {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    wide.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                )
            };
            shell_execute_result(result as usize)
        }
    })
    .await
    .map_err(|e| format!("shell open task stopped: {e}"))?
}

/// Shows the folder of `path` in Explorer, with the file selected. Explorer wants native
/// backslashes and quotes around the path only: with forward slashes or with the whole argument in
/// quotes, as `args` writes one that has a space, it opens Desktop or Documents.
pub async fn show_in_folder(path: &Path) -> Result<(), String> {
    let select = explorer_select_arg(path)?;
    tokio::process::Command::new("explorer.exe")
        .raw_arg(select)
        .spawn()
        .map(drop)
        .map_err(|e| format!("explorer.exe did not start: {e}"))
}
