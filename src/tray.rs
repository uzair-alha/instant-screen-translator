use std::cell::RefCell;
use std::mem::size_of;
use std::sync::Once;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, ValidateRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, LoadCursorW, LoadIconW, PostQuitMessage, RegisterClassExW, SetCursor,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    GWLP_USERDATA, HICON, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDI_APPLICATION, MSG, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_DESTROY, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::hotkey::hotkey_presets;
use crate::types::{AppConfig, SourceLanguage, TargetLanguage, TrayCommand};

pub const WM_TRAY_ICON: u32 = WM_APP + 1;
const TRAY_ICON_ID: u32 = 1;

const MENU_CLASS_NAME: &str = "IST_DarkTrayMenu";
const SUBMENU_CLASS_NAME: &str = "IST_DarkTraySubmenu";
const MENU_W: i32 = 280;
const SUBMENU_W: i32 = 220;
const HEADER_H: f32 = 38.0;
const ITEM_H: f32 = 32.0;
const SUB_ITEM_H: f32 = 30.0;
const DIVIDER_H: f32 = 9.0;
const PAD_V: f32 = 6.0;

static REGISTER_MENU_CLASSES: Once = Once::new();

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

pub(crate) fn load_app_icon() -> Result<HICON, String> {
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

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn write_wide_buf(buf: &mut [u16], text: &str) {
    buf.fill(0);
    let max_len = buf.len().saturating_sub(1);
    for (dst, src) in buf.iter_mut().take(max_len).zip(text.encode_utf16()) {
        *dst = src;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubmenuKind {
    Source,
    Target,
    Hotkey,
}

enum MenuEntry {
    Submenu {
        label: String,
        kind: SubmenuKind,
    },
    Action {
        label: &'static str,
        checked: bool,
        danger: bool,
        cmd: TrayCommand,
    },
    Divider,
}

struct SubmenuItem {
    label: String,
    checked: bool,
    cmd: TrayCommand,
}

struct MenuRow {
    rect: D2D_RECT_F,
    entry_idx: usize,
}

struct TrayMenuState {
    _d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    main_target: ID2D1HwndRenderTarget,
    icon_bitmap: Option<ID2D1Bitmap>,
    sub_hwnd: HWND,
    sub_target: ID2D1HwndRenderTarget,
    work_rect: RECT,
    main_pos: (i32, i32),
    main_h: i32,
    entries: Vec<MenuEntry>,
    rows: Vec<MenuRow>,
    hovered_row: Option<usize>,
    open_submenu: Option<(SubmenuKind, usize)>,
    sub_items: Vec<SubmenuItem>,
    sub_hovered: Option<usize>,
    source_items: Vec<SubmenuItem>,
    target_items: Vec<SubmenuItem>,
    hotkey_items: Vec<SubmenuItem>,
    selected: Option<TrayCommand>,
    done: bool,
}

impl TrayMenuState {
    fn create_text_format(
        &self,
        size: f32,
        bold: bool,
        center_h: bool,
    ) -> Result<IDWriteTextFormat, String> {
        unsafe {
            let family = to_wide_null("Segoe UI");
            let locale = to_wide_null("en-US");
            let fmt = self
                .dwrite_factory
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    if bold {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
                .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
            let _ = fmt.SetTextAlignment(if center_h {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            Ok(fmt)
        }
    }

    fn paint_main(&self) {
        unsafe {
            let t = &self.main_target;
            t.BeginDraw();
            t.Clear(Some(&D2D1_COLOR_F {
                r: 0.071,
                g: 0.078,
                b: 0.102,
                a: 1.0,
            }));

            let (
                Ok(border_brush),
                Ok(hover_brush),
                Ok(danger_hover_brush),
                Ok(accent_brush),
                Ok(text_brush),
                Ok(muted_brush),
                Ok(danger_brush),
            ) = (
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.94, g: 0.27, b: 0.27, a: 0.22 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.055, g: 0.647, b: 0.914, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.96, g: 0.97, b: 0.99, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.62, g: 0.67, b: 0.76, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.98, g: 0.45, b: 0.45, a: 1.0 }, None),
            ) else {
                let _ = t.EndDraw(None, None);
                return;
            };

            let w = MENU_W as f32;
            let h = self.main_h as f32;
            t.DrawRectangle(
                &D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: w - 0.5,
                    bottom: h - 0.5,
                },
                &border_brush,
                1.0,
                None,
            );

            // Header with IST logo + title
            if let Some(bmp) = &self.icon_bitmap {
                t.DrawBitmap(
                    bmp,
                    Some(&D2D_RECT_F {
                        left: 14.0,
                        top: 9.0,
                        right: 34.0,
                        bottom: 29.0,
                    }),
                    1.0,
                    windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            if let Ok(hdr_fmt) = self.create_text_format(12.5, true, false) {
                let title = to_wide("Instant Screen Translator");
                t.DrawText(
                    &title,
                    &hdr_fmt,
                    &D2D_RECT_F {
                        left: 42.0,
                        top: 4.0,
                        right: w - 12.0,
                        bottom: HEADER_H - 2.0,
                    },
                    &text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            t.DrawLine(
                D2D_POINT_2F { x: 10.0, y: HEADER_H },
                D2D_POINT_2F { x: w - 10.0, y: HEADER_H },
                &border_brush,
                1.0,
                None,
            );

            let item_fmt = self.create_text_format(13.0, false, false);
            let icon_fmt = self.create_text_format(12.5, true, true);

            for (row_idx, row) in self.rows.iter().enumerate() {
                let entry = &self.entries[row.entry_idx];
                match entry {
                    MenuEntry::Divider => {
                        let dy = (row.rect.top + row.rect.bottom) * 0.5;
                        t.DrawLine(
                            D2D_POINT_2F { x: 12.0, y: dy },
                            D2D_POINT_2F { x: w - 12.0, y: dy },
                            &border_brush,
                            1.0,
                            None,
                        );
                    }
                    MenuEntry::Submenu { label, .. } => {
                        let active = self.hovered_row == Some(row_idx)
                            || self.open_submenu.is_some_and(|(_, r)| r == row_idx);
                        if active {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: row.rect,
                                radiusX: 6.0,
                                radiusY: 6.0,
                            };
                            t.FillRoundedRectangle(&rr, &hover_brush);
                        }
                        if let Ok(ref fmt) = item_fmt {
                            let lw = to_wide(label);
                            t.DrawText(
                                &lw,
                                fmt,
                                &D2D_RECT_F {
                                    left: row.rect.left + 26.0,
                                    top: row.rect.top,
                                    right: row.rect.right - 22.0,
                                    bottom: row.rect.bottom,
                                },
                                &text_brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        if let Ok(ref ifmt) = icon_fmt {
                            let arrow = to_wide("›");
                            t.DrawText(
                                &arrow,
                                ifmt,
                                &D2D_RECT_F {
                                    left: row.rect.right - 22.0,
                                    top: row.rect.top,
                                    right: row.rect.right - 4.0,
                                    bottom: row.rect.bottom,
                                },
                                &muted_brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                    MenuEntry::Action {
                        label,
                        checked,
                        danger,
                        ..
                    } => {
                        if self.hovered_row == Some(row_idx) {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: row.rect,
                                radiusX: 6.0,
                                radiusY: 6.0,
                            };
                            t.FillRoundedRectangle(
                                &rr,
                                if *danger {
                                    &danger_hover_brush
                                } else {
                                    &hover_brush
                                },
                            );
                        }
                        if *checked {
                            if let Ok(ref ifmt) = icon_fmt {
                                let ck = to_wide("✓");
                                t.DrawText(
                                    &ck,
                                    ifmt,
                                    &D2D_RECT_F {
                                        left: row.rect.left + 4.0,
                                        top: row.rect.top,
                                        right: row.rect.left + 24.0,
                                        bottom: row.rect.bottom,
                                    },
                                    &accent_brush,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                        }
                        if let Ok(ref fmt) = item_fmt {
                            let lw = to_wide(label);
                            t.DrawText(
                                &lw,
                                fmt,
                                &D2D_RECT_F {
                                    left: row.rect.left + 26.0,
                                    top: row.rect.top,
                                    right: row.rect.right - 10.0,
                                    bottom: row.rect.bottom,
                                },
                                if *danger && self.hovered_row == Some(row_idx) {
                                    &danger_brush
                                } else if *danger {
                                    &muted_brush
                                } else {
                                    &text_brush
                                },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                }
            }

            let _ = t.EndDraw(None, None);
        }
    }

    fn paint_submenu(&self) {
        if self.open_submenu.is_none() || self.sub_items.is_empty() {
            return;
        }
        unsafe {
            let t = &self.sub_target;
            let sub_h = (PAD_V * 2.0 + self.sub_items.len() as f32 * SUB_ITEM_H) as f32;
            t.BeginDraw();
            t.Clear(Some(&D2D1_COLOR_F {
                r: 0.071,
                g: 0.078,
                b: 0.102,
                a: 1.0,
            }));

            let (Ok(border_brush), Ok(hover_brush), Ok(accent_brush), Ok(text_brush)) = (
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.055, g: 0.647, b: 0.914, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.96, g: 0.97, b: 0.99, a: 1.0 }, None),
            ) else {
                let _ = t.EndDraw(None, None);
                return;
            };

            let w = SUBMENU_W as f32;
            t.DrawRectangle(
                &D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: w - 0.5,
                    bottom: sub_h - 0.5,
                },
                &border_brush,
                1.0,
                None,
            );

            let item_fmt = self.create_text_format(13.0, false, false);
            let icon_fmt = self.create_text_format(12.5, true, true);

            for (idx, item) in self.sub_items.iter().enumerate() {
                let top = PAD_V + idx as f32 * SUB_ITEM_H;
                let rect = D2D_RECT_F {
                    left: 6.0,
                    top,
                    right: w - 6.0,
                    bottom: top + SUB_ITEM_H,
                };
                if self.sub_hovered == Some(idx) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect,
                        radiusX: 6.0,
                        radiusY: 6.0,
                    };
                    t.FillRoundedRectangle(&rr, &hover_brush);
                }
                if item.checked {
                    if let Ok(ref ifmt) = icon_fmt {
                        let ck = to_wide("✓");
                        t.DrawText(
                            &ck,
                            ifmt,
                            &D2D_RECT_F {
                                left: rect.left + 4.0,
                                top: rect.top,
                                right: rect.left + 24.0,
                                bottom: rect.bottom,
                            },
                            &accent_brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
                if let Ok(ref fmt) = item_fmt {
                    let lw = to_wide(&item.label);
                    t.DrawText(
                        &lw,
                        fmt,
                        &D2D_RECT_F {
                            left: rect.left + 26.0,
                            top: rect.top,
                            right: rect.right - 8.0,
                            bottom: rect.bottom,
                        },
                        &text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            let _ = t.EndDraw(None, None);
        }
    }

    fn open_submenu_for(&mut self, kind: SubmenuKind, row_idx: usize) {
        if self.open_submenu == Some((kind, row_idx)) {
            return;
        }
        let items = match kind {
            SubmenuKind::Source => &self.source_items,
            SubmenuKind::Target => &self.target_items,
            SubmenuKind::Hotkey => &self.hotkey_items,
        };
        self.sub_items = items
            .iter()
            .map(|i| SubmenuItem {
                label: i.label.clone(),
                checked: i.checked,
                cmd: i.cmd.clone(),
            })
            .collect();
        self.open_submenu = Some((kind, row_idx));
        self.sub_hovered = None;

        let sub_h = (PAD_V * 2.0 + self.sub_items.len() as f32 * SUB_ITEM_H).round() as i32;
        let row_top = self.rows[row_idx].rect.top.round() as i32;

        let right_x = self.main_pos.0 + MENU_W + 4;
        let left_x = self.main_pos.0 - SUBMENU_W - 4;
        let sx = if right_x + SUBMENU_W <= self.work_rect.right - 4 {
            right_x
        } else {
            left_x.max(self.work_rect.left + 4)
        };
        let sy = (self.main_pos.1 + row_top - PAD_V as i32).clamp(
            self.work_rect.top + 4,
            (self.work_rect.bottom - 4 - sub_h).max(self.work_rect.top + 4),
        );

        unsafe {
            let _ = self.sub_target.Resize(&D2D_SIZE_U {
                width: SUBMENU_W as u32,
                height: sub_h as u32,
            });
            let _ = SetWindowPos(
                self.sub_hwnd,
                HWND_TOPMOST,
                sx,
                sy,
                SUBMENU_W,
                sub_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.paint_submenu();
    }

    fn close_submenu(&mut self) {
        if self.open_submenu.is_some() {
            self.open_submenu = None;
            self.sub_hovered = None;
            unsafe {
                let _ = ShowWindow(self.sub_hwnd, SW_HIDE);
            }
        }
    }
}

fn ensure_menu_classes() -> Result<(), String> {
    let mut err: Option<String> = None;
    REGISTER_MENU_CLASSES.call_once(|| unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            err = Some("GetModuleHandleW failed".to_string());
            return;
        };
        let main_cls = to_wide_null(MENU_CLASS_NAME);
        let wc_main = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(menu_wnd_proc),
            hInstance: HINSTANCE::from(hinst),
            lpszClassName: PCWSTR(main_cls.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc_main) == 0 {
            err = Some("RegisterClassExW failed for tray menu".to_string());
            return;
        }

        let sub_cls = to_wide_null(SUBMENU_CLASS_NAME);
        let wc_sub = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(submenu_wnd_proc),
            hInstance: HINSTANCE::from(hinst),
            lpszClassName: PCWSTR(sub_cls.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc_sub) == 0 {
            err = Some("RegisterClassExW failed for tray submenu".to_string());
        }
    });
    if let Some(e) = err {
        Err(e)
    } else {
        Ok(())
    }
}

fn lparam_to_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn apply_rounded_corners(hwnd: HWND) {
    unsafe {
        let pref: i32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33), // DWMWA_WINDOW_CORNER_PREFERENCE
            &pref as *const i32 as *const _,
            size_of::<i32>() as u32,
        );
    }
}

unsafe extern "system" fn menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<TrayMenuState>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cell = &*ptr;
    let Ok(mut state) = cell.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    match msg {
        WM_PAINT => {
            state.paint_main();
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let cursor_id = if state.hovered_row.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(hcur) = LoadCursorW(None, cursor_id) {
                SetCursor(hcur);
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_to_xy(lparam);
            let mut new_hover = None;
            for (idx, row) in state.rows.iter().enumerate() {
                if !matches!(state.entries[row.entry_idx], MenuEntry::Divider)
                    && x >= row.rect.left
                    && x <= row.rect.right
                    && y >= row.rect.top
                    && y <= row.rect.bottom
                {
                    new_hover = Some(idx);
                    break;
                }
            }
            if state.hovered_row != new_hover {
                state.hovered_row = new_hover;
                if let Some(r_idx) = new_hover {
                    let entry_idx = state.rows[r_idx].entry_idx;
                    if let MenuEntry::Submenu { kind, .. } = state.entries[entry_idx] {
                        state.open_submenu_for(kind, r_idx);
                    } else {
                        state.close_submenu();
                    }
                }
                state.paint_main();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_to_xy(lparam);
            for (idx, row) in state.rows.iter().enumerate() {
                if x >= row.rect.left
                    && x <= row.rect.right
                    && y >= row.rect.top
                    && y <= row.rect.bottom
                {
                    match &state.entries[row.entry_idx] {
                        MenuEntry::Submenu { kind, .. } => {
                            let k = *kind;
                            state.open_submenu_for(k, idx);
                            state.paint_main();
                        }
                        MenuEntry::Action { cmd, .. } => {
                            state.selected = Some(cmd.clone());
                            state.done = true;
                        }
                        MenuEntry::Divider => {}
                    }
                    break;
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            if state.open_submenu.is_some() {
                state.close_submenu();
                state.paint_main();
            } else {
                state.done = true;
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let activating = HWND(lparam.0 as *mut core::ffi::c_void);
                if activating != state.sub_hwnd {
                    state.done = true;
                }
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            let gained = HWND(wparam.0 as *mut core::ffi::c_void);
            if gained != state.sub_hwnd {
                state.done = true;
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            state.done = true;
            LRESULT(0)
        }
        _ => {
            drop(state);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe extern "system" fn submenu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<TrayMenuState>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cell = &*ptr;
    let Ok(mut state) = cell.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    match msg {
        WM_PAINT => {
            state.paint_submenu();
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let cursor_id = if state.sub_hovered.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            if let Ok(hcur) = LoadCursorW(None, cursor_id) {
                SetCursor(hcur);
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_to_xy(lparam);
            let mut new_hover = None;
            if x >= 6.0 && x <= (SUBMENU_W as f32) - 6.0 && y >= PAD_V {
                let idx = ((y - PAD_V) / SUB_ITEM_H).floor() as usize;
                if idx < state.sub_items.len() {
                    new_hover = Some(idx);
                }
            }
            if state.sub_hovered != new_hover {
                state.sub_hovered = new_hover;
                state.paint_submenu();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (_x, y) = lparam_to_xy(lparam);
            if y >= PAD_V {
                let idx = ((y - PAD_V) / SUB_ITEM_H).floor() as usize;
                if let Some(item) = state.sub_items.get(idx) {
                    state.selected = Some(item.cmd.clone());
                    state.done = true;
                }
            }
            LRESULT(0)
        }
        _ => {
            drop(state);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

/// Displays the dark midnight-navy right-click System Tray menu and returns the selected command.
pub fn show_context_menu(_hwnd: HWND, config: &AppConfig) -> Option<TrayCommand> {
    if ensure_menu_classes().is_err() {
        return None;
    }

    let active_target = TargetLanguage::from_code(&config.target_language);
    let entries = vec![
        MenuEntry::Submenu {
            label: format!("Source Language ({})", config.source_language.short_name()),
            kind: SubmenuKind::Source,
        },
        MenuEntry::Submenu {
            label: format!("Target Language ({})", active_target.short_name()),
            kind: SubmenuKind::Target,
        },
        MenuEntry::Submenu {
            label: format!("Hotkey ({})", config.hotkey.label),
            kind: SubmenuKind::Hotkey,
        },
        MenuEntry::Divider,
        MenuEntry::Action {
            label: "Offline Mode",
            checked: config.offline_mode,
            danger: false,
            cmd: TrayCommand::ToggleOfflineMode,
        },
        MenuEntry::Action {
            label: "Start with Windows",
            checked: crate::startup::is_start_with_windows_enabled(),
            danger: false,
            cmd: TrayCommand::ToggleStartWithWindows,
        },
        MenuEntry::Action {
            label: "Gemini API Settings...",
            checked: config
                .gemini_api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty()),
            danger: false,
            cmd: TrayCommand::ConfigureGeminiKey,
        },
        MenuEntry::Action {
            label: "Check Connection Status",
            checked: false,
            danger: false,
            cmd: TrayCommand::CheckConnection,
        },
        MenuEntry::Divider,
        MenuEntry::Action {
            label: "Exit",
            checked: false,
            danger: true,
            cmd: TrayCommand::Exit,
        },
    ];

    let mut rows = Vec::with_capacity(entries.len());
    let mut cur_y = HEADER_H + PAD_V;
    for (idx, entry) in entries.iter().enumerate() {
        let h = match entry {
            MenuEntry::Divider => DIVIDER_H,
            _ => ITEM_H,
        };
        rows.push(MenuRow {
            rect: D2D_RECT_F {
                left: 6.0,
                top: cur_y,
                right: (MENU_W as f32) - 6.0,
                bottom: cur_y + h,
            },
            entry_idx: idx,
        });
        cur_y += h;
    }
    let main_h = (cur_y + PAD_V).round() as i32;

    let source_items: Vec<SubmenuItem> = SourceLanguage::ALL
        .iter()
        .map(|&lang| SubmenuItem {
            label: lang.display_name().to_string(),
            checked: config.source_language == lang,
            cmd: TrayCommand::SetSourceLanguage(lang),
        })
        .collect();
    let target_items: Vec<SubmenuItem> = TargetLanguage::ALL
        .iter()
        .map(|&tlang| SubmenuItem {
            label: tlang.display_name().to_string(),
            checked: active_target == tlang,
            cmd: TrayCommand::SetTargetLanguage(tlang.as_code().to_string()),
        })
        .collect();
    let hotkey_items: Vec<SubmenuItem> = hotkey_presets()
        .into_iter()
        .map(|preset| SubmenuItem {
            label: preset.label.clone(),
            checked: config.hotkey.vk_code == preset.vk_code
                && config.hotkey.modifiers == preset.modifiers,
            cmd: TrayCommand::SetHotkey(preset),
        })
        .collect();

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work_rect = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            }
        };

        let mx = pt.x.clamp(
            work_rect.left + 4,
            (work_rect.right - 4 - MENU_W).max(work_rect.left + 4),
        );
        let my = if pt.y - main_h >= work_rect.top + 4 {
            pt.y - main_h
        } else {
            pt.y.clamp(
                work_rect.top + 4,
                (work_rect.bottom - 4 - main_h).max(work_rect.top + 4),
            )
        };

        let main_cls = to_wide_null(MENU_CLASS_NAME);
        let sub_cls = to_wide_null(SUBMENU_CLASS_NAME);
        let title = to_wide_null("IST Menu");

        let Ok(main_hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(main_cls.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            mx,
            my,
            MENU_W,
            main_h,
            None,
            None,
            hinst,
            None,
        ) else {
            return None;
        };

        let Ok(sub_hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            PCWSTR(sub_cls.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            mx,
            my,
            SUBMENU_W,
            100,
            None,
            None,
            hinst,
            None,
        ) else {
            let _ = DestroyWindow(main_hwnd);
            return None;
        };

        apply_rounded_corners(main_hwnd);
        apply_rounded_corners(sub_hwnd);

        let Ok(d2d_factory) = D2D1CreateFactory::<ID2D1Factory>(
            D2D1_FACTORY_TYPE_SINGLE_THREADED,
            None,
        ) else {
            let _ = DestroyWindow(sub_hwnd);
            let _ = DestroyWindow(main_hwnd);
            return None;
        };
        let Ok(dwrite_factory) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)
        else {
            let _ = DestroyWindow(sub_hwnd);
            let _ = DestroyWindow(main_hwnd);
            return None;
        };
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let Ok(main_target) = d2d_factory.CreateHwndRenderTarget(
            &rt_props,
            &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: main_hwnd,
                pixelSize: D2D_SIZE_U {
                    width: MENU_W as u32,
                    height: main_h as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            },
        ) else {
            let _ = DestroyWindow(sub_hwnd);
            let _ = DestroyWindow(main_hwnd);
            return None;
        };
        let Ok(sub_target) = d2d_factory.CreateHwndRenderTarget(
            &rt_props,
            &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: sub_hwnd,
                pixelSize: D2D_SIZE_U {
                    width: SUBMENU_W as u32,
                    height: 100,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            },
        ) else {
            let _ = DestroyWindow(sub_hwnd);
            let _ = DestroyWindow(main_hwnd);
            return None;
        };

        let icon_bitmap = crate::settings_dialog::create_app_icon_bitmap(&main_target, 20);

        let state = RefCell::new(TrayMenuState {
            _d2d_factory: d2d_factory,
            dwrite_factory,
            main_target,
            icon_bitmap,
            sub_hwnd,
            sub_target,
            work_rect,
            main_pos: (mx, my),
            main_h,
            entries,
            rows,
            hovered_row: None,
            open_submenu: None,
            sub_items: Vec::new(),
            sub_hovered: None,
            source_items,
            target_items,
            hotkey_items,
            selected: None,
            done: false,
        });

        let state_ptr = &state as *const RefCell<TrayMenuState> as isize;
        SetWindowLongPtrW(main_hwnd, GWLP_USERDATA, state_ptr);
        SetWindowLongPtrW(sub_hwnd, GWLP_USERDATA, state_ptr);

        let _ = ShowWindow(main_hwnd, SW_SHOW);
        let _ = SetForegroundWindow(main_hwnd);
        state.borrow().paint_main();

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                if ret.0 == 0 {
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if state.borrow().done {
                break;
            }
        }

        SetWindowLongPtrW(sub_hwnd, GWLP_USERDATA, 0);
        SetWindowLongPtrW(main_hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(sub_hwnd);
        let _ = DestroyWindow(main_hwnd);
        state.into_inner().selected
    }
}
