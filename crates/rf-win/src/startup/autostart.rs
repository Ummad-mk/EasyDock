//! Per-user Windows sign-in auto-start management for EasyDock via
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "EasyDock";

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Formats an executable path as a quoted Windows `Run` command line.
pub fn quote_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"');
    format!("\"{trimmed}\"")
}

/// Resolves the `EasyDock.exe` path from the currently running binary.
/// When invoked from `EasyDockHub.exe`, prefers a sibling `EasyDock.exe` in the same folder.
pub fn resolve_easydock_exe_from(current_exe: &Path) -> PathBuf {
    let is_dock = current_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("EasyDock.exe"));
    if !is_dock {
        let sibling = current_exe.with_file_name("EasyDock.exe");
        if sibling.is_file() {
            return sibling;
        }
    }
    current_exe.to_path_buf()
}

/// Returns whether EasyDock is currently registered to start automatically at Windows sign-in.
pub fn is_enabled() -> bool {
    let sub = wide_null(RUN_SUBKEY);
    let val = wide_null(VALUE_NAME);
    let mut hkey = HKEY::default();
    let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), None, KEY_QUERY_VALUE, &mut hkey) };
    if opened != ERROR_SUCCESS {
        return false;
    }
    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    let status = unsafe { RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, Some(&mut kind), None, Some(&mut bytes)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    status == ERROR_SUCCESS && bytes > 2
}

/// Enables or disables launching EasyDock automatically when the current Windows user signs in.
pub fn set_enabled(enable: bool) -> Result<(), String> {
    let sub = wide_null(RUN_SUBKEY);
    let val = wide_null(VALUE_NAME);
    if enable {
        let current = std::env::current_exe().map_err(|e| format!("could not locate current executable: {e}"))?;
        let target = resolve_easydock_exe_from(&current);
        let cmd = quote_command(&target);
        let wide_cmd = wide_null(&cmd);
        let raw_bytes: &[u8] = unsafe { std::slice::from_raw_parts(wide_cmd.as_ptr().cast::<u8>(), wide_cmd.len() * 2) };
        let mut hkey = HKEY::default();
        let created = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        if created != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW failed with code {}", created.0));
        }
        let written = unsafe { RegSetValueExW(hkey, PCWSTR(val.as_ptr()), None, REG_SZ, Some(raw_bytes)) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if written != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW failed with code {}", written.0));
        }
        Ok(())
    } else {
        let mut hkey = HKEY::default();
        let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), None, KEY_SET_VALUE, &mut hkey) };
        if opened == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if opened != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed with code {}", opened.0));
        }
        let deleted = unsafe { RegDeleteValueW(hkey, PCWSTR(val.as_ptr())) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if deleted == ERROR_SUCCESS || deleted == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!("RegDeleteValueW failed with code {}", deleted.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_command_wraps_path_with_spaces() {
        let p = Path::new(r"C:\Program Files\EasyDock\EasyDock.exe");
        assert_eq!(quote_command(p), "\"C:\\Program Files\\EasyDock\\EasyDock.exe\"");
    }

    #[test]
    fn resolve_easydock_exe_prefers_sibling_when_running_hub() {
        let dir = std::env::temp_dir().join(format!("easydock_autostart_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let dock = dir.join("EasyDock.exe");
        let hub = dir.join("EasyDockHub.exe");
        std::fs::write(&dock, b"").expect("create fake EasyDock.exe");
        std::fs::write(&hub, b"").expect("create fake EasyDockHub.exe");

        assert_eq!(resolve_easydock_exe_from(&hub), dock);
        assert_eq!(resolve_easydock_exe_from(&dock), dock);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
