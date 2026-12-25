//! Path encoding and Win32 result mapping for `windows::open`, kept portable so its tests run on
//! every system.

use std::path::Path;

/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)` (`ERROR_CANCELLED` = 1223).
pub(crate) const HRESULT_CANCELLED: i32 = 0x8007_04C7_u32 as i32;
/// `RPC_E_CHANGED_MODE`: the thread already initialized COM in another apartment.
pub(crate) const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

/// Normalizes `path` to a native Windows path string with `\` separators and without `\\?\`
/// verbatim prefixes.
///
/// Qt's `QUrl::toLocalFile()` always uses `/` on Windows, and Win32 shell APIs (`ShellExecuteW`,
/// `SHOpenWithDialog`, `explorer.exe /select,`) expect backslashes and reject `\\?\` prefixes.
pub(crate) fn native_path(path: &Path) -> Result<String, String> {
    let raw = path.to_string_lossy();
    if raw.is_empty() {
        return Err("empty file path".into());
    }
    if raw.contains('\0') {
        return Err("file path contains a NUL byte".into());
    }
    let normalized = raw.replace('/', "\\");
    let stripped = if let Some(rest) = normalized.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = normalized.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        normalized
    };
    if stripped.is_empty() {
        return Err("empty file path".into());
    }
    Ok(stripped)
}

/// Encodes `path` as a NUL-terminated UTF-16 Windows path with native `\` separators.
pub(crate) fn native_wide_path(path: &Path) -> Result<Vec<u16>, String> {
    Ok(native_path(path)?.encode_utf16().chain([0]).collect())
}

/// Formats the `explorer.exe` `/select,"<path>"` argument with native `\` separators.
///
/// Explorer wants quotes around the path only (not around `/select,`) and requires backslashes;
/// Qt's forward-slash paths cause Explorer to fall back to Desktop or Documents.
pub(crate) fn explorer_select_arg(path: &Path) -> Result<String, String> {
    let native = native_path(path)?;
    if native.contains('"') {
        return Err("file path contains a quote".into());
    }
    Ok(format!("/select,\"{native}\""))
}

/// Maps `CoInitializeEx`'s HRESULT to whether the caller must pair it with `CoUninitialize`.
/// `RPC_E_CHANGED_MODE` means COM is already active on this thread, so the call can proceed
/// without uninitializing it.
pub(crate) fn com_should_uninitialize(hr: i32) -> Result<bool, String> {
    if hr >= 0 {
        Ok(true)
    } else if hr == RPC_E_CHANGED_MODE {
        Ok(false)
    } else {
        Err(format!("CoInitializeEx failed (0x{:08x})", hr as u32))
    }
}

/// Maps `ShellExecuteW`'s return value: values above 32 succeeded.
pub(crate) fn shell_execute_result(result: usize) -> Result<(), String> {
    if result > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed ({result})"))
    }
}

/// Maps `SHOpenWithDialog`'s HRESULT. Cancelling the chooser (`ERROR_CANCELLED`) is not a failure.
pub(crate) fn open_with_result(hr: i32) -> Result<(), String> {
    if hr >= 0 || hr == HRESULT_CANCELLED {
        Ok(())
    } else {
        Err(format!("SHOpenWithDialog failed (0x{:08x})", hr as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(wide: &[u16]) -> String {
        assert_eq!(wide.last(), Some(&0), "must be NUL-terminated");
        String::from_utf16(&wide[..wide.len() - 1]).unwrap()
    }

    #[test]
    fn converts_qt_forward_slashes_to_windows_backslashes() {
        let wide = native_wide_path(Path::new(
            "C:/Users/Alice/AppData/Local/hyperbox/attachments/1-2/Q4 Budget.xlsx",
        ))
        .unwrap();
        assert_eq!(
            decode(&wide),
            r"C:\Users\Alice\AppData\Local\hyperbox\attachments\1-2\Q4 Budget.xlsx"
        );
    }

    #[test]
    fn preserves_spaces_commas_and_unicode_and_strips_verbatim_prefixes() {
        let wide = native_wide_path(Path::new(r"\\?\C:\Users\Jöhn, D\file (1).xlsm")).unwrap();
        assert_eq!(decode(&wide), r"C:\Users\Jöhn, D\file (1).xlsm");

        let unc = native_wide_path(Path::new(r"\\?\UNC\server\share\dir/doc.pdf")).unwrap();
        assert_eq!(decode(&unc), r"\\server\share\dir\doc.pdf");
    }

    #[test]
    fn rejects_empty_or_nul_paths() {
        assert!(native_wide_path(Path::new("")).is_err());
        assert!(native_wide_path(Path::new(r"\\?\")).is_err());
        assert!(native_wide_path(Path::new("C:/a\0b.pdf")).is_err());
    }

    #[test]
    fn formats_explorer_select_arg_with_native_backslashes_and_quotes() {
        let arg = explorer_select_arg(Path::new(
            "C:/Users/Alice/Saved Files/Q4 Budget Report 2026.xlsx",
        ))
        .unwrap();
        assert_eq!(
            arg,
            r#"/select,"C:\Users\Alice\Saved Files\Q4 Budget Report 2026.xlsx""#
        );
        assert!(explorer_select_arg(Path::new("")).is_err());
        assert!(explorer_select_arg(Path::new(r#"C:/bad"name.xlsx"#)).is_err());
    }

    #[test]
    fn maps_shell_and_com_results() {
        assert_eq!(com_should_uninitialize(0), Ok(true));
        assert_eq!(com_should_uninitialize(1), Ok(true));
        assert_eq!(com_should_uninitialize(RPC_E_CHANGED_MODE), Ok(false));
        assert!(com_should_uninitialize(0x8000_4005_u32 as i32).is_err());

        assert!(shell_execute_result(33).is_ok());
        assert!(shell_execute_result(32).is_err());
        assert!(shell_execute_result(31).is_err());

        assert!(open_with_result(0).is_ok());
        assert!(open_with_result(1).is_ok());
        assert!(open_with_result(HRESULT_CANCELLED).is_ok());
        assert!(open_with_result(0x8007_0002_u32 as i32).is_err());
    }
}
