use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "InstantScreenTranslator";

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Formats an executable path as a quoted command string for the Windows `Run` registry key.
pub fn format_run_command(exe_path: &Path) -> String {
    format!("\"{}\"", exe_path.display())
}

/// Checks whether the `InstantScreenTranslator` entry exists in `HKCU\...\Run`.
pub fn is_start_with_windows_enabled() -> bool {
    unsafe {
        let subkey = to_wide_null(RUN_SUBKEY);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return false;
        }

        let name = to_wide_null(VALUE_NAME);
        let mut data_bytes = 0u32;
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut data_bytes),
        );
        let _ = RegCloseKey(hkey);

        status == ERROR_SUCCESS && data_bytes > 2
    }
}

/// Enables or disables starting `ist.exe` automatically with Windows via `HKCU\...\Run`.
pub fn set_start_with_windows(enable: bool) -> Result<(), String> {
    unsafe {
        let subkey = to_wide_null(RUN_SUBKEY);
        let mut hkey = HKEY::default();
        let open_status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if open_status != ERROR_SUCCESS {
            return Err(format!(
                "Failed to open HKCU Run registry key (error {})",
                open_status.0
            ));
        }

        let name = to_wide_null(VALUE_NAME);
        let result = if enable {
            let exe_path = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve executable path: {e}"));
            match exe_path {
                Ok(path) => {
                    let cmd = format_run_command(&path);
                    let wide = to_wide_null(&cmd);
                    let bytes =
                        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                    let set_status =
                        RegSetValueExW(hkey, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes));
                    if set_status == ERROR_SUCCESS {
                        Ok(())
                    } else {
                        Err(format!(
                            "Failed to write Run registry value (error {})",
                            set_status.0
                        ))
                    }
                }
                Err(e) => Err(e),
            }
        } else {
            let del_status = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
            if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(format!(
                    "Failed to remove Run registry value (error {})",
                    del_status.0
                ))
            }
        };

        let _ = RegCloseKey(hkey);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn format_run_command_quotes_path_with_spaces() {
        let p = PathBuf::from(r"C:\Program Files\Instant Screen Translator\ist.exe");
        assert_eq!(
            format_run_command(&p),
            r#""C:\Program Files\Instant Screen Translator\ist.exe""#
        );
    }
}
