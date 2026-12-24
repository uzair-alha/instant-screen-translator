use std::cell::RefCell;
use std::sync::Once;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE,
    DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_HIT_TEST_METRICS,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_END, VK_ESCAPE,
    VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, GWLP_USERDATA, IDC_ARROW, IDC_CROSS, IDC_HAND, LWA_ALPHA,
    MSG, SW_SHOW, WM_CHAR, WM_DESTROY, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::types::{
    InPlaceTranslation, RegionSelection, ScreenRect, ScreenSnapshot, SourceLanguage,
    TargetLanguage,
};

const OVERLAY_CLASS_NAME: &str = "IST_Direct2DOverlayWindow";
const TOAST_CLASS_NAME: &str = "IST_ToastOverlayWindow";
const TOAST_TIMER_ID: usize = 1;
const CARET_TIMER_ID: usize = 2;

static REGISTER_CLASSES: Once = Once::new();

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn argb_to_d2d(argb: u32, alpha_override: Option<f32>) -> D2D1_COLOR_F {
    let a = alpha_override.unwrap_or_else(|| ((argb >> 24) & 0xFF) as f32 / 255.0);
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r, g, b, a }
}

fn ensure_classes_registered() -> Result<(), String> {
    let mut init_err: Option<String> = None;
    REGISTER_CLASSES.call_once(|| unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            init_err = Some("GetModuleHandleW failed".to_string());
            return;
        };

        let overlay_class = to_wide_null(OVERLAY_CLASS_NAME);
        let wc_overlay = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(overlay_class.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc_overlay) == 0 {
            init_err = Some("RegisterClassExW failed for overlay window".to_string());
            return;
        }

        let toast_class = to_wide_null(TOAST_CLASS_NAME);
        let wc_toast = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(toast_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(toast_class.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc_toast) == 0 {
            init_err = Some("RegisterClassExW failed for toast window".to_string());
        }
    });

    if let Some(err) = init_err {
        Err(err)
    } else {
        Ok(())
    }
}

struct D2DContext {
    _d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    target: ID2D1HwndRenderTarget,
    bitmap: ID2D1Bitmap,
}

impl D2DContext {
    fn new(hwnd: HWND, snapshot: &ScreenSnapshot) -> Result<Self, String> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;

            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                    .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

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

            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: snapshot.width,
                    height: snapshot.height,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };

            let target = d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("CreateHwndRenderTarget failed: {e}"))?;

            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };

            let pitch = snapshot.width * 4;
            let bitmap = target
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: snapshot.width,
                        height: snapshot.height,
                    },
                    Some(snapshot.pixels.as_ptr() as *const _),
                    pitch,
                    &bmp_props,
                )
                .map_err(|e| format!("CreateBitmap failed: {e}"))?;

            Ok(Self {
                _d2d_factory: d2d_factory,
                dwrite_factory,
                target,
                bitmap,
            })
        }
    }

    fn create_brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush, String> {
        unsafe {
            self.target
                .CreateSolidColorBrush(&color, None)
                .map_err(|e| format!("CreateSolidColorBrush failed: {e}"))
        }
    }

    fn create_text_format(
        &self,
        font_size: f32,
        bold: bool,
        center_h: bool,
    ) -> Result<IDWriteTextFormat, String> {
        self.create_text_format_with_wrap(font_size, bold, center_h, true)
    }

    fn create_text_format_with_wrap(
        &self,
        font_size: f32,
        bold: bool,
        center_h: bool,
        wrap: bool,
    ) -> Result<IDWriteTextFormat, String> {
        self.create_text_format_styled(font_size, bold, center_h, wrap, DWRITE_FONT_STYLE_NORMAL)
    }

    fn create_text_format_styled(
        &self,
        font_size: f32,
        bold: bool,
        center_h: bool,
        wrap: bool,
        style: DWRITE_FONT_STYLE,
    ) -> Result<IDWriteTextFormat, String> {
        unsafe {
            let family = to_wide_null("Segoe UI");
            let locale = to_wide_null("en-US");
            let weight = if bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            };
            let format = self
                .dwrite_factory
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    weight,
                    style,
                    DWRITE_FONT_STRETCH_NORMAL,
                    font_size,
                    PCWSTR(locale.as_ptr()),
                )
                .map_err(|e| format!("CreateTextFormat failed: {e}"))?;

            let _ = format.SetTextAlignment(if center_h {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = format.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            Ok(format)
        }
    }

    fn measure_wrapped_height(
        &self,
        text: &str,
        font_size: f32,
        style: DWRITE_FONT_STYLE,
        width: f32,
        min_h: f32,
        max_h: f32,
    ) -> f32 {
        if text.is_empty() {
            return min_h;
        }
        unsafe {
            let Ok(fmt) = self.create_text_format_styled(font_size, false, false, true, style)
            else {
                return min_h;
            };
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let wide = to_wide(text);
            let Ok(layout) =
                self.dwrite_factory
                    .CreateTextLayout(&wide, &fmt, width.max(20.0), 4096.0)
            else {
                return min_h;
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                metrics.height.clamp(min_h, max_h)
            } else {
                min_h
            }
        }
    }
}

/// Returns the monitor rect (in virtual-screen physical pixels) where the cursor currently is,
/// converted to overlay-local coordinates (`origin_x/origin_y` subtracted).
fn active_monitor_local_rect(snapshot: &ScreenSnapshot) -> D2D_RECT_F {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let r = mi.rcMonitor;
                return D2D_RECT_F {
                    left: (r.left - snapshot.origin_x) as f32,
                    top: (r.top - snapshot.origin_y) as f32,
                    right: (r.right - snapshot.origin_x) as f32,
                    bottom: (r.bottom - snapshot.origin_y) as f32,
                };
            }
        }
    }
    D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: snapshot.width as f32,
        bottom: snapshot.height as f32,
    }
}

fn point_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveDropdown {
    None,
    Source,
    Target,
    ReplySource,
    ReplyTarget,
}

fn reply_source_options() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut opts = vec![("auto", "Auto", "Auto Detect")];
    for lang in TargetLanguage::ALL {
        opts.push((lang.as_code(), lang.short_name(), lang.display_name()));
    }
    opts
}

fn reply_code_short(code: &str) -> &'static str {
    if code.eq_ignore_ascii_case("auto") {
        "Auto"
    } else {
        TargetLanguage::from_code(code).short_name()
    }
}

fn reply_placeholder(reply_src: &str) -> &'static str {
    match reply_src.trim().to_ascii_lowercase().as_str() {
        "id" => "Ketik teks di sini...",
        "ja" => "ここにテキストを入力...",
        "zh-cn" | "zh" | "zh-hans" => "在此输入文本...",
        "ko" => "여기에 텍스트를 입력하세요...",
        "ar" | "ar-sa" => "اكتب النص هنا...",
        "en" | "en-slang" | "en-s" | "auto" => "Type text here...",
        _ => "Type text here...",
    }
}

enum OverlayMode<'a> {
    Select {
        source: SourceLanguage,
        target: String,
        offline_mode: bool,
        gemini_api_key: Option<String>,
        dropdown: ActiveDropdown,
        dragging: bool,
        drag_start: (i32, i32),
        drag_end: (i32, i32),
        hover_pos: (f32, f32),
        monitor_rect: D2D_RECT_F,
        pill_offset: (f32, f32),
        dragging_pill: bool,
        pill_drag_anchor: (i32, i32),
        pill_drag_start_offset: (f32, f32),
        reply_open: bool,
        reply_src: String,
        reply_dst: String,
        reply_input: String,
        reply_cursor: usize,
        reply_selected_all: bool,
        input_scroll_y: f32,
        output_scroll_y: f32,
        follow_caret: bool,
        reply_output: String,
        reply_romanization: Option<String>,
        reply_copied: bool,
        reply_is_offline: bool,
        caret_visible: bool,
        result: Option<RegionSelection>,
        done: bool,
    },
    InPlace {
        translation: &'a InPlaceTranslation,
        monitor_rect: D2D_RECT_F,
        done: bool,
    },
}

struct OverlayState<'a> {
    snapshot: &'a ScreenSnapshot,
    d2d: D2DContext,
    mode: OverlayMode<'a>,
}

impl<'a> OverlayState<'a> {
    const PILL_W: f32 = 304.0;
    const PILL_H: f32 = 40.0;

    fn clamp_pill_offset(monitor_rect: D2D_RECT_F, offset: (f32, f32)) -> (f32, f32) {
        let center_x = (monitor_rect.left + monitor_rect.right) * 0.5;
        let base_left = center_x - Self::PILL_W * 0.5;
        let base_top = monitor_rect.top + 22.0;

        let min_dx = (monitor_rect.left + 8.0) - base_left;
        let max_dx = ((monitor_rect.right - 8.0 - Self::PILL_W) - base_left).max(min_dx);
        let min_dy = (monitor_rect.top + 8.0) - base_top;
        let max_dy = ((monitor_rect.bottom - 8.0 - Self::PILL_H) - base_top).max(min_dy);

        (
            offset.0.clamp(min_dx, max_dx),
            offset.1.clamp(min_dy, max_dy),
        )
    }

