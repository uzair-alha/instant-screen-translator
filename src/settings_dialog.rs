use std::cell::RefCell;
use std::sync::Once;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, GetDC, GetDIBits, ReleaseDC, SetBkColor,
    SetTextColor, ValidateRect, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, DIB_RGB_COLORS, FF_DONTCARE, HBRUSH, HDC,
    HFONT, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetIconInfo, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, LoadCursorW, LoadImageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetCursor, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TranslateMessage,
    ES_AUTOHSCROLL, ES_PASSWORD, GWLP_USERDATA, HICON, HMENU, ICONINFO, ICON_BIG, ICON_SMALL,
    IDC_ARROW, IDC_HAND, IMAGE_ICON, LR_SHARED, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_CLOSE,
    WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT,
    WM_SETCURSOR, WM_SETFONT, WM_SETICON, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const DIALOG_CLASS_NAME: &str = "IST_GeminiSettingsDialog";
const CLIENT_W: i32 = 460;
const CLIENT_H: i32 = 232;
const ID_EDIT: usize = 100;
const EM_SETPASSWORDCHAR_MSG: u32 = 0x00CC;

static REGISTER_DIALOG_CLASS: Once = Once::new();

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn point_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn lparam_to_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn link_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 24.0,
        top: 72.0,
        right: 360.0,
        bottom: 94.0,
    }
}

fn show_btn_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 396.0,
        top: 113.0,
        right: 432.0,
        bottom: 143.0,
    }
}

fn cancel_btn_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 200.0,
        top: 174.0,
        right: 274.0,
        bottom: 210.0,
    }
}

fn clear_btn_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 284.0,
        top: 174.0,
        right: 356.0,
        bottom: 210.0,
    }
}

fn save_btn_rect() -> D2D_RECT_F {
    D2D_RECT_F {
        left: 366.0,
        top: 174.0,
        right: 440.0,
        bottom: 210.0,
    }
}

fn ensure_dialog_class() -> Result<(), String> {
    let mut err: Option<String> = None;
    REGISTER_DIALOG_CLASS.call_once(|| unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            err = Some("GetModuleHandleW failed".to_string());
            return;
        };
        let app_icon = crate::tray::load_app_icon().unwrap_or_default();
        let class_name = to_wide_null(DIALOG_CLASS_NAME);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(dialog_wnd_proc),
            hInstance: HINSTANCE::from(hinst),
            hIcon: app_icon,
            hIconSm: app_icon,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            err = Some("RegisterClassExW failed for settings dialog".to_string());
        }
    });
    if let Some(e) = err {
        Err(e)
    } else {
        Ok(())
    }
}

pub(crate) unsafe fn create_app_icon_bitmap(
    target: &ID2D1HwndRenderTarget,
    size: i32,
) -> Option<ID2D1Bitmap> {
    let hinst = GetModuleHandleW(None).ok()?;
    let hicon_handle = LoadImageW(
        hinst,
        PCWSTR(1usize as *const u16),
        IMAGE_ICON,
        size,
        size,
        LR_SHARED,
    )
    .ok()?;
    let hicon = HICON(hicon_handle.0);

    let mut ii = ICONINFO::default();
    if GetIconInfo(hicon, &mut ii).is_err() {
        return None;
    }

    let mut bmp = BITMAP::default();
    let got_obj = windows::Win32::Graphics::Gdi::GetObjectW(
        ii.hbmColor,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut BITMAP as *mut _),
    );
    if got_obj == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask);
        }
        return None;
    }

    let w = bmp.bmWidth as u32;
    let h = bmp.bmHeight as u32;
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let hdc = GetDC(None);
    let lines = GetDIBits(
        hdc,
        ii.hbmColor,
        0,
        h,
        Some(pixels.as_mut_ptr() as *mut _),
        &mut bi,
        DIB_RGB_COLORS,
    );
    let _ = ReleaseDC(None, hdc);

    if !ii.hbmColor.is_invalid() {
        let _ = DeleteObject(ii.hbmColor);
    }
    if !ii.hbmMask.is_invalid() {
        let _ = DeleteObject(ii.hbmMask);
    }

    if lines == 0 {
        return None;
    }

    // Premultiply alpha for D2D1_ALPHA_MODE_PREMULTIPLIED
    for px in pixels.chunks_exact_mut(4) {
        let a = px[3] as u32;
        px[0] = ((px[0] as u32 * a) / 255) as u8;
        px[1] = ((px[1] as u32 * a) / 255) as u8;
        px[2] = ((px[2] as u32 * a) / 255) as u8;
    }

    let bmp_props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };

    target
        .CreateBitmap(
            D2D_SIZE_U {
                width: w,
                height: h,
            },
            Some(pixels.as_ptr() as *const _),
            w * 4,
            &bmp_props,
        )
        .ok()
}

