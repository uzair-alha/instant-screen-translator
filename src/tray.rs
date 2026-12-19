use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, PostMessageW,
    SetForegroundWindow, TrackPopupMenu, HICON, HMENU, IDI_APPLICATION, MF_CHECKED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

use crate::hotkey::hotkey_presets;
use crate::types::{AppConfig, SourceLanguage, TargetLanguage, TrayCommand};

pub const WM_TRAY_ICON: u32 = WM_APP + 1;
const TRAY_ICON_ID: u32 = 1;

const CMD_LANG_BASE: u32 = 1000;
const CMD_TARGET_BASE: u32 = 1050;
const CMD_HOTKEY_BASE: u32 = 1100;
const CMD_TOGGLE_OFFLINE: u32 = 1200;
const CMD_CHECK_CONN: u32 = 1201;
const CMD_TOGGLE_STARTUP: u32 = 1202;
const CMD_EXIT: u32 = 1299;

/// Manages the Windows System Tray icon lifetime.
pub struct TrayIcon {
    hwnd: HWND,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, config: &AppConfig) -> Result<Self, String> {
        Self::add_icon(hwnd, config)?;
        Ok(Self { hwnd, added: true })
    }

    fn add_icon(hwnd: HWND, config: &AppConfig) -> Result<(), String> {
        let mut nid = base_nid(hwnd);
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = load_app_icon()?;
        write_wide_buf(&mut nid.szTip, &format_tooltip(config));

        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
        if !ok {
            return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }
        Ok(())
    }

    /// Re-adds the tray icon (e.g. after Windows Explorer restarts and broadcasts `TaskbarCreated`).
    pub fn re_add(&self, config: &AppConfig) {
        if let Err(err) = Self::add_icon(self.hwnd, config) {
            crate::config::append_log("TRAY", &format!("re_add failed: {err}"));
        }
    }

    /// Verifies the tray icon is still registered with the shell, re-adding it if missing.
    pub fn ensure_present(&self, config: &AppConfig) {
        if !self.added {
            return;
        }
        let mut nid = base_nid(self.hwnd);
        nid.uFlags = NIF_TIP;
        write_wide_buf(&mut nid.szTip, &format_tooltip(config));
        let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) }.as_bool();
        if !ok {
            self.re_add(config);
        }
    }

    pub fn update_tooltip(&self, config: &AppConfig) {
        if !self.added {
            return;
        }
        let mut nid = base_nid(self.hwnd);
        nid.uFlags = NIF_TIP;
        write_wide_buf(&mut nid.szTip, &format_tooltip(config));
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_balloon(&self, title: &str, message: &str) {
        if !self.added {
            return;
        }
        let mut nid = base_nid(self.hwnd);
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        write_wide_buf(&mut nid.szInfoTitle, title);
        write_wide_buf(&mut nid.szInfo, message);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            let nid = base_nid(self.hwnd);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
    }
}

fn load_app_icon() -> Result<HICON, String> {
    unsafe {
        if let Ok(hmodule) = GetModuleHandleW(None) {
            if let Ok(icon) = LoadIconW(HINSTANCE::from(hmodule), PCWSTR(1usize as *const u16)) {
                return Ok(icon);
            }
        }
        LoadIconW(None, IDI_APPLICATION).map_err(|e| format!("Failed to load tray icon: {e}"))
    }
}

fn base_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_ID;
    nid
}

fn format_tooltip(config: &AppConfig) -> String {
    let mode = if config.offline_mode { "Offline" } else { "Online" };
    let target = TargetLanguage::from_code(&config.target_language);
    format!(
        "Instant Screen Translator\nHotkey: {} | {} -> {} | {}",
        config.hotkey.label,
        config.source_language.short_name(),
        target.short_name(),
        mode
    )
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn write_wide_buf(buf: &mut [u16], text: &str) {
    buf.fill(0);
    let max_len = buf.len().saturating_sub(1);
    for (dst, src) in buf.iter_mut().take(max_len).zip(text.encode_utf16()) {
        *dst = src;
    }
}

unsafe fn append_string_item(menu: HMENU, id: u32, label: &str, checked: bool) {
    let wide = to_wide_null(label);
    let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(wide.as_ptr()));
}

