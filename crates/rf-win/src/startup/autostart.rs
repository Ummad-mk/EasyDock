//! Per-user Windows sign-in auto-start management for EasyShell / EasyDock via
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
const VALUE_NAME: &str = "EasyShell";
const LEGACY_VALUE_NAME: &str = "EasyDock";

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Formats an executable path as a quoted Windows `Run` command line, stripping any `\\?\` prefix.
pub fn quote_command(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let trimmed = raw.trim().trim_matches('"');
    let clean = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed);
    format!("\"{clean}\"")
}

/// Resolves the main dock executable (`EasyShell.exe` or `EasyDock.exe`) from the currently running binary.
/// When invoked from `EasyShellHub.exe` or `EasyDockHub.exe`, prefers a sibling dock executable in the same folder.
pub fn resolve_easydock_exe_from(current_exe: &Path) -> PathBuf {
    let file_name = current_exe.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let is_dock = file_name.eq_ignore_ascii_case("EasyShell.exe") || file_name.eq_ignore_ascii_case("EasyDock.exe");
    if !is_dock {
        for candidate in ["EasyShell.exe", "EasyDock.exe"] {
            let sibling = current_exe.with_file_name(candidate);
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    current_exe.to_path_buf()
}

fn read_run_value(value_name: &str) -> Option<String> {
    let sub = wide_null(RUN_SUBKEY);
    let val = wide_null(value_name);
    let mut hkey = HKEY::default();
    let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), None, KEY_QUERY_VALUE, &mut hkey) };
    if opened != ERROR_SUCCESS {
        return None;
    }
    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    let st = unsafe { RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, Some(&mut kind), None, Some(&mut bytes)) };
    if st != ERROR_SUCCESS || bytes < 2 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize + 1) / 2];
    let mut read_bytes = bytes;
    let st2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut read_bytes),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if st2 != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn extract_exe_path(cmd: &str) -> &str {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        trimmed.split_whitespace().next().unwrap_or(trimmed)
    }
}

/// Returns whether EasyShell / EasyDock is currently registered to start automatically at Windows sign-in
/// AND the registered executable still exists on disk.
pub fn is_enabled() -> bool {
    for key in [VALUE_NAME, LEGACY_VALUE_NAME] {
        if let Some(cmd) = read_run_value(key) {
            let exe = extract_exe_path(&cmd);
            if Path::new(exe).is_file() {
                return true;
            }
        }
    }
    false
}

/// If auto-start is already enabled (under either EasyShell or legacy EasyDock), updates the registry
/// entry to point at the currently running executable so moving the binary never breaks Windows startup.
pub fn refresh_if_enabled() {
    if read_run_value(VALUE_NAME).is_some() || read_run_value(LEGACY_VALUE_NAME).is_some() {
        let _ = set_enabled(true);
    }
}

fn delete_run_value(hkey: HKEY, name: &str) -> Result<(), String> {
    let val = wide_null(name);
    let deleted = unsafe { RegDeleteValueW(hkey, PCWSTR(val.as_ptr())) };
    if deleted == ERROR_SUCCESS || deleted == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("RegDeleteValueW({name}) failed with code {}", deleted.0))
    }
}

/// Enables or disables launching EasyShell automatically when the current Windows user signs in.
pub fn set_enabled(enable: bool) -> Result<(), String> {
    let sub = wide_null(RUN_SUBKEY);
    if enable {
        let current = std::env::current_exe().map_err(|e| format!("could not locate current executable: {e}"))?;
        let target = resolve_easydock_exe_from(&current);
        let cmd = quote_command(&target);
        let wide_cmd = wide_null(&cmd);
        let raw_bytes: &[u8] = unsafe { std::slice::from_raw_parts(wide_cmd.as_ptr().cast::<u8>(), wide_cmd.len() * 2) };
        let val = wide_null(VALUE_NAME);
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
        // Remove legacy EasyDock Run entry so Windows does not launch duplicate instances.
        let _ = delete_run_value(hkey, LEGACY_VALUE_NAME);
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
        let r1 = delete_run_value(hkey, VALUE_NAME);
        let r2 = delete_run_value(hkey, LEGACY_VALUE_NAME);
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        r1.and(r2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_command_wraps_path_with_spaces_and_strips_verbatim() {
        let p = Path::new(r"\\?\C:\Program Files\EasyShell\EasyShell.exe");
        assert_eq!(quote_command(p), "\"C:\\Program Files\\EasyShell\\EasyShell.exe\"");
    }

    #[test]
    fn resolve_easydock_exe_prefers_sibling_when_running_hub() {
        let dir = std::env::temp_dir().join(format!("easyshell_autostart_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let dock = dir.join("EasyShell.exe");
        let hub = dir.join("EasyShellHub.exe");
        std::fs::write(&dock, b"").expect("create fake EasyShell.exe");
        std::fs::write(&hub, b"").expect("create fake EasyShellHub.exe");

        assert_eq!(resolve_easydock_exe_from(&hub), dock);
        assert_eq!(resolve_easydock_exe_from(&dock), dock);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