    fn pill_layout(
        monitor_rect: D2D_RECT_F,
        pill_offset: (f32, f32),
    ) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
        let (dx, dy) = Self::clamp_pill_offset(monitor_rect, pill_offset);
        let center_x = (monitor_rect.left + monitor_rect.right) * 0.5 + dx;
        let top = monitor_rect.top + 22.0 + dy;
        let pill = D2D_RECT_F {
            left: center_x - Self::PILL_W * 0.5,
            top,
            right: center_x + Self::PILL_W * 0.5,
            bottom: top + Self::PILL_H,
        };
        let src_btn = D2D_RECT_F {
            left: pill.left + 30.0,
            top: pill.top + 5.0,
            right: pill.left + 100.0,
            bottom: pill.bottom - 5.0,
        };
        let dst_btn = D2D_RECT_F {
            left: pill.left + 122.0,
            top: pill.top + 5.0,
            right: pill.left + 192.0,
            bottom: pill.bottom - 5.0,
        };
        let ketik_btn = D2D_RECT_F {
            left: pill.left + 208.0,
            top: pill.top + 5.0,
            right: pill.right - 8.0,
            bottom: pill.bottom - 5.0,
        };
        (pill, src_btn, dst_btn, ketik_btn)
    }

    fn quick_reply_heights(
        &self,
        monitor_rect: D2D_RECT_F,
        reply_input: &str,
        reply_output: &str,
        reply_romanization: Option<&str>,
    ) -> (f32, f32) {
        Self::quick_reply_heights_for_d2d(
            &self.d2d,
            monitor_rect,
            reply_input,
            reply_output,
            reply_romanization,
        )
    }

    fn quick_reply_heights_for_d2d(
        d2d: &D2DContext,
        monitor_rect: D2D_RECT_F,
        reply_input: &str,
        reply_output: &str,
        reply_romanization: Option<&str>,
    ) -> (f32, f32) {
        let panel_w = 480.0_f32;
        let input_text_w = panel_w - 28.0 - 24.0;
        let input_h = if reply_input.is_empty() {
            42.0_f32
        } else {
            let text_h = d2d.measure_wrapped_height(
                reply_input,
                14.0,
                DWRITE_FONT_STYLE_NORMAL,
                input_text_w,
                20.0,
                100.0,
            );
            (text_h + 20.0).clamp(42.0, 120.0)
        };

        let output_h = if reply_output.is_empty() {
            0.0_f32
        } else {
            let out_text_w = panel_w - 28.0 - 150.0;
            let out_h = d2d.measure_wrapped_height(
                reply_output,
                13.5,
                DWRITE_FONT_STYLE_NORMAL,
                out_text_w,
                22.0,
                220.0,
            );
            let rm_h = match reply_romanization {
                Some(rm) => {
                    d2d.measure_wrapped_height(
                        rm,
                        12.0,
                        DWRITE_FONT_STYLE_ITALIC,
                        out_text_w,
                        18.0,
                        120.0,
                    ) + 6.0
                }
                None => 0.0,
            };
            let max_out_h = ((monitor_rect.bottom - monitor_rect.top) - 240.0).max(90.0);
            (out_h + rm_h + 18.0).clamp(48.0, max_out_h)
        };

        (input_h, output_h)
    }

    fn quick_reply_layout(
        monitor_rect: D2D_RECT_F,
        pill_offset: (f32, f32),
        input_h: f32,
        output_h: f32,
    ) -> (
        D2D_RECT_F,
        D2D_RECT_F,
        D2D_RECT_F,
        D2D_RECT_F,
        D2D_RECT_F,
        D2D_RECT_F,
        D2D_RECT_F,
        D2D_RECT_F,
    ) {
        let (pill, _, _, _) = Self::pill_layout(monitor_rect, pill_offset);
        let panel_w = 480.0_f32;
        let panel_h = if output_h <= 0.0 {
            46.0 + input_h + 14.0
        } else {
            46.0 + input_h + 10.0 + output_h + 14.0
        };
        let pill_center_x = (pill.left + pill.right) * 0.5;
        let min_left = monitor_rect.left + 8.0;
        let max_left = (monitor_rect.right - 8.0 - panel_w).max(min_left);
        let panel_left = (pill_center_x - panel_w * 0.5).clamp(min_left, max_left);
        let panel_top = if pill.bottom + 20.0 + panel_h <= monitor_rect.bottom - 8.0 {
            pill.bottom + 20.0
        } else {
            (pill.top - 20.0 - panel_h).max(monitor_rect.top + 8.0)
        };
        let panel = D2D_RECT_F {
            left: panel_left,
            top: panel_top,
            right: panel_left + panel_w,
            bottom: panel_top + panel_h,
        };
        let reply_src_btn = D2D_RECT_F {
            left: panel.left + 14.0,
            top: panel.top + 11.0,
            right: panel.left + 84.0,
            bottom: panel.top + 37.0,
        };
        let swap_btn = D2D_RECT_F {
            left: panel.left + 90.0,
            top: panel.top + 11.0,
            right: panel.left + 120.0,
            bottom: panel.top + 37.0,
        };
        let reply_dst_btn = D2D_RECT_F {
            left: panel.left + 126.0,
            top: panel.top + 11.0,
            right: panel.left + 196.0,
            bottom: panel.top + 37.0,
        };
        let input_box = D2D_RECT_F {
            left: panel.left + 14.0,
            top: panel.top + 46.0,
            right: panel.right - 14.0,
            bottom: panel.top + 46.0 + input_h,
        };
        let output_box = D2D_RECT_F {
            left: panel.left + 14.0,
            top: input_box.bottom + 10.0,
            right: panel.right - 14.0,
            bottom: panel.bottom - 14.0,
        };
        let copy_btn = D2D_RECT_F {
            left: output_box.right - 92.0,
            top: output_box.top + 8.0,
            right: output_box.right - 8.0,
            bottom: output_box.top + 34.0,
        };
        let speak_btn = D2D_RECT_F {
            left: copy_btn.left - 34.0,
            top: output_box.top + 8.0,
            right: copy_btn.left - 6.0,
            bottom: output_box.top + 34.0,
        };
        (
            panel,
            reply_src_btn,
            swap_btn,
            reply_dst_btn,
            input_box,
            speak_btn,
            copy_btn,
            output_box,
        )
    }

    fn dropdown_item_rects(anchor_btn: D2D_RECT_F, count: usize) -> Vec<D2D_RECT_F> {
        let item_h = 32.0_f32;
        let top_start = anchor_btn.bottom + 8.0;
        let width = (anchor_btn.right - anchor_btn.left).max(182.0);
        (0..count)
            .map(|i| D2D_RECT_F {
                left: anchor_btn.left,
                top: top_start + (i as f32) * item_h,
                right: anchor_btn.left + width,
                bottom: top_start + ((i + 1) as f32) * item_h,
            })
            .collect()
    }

    fn is_over_ui(&self, x: f32, y: f32) -> bool {
        let OverlayMode::Select {
            dropdown,
            monitor_rect,
            pill_offset,
            reply_open,
            reply_input,
            reply_output,
            reply_romanization,
            ..
        } = &self.mode
        else {
            return false;
        };
        let (pill, src_btn, dst_btn, _) = Self::pill_layout(*monitor_rect, *pill_offset);
        if point_in_rect(x, y, pill) {
            return true;
        }
        if *reply_open {
            let (input_h, output_h) = self.quick_reply_heights(
                *monitor_rect,
                reply_input,
                reply_output,
                reply_romanization.as_deref(),
            );
            let (panel, reply_src_btn, _, reply_dst_btn, _, _, _, _) =
                Self::quick_reply_layout(*monitor_rect, *pill_offset, input_h, output_h);
            if point_in_rect(x, y, panel) {
                return true;
            }
            match dropdown {
                ActiveDropdown::ReplySource => {
                    for r in Self::dropdown_item_rects(reply_src_btn, reply_source_options().len()) {
                        if point_in_rect(x, y, r) {
                            return true;
                        }
                    }
                }
                ActiveDropdown::ReplyTarget => {
                    for r in Self::dropdown_item_rects(reply_dst_btn, TargetLanguage::ALL.len()) {
                        if point_in_rect(x, y, r) {
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }
        match dropdown {
            ActiveDropdown::Source => {
                for r in Self::dropdown_item_rects(src_btn, SourceLanguage::ALL.len()) {
                    if point_in_rect(x, y, r) {
                        return true;
                    }
                }
            }
            ActiveDropdown::Target => {
                for r in Self::dropdown_item_rects(dst_btn, TargetLanguage::ALL.len()) {
                    if point_in_rect(x, y, r) {
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }

    fn paint(&mut self) {
        unsafe {
            let target = &self.d2d.target;
            target.BeginDraw();

            let full_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.snapshot.width as f32,
                bottom: self.snapshot.height as f32,
            };

            target.DrawBitmap(
                &self.d2d.bitmap,
                Some(&full_rect),
                1.0,
                windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );

            match &self.mode {
                OverlayMode::Select {
                    source,
                    target: target_lang,
                    dropdown,
                    dragging,
                    drag_start,
                    drag_end,
                    hover_pos,
                    monitor_rect,
                    pill_offset,
                    reply_open,
                    ..
                } => {
                    if let Ok(dim_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.25,
                    }) {
                        target.FillRectangle(&full_rect, &dim_brush);
                    }

                    if *dragging {
                        let left = drag_start.0.min(drag_end.0) as f32;
                        let top = drag_start.1.min(drag_end.1) as f32;
                        let right = drag_start.0.max(drag_end.0) as f32;
                        let bottom = drag_start.1.max(drag_end.1) as f32;
                        let sel_rect = D2D_RECT_F {
                            left,
                            top,
                            right,
                            bottom,
                        };

                        // Reveal crisp original pixels inside the selection box
                        if right - left > 1.0 && bottom - top > 1.0 {
                            target.DrawBitmap(
                                &self.d2d.bitmap,
                                Some(&sel_rect),
                                1.0,
                                windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                Some(&sel_rect),
                            );
                        }

                        if let Ok(accent) = self.d2d.create_brush(D2D1_COLOR_F {
                            r: 0.29,
                            g: 0.62,
                            b: 1.0,
                            a: 0.95,
                        }) {
                            target.DrawRectangle(&sel_rect, &accent, 2.0, None);
                        }
                    }

                    self.draw_language_pill(
                        *monitor_rect,
                        *pill_offset,
                        *source,
                        target_lang,
                        *dropdown,
                        *reply_open,
                        *hover_pos,
                    );
                }
                OverlayMode::InPlace {
                    translation,
                    monitor_rect,
                    ..
                } => {
                    // Subtle dim so masked translation blocks stand out cleanly
                    if let Ok(dim_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.14,
                    }) {
                        target.FillRectangle(&full_rect, &dim_brush);
                    }

                    self.draw_in_place_lines(translation);
                    self.draw_status_badge(*monitor_rect, translation.is_offline);
                }
            }

            if let OverlayMode::Select {
                source,
                target: target_lang,
                dropdown,
                hover_pos,
                monitor_rect,
                pill_offset,
                reply_open,
                reply_src,
                reply_dst,
                reply_input,
                reply_cursor,
                reply_selected_all,
                input_scroll_y,
                output_scroll_y,
                follow_caret,
                reply_output,
                reply_romanization,
                reply_copied,
                reply_is_offline,
                caret_visible,
                offline_mode,
                gemini_api_key,
                ..
            } = &mut self.mode
            {
                if *reply_open {
                    let ai_active = !*offline_mode
                        && gemini_api_key
                            .as_deref()
                            .is_some_and(|k| !k.trim().is_empty())
                        && (matches!(reply_src.as_str(), "en-slang" | "en-s")
                            || matches!(reply_dst.as_str(), "en-slang" | "en-s"));
                    Self::draw_quick_reply_panel_with_d2d(
                        &self.d2d,
                        *monitor_rect,
                        *pill_offset,
                        *dropdown,
                        reply_src,
                        reply_dst,
                        reply_input,
                        *reply_cursor,
                        *reply_selected_all,
                        input_scroll_y,
                        output_scroll_y,
                        follow_caret,
                        reply_output,
                        reply_romanization.as_deref(),
                        *reply_copied,
                        *reply_is_offline,
                        ai_active,
                        *caret_visible,
                        *hover_pos,
                    );
                }

                Self::draw_pill_dropdown(
                    &self.d2d,
                    *monitor_rect,
                    *pill_offset,
                    *source,
                    target_lang,
                    *dropdown,
                    *hover_pos,
                );
            }

            let _ = target.EndDraw(None, None);
        }
    }

    fn draw_language_pill(
        &self,
        monitor_rect: D2D_RECT_F,
        pill_offset: (f32, f32),
        source: SourceLanguage,
        target_code: &str,
        dropdown: ActiveDropdown,
        reply_open: bool,
        hover_pos: (f32, f32),
    ) {
        unsafe {
            let target = &self.d2d.target;
            let (pill, src_btn, dst_btn, ketik_btn) = Self::pill_layout(monitor_rect, pill_offset);

            let Ok(bg_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 0.071,
                g: 0.078,
                b: 0.102,
                a: 0.99,
            }) else {
                return;
            };
            let Ok(border_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.15,
            }) else {
                return;
            };
            let Ok(hover_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            }) else {
                return;
            };
            let Ok(active_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 0.055,
                g: 0.647,
                b: 0.914,
                a: 0.28,
            }) else {
                return;
            };
            let Ok(ketik_active_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 0.055,
                g: 0.647,
                b: 0.914,
                a: 0.92,
            }) else {
                return;
            };
            let Ok(text_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 0.99,
                a: 1.0,
            }) else {
                return;
            };
            let Ok(muted_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 0.65,
                g: 0.70,
                b: 0.78,
                a: 1.0,
            }) else {
                return;
            };

            let pill_rr = D2D1_ROUNDED_RECT {
                rect: pill,
                radiusX: 12.0,
                radiusY: 12.0,
            };
            target.FillRoundedRectangle(&pill_rr, &bg_brush);
            target.DrawRoundedRectangle(&pill_rr, &border_brush, 1.0, None);

            if dropdown == ActiveDropdown::Source || point_in_rect(hover_pos.0, hover_pos.1, src_btn)
            {
                let rr = D2D1_ROUNDED_RECT {
                    rect: src_btn,
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                target.FillRoundedRectangle(
                    &rr,
                    if dropdown == ActiveDropdown::Source {
                        &active_brush
                    } else {
                        &hover_brush
                    },
                );
            }

            if dropdown == ActiveDropdown::Target || point_in_rect(hover_pos.0, hover_pos.1, dst_btn)
            {
                let rr = D2D1_ROUNDED_RECT {
                    rect: dst_btn,
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                target.FillRoundedRectangle(
                    &rr,
                    if dropdown == ActiveDropdown::Target {
                        &active_brush
                    } else {
                        &hover_brush
                    },
                );
            }

            if let Ok(fmt) = self.d2d.create_text_format(13.5, true, true) {
                let grip_rect = D2D_RECT_F {
                    left: pill.left + 6.0,
                    top: pill.top,
                    right: pill.left + 26.0,
                    bottom: pill.bottom,
                };
                Self::draw_grip_dots(target, grip_rect, &muted_brush);

                let src_label = to_wide(&format!("{} ▾", source.short_name()));
                target.DrawText(
                    &src_label,
                    &fmt,
                    &src_btn,
                    &text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

                let arrow_rect = D2D_RECT_F {
                    left: src_btn.right,
                    top: pill.top,
                    right: dst_btn.left,
                    bottom: pill.bottom,
                };
                Self::draw_arrow_right(target, arrow_rect, &muted_brush);

                let dst_lang = TargetLanguage::from_code(target_code);
                let dst_label = to_wide(&format!("{} ▾", dst_lang.short_name()));
                target.DrawText(
                    &dst_label,
                    &fmt,
                    &dst_btn,
                    &text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

                // Divider before Ketik button
                let div_x = pill.left + 200.0;
                target.DrawLine(
                    D2D_POINT_2F {
                        x: div_x,
                        y: pill.top + 9.0,
                    },
                    D2D_POINT_2F {
                        x: div_x,
                        y: pill.bottom - 9.0,
                    },
                    &border_brush,
                    1.0,
                    None,
                );

                if reply_open || point_in_rect(hover_pos.0, hover_pos.1, ketik_btn) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: ketik_btn,
                        radiusX: 8.0,
                        radiusY: 8.0,
                    };
                    target.FillRoundedRectangle(
                        &rr,
                        if reply_open {
                            &ketik_active_brush
                        } else {
                            &hover_brush
                        },
                    );
                }

                let group_left = (ketik_btn.left + ketik_btn.right - 52.0) * 0.5;
                let icon_cx = group_left + 5.0;
                let icon_cy = (ketik_btn.top + ketik_btn.bottom) * 0.5;
                Self::draw_pencil_icon(target, icon_cx, icon_cy, &text_brush);

                if let Ok(ketik_fmt) = self.d2d.create_text_format(13.5, true, false) {
                    let ketik_text_rect = D2D_RECT_F {
                        left: group_left + 14.0,
                        top: ketik_btn.top,
                        right: ketik_btn.right - 4.0,
                        bottom: ketik_btn.bottom,
                    };
                    let ketik_label = to_wide("Ketik");
                    target.DrawText(
                        &ketik_label,
                        &ketik_fmt,
                        &ketik_text_rect,
                        &text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
    }

    fn draw_pill_dropdown(
        d2d: &D2DContext,
        monitor_rect: D2D_RECT_F,
        pill_offset: (f32, f32),
        source: SourceLanguage,
        target_code: &str,
        dropdown: ActiveDropdown,
        hover_pos: (f32, f32),
    ) {
        let items: Vec<(&str, bool)> = match dropdown {
            ActiveDropdown::Source => SourceLanguage::ALL
                .iter()
                .map(|l| (l.display_name(), *l == source))
                .collect(),
            ActiveDropdown::Target => TargetLanguage::ALL
                .iter()
                .map(|l| (l.display_name(), l.as_code() == target_code))
                .collect(),
            _ => return,
        };
        if items.is_empty() {
            return;
        }

        unsafe {
            let target = &d2d.target;
            let (_, src_btn, dst_btn, _) = Self::pill_layout(monitor_rect, pill_offset);
            let Ok(bg_brush) = d2d.create_brush(D2D1_COLOR_F {
                r: 0.071,
                g: 0.078,
                b: 0.102,
                a: 0.99,
            }) else {
                return;
            };
            let Ok(border_brush) = d2d.create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.15,
            }) else {
                return;
            };
            let Ok(hover_brush) = d2d.create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            }) else {
                return;
            };
            let Ok(active_brush) = d2d.create_brush(D2D1_COLOR_F {
                r: 0.055,
                g: 0.647,
                b: 0.914,
                a: 0.28,
            }) else {
                return;
            };
            let Ok(text_brush) = d2d.create_brush(D2D1_COLOR_F {
                r: 0.96,
                g: 0.97,
                b: 0.99,
                a: 1.0,
            }) else {
                return;
            };

            let anchor = if dropdown == ActiveDropdown::Source {
                src_btn
            } else {
                dst_btn
            };
            let rects = Self::dropdown_item_rects(anchor, items.len());
            if let (Some(first), Some(last)) = (rects.first(), rects.last()) {
                let container = D2D_RECT_F {
                    left: first.left - 4.0,
                    top: first.top - 4.0,
                    right: first.right + 4.0,
                    bottom: last.bottom + 4.0,
                };
                let container_rr = D2D1_ROUNDED_RECT {
                    rect: container,
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                target.FillRoundedRectangle(&container_rr, &bg_brush);
                target.DrawRoundedRectangle(&container_rr, &border_brush, 1.0, None);
            }

            if let Ok(item_fmt) = d2d.create_text_format(13.0, false, false) {
                for (idx, ((label, is_selected), rect)) in
                    items.iter().zip(rects.iter()).enumerate()
                {
                    let _ = idx;
                    if *is_selected {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: *rect,
                            radiusX: 6.0,
                            radiusY: 6.0,
                        };
                        target.FillRoundedRectangle(&rr, &active_brush);
                    } else if point_in_rect(hover_pos.0, hover_pos.1, *rect) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: *rect,
                            radiusX: 6.0,
                            radiusY: 6.0,
                        };
                        target.FillRoundedRectangle(&rr, &hover_brush);
                    }
                    let padded = D2D_RECT_F {
                        left: rect.left + 10.0,
                        top: rect.top,
                        right: rect.right - 8.0,
                        bottom: rect.bottom,
                    };
                    let w = to_wide(label);
                    target.DrawText(
                        &w,
                        &item_fmt,
                        &padded,
                        &text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
    }

    fn draw_in_place_lines(&self, translation: &InPlaceTranslation) {
        struct PreparedLine {
            mask_rect: D2D_RECT_F,
            bg_color: u32,
            fg_color: u32,
            draw_x: f32,
            draw_y: f32,
            layout: IDWriteTextLayout,
        }

        unsafe {
            let target = &self.d2d.target;
            let ox = self.snapshot.origin_x as f32;
            let oy = self.snapshot.origin_y as f32;
            let snap_w = self.snapshot.width as f32;
            let snap_h = self.snapshot.height as f32;

            let mut prepared = Vec::with_capacity(translation.lines.len());

            for line in &translation.lines {
                if line.translated.trim().is_empty() {
                    continue;
                }

                let left = (line.rect.x as f32 - ox).max(0.0);
                let top = (line.rect.y as f32 - oy).max(0.0);
                let width = (line.rect.width as f32).max(24.0);
                let height = (line.rect.height as f32).max(16.0);

                let mask_left = (left - 3.0).max(0.0);
                let mask_top = (top - 2.0).max(0.0);
                let mask_bottom = (top + height + 2.0).min(snap_h);
                let layout_h = (mask_bottom - mask_top).max(12.0);
                let avail_w = (snap_w - left - 6.0).max(width);
                let target_w = width;

                // Fit font size to both original line width and height without wrapping.
                let text_w = to_wide(&line.translated);
                let mut font_size = (height * 0.72).clamp(10.0, 34.0);
                let min_font_size = 8.5_f32;

                let mut chosen: Option<(IDWriteTextLayout, f32)> = None;
                loop {
                    if let Ok(fmt) =
                        self.d2d
                            .create_text_format_with_wrap(font_size, false, false, false)
                    {
                        if let Ok(layout) = self.d2d.dwrite_factory.CreateTextLayout(
                            &text_w,
                            &fmt,
                            avail_w,
                            layout_h,
                        ) {
                            let mut metrics = DWRITE_TEXT_METRICS::default();
                            if layout.GetMetrics(&mut metrics).is_ok() {
                                let text_w_px = metrics.widthIncludingTrailingWhitespace;
                                let fits = text_w_px <= target_w && metrics.height <= layout_h;
                                chosen = Some((layout, text_w_px));
                                if fits || font_size <= min_font_size {
                                    break;
                                }
                            } else {
                                chosen = Some((layout, target_w));
                                break;
                            }
                        }
                    }

                    if font_size <= min_font_size {
                        break;
                    }
                    font_size = (font_size - 1.0).max(min_font_size);
                }

                let Some((layout, text_w_px)) = chosen else {
                    continue;
                };

                let mask_right = (left + width + 3.0)
                    .max(left + text_w_px + 6.0)
                    .min(snap_w);
                let mask_rect = D2D_RECT_F {
                    left: mask_left,
                    top: mask_top,
                    right: mask_right,
                    bottom: mask_bottom,
                };

                prepared.push(PreparedLine {
                    mask_rect,
                    bg_color: line.bg_color,
                    fg_color: line.fg_color,
                    draw_x: left,
                    draw_y: mask_top,
                    layout,
                });
            }

            // Pass 1: draw all background masks first so adjacent lines never cover text.
            for item in &prepared {
                if let Ok(bg_brush) = self.d2d.create_brush(argb_to_d2d(item.bg_color, Some(0.97))) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: item.mask_rect,
                        radiusX: 4.0,
                        radiusY: 4.0,
                    };
                    target.FillRoundedRectangle(&rr, &bg_brush);
                }
            }

            // Pass 2: draw all translated text layouts on top.
            for item in &prepared {
                if let Ok(fg_brush) = self.d2d.create_brush(argb_to_d2d(item.fg_color, Some(1.0))) {
                    target.DrawTextLayout(
                        D2D_POINT_2F {
                            x: item.draw_x,
                            y: item.draw_y,
                        },
                        &item.layout,
                        &fg_brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                }
            }
        }
    }

    fn draw_status_badge(&self, monitor_rect: D2D_RECT_F, is_offline: bool) {
        unsafe {
            let target = &self.d2d.target;
            let label = if is_offline {
                "[Offline]  Click or Esc to close"
            } else {
                "Click or Esc to close"
            };
            let badge_w = if is_offline { 235.0 } else { 165.0 };
            let badge_h = 30.0;
            let center_x = (monitor_rect.left + monitor_rect.right) * 0.5;
            let badge_rect = D2D_RECT_F {
                left: center_x - badge_w * 0.5,
                top: monitor_rect.top + 18.0,
                right: center_x + badge_w * 0.5,
                bottom: monitor_rect.top + 18.0 + badge_h,
            };

            if let (Ok(bg), Ok(border), Ok(fg), Ok(fmt)) = (
                self.d2d.create_brush(D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.09,
                    b: 0.12,
                    a: 0.88,
                }),
                self.d2d.create_brush(D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.16,
                }),
                self.d2d.create_brush(D2D1_COLOR_F {
                    r: 0.94,
                    g: 0.95,
                    b: 0.98,
                    a: 1.0,
                }),
                self.d2d.create_text_format(12.0, true, true),
            ) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: badge_rect,
                    radiusX: 15.0,
                    radiusY: 15.0,
                };
                target.FillRoundedRectangle(&rr, &bg);
                target.DrawRoundedRectangle(&rr, &border, 1.0, None);
                let w = to_wide(label);
                target.DrawText(
                    &w,
                    &fmt,
                    &badge_rect,
                    &fg,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    unsafe fn draw_scrollbar_thumb(
        target: &ID2D1HwndRenderTarget,
        box_rect: D2D_RECT_F,
        total_h: f32,
        visible_h: f32,
        scroll_y: f32,
        brush: &ID2D1SolidColorBrush,
    ) {
        if total_h <= visible_h + 1.0 {
            return;
        }
        let top = box_rect.top + 6.0;
        let bottom = box_rect.bottom - 6.0;
        let track_h = (bottom - top).max(12.0);
        let thumb_h = ((visible_h / total_h) * track_h).clamp(16.0, track_h);
        let max_scroll = (total_h - visible_h).max(1.0);
        let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
        let thumb_top = top + frac * (track_h - thumb_h);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: box_rect.right - 7.0,
                top: thumb_top,
                right: box_rect.right - 3.0,
                bottom: thumb_top + thumb_h,
            },
            radiusX: 2.0,
            radiusY: 2.0,
        };
        target.FillRoundedRectangle(&rr, brush);
    }

    unsafe fn draw_grip_dots(
        target: &ID2D1HwndRenderTarget,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
    ) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        for row in -1..=1 {
            for col in [-1, 1] {
                let x = cx + (col as f32) * 2.2;
                let y = cy + (row as f32) * 4.5;
                let ellipse = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x, y },
                    radiusX: 1.2,
                    radiusY: 1.2,
                };
                target.FillEllipse(&ellipse, brush);
            }
        }
    }

    unsafe fn draw_arrow_right(
        target: &ID2D1HwndRenderTarget,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
    ) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let x0 = cx - 5.5;
        let x1 = cx + 5.5;
        target.DrawLine(
            D2D_POINT_2F { x: x0, y: cy },
            D2D_POINT_2F { x: x1, y: cy },
            brush,
            1.5,
            None,
        );
        target.DrawLine(
            D2D_POINT_2F {
                x: x1 - 3.8,
                y: cy - 3.5,
            },
            D2D_POINT_2F { x: x1, y: cy },
            brush,
            1.5,
            None,
        );
        target.DrawLine(
            D2D_POINT_2F {
                x: x1 - 3.8,
                y: cy + 3.5,
            },
            D2D_POINT_2F { x: x1, y: cy },
            brush,
            1.5,
            None,
        );
    }

    unsafe fn draw_swap_arrows(
        target: &ID2D1HwndRenderTarget,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
    ) {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let x0 = cx - 5.5;
        let x1 = cx + 5.5;
        let yt = cy - 2.8;
        let yb = cy + 2.8;
        // Top arrow pointing right
        target.DrawLine(
            D2D_POINT_2F { x: x0, y: yt },
            D2D_POINT_2F { x: x1, y: yt },
            brush,
            1.4,
            None,
        );
        target.DrawLine(
            D2D_POINT_2F {
                x: x1 - 3.0,
                y: yt - 2.8,
            },
            D2D_POINT_2F { x: x1, y: yt },
            brush,
            1.4,
            None,
        );
        // Bottom arrow pointing left
        target.DrawLine(
            D2D_POINT_2F { x: x0, y: yb },
            D2D_POINT_2F { x: x1, y: yb },
            brush,
            1.4,
            None,
        );
        target.DrawLine(
            D2D_POINT_2F {
                x: x0 + 3.0,
                y: yb + 2.8,
            },
            D2D_POINT_2F { x: x0, y: yb },
            brush,
            1.4,
            None,
        );
    }

    unsafe fn draw_pencil_icon(
        target: &ID2D1HwndRenderTarget,
        cx: f32,
        cy: f32,
        brush: &ID2D1SolidColorBrush,
    ) {
        // Crisp 45-deg pencil body + nib
        target.DrawLine(
            D2D_POINT_2F {
                x: cx - 3.2,
                y: cy + 3.2,
            },
            D2D_POINT_2F {
                x: cx + 3.8,
                y: cy - 3.8,
            },
            brush,
            2.2,
            None,
        );
        target.DrawLine(
            D2D_POINT_2F {
                x: cx - 4.8,
                y: cy + 4.8,
            },
            D2D_POINT_2F {
                x: cx - 2.8,
                y: cy + 2.8,
            },
            brush,
            1.3,
            None,
        );
    }

    unsafe fn draw_speaker_icon(
        factory: &ID2D1Factory,
        target: &ID2D1HwndRenderTarget,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
        enabled: bool,
    ) {
        let cx = (rect.left + rect.right) * 0.5 - 1.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        if let Ok(geom) = factory.CreatePathGeometry() {
            if let Ok(sink) = geom.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: cx - 5.5,
                        y: cy - 2.5,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(D2D_POINT_2F {
                    x: cx - 2.5,
                    y: cy - 2.5,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: cx + 1.5,
                    y: cy - 5.5,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: cx + 1.5,
                    y: cy + 5.5,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: cx - 2.5,
                    y: cy + 2.5,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: cx - 5.5,
                    y: cy + 2.5,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    target.FillGeometry(&geom, brush, None);
                }
            }
        }
        if enabled {
            if let Ok(wave) = factory.CreatePathGeometry() {
                if let Ok(sink) = wave.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: cx + 3.5,
                            y: cy - 3.0,
                        },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: cx + 5.5,
                            y: cy - 1.2,
                        },
                        point2: D2D_POINT_2F {
                            x: cx + 5.5,
                            y: cy + 1.2,
                        },
                        point3: D2D_POINT_2F {
                            x: cx + 3.5,
                            y: cy + 3.0,
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);

                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: cx + 5.5,
                            y: cy - 5.2,
                        },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: cx + 8.5,
                            y: cy - 2.0,
                        },
                        point2: D2D_POINT_2F {
                            x: cx + 8.5,
                            y: cy + 2.0,
                        },
                        point3: D2D_POINT_2F {
                            x: cx + 5.5,
                            y: cy + 5.2,
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);

                    if sink.Close().is_ok() {
                        target.DrawGeometry(&wave, brush, 1.4, None);
                    }
                }
            }
        } else {
            target.DrawLine(
                D2D_POINT_2F {
                    x: rect.left + 7.0,
                    y: rect.bottom - 6.0,
                },
                D2D_POINT_2F {
                    x: rect.right - 7.0,
                    y: rect.top + 6.0,
                },
                brush,
                1.6,
                None,
            );
        }
    }

    unsafe fn draw_copy_icon(
        target: &ID2D1HwndRenderTarget,
        cx: f32,
        cy: f32,
        brush: &ID2D1SolidColorBrush,
    ) {
        let front = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 3.5,
                top: cy - 2.0,
                right: cx + 2.5,
                bottom: cy + 5.0,
            },
            radiusX: 1.2,
            radiusY: 1.2,
        };
        target.DrawRoundedRectangle(&front, brush, 1.3, None);
        // Back sheet L-shape (top & right edges)
        target.DrawLine(
            D2D_POINT_2F {
                x: cx - 1.5,
                y: cy - 4.2,
            },
            D2D_POINT_2F {
                x: cx + 4.5,
                y: cy - 4.2,
            },
            brush,
            1.3,
            None,
        );
        target.DrawLine(
            D2D_POINT_2F {
                x: cx + 4.5,
                y: cy - 4.2,
            },
            D2D_POINT_2F {
                x: cx + 4.5,
                y: cy + 2.8,
            },
            brush,
            1.3,
            None,
        );
    }

    unsafe fn draw_checkmark_icon(
        target: &ID2D1HwndRenderTarget,
        cx: f32,
        cy: f32,
        brush: &ID2D1SolidColorBrush,
    ) {
        target.DrawLine(
            D2D_POINT_2F {
                x: cx - 3.5,
                y: cy + 0.2,
            },
            D2D_POINT_2F {
                x: cx - 1.0,
                y: cy + 2.8,
            },
            brush,
            1.6,
            None,
        );
        target.DrawLine(
            D2D_POINT_2F {
                x: cx - 1.0,
                y: cy + 2.8,
            },
            D2D_POINT_2F {
                x: cx + 4.0,
                y: cy - 2.8,
            },
            brush,
            1.6,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_quick_reply_panel_with_d2d(
        d2d: &D2DContext,
        monitor_rect: D2D_RECT_F,
        pill_offset: (f32, f32),
        dropdown: ActiveDropdown,
        reply_src: &str,
        reply_dst: &str,
        reply_input: &str,
        reply_cursor: usize,
        reply_selected_all: bool,
        input_scroll_y: &mut f32,
        output_scroll_y: &mut f32,
        follow_caret: &mut bool,
        reply_output: &str,
        reply_romanization: Option<&str>,
        reply_copied: bool,
        reply_is_offline: bool,
        ai_active: bool,
        caret_visible: bool,
        hover_pos: (f32, f32),
    ) {
        unsafe {
            let target = &d2d.target;
            let has_output = !reply_output.is_empty();
            let (input_h, output_h) = Self::quick_reply_heights_for_d2d(
                d2d,
                monitor_rect,
                reply_input,
                reply_output,
                reply_romanization,
            );
            let (
                panel,
                reply_src_btn,
                swap_btn,
                reply_dst_btn,
                input_box,
                speak_btn,
                copy_btn,
                output_box,
            ) = Self::quick_reply_layout(monitor_rect, pill_offset, input_h, output_h);

            let (
                Ok(bg_brush),
                Ok(border_brush),
                Ok(inner_border_brush),
                Ok(input_border_brush),
                Ok(box_brush),
                Ok(accent_brush),
                Ok(accent_hover_brush),
                Ok(hover_brush),
                Ok(copy_bg_brush),
                Ok(copy_hover_brush),
                Ok(copy_border_brush),
                Ok(copied_bg_brush),
                Ok(copied_hover_brush),
                Ok(copied_border_brush),
                Ok(select_brush),
                Ok(text_brush),
                Ok(muted_brush),
                Ok(green_brush),
                Ok(amber_brush),
                Ok(ai_fill_brush),
                Ok(amber_fill_brush),
                Ok(keycap_brush),
                Ok(scroll_brush),
            ) = (
                d2d.create_brush(D2D1_COLOR_F { r: 0.071, g: 0.078, b: 0.102, a: 0.99 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.08 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.16 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.043, g: 0.051, b: 0.071, a: 0.99 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.055, g: 0.647, b: 0.914, a: 0.92 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.220, g: 0.741, b: 0.973, a: 0.95 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.06 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.12 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.12 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.204, g: 0.827, b: 0.600, a: 0.16 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.204, g: 0.827, b: 0.600, a: 0.24 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.204, g: 0.827, b: 0.600, a: 0.45 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.055, g: 0.647, b: 0.914, a: 0.28 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.96, g: 0.97, b: 0.99, a: 1.0 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.62, g: 0.67, b: 0.76, a: 1.0 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.204, g: 0.827, b: 0.600, a: 1.0 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.984, g: 0.749, b: 0.141, a: 1.0 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.055, g: 0.647, b: 0.914, a: 0.18 }),
                d2d.create_brush(D2D1_COLOR_F { r: 0.984, g: 0.749, b: 0.141, a: 0.16 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }),
                d2d.create_brush(D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.22 }),
            ) else {
                return;
            };

            let panel_rr = D2D1_ROUNDED_RECT {
                rect: panel,
                radiusX: 12.0,
                radiusY: 12.0,
            };
            target.FillRoundedRectangle(&panel_rr, &bg_brush);
            target.DrawRoundedRectangle(&panel_rr, &border_brush, 1.0, None);

            // Header: clickable source & target language selectors + swap button + shortcut hint
            let src_rr = D2D1_ROUNDED_RECT {
                rect: reply_src_btn,
                radiusX: 8.0,
                radiusY: 8.0,
            };
            target.FillRoundedRectangle(
                &src_rr,
                if dropdown == ActiveDropdown::ReplySource {
                    &select_brush
                } else if point_in_rect(hover_pos.0, hover_pos.1, reply_src_btn) {
                    &hover_brush
                } else {
                    &box_brush
                },
            );
            target.DrawRoundedRectangle(&src_rr, &border_brush, 1.0, None);

            let dst_rr = D2D1_ROUNDED_RECT {
                rect: reply_dst_btn,
                radiusX: 8.0,
                radiusY: 8.0,
            };
            target.FillRoundedRectangle(
                &dst_rr,
                if dropdown == ActiveDropdown::ReplyTarget {
                    &select_brush
                } else if point_in_rect(hover_pos.0, hover_pos.1, reply_dst_btn) {
                    &hover_brush
                } else {
                    &box_brush
                },
            );
            target.DrawRoundedRectangle(&dst_rr, &border_brush, 1.0, None);

            if let Ok(fmt_center) = d2d.create_text_format(12.5, true, true) {
                let src_lbl = to_wide(&format!("{} ▾", reply_code_short(reply_src)));
                target.DrawText(
                    &src_lbl,
                    &fmt_center,
                    &reply_src_btn,
                    &text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

                let dst_lbl = to_wide(&format!("{} ▾", reply_code_short(reply_dst)));
                target.DrawText(
                    &dst_lbl,
                    &fmt_center,
                    &reply_dst_btn,
                    &text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            let swap_rr = D2D1_ROUNDED_RECT {
                rect: swap_btn,
                radiusX: 8.0,
                radiusY: 8.0,
            };
            target.FillRoundedRectangle(
                &swap_rr,
                if point_in_rect(hover_pos.0, hover_pos.1, swap_btn) {
                    &hover_brush
                } else {
                    &box_brush
                },
            );
            target.DrawRoundedRectangle(&swap_rr, &border_brush, 1.0, None);
            Self::draw_swap_arrows(
                target,
                swap_btn,
                if reply_src.eq_ignore_ascii_case("auto") {
                    &muted_brush
                } else {
                    &text_brush
                },
            );

            // Header right: micro status badge (Offline / AI) + keycap shortcut badges
            let mut x = reply_dst_btn.right + 10.0;
            let row_top = panel.top + 14.0;
            let row_bottom = panel.top + 34.0;
            if let (Ok(fmt_badge), Ok(fmt_hint)) = (
                d2d.create_text_format(10.5, true, true),
                d2d.create_text_format(10.5, false, false),
            ) {
                if reply_is_offline || ai_active {
                    let (badge_w, label, fill_b, stroke_b, text_b) = if reply_is_offline {
                        (48.0, "Offline", &amber_fill_brush, &amber_brush, &amber_brush)
                    } else {
                        (26.0, "AI", &ai_fill_brush, &accent_brush, &accent_hover_brush)
                    };
                    let badge_rect = D2D_RECT_F {
                        left: x,
                        top: row_top,
                        right: x + badge_w,
                        bottom: row_bottom,
                    };
                    let badge_rr = D2D1_ROUNDED_RECT {
                        rect: badge_rect,
                        radiusX: 5.0,
                        radiusY: 5.0,
                    };
                    target.FillRoundedRectangle(&badge_rr, fill_b);
                    target.DrawRoundedRectangle(&badge_rr, stroke_b, 0.9, None);
                    let w = to_wide(label);
                    target.DrawText(
                        &w,
                        &fmt_badge,
                        &badge_rect,
                        text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    x += badge_w + 8.0;
                }

                // [Enter] Translate · [Esc] Close
                let draw_keycap = |kx: f32, kw: f32, lbl: &str| {
                    let r = D2D_RECT_F {
                        left: kx,
                        top: row_top + 1.0,
                        right: kx + kw,
                        bottom: row_bottom - 1.0,
                    };
                    let rr = D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: 4.0,
                        radiusY: 4.0,
                    };
                    target.FillRoundedRectangle(&rr, &keycap_brush);
                    target.DrawRoundedRectangle(&rr, &border_brush, 0.8, None);
                    let w = to_wide(lbl);
                    target.DrawText(
                        &w,
                        &fmt_badge,
                        &r,
                        &text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                };

                let group_w = 164.0;
                if x + group_w <= panel.right - 12.0 {
                    let mut kx = panel.right - 14.0 - group_w;
                    draw_keycap(kx, 36.0, "Enter");
                    kx += 40.0;
                    let t_rect = D2D_RECT_F {
                        left: kx,
                        top: row_top,
                        right: kx + 48.0,
                        bottom: row_bottom,
                    };
                    let t_w = to_wide("Translate");
                    target.DrawText(
                        &t_w,
                        &fmt_hint,
                        &t_rect,
                        &muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    kx += 51.0;
                    let dot_rect = D2D_RECT_F {
                        left: kx,
                        top: row_top,
                        right: kx + 8.0,
                        bottom: row_bottom,
                    };
                    let dot_w = to_wide("·");
                    target.DrawText(
                        &dot_w,
                        &fmt_hint,
                        &dot_rect,
                        &muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    kx += 9.0;
                    draw_keycap(kx, 26.0, "Esc");
                    kx += 30.0;
                    let c_rect = D2D_RECT_F {
                        left: kx,
                        top: row_top,
                        right: panel.right - 10.0,
                        bottom: row_bottom,
                    };
                    let c_w = to_wide("Close");
                    target.DrawText(
                        &c_w,
                        &fmt_hint,
                        &c_rect,
                        &muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Input box
            let input_rr = D2D1_ROUNDED_RECT {
                rect: input_box,
                radiusX: 8.0,
                radiusY: 8.0,
            };
            target.FillRoundedRectangle(&input_rr, &box_brush);
            target.DrawRoundedRectangle(&input_rr, &input_border_brush, 1.0, None);

            let input_text_rect = D2D_RECT_F {
                left: input_box.left + 12.0,
                top: input_box.top + 10.0,
                right: input_box.right - 12.0,
                bottom: input_box.bottom - 10.0,
            };
            let text_w = (input_text_rect.right - input_text_rect.left).max(40.0);
            let visible_h = (input_text_rect.bottom - input_text_rect.top).max(20.0);

            if let Ok(input_fmt) = d2d.create_text_format_with_wrap(14.0, false, false, true) {
                let _ = input_fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                if reply_input.is_empty() {
                    *input_scroll_y = 0.0;
                    *follow_caret = false;
                    let placeholder = to_wide(reply_placeholder(reply_src));
                    target.DrawText(
                        &placeholder,
                        &input_fmt,
                        &input_text_rect,
                        &muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    if caret_visible {
                        target.DrawLine(
                            D2D_POINT_2F {
                                x: input_text_rect.left,
                                y: input_text_rect.top,
                            },
                            D2D_POINT_2F {
                                x: input_text_rect.left,
                                y: (input_text_rect.top + 20.0).min(input_text_rect.bottom),
                            },
                            &text_brush,
                            1.5,
                            None,
                        );
                    }
                } else {
                    let wide_in = to_wide(reply_input);
                    if let Ok(layout) = d2d.dwrite_factory.CreateTextLayout(
                        &wide_in,
                        &input_fmt,
                        text_w,
                        4096.0,
                    ) {
                        let mut metrics = DWRITE_TEXT_METRICS::default();
                        let total_input_h = if layout.GetMetrics(&mut metrics).is_ok() {
                            metrics.height
                        } else {
                            visible_h
                        };
                        let max_input_scroll = (total_input_h - visible_h).max(0.0);

                        let utf16_pos: u32 = reply_input
                            .chars()
                            .take(reply_cursor)
                            .map(|c| c.len_utf16() as u32)
                            .sum();
                        let mut cx = 0.0_f32;
                        let mut cy = 0.0_f32;
                        let mut htm = DWRITE_HIT_TEST_METRICS::default();
                        let has_caret_hit = layout
                            .HitTestTextPosition(utf16_pos, false, &mut cx, &mut cy, &mut htm)
                            .is_ok();
                        let line_h = if has_caret_hit && htm.height > 4.0 {
                            htm.height
                        } else {
                            20.0
                        };

                        if *follow_caret && has_caret_hit {
                            if cy < *input_scroll_y {
                                *input_scroll_y = cy;
                            } else if cy + line_h > *input_scroll_y + visible_h {
                                *input_scroll_y = cy + line_h - visible_h;
                            }
                            *follow_caret = false;
                        }
                        *input_scroll_y = input_scroll_y.clamp(0.0, max_input_scroll);
                        let scroll_y = *input_scroll_y;

                        target.PushAxisAlignedClip(&input_text_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                        if reply_selected_all {
                            let sel_r = D2D_RECT_F {
                                left: input_text_rect.left,
                                top: input_text_rect.top,
                                right: (input_text_rect.left
                                    + metrics.widthIncludingTrailingWhitespace)
                                    .min(input_text_rect.right),
                                bottom: (input_text_rect.top + total_input_h - scroll_y)
                                    .clamp(input_text_rect.top, input_text_rect.bottom),
                            };
                            target.FillRectangle(&sel_r, &select_brush);
                        }

                        target.DrawTextLayout(
                            D2D_POINT_2F {
                                x: input_text_rect.left,
                                y: input_text_rect.top - scroll_y,
                            },
                            &layout,
                            &text_brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );

                        if caret_visible && has_caret_hit {
                            let caret_x = (input_text_rect.left + cx).min(input_text_rect.right);
                            let caret_top = input_text_rect.top + cy - scroll_y;
                            let caret_bottom = caret_top + line_h;
                            target.DrawLine(
                                D2D_POINT_2F {
                                    x: caret_x,
                                    y: caret_top,
                                },
                                D2D_POINT_2F {
                                    x: caret_x,
                                    y: caret_bottom,
                                },
                                &text_brush,
                                1.5,
                                None,
                            );
                        }

                        target.PopAxisAlignedClip();

                        Self::draw_scrollbar_thumb(
                            target,
                            input_box,
                            total_input_h,
                            visible_h,
                            scroll_y,
                            &scroll_brush,
                        );
                    }
                }
            }

            // Output box (shown once translated)
            if has_output {
                let out_rr = D2D1_ROUNDED_RECT {
                    rect: output_box,
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                target.FillRoundedRectangle(&out_rr, &box_brush);
                target.DrawRoundedRectangle(&out_rr, &inner_border_brush, 1.0, None);

                let out_clip_rect = D2D_RECT_F {
                    left: output_box.left + 12.0,
                    top: output_box.top + 8.0,
                    right: speak_btn.left - 10.0,
                    bottom: output_box.bottom - 8.0,
                };
                let out_text_w = (out_clip_rect.right - out_clip_rect.left).max(60.0);
                let visible_out_h = (out_clip_rect.bottom - out_clip_rect.top).max(20.0);

                let out_layout = d2d
                    .create_text_format(13.5, false, false)
                    .ok()
                    .and_then(|fmt| {
                        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                        let wide = to_wide(reply_output);
                        d2d.dwrite_factory
                            .CreateTextLayout(&wide, &fmt, out_text_w, 4096.0)
                            .ok()
                    });
                let out_h = out_layout
                    .as_ref()
                    .and_then(|l| {
                        let mut m = DWRITE_TEXT_METRICS::default();
                        l.GetMetrics(&mut m).ok().map(|_| m.height)
                    })
                    .unwrap_or(22.0);

                let rm_layout = reply_romanization.and_then(|rm| {
                    d2d.create_text_format_styled(
                        12.0,
                        false,
                        false,
                        true,
                        DWRITE_FONT_STYLE_ITALIC,
                    )
                    .ok()
                    .and_then(|fmt| {
                        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                        let wide = to_wide(rm);
                        d2d.dwrite_factory
                            .CreateTextLayout(&wide, &fmt, out_text_w, 4096.0)
                            .ok()
                    })
                });
                let rm_h = rm_layout
                    .as_ref()
                    .and_then(|l| {
                        let mut m = DWRITE_TEXT_METRICS::default();
                        l.GetMetrics(&mut m).ok().map(|_| m.height + 6.0)
                    })
                    .unwrap_or(0.0);

                let total_out_h = out_h + rm_h;
                let max_out_scroll = (total_out_h - visible_out_h).max(0.0);
                *output_scroll_y = output_scroll_y.clamp(0.0, max_out_scroll);
                let out_scroll = *output_scroll_y;

                target.PushAxisAlignedClip(&out_clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                if let Some(ref layout) = out_layout {
                    target.DrawTextLayout(
                        D2D_POINT_2F {
                            x: out_clip_rect.left,
                            y: out_clip_rect.top - out_scroll,
                        },
                        layout,
                        &text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                }
                if let Some(ref r_layout) = rm_layout {
                    target.DrawTextLayout(
                        D2D_POINT_2F {
                            x: out_clip_rect.left,
                            y: out_clip_rect.top + out_h + 6.0 - out_scroll,
                        },
                        r_layout,
                        &muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                }
                target.PopAxisAlignedClip();

                Self::draw_scrollbar_thumb(
                    target,
                    output_box,
                    total_out_h,
                    visible_out_h,
                    out_scroll,
                    &scroll_brush,
                );

                let tts_enabled = crate::tts::is_tts_supported(reply_output);
                let speak_rr = D2D1_ROUNDED_RECT {
                    rect: speak_btn,
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                target.FillRoundedRectangle(
                    &speak_rr,
                    if tts_enabled && point_in_rect(hover_pos.0, hover_pos.1, speak_btn) {
                        &copy_hover_brush
                    } else {
                        &copy_bg_brush
                    },
                );
                target.DrawRoundedRectangle(&speak_rr, &copy_border_brush, 1.0, None);
                Self::draw_speaker_icon(
                    &d2d._d2d_factory,
                    target,
                    speak_btn,
                    if tts_enabled {
                        &text_brush
                    } else {
                        &muted_brush
                    },
                    tts_enabled,
                );

                let copy_hovered = point_in_rect(hover_pos.0, hover_pos.1, copy_btn);
                let copy_rr = D2D1_ROUNDED_RECT {
                    rect: copy_btn,
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                let (copy_fill, copy_border, copy_fg) = if reply_copied {
                    (
                        if copy_hovered {
                            &copied_hover_brush
                        } else {
                            &copied_bg_brush
                        },
                        &copied_border_brush,
                        &green_brush,
                    )
                } else {
                    (
                        if copy_hovered {
                            &copy_hover_brush
                        } else {
                            &copy_bg_brush
                        },
                        &copy_border_brush,
                        &text_brush,
                    )
                };
                target.FillRoundedRectangle(&copy_rr, copy_fill);
                target.DrawRoundedRectangle(&copy_rr, copy_border, 1.0, None);

                let cy = (copy_btn.top + copy_btn.bottom) * 0.5;
                let (group_w, label) = if reply_copied {
                    (58.0, "Copied")
                } else {
                    (46.0, "Copy")
                };
                let group_left = (copy_btn.left + copy_btn.right - group_w) * 0.5;
                if reply_copied {
                    Self::draw_checkmark_icon(target, group_left + 5.0, cy, copy_fg);
                } else {
                    Self::draw_copy_icon(target, group_left + 5.0, cy, copy_fg);
                }
                if let Ok(btn_fmt) = d2d.create_text_format(12.0, true, false) {
                    let copy_text_rect = D2D_RECT_F {
                        left: group_left + 14.0,
                        top: copy_btn.top,
                        right: copy_btn.right - 2.0,
                        bottom: copy_btn.bottom,
                    };
                    let copy_lbl = to_wide(label);
                    target.DrawText(
                        &copy_lbl,
                        &btn_fmt,
                        &copy_text_rect,
                        copy_fg,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Quick Reply language dropdown (drawn last so it sits on top of panel controls)
            let reply_items: Vec<(&str, bool)> = match dropdown {
                ActiveDropdown::ReplySource => reply_source_options()
                    .into_iter()
                    .map(|(code, _, name)| (name, reply_src.eq_ignore_ascii_case(code)))
                    .collect(),
                ActiveDropdown::ReplyTarget => TargetLanguage::ALL
                    .iter()
                    .map(|l| (l.display_name(), reply_dst.eq_ignore_ascii_case(l.as_code())))
                    .collect(),
                _ => Vec::new(),
            };
            if !reply_items.is_empty() {
                let anchor = if dropdown == ActiveDropdown::ReplySource {
                    reply_src_btn
                } else {
                    reply_dst_btn
                };
                let rects = Self::dropdown_item_rects(anchor, reply_items.len());
                if let (Some(first), Some(last)) = (rects.first(), rects.last()) {
                    let container = D2D_RECT_F {
                        left: first.left - 4.0,
                        top: first.top - 4.0,
                        right: first.right + 4.0,
                        bottom: last.bottom + 4.0,
                    };
                    let container_rr = D2D1_ROUNDED_RECT {
                        rect: container,
                        radiusX: 10.0,
                        radiusY: 10.0,
                    };
                    target.FillRoundedRectangle(&container_rr, &bg_brush);
                    target.DrawRoundedRectangle(&container_rr, &border_brush, 1.0, None);
                }
                if let Ok(item_fmt) = d2d.create_text_format(13.0, false, false) {
                    for ((label, is_selected), rect) in reply_items.iter().zip(rects.iter()) {
                        if *is_selected {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: *rect,
                                radiusX: 6.0,
                                radiusY: 6.0,
                            };
                            target.FillRoundedRectangle(&rr, &select_brush);
                        } else if point_in_rect(hover_pos.0, hover_pos.1, *rect) {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: *rect,
                                radiusX: 6.0,
                                radiusY: 6.0,
                            };
                            target.FillRoundedRectangle(&rr, &hover_brush);
                        }
                        let padded = D2D_RECT_F {
                            left: rect.left + 10.0,
                            top: rect.top,
                            right: rect.right - 8.0,
                            bottom: rect.bottom,
                        };
                        let w = to_wide(label);
                        target.DrawText(
                            &w,
                            &item_fmt,
                            &padded,
                            &text_brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }
        }
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(idx, _)| idx)
        .unwrap_or(s.len())
}

fn lparam_to_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<OverlayState<'static>>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state_cell = &*ptr;
    let Ok(mut state) = state_cell.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    match msg {
        WM_PAINT => {
            state.paint();
            let _ = windows::Win32::Graphics::Gdi::ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let cursor_id = match &state.mode {
                OverlayMode::Select {
                    hover_pos,
                    monitor_rect,
                    pill_offset,
                    dragging_pill,
                    reply_open,
                    reply_input,
                    reply_output,
                    reply_romanization,
                    ..
                } => {
                    if *dragging_pill {
                        IDC_ARROW
                    } else {
                        let (hx, hy) = *hover_pos;
                        let (pill, src_btn, dst_btn, ketik_btn) =
                            OverlayState::pill_layout(*monitor_rect, *pill_offset);
                        let over_pill_btn = point_in_rect(hx, hy, src_btn)
                            || point_in_rect(hx, hy, dst_btn)
                            || point_in_rect(hx, hy, ketik_btn);
                        let over_pill_drag = point_in_rect(hx, hy, pill) && !over_pill_btn;
                        let mut over_panel_drag = false;
                        let mut over_disabled_speak = false;
                        if *reply_open {
                            let (input_h, output_h) = state.quick_reply_heights(
                                *monitor_rect,
                                reply_input,
                                reply_output,
                                reply_romanization.as_deref(),
                            );
                            let (panel, reply_src_btn, swap_btn, reply_dst_btn, _, speak_btn, _, _) =
                                OverlayState::quick_reply_layout(
                                    *monitor_rect,
                                    *pill_offset,
                                    input_h,
                                    output_h,
                                );
                            let over_header_btn = point_in_rect(hx, hy, reply_src_btn)
                                || point_in_rect(hx, hy, swap_btn)
                                || point_in_rect(hx, hy, reply_dst_btn);
                            over_panel_drag = point_in_rect(hx, hy, panel)
                                && hy <= panel.top + 42.0
                                && !over_header_btn;
                            over_disabled_speak = !reply_output.is_empty()
                                && !crate::tts::is_tts_supported(reply_output)
                                && point_in_rect(hx, hy, speak_btn);
                        }
                        if over_pill_drag || over_panel_drag || over_disabled_speak {
                            IDC_ARROW
                        } else if state.is_over_ui(hx, hy) {
                            IDC_HAND
                        } else {
                            IDC_CROSS
                        }
                    }
                }
                OverlayMode::InPlace { .. } => IDC_ARROW,
            };
            if let Ok(hcur) = LoadCursorW(None, cursor_id) {
                SetCursor(hcur);
            }
            LRESULT(1)
        }
        WM_TIMER if wparam.0 == CARET_TIMER_ID => {
            if let OverlayMode::Select {
                reply_open,
                caret_visible,
                ..
            } = &mut state.mode
            {
                if *reply_open {
                    *caret_visible = !*caret_visible;
                    state.paint();
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let OverlayMode::Select {
                reply_open,
                reply_input,
                reply_cursor,
                reply_selected_all,
                follow_caret,
                reply_copied,
                caret_visible,
                ..
            } = &mut state.mode
            {
                if *reply_open {
                    if let Some(ch) = char::from_u32(wparam.0 as u32) {
                        if !ch.is_control() {
                            if *reply_selected_all {
                                reply_input.clear();
                                *reply_cursor = 0;
                                *reply_selected_all = false;
                            }
                            let byte_idx = char_to_byte_idx(reply_input, *reply_cursor);
                            reply_input.insert(byte_idx, ch);
                            *reply_cursor += 1;
                            *follow_caret = true;
                            *reply_copied = false;
                            *caret_visible = true;
                            state.paint();
                        }
                    }
                    return LRESULT(0);
                }
            }
            drop(state);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                let mut need_release = false;
                match &mut state.mode {
                    OverlayMode::Select {
                        dragging,
                        dragging_pill,
                        result,
                        done,
                        ..
                    } => {
                        if *dragging || *dragging_pill {
                            *dragging = false;
                            *dragging_pill = false;
                            need_release = true;
                        }
                        *result = None;
                        *done = true;
                    }
                    OverlayMode::InPlace { done, .. } => {
                        *done = true;
                    }
                }
                drop(state);
                if need_release {
                    let _ = ReleaseCapture();
                }
                return LRESULT(0);
            }

            if let OverlayMode::Select {
                offline_mode,
                gemini_api_key,
                reply_open,
                reply_src,
                reply_dst,
                reply_input,
                reply_cursor,
                reply_selected_all,
                input_scroll_y,
                output_scroll_y,
                follow_caret,
                reply_output,
                reply_romanization,
                reply_copied,
                reply_is_offline,
                caret_visible,
                ..
            } = &mut state.mode
            {
                if *reply_open {
                    let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let mut handled = true;

                    if vk == VK_RETURN.0 && shift_down {
                        if *reply_selected_all {
                            reply_input.clear();
                            *reply_cursor = 0;
                            *reply_selected_all = false;
                        }
                        let byte_idx = char_to_byte_idx(reply_input, *reply_cursor);
                        reply_input.insert(byte_idx, '\n');
                        *reply_cursor += 1;
                        *follow_caret = true;
                        *reply_copied = false;
                    } else if vk == VK_RETURN.0 {
                        if !reply_input.trim().is_empty() {
                            match crate::translate::translate_by_codes(
                                reply_input,
                                reply_src,
                                reply_dst,
                                *offline_mode,
                                gemini_api_key.as_deref(),
                            ) {
                                Ok(res) => {
                                    *reply_output = res.translated_text;
                                    *reply_romanization = res.romanization;
                                    *reply_is_offline = res.is_offline;
                                    *output_scroll_y = 0.0;
                                    *reply_copied = !reply_output.is_empty()
                                        && crate::clipboard::set_text(reply_output).is_ok();
                                }
                                Err(err) => {
                                    *reply_output = format!("Error: {err}");
                                    *reply_romanization = None;
                                    *reply_is_offline = false;
                                    *output_scroll_y = 0.0;
                                    *reply_copied = false;
                                }
                            }
                        }
                    } else if vk == VK_BACK.0 {
                        if *reply_selected_all {
                            reply_input.clear();
                            *reply_cursor = 0;
                            *reply_selected_all = false;
                            *input_scroll_y = 0.0;
                            *reply_copied = false;
                        } else if *reply_cursor > 0 {
                            *reply_cursor -= 1;
                            let byte_idx = char_to_byte_idx(reply_input, *reply_cursor);
                            reply_input.remove(byte_idx);
                            if reply_input.is_empty() {
                                *input_scroll_y = 0.0;
                            }
                            *reply_copied = false;
                        }
                        *follow_caret = true;
                    } else if vk == VK_DELETE.0 {
                        if *reply_selected_all {
                            reply_input.clear();
                            *reply_cursor = 0;
                            *reply_selected_all = false;
                            *input_scroll_y = 0.0;
                            *reply_copied = false;
                        } else if *reply_cursor < reply_input.chars().count() {
                            let byte_idx = char_to_byte_idx(reply_input, *reply_cursor);
                            reply_input.remove(byte_idx);
                            if reply_input.is_empty() {
                                *input_scroll_y = 0.0;
                            }
                            *reply_copied = false;
                        }
                        *follow_caret = true;
                    } else if vk == VK_LEFT.0 {
                        *reply_selected_all = false;
                        *reply_cursor = reply_cursor.saturating_sub(1);
                        *follow_caret = true;
                    } else if vk == VK_RIGHT.0 {
                        *reply_selected_all = false;
                        let max_c = reply_input.chars().count();
                        *reply_cursor = (*reply_cursor + 1).min(max_c);
                        *follow_caret = true;
                    } else if vk == VK_HOME.0 {
                        *reply_selected_all = false;
                        *reply_cursor = 0;
                        *follow_caret = true;
                    } else if vk == VK_END.0 {
                        *reply_selected_all = false;
                        *reply_cursor = reply_input.chars().count();
                        *follow_caret = true;
                    } else if ctrl_down && vk == b'A' as u16 {
                        *reply_selected_all = !reply_input.is_empty();
                        *reply_cursor = reply_input.chars().count();
                        *follow_caret = true;
                    } else if ctrl_down && vk == b'V' as u16 {
                        if let Some(pasted) = crate::clipboard::get_text() {
                            let sanitized = pasted.replace("\r\n", "\n").replace('\r', "\n");
                            if *reply_selected_all {
                                reply_input.clear();
                                *reply_cursor = 0;
                                *reply_selected_all = false;
                            }
                            let byte_idx = char_to_byte_idx(reply_input, *reply_cursor);
                            reply_input.insert_str(byte_idx, &sanitized);
                            *reply_cursor += sanitized.chars().count();
                            *follow_caret = true;
                            *reply_copied = false;
                        }
                    } else if ctrl_down && vk == b'C' as u16 {
                        if !reply_output.is_empty() {
                            *reply_copied = crate::clipboard::set_text(reply_output).is_ok();
                        } else if !reply_input.is_empty() {
                            let _ = crate::clipboard::set_text(reply_input);
                        }
                    } else {
                        handled = false;
                    }

                    if handled {
                        *caret_visible = true;
                        state.paint();
                        return LRESULT(0);
                    }
                }
            }

            drop(state);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_RBUTTONDOWN | WM_RBUTTONUP => {
            let mut need_release = false;
            match &mut state.mode {
                OverlayMode::Select {
                    dragging,
                    result,
                    done,
                    ..
                } => {
                    if *dragging {
                        *dragging = false;
                        need_release = true;
                    }
                    *result = None;
                    *done = true;
                }
                OverlayMode::InPlace { done, .. } => {
                    *done = true;
                }
            }
            drop(state);
            if need_release {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            if let OverlayMode::InPlace { done, .. } = &mut state.mode {
                *done = true;
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_to_xy(lparam);
            let xf = x as f32;
            let yf = y as f32;

            let (input_h, output_h) = match &state.mode {
                OverlayMode::Select {
                    monitor_rect,
                    reply_input,
                    reply_output,
                    reply_romanization,
                    ..
                } => OverlayState::quick_reply_heights_for_d2d(
                    &state.d2d,
                    *monitor_rect,
                    reply_input,
                    reply_output,
                    reply_romanization.as_deref(),
                ),
                OverlayMode::InPlace { .. } => (42.0, 0.0),
            };

            match &mut state.mode {
                OverlayMode::InPlace { done, .. } => {
                    *done = true;
                }
                OverlayMode::Select {
                    source,
                    target,
                    offline_mode,
                    dropdown,
                    dragging,
                    drag_start,
                    drag_end,
                    monitor_rect,
                    pill_offset,
                    dragging_pill,
                    pill_drag_anchor,
                    pill_drag_start_offset,
                    reply_open,
                    reply_src,
                    reply_dst,
                    reply_input: _,
                    reply_selected_all,
                    reply_output,
                    reply_romanization,
                    reply_copied,
                    caret_visible,
                    ..
                } => {
                    let (pill, src_btn, dst_btn, ketik_btn) =
                        OverlayState::pill_layout(*monitor_rect, *pill_offset);
                    let (
                        panel,
                        reply_src_btn,
                        swap_btn,
                        reply_dst_btn,
                        _input_box,
                        speak_btn,
                        copy_btn,
                        _output_box,
                    ) = OverlayState::quick_reply_layout(
                        *monitor_rect,
                        *pill_offset,
                        input_h,
                        output_h,
                    );

                    // Check dropdown items first if open
                    if *dropdown == ActiveDropdown::Source {
                        let rects =
                            OverlayState::dropdown_item_rects(src_btn, SourceLanguage::ALL.len());
                        for (idx, r) in rects.iter().enumerate() {
                            if point_in_rect(xf, yf, *r) {
                                *source = SourceLanguage::ALL[idx];
                                *dropdown = ActiveDropdown::None;
                                state.paint();
                                return LRESULT(0);
                            }
                        }
                    } else if *dropdown == ActiveDropdown::Target {
                        let rects =
                            OverlayState::dropdown_item_rects(dst_btn, TargetLanguage::ALL.len());
                        for (idx, r) in rects.iter().enumerate() {
                            if point_in_rect(xf, yf, *r) {
                                *target = TargetLanguage::ALL[idx].as_code().to_string();
                                *dropdown = ActiveDropdown::None;
                                state.paint();
                                return LRESULT(0);
                            }
                        }
                    } else if *dropdown == ActiveDropdown::ReplySource && *reply_open {
                        let opts = reply_source_options();
                        let rects = OverlayState::dropdown_item_rects(reply_src_btn, opts.len());
                        for (idx, r) in rects.iter().enumerate() {
                            if point_in_rect(xf, yf, *r) {
                                *reply_src = opts[idx].0.to_string();
                                *reply_copied = false;
                                *dropdown = ActiveDropdown::None;
                                state.paint();
                                return LRESULT(0);
                            }
                        }
                    } else if *dropdown == ActiveDropdown::ReplyTarget && *reply_open {
                        let rects = OverlayState::dropdown_item_rects(
                            reply_dst_btn,
                            TargetLanguage::ALL.len(),
                        );
                        for (idx, r) in rects.iter().enumerate() {
                            if point_in_rect(xf, yf, *r) {
                                *reply_dst = TargetLanguage::ALL[idx].as_code().to_string();
                                *reply_copied = false;
                                *dropdown = ActiveDropdown::None;
                                state.paint();
                                return LRESULT(0);
                            }
                        }
                    }

                    if point_in_rect(xf, yf, ketik_btn) {
                        *dropdown = ActiveDropdown::None;
                        *reply_open = !*reply_open;
                        *caret_visible = *reply_open;
                        let now_open = *reply_open;
                        state.paint();
                        drop(state);
                        if now_open {
                            let _ = SetTimer(hwnd, CARET_TIMER_ID, 530, None);
                        } else {
                            let _ = KillTimer(hwnd, CARET_TIMER_ID);
                        }
                        return LRESULT(0);
                    }

                    if point_in_rect(xf, yf, src_btn) {
                        *dropdown = if *dropdown == ActiveDropdown::Source {
                            ActiveDropdown::None
                        } else {
                            ActiveDropdown::Source
                        };
                        state.paint();
                        return LRESULT(0);
                    }

                    if point_in_rect(xf, yf, dst_btn) {
                        *dropdown = if *dropdown == ActiveDropdown::Target {
                            ActiveDropdown::None
                        } else {
                            ActiveDropdown::Target
                        };
                        state.paint();
                        return LRESULT(0);
                    }

                    if *reply_open && point_in_rect(xf, yf, panel) {
                        if point_in_rect(xf, yf, reply_src_btn) {
                            *dropdown = if *dropdown == ActiveDropdown::ReplySource {
                                ActiveDropdown::None
                            } else {
                                ActiveDropdown::ReplySource
                            };
                        } else if point_in_rect(xf, yf, reply_dst_btn) {
                            *dropdown = if *dropdown == ActiveDropdown::ReplyTarget {
                                ActiveDropdown::None
                            } else {
                                ActiveDropdown::ReplyTarget
                            };
                        } else if point_in_rect(xf, yf, swap_btn) {
                            *dropdown = ActiveDropdown::None;
                            if !reply_src.eq_ignore_ascii_case("auto") {
                                std::mem::swap(reply_src, reply_dst);
                                *reply_romanization = None;
                                *reply_copied = false;
                            }
                        } else if !reply_output.is_empty() && point_in_rect(xf, yf, speak_btn) {
                            *dropdown = ActiveDropdown::None;
                            if crate::tts::is_tts_supported(reply_output) {
                                crate::tts::speak_async(
                                    reply_output.clone(),
                                    reply_dst.clone(),
                                    *offline_mode,
                                );
                            }
                        } else if !reply_output.is_empty() && point_in_rect(xf, yf, copy_btn) {
                            *dropdown = ActiveDropdown::None;
                            *reply_copied = crate::clipboard::set_text(reply_output).is_ok();
                        } else if yf <= panel.top + 42.0 {
                            *dropdown = ActiveDropdown::None;
                            *dragging_pill = true;
                            *pill_drag_anchor = (x, y);
                            *pill_drag_start_offset = *pill_offset;
                            state.paint();
                            drop(state);
                            SetCapture(hwnd);
                            return LRESULT(0);
                        } else {
                            *dropdown = ActiveDropdown::None;
                            *reply_selected_all = false;
                            *caret_visible = true;
                        }
                        state.paint();
                        return LRESULT(0);
                    }

                    if point_in_rect(xf, yf, pill) {
                        *dropdown = ActiveDropdown::None;
                        *dragging_pill = true;
                        *pill_drag_anchor = (x, y);
                        *pill_drag_start_offset = *pill_offset;
                        state.paint();
                        drop(state);
                        SetCapture(hwnd);
                        return LRESULT(0);
                    }

                    // Clicking outside closes any open dropdown without starting a drag
                    if *dropdown != ActiveDropdown::None {
                        *dropdown = ActiveDropdown::None;
                        state.paint();
                        return LRESULT(0);
                    }

                    *dragging = true;
                    *drag_start = (x, y);
                    *drag_end = (x, y);
                    state.paint();
                    drop(state);
                    SetCapture(hwnd);
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32 / 120.0;
            let (sx, sy) = lparam_to_xy(lparam);
            let mut pt = POINT { x: sx, y: sy };
            let _ = ScreenToClient(hwnd, &mut pt);
            let px = pt.x as f32;
            let py = pt.y as f32;

            let mut need_paint = false;
            let (input_h, output_h) = match &state.mode {
                OverlayMode::Select {
                    reply_open: true,
                    monitor_rect,
                    reply_input,
                    reply_output,
                    reply_romanization,
                    ..
                } => OverlayState::quick_reply_heights_for_d2d(
                    &state.d2d,
                    *monitor_rect,
                    reply_input,
                    reply_output,
                    reply_romanization.as_deref(),
                ),
                _ => (42.0, 0.0),
            };

            if let OverlayMode::Select {
                reply_open: true,
                monitor_rect,
                pill_offset,
                input_scroll_y,
                output_scroll_y,
                follow_caret,
                reply_output,
                ..
            } = &mut state.mode
            {
                let (_panel, _, _, _, input_box, _, _, output_box) =
                    OverlayState::quick_reply_layout(
                        *monitor_rect,
                        *pill_offset,
                        input_h,
                        output_h,
                    );
                if point_in_rect(px, py, input_box) {
                    *input_scroll_y = (*input_scroll_y - delta * 36.0).max(0.0);
                    *follow_caret = false;
                    need_paint = true;
                } else if !reply_output.is_empty() && point_in_rect(px, py, output_box) {
                    *output_scroll_y = (*output_scroll_y - delta * 36.0).max(0.0);
                    need_paint = true;
                }
            }

            if need_paint {
                state.paint();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_to_xy(lparam);
            if let OverlayMode::Select {
                dragging,
                drag_end,
                dragging_pill,
                pill_drag_anchor,
                pill_drag_start_offset,
                pill_offset,
                monitor_rect,
                hover_pos,
                ..
            } = &mut state.mode
            {
                *hover_pos = (x as f32, y as f32);
                if *dragging_pill {
                    let dx = (x - pill_drag_anchor.0) as f32;
                    let dy = (y - pill_drag_anchor.1) as f32;
                    *pill_offset = OverlayState::clamp_pill_offset(
                        *monitor_rect,
                        (
                            pill_drag_start_offset.0 + dx,
                            pill_drag_start_offset.1 + dy,
                        ),
                    );
                    state.paint();
                } else if *dragging {
                    *drag_end = (x, y);
                    state.paint();
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut need_release = false;
            let state_ref = &mut *state;
            if let OverlayMode::Select {
                source,
                target,
                dragging,
                dragging_pill,
                drag_start,
                drag_end,
                result,
                done,
                ..
            } = &mut state_ref.mode
            {
                if *dragging_pill {
                    *dragging_pill = false;
                    drop(state);
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
                if *dragging {
                    *dragging = false;
                    need_release = true;
                    *drag_end = lparam_to_xy(lparam);

                    let left = drag_start.0.min(drag_end.0) + state_ref.snapshot.origin_x;
                    let top = drag_start.1.min(drag_end.1) + state_ref.snapshot.origin_y;
                    let width = (drag_start.0 - drag_end.0).unsigned_abs();
                    let height = (drag_start.1 - drag_end.1).unsigned_abs();

                    *result = Some(RegionSelection {
                        rect: ScreenRect {
                            x: left,
                            y: top,
                            width,
                            height,
                        },
                        source_language: *source,
                        target_language: target.clone(),
                    });
                    *done = true;
                }
            }
            drop(state);
            if need_release {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            match &mut state.mode {
                OverlayMode::Select { done, .. } | OverlayMode::InPlace { done, .. } => {
                    *done = true;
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

fn run_overlay_window<'a>(
    snapshot: &'a ScreenSnapshot,
    mode: OverlayMode<'a>,
) -> Result<OverlayMode<'a>, String> {
    ensure_classes_registered()?;

    unsafe {
        let hinstance =
            GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let class_name = to_wide_null(OVERLAY_CLASS_NAME);
        let title = to_wide_null("IST Overlay");

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            snapshot.origin_x,
            snapshot.origin_y,
            snapshot.width as i32,
            snapshot.height as i32,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed for overlay: {e}"))?;

        let d2d = match D2DContext::new(hwnd, snapshot) {
            Ok(ctx) => ctx,
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
        };

        let state = RefCell::new(OverlayState {
            snapshot,
            d2d,
            mode,
        });
        let state_ptr = &state as *const RefCell<OverlayState<'a>> as isize;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        state.borrow_mut().paint();

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                if ret.0 == 0 {
                    // Preserve external WM_QUIT for the host message loop.
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            let is_done = match &state.borrow().mode {
                OverlayMode::Select { done, .. } | OverlayMode::InPlace { done, .. } => *done,
            };
            if is_done {
                break;
            }
        }

        let _ = KillTimer(hwnd, CARET_TIMER_ID);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        Ok(state.into_inner().mode)
    }
}

/// Freezes the screen with a dim overlay and top-center Floating Language Pill,
/// allowing the user to pick languages, open Quick Reply (`Ketik`), or drag a region rectangle.
pub fn select_region_with_languages(
    snapshot: &ScreenSnapshot,
    initial_source: SourceLanguage,
    initial_target: &str,
    offline_mode: bool,
    gemini_api_key: Option<&str>,
) -> Result<Option<RegionSelection>, String> {
    let monitor_rect = active_monitor_local_rect(snapshot);
    let mode = OverlayMode::Select {
        source: initial_source,
        target: initial_target.to_string(),
        offline_mode,
        gemini_api_key: gemini_api_key.map(|s| s.to_string()),
        dropdown: ActiveDropdown::None,
        dragging: false,
        drag_start: (0, 0),
        drag_end: (0, 0),
        hover_pos: (0.0, 0.0),
        monitor_rect,
        pill_offset: (0.0, 0.0),
        dragging_pill: false,
        pill_drag_anchor: (0, 0),
        pill_drag_start_offset: (0.0, 0.0),
        reply_open: false,
        reply_src: "id".to_string(),
        reply_dst: "en".to_string(),
        reply_input: String::new(),
        reply_cursor: 0,
        reply_selected_all: false,
        input_scroll_y: 0.0,
        output_scroll_y: 0.0,
        follow_caret: false,
        reply_output: String::new(),
        reply_romanization: None,
        reply_copied: false,
        reply_is_offline: false,
        caret_visible: false,
        result: None,
        done: false,
    };

    let finished = run_overlay_window(snapshot, mode)?;
    match finished {
        OverlayMode::Select { result, .. } => Ok(result),
        _ => Ok(None),
    }
}

/// Renders the translated lines in-place over the frozen screen snapshot until
/// the user presses `Esc`, clicks, or switches focus.
pub fn show_in_place_translation(
    snapshot: &ScreenSnapshot,
    translation: &InPlaceTranslation,
) -> Result<(), String> {
    let monitor_rect = active_monitor_local_rect(snapshot);
    let mode = OverlayMode::InPlace {
        translation,
        monitor_rect,
        done: false,
    };
    let _ = run_overlay_window(snapshot, mode)?;
    Ok(())
}

struct ToastState {
    dwrite_factory: IDWriteFactory,
    _d2d_factory: ID2D1Factory,
    target: ID2D1HwndRenderTarget,
    message: String,
    width: u32,
    height: u32,
    done: bool,
}

impl ToastState {
    fn paint(&self) {
        unsafe {
            self.target.BeginDraw();
            let rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.width as f32,
                bottom: self.height as f32,
            };
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 12.0,
                radiusY: 12.0,
            };

            if let (Ok(bg), Ok(border), Ok(fg)) = (
                self.target.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 0.09,
                        g: 0.10,
                        b: 0.13,
                        a: 1.0,
                    },
                    None,
                ),
                self.target.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.20,
                    },
                    None,
                ),
                self.target.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 0.96,
                        g: 0.97,
                        b: 0.99,
                        a: 1.0,
                    },
                    None,
                ),
            ) {
                self.target.FillRoundedRectangle(&rr, &bg);
                self.target.DrawRoundedRectangle(&rr, &border, 1.0, None);

                let family = to_wide_null("Segoe UI");
                let locale = to_wide_null("en-US");
                if let Ok(fmt) = self.dwrite_factory.CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    13.5,
                    PCWSTR(locale.as_ptr()),
                ) {
                    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    let w = to_wide(&self.message);
                    self.target.DrawText(
                        &w,
                        &fmt,
                        &rect,
                        &fg,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            let _ = self.target.EndDraw(None, None);
        }
    }
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToastState;
    match msg {
        WM_PAINT if !ptr.is_null() => {
            (*ptr).paint();
            let _ = windows::Win32::Graphics::Gdi::ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TOAST_TIMER_ID => {
            let _ = KillTimer(hwnd, TOAST_TIMER_ID);
            if !ptr.is_null() {
                (*ptr).done = true;
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let _ = KillTimer(hwnd, TOAST_TIMER_ID);
            if !ptr.is_null() {
                (*ptr).done = true;
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            let _ = KillTimer(hwnd, TOAST_TIMER_ID);
            if !ptr.is_null() {
                (*ptr).done = true;
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TOAST_TIMER_ID);
            if !ptr.is_null() {
                (*ptr).done = true;
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows a lightweight auto-dismissing toast notification near `anchor_rect`.
pub fn show_toast(anchor_rect: ScreenRect, message: &str, duration_ms: u32) -> Result<(), String> {
    ensure_classes_registered()?;

    let width = ((message.chars().count() as u32) * 8 + 48).clamp(180, 420);
    let height = 38_u32;
    let x = anchor_rect.x + (anchor_rect.width as i32 / 2) - (width as i32 / 2);
    let y = anchor_rect.y.max(24) - (height as i32) - 8;
    let y = if y < 12 { anchor_rect.y + 12 } else { y };

    unsafe {
        let hinstance =
            GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let class_name = to_wide_null(TOAST_CLASS_NAME);
        let title = to_wide_null("IST Toast");

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            x,
            y,
            width as i32,
            height as i32,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed for toast: {e}"))?;

        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 235, LWA_ALPHA);

        let d2d_factory: ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
        let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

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
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let target = d2d_factory
            .CreateHwndRenderTarget(&rt_props, &hwnd_props)
            .map_err(|e| format!("CreateHwndRenderTarget failed: {e}"))?;

        let mut state = ToastState {
            dwrite_factory,
            _d2d_factory: d2d_factory,
            target,
            message: message.to_string(),
            width,
            height,
            done: false,
        };
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut state as *mut ToastState as isize);

        let _ = ShowWindow(hwnd, SW_SHOW);
        state.paint();
        let _ = SetTimer(hwnd, TOAST_TIMER_ID, duration_ms.max(200), None);

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                if ret.0 == 0 {
                    // Preserve external WM_QUIT for the host message loop.
                    PostQuitMessage(msg.wParam.0 as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if state.done {
                break;
            }
        }

        let _ = KillTimer(hwnd, TOAST_TIMER_ID);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{reply_placeholder, OverlayState};
    use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

    #[test]
    fn clamp_pill_offset_respects_monitor_bounds() {
        let mon = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let (pill_far_tl, _, _, _) = OverlayState::pill_layout(mon, (-5000.0, -5000.0));
        assert!((pill_far_tl.left - 8.0).abs() < 0.01);
        assert!((pill_far_tl.top - 8.0).abs() < 0.01);

        let (pill_far_br, _, _, _) = OverlayState::pill_layout(mon, (5000.0, 5000.0));
        assert!((pill_far_br.right - (1920.0 - 8.0)).abs() < 0.01);
        assert!((pill_far_br.bottom - (1080.0 - 8.0)).abs() < 0.01);
    }

    #[test]
    fn reply_placeholder_matches_all_supported_languages() {
        assert_eq!(reply_placeholder("id"), "Ketik teks di sini...");
        assert_eq!(reply_placeholder("en"), "Type text here...");
        assert_eq!(reply_placeholder("en-slang"), "Type text here...");
        assert_eq!(reply_placeholder("en-s"), "Type text here...");
        assert_eq!(reply_placeholder("auto"), "Type text here...");
        assert_eq!(reply_placeholder("ja"), "ここにテキストを入力...");
        assert_eq!(reply_placeholder("zh-CN"), "在此输入文本...");
        assert_eq!(reply_placeholder("zh"), "在此输入文本...");
        assert_eq!(reply_placeholder("zh-Hans"), "在此输入文本...");
        assert_eq!(reply_placeholder("ko"), "여기에 텍스트를 입력하세요...");
        assert_eq!(reply_placeholder("ar"), "اكتب النص هنا...");
        assert_eq!(reply_placeholder("ar-SA"), "اكتب النص هنا...");
    }
}