/// Displays the right-click System Tray context menu and returns the selected command.
pub fn show_context_menu(hwnd: HWND, config: &AppConfig) -> Option<TrayCommand> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let lang_menu = CreatePopupMenu().ok()?;
        let target_menu = CreatePopupMenu().ok()?;
        let hotkey_menu = CreatePopupMenu().ok()?;

        // Source Language submenu
        for (idx, &lang) in SourceLanguage::ALL.iter().enumerate() {
            append_string_item(
                lang_menu,
                CMD_LANG_BASE + idx as u32,
                lang.display_name(),
                config.source_language == lang,
            );
        }
        let lang_title = to_wide_null(&format!(
            "Source Language ({})",
            config.source_language.display_name()
        ));
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            lang_menu.0 as usize,
            PCWSTR(lang_title.as_ptr()),
        );

        // Target Language submenu
        let active_target = TargetLanguage::from_code(&config.target_language);
        for (idx, &tlang) in TargetLanguage::ALL.iter().enumerate() {
            append_string_item(
                target_menu,
                CMD_TARGET_BASE + idx as u32,
                tlang.display_name(),
                active_target == tlang,
            );
        }
        let target_title = to_wide_null(&format!(
            "Target Language ({})",
            active_target.display_name()
        ));
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            target_menu.0 as usize,
            PCWSTR(target_title.as_ptr()),
        );

        // Hotkey submenu
        let presets = hotkey_presets();
        for (idx, preset) in presets.iter().enumerate() {
            append_string_item(
                hotkey_menu,
                CMD_HOTKEY_BASE + idx as u32,
                &preset.label,
                config.hotkey.vk_code == preset.vk_code
                    && config.hotkey.modifiers == preset.modifiers,
            );
        }
        let hotkey_title = to_wide_null(&format!("Hotkey ({})", config.hotkey.label));
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            hotkey_menu.0 as usize,
            PCWSTR(hotkey_title.as_ptr()),
        );

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        // Offline Mode toggle, Start with Windows, & Connection Check
        append_string_item(
            menu,
            CMD_TOGGLE_OFFLINE,
            "Offline Mode",
            config.offline_mode,
        );
        append_string_item(
            menu,
            CMD_TOGGLE_STARTUP,
            "Start with Windows",
            crate::startup::is_start_with_windows_enabled(),
        );
        append_string_item(menu, CMD_CHECK_CONN, "Check Connection Status", false);

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append_string_item(menu, CMD_EXIT, "Exit", false);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);

        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        )
        .0 as u32;

        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        if cmd == 0 {
            return None;
        }
        if (CMD_LANG_BASE..CMD_LANG_BASE + SourceLanguage::ALL.len() as u32).contains(&cmd) {
            let idx = (cmd - CMD_LANG_BASE) as usize;
            return Some(TrayCommand::SetSourceLanguage(SourceLanguage::ALL[idx]));
        }
        if (CMD_TARGET_BASE..CMD_TARGET_BASE + TargetLanguage::ALL.len() as u32).contains(&cmd) {
            let idx = (cmd - CMD_TARGET_BASE) as usize;
            return Some(TrayCommand::SetTargetLanguage(
                TargetLanguage::ALL[idx].as_code().to_string(),
            ));
        }
        if (CMD_HOTKEY_BASE..CMD_HOTKEY_BASE + presets.len() as u32).contains(&cmd) {
            let idx = (cmd - CMD_HOTKEY_BASE) as usize;
            return Some(TrayCommand::SetHotkey(presets[idx].clone()));
        }
        match cmd {
            CMD_TOGGLE_OFFLINE => Some(TrayCommand::ToggleOfflineMode),
            CMD_TOGGLE_STARTUP => Some(TrayCommand::ToggleStartWithWindows),
            CMD_CHECK_CONN => Some(TrayCommand::CheckConnection),
            CMD_EXIT => Some(TrayCommand::Exit),
            _ => None,
        }
    }
}
