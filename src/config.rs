use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::types::AppConfig;

const APP_DIR_NAME: &str = "InstantScreenTranslator";
const CONFIG_FILE_NAME: &str = "config.json";

/// Returns the application data directory under `%APPDATA%`.
pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_DIR_NAME)
}

/// Appends a timestamped diagnostic/error line to `%APPDATA%\InstantScreenTranslator\crash.log`.
pub fn append_log(context: &str, message: &str) {
    let dir = app_data_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let log_path = dir.join("crash.log");
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) else {
        return;
    };
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(file, "[{secs}] [{context}] {message}");
}

/// Returns the default configuration file path under `%APPDATA%`.
pub fn config_path() -> PathBuf {
    app_data_dir().join(CONFIG_FILE_NAME)
}

/// Loads `AppConfig` from `%APPDATA%`, or returns defaults if missing/invalid.
pub fn load_config() -> AppConfig {
    load_config_from(&config_path())
}

/// Saves `AppConfig` to `%APPDATA%`, creating the directory if necessary.
pub fn save_config(config: &AppConfig) -> Result<(), String> {
    save_config_to(&config_path(), config)
}

pub fn load_config_from(path: &Path) -> AppConfig {
    let Ok(contents) = fs::read_to_string(path) else {
        return AppConfig::default();
    };
    serde_json::from_str(&contents).unwrap_or_default()
}

pub fn save_config_to(path: &Path, config: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {e}"))?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Failed to write config file: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{HotkeyConfig, HotkeyModifiers, SourceLanguage};

    #[test]
    fn roundtrip_save_and_load() {
        let dir = std::env::temp_dir().join(format!("ist_test_{}", std::process::id()));
        let file = dir.join("config.json");

        let cfg = AppConfig {
            source_language: SourceLanguage::Japanese,
            target_language: "id".to_string(),
            hotkey: HotkeyConfig {
                modifiers: HotkeyModifiers {
                    alt: false,
                    ctrl: true,
                    shift: true,
                    win: false,
                },
                vk_code: 0x51,
                label: "Ctrl + Shift + Q".to_string(),
            },
            offline_mode: true,
            gemini_api_key: Some("test-key".to_string()),
        };

        save_config_to(&file, &cfg).expect("save should succeed");
        let loaded = load_config_from(&file);
        assert_eq!(loaded, cfg);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_returns_default() {
        let missing = std::env::temp_dir().join("ist_nonexistent_config_12345.json");
        let loaded = load_config_from(&missing);
        assert_eq!(loaded, AppConfig::default());
    }
}