struct DialogState {
    _d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    target: ID2D1HwndRenderTarget,
    icon_bitmap: Option<ID2D1Bitmap>,
    edit_hwnd: HWND,
    edit_bg_brush: HBRUSH,
    show_key: bool,
    hover_pos: (f32, f32),
    result: Option<Option<String>>,
    done: bool,
}

impl DialogState {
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

    fn draw_eye_icon(
        &self,
        rect: D2D_RECT_F,
        visible: bool,
        brush: &ID2D1SolidColorBrush,
        bg_brush: &ID2D1SolidColorBrush,
    ) {
        unsafe {
            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let t = &self.target;

            if let Ok(geom) = self._d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    let left_pt = D2D_POINT_2F { x: cx - 9.0, y: cy };
                    let right_pt = D2D_POINT_2F { x: cx + 9.0, y: cy };
                    sink.BeginFigure(left_pt, D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: cx - 4.0, y: cy - 6.5 },
                        point2: D2D_POINT_2F { x: cx + 4.0, y: cy - 6.5 },
                        point3: right_pt,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: cx + 4.0, y: cy + 6.5 },
                        point2: D2D_POINT_2F { x: cx - 4.0, y: cy + 6.5 },
                        point3: left_pt,
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    t.DrawGeometry(&geom, brush, 1.5, None);
                }
            }

            let pupil = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 2.5,
                radiusY: 2.5,
            };
            t.FillEllipse(&pupil, brush);

            if !visible {
                let p1 = D2D_POINT_2F {
                    x: cx - 7.5,
                    y: cy + 6.5,
                };
                let p2 = D2D_POINT_2F {
                    x: cx + 7.5,
                    y: cy - 6.5,
                };
                t.DrawLine(p1, p2, bg_brush, 3.2, None);
                t.DrawLine(p1, p2, brush, 1.6, None);
            }
        }
    }

    fn paint(&self) {
        unsafe {
            let t = &self.target;
            t.BeginDraw();
            t.Clear(Some(&D2D1_COLOR_F {
                r: 0.071,
                g: 0.078,
                b: 0.102,
                a: 1.0,
            }));

            let (
                Ok(card_brush),
                Ok(input_bg),
                Ok(border_brush),
                Ok(accent_brush),
                Ok(hover_brush),
                Ok(text_brush),
                Ok(muted_brush),
                Ok(link_brush),
            ) = (
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.09, g: 0.10, b: 0.13, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.043, g: 0.051, b: 0.071, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.055, g: 0.647, b: 0.914, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.96, g: 0.97, b: 0.99, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.62, g: 0.67, b: 0.76, a: 1.0 }, None),
                t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.220, g: 0.741, b: 0.973, a: 1.0 }, None),
            ) else {
                let _ = t.EndDraw(None, None);
                return;
            };

            // Header IST logo
            if let Some(bmp) = &self.icon_bitmap {
                let icon_rect = D2D_RECT_F {
                    left: 24.0,
                    top: 20.0,
                    right: 64.0,
                    bottom: 60.0,
                };
                t.DrawBitmap(
                    bmp,
                    Some(&icon_rect),
                    1.0,
                    windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }

            if let Ok(title_fmt) = self.create_text_format(17.0, true, false) {
                let r = D2D_RECT_F {
                    left: 76.0,
                    top: 19.0,
                    right: 436.0,
                    bottom: 42.0,
                };
                let w = to_wide("Gemini API Settings");
                t.DrawText(&w, &title_fmt, &r, &text_brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }

            if let Ok(sub_fmt) = self.create_text_format(12.0, false, false) {
                let r = D2D_RECT_F {
                    left: 76.0,
                    top: 42.0,
                    right: 436.0,
                    bottom: 61.0,
                };
                let w = to_wide("Optional • Powers natural EN-S slang translation");
                t.DrawText(&w, &sub_fmt, &r, &muted_brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);

                let lr = link_rect();
                let lw = to_wide("Get a free key at aistudio.google.com/apikey ↗");
                t.DrawText(
                    &lw,
                    &sub_fmt,
                    &lr,
                    if point_in_rect(self.hover_pos.0, self.hover_pos.1, lr) {
                        &text_brush
                    } else {
                        &link_brush
                    },
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Rounded input container framing the borderless dark EDIT child
            let input_box = D2D_RECT_F {
                left: 20.0,
                top: 106.0,
                right: 440.0,
                bottom: 150.0,
            };
            let input_rr = D2D1_ROUNDED_RECT {
                rect: input_box,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            t.FillRoundedRectangle(&input_rr, &input_bg);
            t.DrawRoundedRectangle(&input_rr, &accent_brush, 1.2, None);

            // Eye toggle button (vector eye / eye-off)
            let sb = show_btn_rect();
            let sb_hovered = point_in_rect(self.hover_pos.0, self.hover_pos.1, sb);
            let sb_rr = D2D1_ROUNDED_RECT {
                rect: sb,
                radiusX: 7.0,
                radiusY: 7.0,
            };
            if sb_hovered {
                t.FillRoundedRectangle(&sb_rr, &hover_brush);
            }
            self.draw_eye_icon(
                sb,
                self.show_key,
                if sb_hovered { &text_brush } else { &muted_brush },
                &input_bg,
            );

            // Action buttons: Cancel, Clear, Save
            let btn_fmt = self.create_text_format(13.0, true, true);
            for (rect, label, is_primary) in [
                (cancel_btn_rect(), "Cancel", false),
                (clear_btn_rect(), "Clear", false),
                (save_btn_rect(), "Save", true),
            ] {
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                let hovered = point_in_rect(self.hover_pos.0, self.hover_pos.1, rect);
                if is_primary {
                    let fill = if hovered { &link_brush } else { &accent_brush };
                    t.FillRoundedRectangle(&rr, fill);
                } else {
                    let fill = if hovered { &hover_brush } else { &card_brush };
                    t.FillRoundedRectangle(&rr, fill);
                    t.DrawRoundedRectangle(&rr, &border_brush, 1.0, None);
                }
                if let Ok(ref fmt) = btn_fmt {
                    let w = to_wide(label);
                    t.DrawText(&w, fmt, &rect, &text_brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
            }

            let _ = t.EndDraw(None, None);
        }
    }
}

unsafe fn read_edit_text(edit_hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(edit_hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    let copied = GetWindowTextW(edit_hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..copied as usize])
}

unsafe extern "system" fn dialog_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<DialogState>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cell = &*ptr;
    let Ok(mut state) = cell.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    match msg {
        WM_PAINT => {
            state.paint();
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
            SetTextColor(hdc, COLORREF(0x00FCF7F5));
            SetBkColor(hdc, COLORREF(0x00120D0B));
            LRESULT(state.edit_bg_brush.0 as isize)
        }
        WM_SETCURSOR => {
            let (hx, hy) = state.hover_pos;
            let over_interactive = point_in_rect(hx, hy, link_rect())
                || point_in_rect(hx, hy, show_btn_rect())
                || point_in_rect(hx, hy, cancel_btn_rect())
                || point_in_rect(hx, hy, clear_btn_rect())
                || point_in_rect(hx, hy, save_btn_rect());
            let cursor_id = if over_interactive { IDC_HAND } else { IDC_ARROW };
            if let Ok(hcur) = LoadCursorW(None, cursor_id) {
                SetCursor(hcur);
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            state.hover_pos = lparam_to_xy(lparam);
            state.paint();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_to_xy(lparam);
            if point_in_rect(x, y, link_rect()) {
                let op = to_wide_null("open");
                let url = to_wide_null("https://aistudio.google.com/apikey");
                let _ = ShellExecuteW(
                    hwnd,
                    PCWSTR(op.as_ptr()),
                    PCWSTR(url.as_ptr()),
                    None,
                    None,
                    SW_SHOW,
                );
                return LRESULT(0);
            }
            if point_in_rect(x, y, show_btn_rect()) {
                state.show_key = !state.show_key;
                let pw_char = if state.show_key { 0usize } else { '*' as usize };
                let edit_hwnd = state.edit_hwnd;
                state.paint();
                drop(state);
                let _ = SendMessageW(edit_hwnd, EM_SETPASSWORDCHAR_MSG, WPARAM(pw_char), LPARAM(0));
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(edit_hwnd, None, true);
                let _ = SetFocus(edit_hwnd);
                return LRESULT(0);
            }
            if point_in_rect(x, y, save_btn_rect()) {
                let text = read_edit_text(state.edit_hwnd).trim().to_string();
                state.result = Some(if text.is_empty() { None } else { Some(text) });
                state.done = true;
                return LRESULT(0);
            }
            if point_in_rect(x, y, clear_btn_rect()) {
                state.result = Some(None);
                state.done = true;
                return LRESULT(0);
            }
            if point_in_rect(x, y, cancel_btn_rect()) {
                state.result = None;
                state.done = true;
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            if (wparam.0 & 0xFFFF) == ID_EDIT {
                return LRESULT(0);
            }
            drop(state);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            state.result = None;
            state.done = true;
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

/// Shows a modern dark Direct2D modal dialog to configure or clear the optional Gemini API key.
/// Returns `None` if cancelled, `Some(None)` if cleared, or `Some(Some(key))` if saved.
pub fn show_gemini_key_dialog(
    parent: HWND,
    current_key: Option<&str>,
) -> Option<Option<String>> {
    if ensure_dialog_class().is_err() {
        return None;
    }

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        let class_name = to_wide_null(DIALOG_CLASS_NAME);
        let title = to_wide_null("Gemini API Settings");

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let ex_style = WS_EX_TOPMOST;
        let mut win_rect = RECT {
            left: 0,
            top: 0,
            right: CLIENT_W,
            bottom: CLIENT_H,
        };
        let _ = AdjustWindowRectEx(&mut win_rect, style, false, ex_style);
        let dlg_w = win_rect.right - win_rect.left;
        let dlg_h = win_rect.bottom - win_rect.top;

        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let x = ((screen_w - dlg_w) / 2).max(0);
        let y = ((screen_h - dlg_h) / 2).max(0);

        let Ok(dlg) = CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            dlg_w,
            dlg_h,
            parent,
            None,
            hinst,
            None,
        ) else {
            return None;
        };

        // Best-effort dark title bar on Windows 10/11 + title-bar icon
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            dlg,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        if let Ok(app_icon) = crate::tray::load_app_icon() {
            let _ = SendMessageW(dlg, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(app_icon.0 as isize));
            let _ = SendMessageW(dlg, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(app_icon.0 as isize));
        }

        let Ok(d2d_factory) = D2D1CreateFactory::<ID2D1Factory>(
            D2D1_FACTORY_TYPE_SINGLE_THREADED,
            None,
        ) else {
            let _ = DestroyWindow(dlg);
            return None;
        };
        let Ok(dwrite_factory) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)
        else {
            let _ = DestroyWindow(dlg);
            return None;
        };
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: dlg,
            pixelSize: D2D_SIZE_U {
                width: CLIENT_W as u32,
                height: CLIENT_H as u32,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let Ok(target) = d2d_factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) else {
            let _ = DestroyWindow(dlg);
            return None;
        };
        let icon_bitmap = create_app_icon_bitmap(&target, 40);

        let edit_cls = to_wide_null("EDIT");
        let init_txt = to_wide_null(current_key.unwrap_or(""));
        let Ok(edit_hwnd) = CreateWindowExW(
            Default::default(),
            PCWSTR(edit_cls.as_ptr()),
            PCWSTR(init_txt.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                    (ES_PASSWORD | ES_AUTOHSCROLL) as u32,
                ),
            32,
            119,
            356,
            20,
            dlg,
            HMENU(ID_EDIT as *mut core::ffi::c_void),
            hinst,
            None,
        ) else {
            let _ = DestroyWindow(dlg);
            return None;
        };

        let font_face = to_wide_null("Segoe UI");
        let edit_font: HFONT = CreateFontW(
            -15,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            DEFAULT_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(font_face.as_ptr()),
        );
        if !edit_font.is_invalid() {
            let _ = SendMessageW(edit_hwnd, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));
        }
        let edit_bg_brush = CreateSolidBrush(COLORREF(0x00120D0B));

        let state = RefCell::new(DialogState {
            _d2d_factory: d2d_factory,
            dwrite_factory,
            target,
            icon_bitmap,
            edit_hwnd,
            edit_bg_brush,
            show_key: false,
            hover_pos: (-1.0, -1.0),
            result: None,
            done: false,
        });
        SetWindowLongPtrW(dlg, GWLP_USERDATA, &state as *const RefCell<DialogState> as isize);

        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetForegroundWindow(dlg);
        let _ = SetFocus(edit_hwnd);
        state.borrow().paint();

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                if ret.0 == 0 {
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            if msg.message == WM_KEYDOWN {
                let vk = msg.wParam.0 as u16;
                if vk == VK_RETURN.0 {
                    let text = read_edit_text(edit_hwnd).trim().to_string();
                    let mut s = state.borrow_mut();
                    s.result = Some(if text.is_empty() { None } else { Some(text) });
                    s.done = true;
                } else if vk == VK_ESCAPE.0 {
                    let mut s = state.borrow_mut();
                    s.result = None;
                    s.done = true;
                } else {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if state.borrow().done {
                break;
            }
        }

        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        let _ = DestroyWindow(dlg);
        if !edit_bg_brush.is_invalid() {
            let _ = DeleteObject(edit_bg_brush);
        }
        if !edit_font.is_invalid() {
            let _ = DeleteObject(edit_font);
        }
        state.into_inner().result
    }
}
