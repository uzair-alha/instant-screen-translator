#![windows_subsystem = "windows"]

mod capture;
mod clipboard;
mod config;
mod hotkey;
mod ocr;
mod overlay;
mod settings_dialog;
mod startup;
mod translate;
mod tray;
mod tts;
mod types;

use std::cell::RefCell;
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_SINGLETHREADED};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, TranslateMessage, MSG,
    WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

const WM_POWERBROADCAST_MSG: u32 = 0x0218;
const PBT_APMRESUMEAUTOMATIC_VAL: usize = 0x0012;
static TASKBAR_CREATED_MSG: OnceLock<u32> = OnceLock::new();

fn taskbar_created_msg() -> u32 {
    *TASKBAR_CREATED_MSG.get_or_init(|| unsafe {
        let name = to_wide_null("TaskbarCreated");
        RegisterWindowMessageW(PCWSTR(name.as_ptr()))
    })
}

use crate::tray::{TrayIcon, WM_TRAY_ICON};
use crate::types::{AppConfig, TrayCommand};

struct AppState {
    config: AppConfig,
    tray: Option<TrayIcon>,
    busy: bool,
    exiting_via_menu: bool,
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        config::append_log("PANIC", &format!("{payload} at {location}"));
    }));
}

struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

enum SingleInstance {
    Acquired(SingleInstanceGuard),
    AlreadyRunning,
    Unavailable,
}

fn acquire_single_instance_mutex() -> SingleInstance {
    let name = to_wide_null("Local\\InstantScreenTranslator_SingleInstance");
    unsafe {
        match CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(handle);
                    SingleInstance::AlreadyRunning
                } else {
                    SingleInstance::Acquired(SingleInstanceGuard(handle))
                }
            }
            Err(err) => {
                config::append_log("STARTUP", &format!("CreateMutexW failed: {err}"));
                SingleInstance::Unavailable
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn handle_hotkey(_hwnd: HWND) {
    let already_busy = APP_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return true;
        };
        if state.busy {
            true
        } else {
            state.busy = true;
            false
        }
    });
    if already_busy {
        return;
    }

    let mut config = APP_STATE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|s| s.config.clone())
            .unwrap_or_default()
    });

    let pipeline_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_translate_pipeline(&mut config)
    }));

    match pipeline_res {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    if let Some(tray) = &state.tray {
                        tray.show_balloon("IST Error", &err);
                    }
                }
            });
        }
        Err(_) => {
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    if let Some(tray) = &state.tray {
                        tray.show_balloon(
                            "IST Error",
                            "Unexpected internal error (see crash.log)",
                        );
                    }
                }
            });
        }
    }

    // Persist any language changes made on the Floating Language Pill.
    APP_STATE.with(|cell| {
        if let Some(state) = cell.borrow_mut().as_mut() {
            if state.config.source_language != config.source_language
                || state.config.target_language != config.target_language
            {
                state.config.source_language = config.source_language;
                state.config.target_language = config.target_language.clone();
                let _ = config::save_config(&state.config);
                if let Some(tray) = &state.tray {
                    tray.update_tooltip(&state.config);
                }
            }
            state.busy = false;
        }
    });
}

fn run_translate_pipeline(config: &mut AppConfig) -> Result<(), String> {
    let snapshot = capture::capture_virtual_screen()?;
    let Some(selection) = overlay::select_region_with_languages(
        &snapshot,
        config.source_language,
        &config.target_language,
        config.offline_mode,
        config.gemini_api_key.as_deref(),
    )?
    else {
        return Ok(());
    };

    config.source_language = selection.source_language;
    config.target_language = selection.target_language;
    let rect = selection.rect;

    if rect.is_too_small() {
        drop(snapshot);
        return overlay::show_toast(rect, "Teks tidak terbaca", 1500);
    }

    let region = capture::crop_region(&snapshot, rect)?;
    let ocr_result = ocr::recognize_text(&region, config.source_language)?;
    drop(region);

    if ocr_result.text.trim().is_empty() || ocr_result.lines.is_empty() {
        drop(snapshot);
        return overlay::show_toast(rect, "Teks tidak terbaca", 1500);
    }

    let lines_with_colors: Vec<(crate::types::OcrLine, u32, u32)> = ocr_result
        .lines
        .into_iter()
        .map(|line| {
            let (bg, fg) = capture::sample_line_colors(&snapshot, line.rect);
            (line, bg, fg)
        })
        .collect();

    let translation = translate::translate_lines_in_context(
        &lines_with_colors,
        config.source_language,
        &config.target_language,
        config.offline_mode,
        config.gemini_api_key.as_deref(),
    )?;

    overlay::show_in_place_translation(&snapshot, &translation)
}

