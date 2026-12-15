use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};

use crate::types::{HotkeyConfig, HotkeyModifiers};

pub const HOTKEY_ID: i32 = 1;

/// Converts `HotkeyModifiers` into Win32 `HOT_KEY_MODIFIERS` with `MOD_NOREPEAT`.
pub fn to_win32_modifiers(mods: HotkeyModifiers) -> HOT_KEY_MODIFIERS {
    let mut flags = MOD_NOREPEAT;
    if mods.alt {
        flags |= MOD_ALT;
    }
    if mods.ctrl {
        flags |= MOD_CONTROL;
    }
    if mods.shift {
        flags |= MOD_SHIFT;
    }
    if mods.win {
        flags |= MOD_WIN;
    }
    flags
}

/// Registers a global hotkey on the given window handle.
pub fn register_hotkey(hwnd: HWND, id: i32, config: &HotkeyConfig) -> Result<(), String> {
    let mods = to_win32_modifiers(config.modifiers);
    unsafe { RegisterHotKey(hwnd, id, mods, config.vk_code) }.map_err(|e| {
        format!(
            "Failed to register hotkey '{}' (maybe in use by another app): {e}",
            config.label
        )
    })
}

/// Unregisters a previously registered global hotkey.
pub fn unregister_hotkey(hwnd: HWND, id: i32) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, id);
    }
}

/// Preset hotkeys selectable from the System Tray menu.
pub fn hotkey_presets() -> Vec<HotkeyConfig> {
    vec![
        HotkeyConfig::default(), // Alt + T
        HotkeyConfig {
            modifiers: HotkeyModifiers {
                alt: true,
                ctrl: false,
                shift: false,
                win: false,
            },
            vk_code: 0x51, // 'Q'
            label: "Alt + Q".to_string(),
        },
        HotkeyConfig {
            modifiers: HotkeyModifiers {
                alt: true,
                ctrl: false,
                shift: false,
                win: false,
            },
            vk_code: 0x58, // 'X'
            label: "Alt + X".to_string(),
        },
        HotkeyConfig {
            modifiers: HotkeyModifiers {
                alt: true,
                ctrl: true,
                shift: false,
                win: false,
            },
            vk_code: 0x54, // 'T'
            label: "Ctrl + Alt + T".to_string(),
        },
        HotkeyConfig {
            modifiers: HotkeyModifiers {
                alt: false,
                ctrl: true,
                shift: true,
                win: false,
            },
            vk_code: 0x54, // 'T'
            label: "Ctrl + Shift + T".to_string(),
        },
        HotkeyConfig {
            modifiers: HotkeyModifiers {
                alt: false,
                ctrl: false,
                shift: false,
                win: false,
            },
            vk_code: 0x78, // VK_F9
            label: "F9".to_string(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_modifiers_include_alt_and_norepeat() {
        let mods = to_win32_modifiers(HotkeyModifiers::default());
        assert!(mods.contains(MOD_ALT));
        assert!(mods.contains(MOD_NOREPEAT));
        assert!(!mods.contains(MOD_CONTROL));
    }

    #[test]
    fn presets_include_default_alt_t() {
        let presets = hotkey_presets();
        assert!(!presets.is_empty());
        assert_eq!(presets[0], HotkeyConfig::default());
        assert_eq!(presets[0].vk_code, 0x54);
    }
}