fn handle_tray_menu(hwnd: HWND) {
    let already_busy = APP_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return true;
        };
        if state.busy {
            true
        } else {
            state.busy = true;
            false
        }
    });
    if already_busy {
        return;
    }

    let menu_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handle_tray_menu_inner(hwnd);
    }));
    if menu_res.is_err() {
        APP_STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                if let Some(tray) = &state.tray {
                    tray.show_balloon(
                        "IST Error",
                        "Unexpected internal error (see crash.log)",
                    );
                }
            }
        });
    }

    APP_STATE.with(|cell| {
        if let Some(state) = cell.borrow_mut().as_mut() {
            state.busy = false;
        }
    });
}

fn handle_tray_menu_inner(hwnd: HWND) {
    let config_snapshot = APP_STATE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|s| s.config.clone())
    });
    let Some(config_snapshot) = config_snapshot else {
        return;
    };

    let Some(cmd) = tray::show_context_menu(hwnd, &config_snapshot) else {
        return;
    };

    match cmd {
        TrayCommand::SetSourceLanguage(lang) => {
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.config.source_language = lang;
                    let _ = config::save_config(&state.config);
                    if let Some(tray) = &state.tray {
                        tray.update_tooltip(&state.config);
                    }
                }
            });
        }
        TrayCommand::SetTargetLanguage(lang_code) => {
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.config.target_language = lang_code;
                    let _ = config::save_config(&state.config);
                    if let Some(tray) = &state.tray {
                        tray.update_tooltip(&state.config);
                    }
                }
            });
        }
        TrayCommand::SetHotkey(new_hotkey) => {
            let old_hotkey = config_snapshot.hotkey;
            hotkey::unregister_hotkey(hwnd, hotkey::HOTKEY_ID);
            match hotkey::register_hotkey(hwnd, hotkey::HOTKEY_ID, &new_hotkey) {
                Ok(()) => {
                    APP_STATE.with(|cell| {
                        if let Some(state) = cell.borrow_mut().as_mut() {
                            state.config.hotkey = new_hotkey.clone();
                            let _ = config::save_config(&state.config);
                            if let Some(tray) = &state.tray {
                                tray.update_tooltip(&state.config);
                                tray.show_balloon(
                                    "Hotkey Updated",
                                    &format!("New hotkey: {}", new_hotkey.label),
                                );
                            }
                        }
                    });
                }
                Err(err) => {
                    let _ = hotkey::register_hotkey(hwnd, hotkey::HOTKEY_ID, &old_hotkey);
                    APP_STATE.with(|cell| {
                        if let Some(state) = cell.borrow().as_ref() {
                            if let Some(tray) = &state.tray {
                                tray.show_balloon("Hotkey Error", &err);
                            }
                        }
                    });
                }
            }
        }
        TrayCommand::ToggleOfflineMode => {
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.config.offline_mode = !state.config.offline_mode;
                    let _ = config::save_config(&state.config);
                    if let Some(tray) = &state.tray {
                        tray.update_tooltip(&state.config);
                        let msg = if state.config.offline_mode {
                            "Offline mode enabled (local fallback)"
                        } else {
                            "Online mode enabled (auto-fallback on timeout)"
                        };
                        tray.show_balloon("Translation Mode", msg);
                    }
                }
            });
        }
        TrayCommand::ToggleStartWithWindows => {
            let target = !startup::is_start_with_windows_enabled();
            match startup::set_start_with_windows(target) {
                Ok(()) => {
                    let msg = if target {
                        "Start with Windows enabled"
                    } else {
                        "Start with Windows disabled"
                    };
                    APP_STATE.with(|cell| {
                        if let Some(state) = cell.borrow().as_ref() {
                            if let Some(tray) = &state.tray {
                                tray.show_balloon("Startup Setting", msg);
                            }
                        }
                    });
                }
                Err(err) => {
                    APP_STATE.with(|cell| {
                        if let Some(state) = cell.borrow().as_ref() {
                            if let Some(tray) = &state.tray {
                                tray.show_balloon("Startup Error", &err);
                            }
                        }
                    });
                }
            }
        }
        TrayCommand::ConfigureGeminiKey => {
            if let Some(new_key) =
                settings_dialog::show_gemini_key_dialog(hwnd, config_snapshot.gemini_api_key.as_deref())
            {
                let cleared = new_key.is_none();
                APP_STATE.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut() {
                        state.config.gemini_api_key = new_key;
                        let _ = config::save_config(&state.config);
                        if let Some(tray) = &state.tray {
                            let msg = if cleared {
                                "Gemini API key cleared"
                            } else {
                                "Gemini API key saved"
                            };
                            tray.show_balloon("Gemini API Settings", msg);
                        }
                    }
                });
            }
        }
        TrayCommand::CheckConnection => {
            let online = translate::check_online_connection();
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    if let Some(tray) = &state.tray {
                        let msg = if online {
                            "Online — Google Translate is reachable"
                        } else {
                            "Offline — Unable to reach Google Translate (fallback ready)"
                        };
                        tray.show_balloon("Connection Status", msg);
                    }
                }
            });
        }
        TrayCommand::Exit => {
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.exiting_via_menu = true;
                }
            });
            unsafe {
                PostQuitMessage(0);
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let tb_created = taskbar_created_msg();
    if tb_created != 0 && msg == tb_created {
        APP_STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                if let Some(tray) = &state.tray {
                    tray.re_add(&state.config);
                }
            }
        });
        return LRESULT(0);
    }

    match msg {
        WM_HOTKEY if wparam.0 as i32 == hotkey::HOTKEY_ID => {
            handle_hotkey(hwnd);
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                handle_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST_MSG if wparam.0 == PBT_APMRESUMEAUTOMATIC_VAL => {
            APP_STATE.with(|cell| {
                if let Some(state) = cell.borrow().as_ref() {
                    if let Some(tray) = &state.tray {
                        tray.ensure_present(&state.config);
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            let expected = APP_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .is_some_and(|s| s.exiting_via_menu)
            });
            if !expected {
                config::append_log("WM_DESTROY", "Host window destroyed unexpectedly");
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_host_window() -> Result<HWND, String> {
    unsafe {
        let hinstance = GetModuleHandleW(None)
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let class_name = to_wide_null("IST_HostWindow");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };

        if RegisterClassExW(&wc) == 0 {
            return Err("RegisterClassExW failed for host window".to_string());
        }

        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(to_wide_null("IST").as_ptr()),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed for host window: {e}"))
    }
}

fn main() {
    install_panic_hook();

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let _instance_guard = match acquire_single_instance_mutex() {
        SingleInstance::AlreadyRunning => return,
        SingleInstance::Acquired(guard) => Some(guard),
        SingleInstance::Unavailable => None,
    };

    // Initialize WinRT STA once for the UI thread and keep it alive for process lifetime
    // so `windows::core::FactoryCache` statics never reference an uninitialized apartment.
    let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };

    let cfg = config::load_config();
    let hwnd = match create_host_window() {
        Ok(h) => h,
        Err(err) => {
            config::append_log("STARTUP", &err);
            return;
        }
    };

    let tray = TrayIcon::new(hwnd, &cfg).ok();
    if let Err(err) = hotkey::register_hotkey(hwnd, hotkey::HOTKEY_ID, &cfg.hotkey) {
        if let Some(ref t) = tray {
            t.show_balloon("Hotkey Registration Failed", &err);
        }
    }

    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(AppState {
            config: cfg,
            tray,
            busy: false,
            exiting_via_menu: false,
        });
    });

    unsafe {
        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                if ret.0 < 0 {
                    config::append_log("MSG_LOOP", "GetMessageW returned -1");
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        hotkey::unregister_hotkey(hwnd, hotkey::HOTKEY_ID);
        APP_STATE.with(|cell| {
            *cell.borrow_mut() = None;
        });
        let _ = DestroyWindow(hwnd);
    }
}
