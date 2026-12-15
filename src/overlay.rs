use std::cell::RefCell;
use std::sync::Once;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget,
    ID2D1SolidColorBrush, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, GWLP_USERDATA, IDC_ARROW, IDC_CROSS, IDC_HAND, LWA_ALPHA,
    MSG, SW_SHOW, WM_DESTROY, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::types::{
    InPlaceTranslation, RegionSelection, ScreenRect, ScreenSnapshot, SourceLanguage,
    TargetLanguage,
};

const OVERLAY_CLASS_NAME: &str = "IST_Direct2DOverlayWindow";
const TOAST_CLASS_NAME: &str = "IST_ToastOverlayWindow";
const TOAST_TIMER_ID: usize = 1;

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
                    DWRITE_FONT_STYLE_NORMAL,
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
}

enum OverlayMode<'a> {
    Select {
        source: SourceLanguage,
        target: String,
        dropdown: ActiveDropdown,
        dragging: bool,
        drag_start: (i32, i32),
        drag_end: (i32, i32),
        hover_pos: (f32, f32),
        monitor_rect: D2D_RECT_F,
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
    fn pill_layout(monitor_rect: D2D_RECT_F) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
        let pill_w = 340.0_f32;
        let pill_h = 40.0_f32;
        let center_x = (monitor_rect.left + monitor_rect.right) * 0.5;
        let pill = D2D_RECT_F {
            left: center_x - pill_w * 0.5,
            top: monitor_rect.top + 22.0,
            right: center_x + pill_w * 0.5,
            bottom: monitor_rect.top + 22.0 + pill_h,
        };
        let src_btn = D2D_RECT_F {
            left: pill.left + 8.0,
            top: pill.top + 5.0,
            right: center_x - 16.0,
            bottom: pill.bottom - 5.0,
        };
        let dst_btn = D2D_RECT_F {
            left: center_x + 16.0,
            top: pill.top + 5.0,
            right: pill.right - 8.0,
            bottom: pill.bottom - 5.0,
        };
        (pill, src_btn, dst_btn)
    }

    fn dropdown_item_rects(anchor_btn: D2D_RECT_F, count: usize) -> Vec<D2D_RECT_F> {
        let item_h = 32.0_f32;
        let top_start = anchor_btn.bottom + 8.0;
        let width = (anchor_btn.right - anchor_btn.left).max(168.0);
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
            ..
        } = &self.mode
        else {
            return false;
        };
        let (pill, src_btn, dst_btn) = Self::pill_layout(*monitor_rect);
        if point_in_rect(x, y, pill) {
            return true;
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
            ActiveDropdown::None => {}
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
                        *source,
                        target_lang,
                        *dropdown,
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

            let _ = target.EndDraw(None, None);
        }
    }

    fn draw_language_pill(
        &self,
        monitor_rect: D2D_RECT_F,
        source: SourceLanguage,
        target_code: &str,
        dropdown: ActiveDropdown,
        hover_pos: (f32, f32),
    ) {
        unsafe {
            let target = &self.d2d.target;
            let (pill, src_btn, dst_btn) = Self::pill_layout(monitor_rect);

            let Ok(bg_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 0.09,
                g: 0.10,
                b: 0.13,
                a: 0.92,
            }) else {
                return;
            };
            let Ok(border_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.18,
            }) else {
                return;
            };
            let Ok(hover_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.12,
            }) else {
                return;
            };
            let Ok(active_brush) = self.d2d.create_brush(D2D1_COLOR_F {
                r: 0.29,
                g: 0.62,
                b: 1.0,
                a: 0.25,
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
                radiusX: 20.0,
                radiusY: 20.0,
            };
            target.FillRoundedRectangle(&pill_rr, &bg_brush);
            target.DrawRoundedRectangle(&pill_rr, &border_brush, 1.0, None);

            if dropdown == ActiveDropdown::Source || point_in_rect(hover_pos.0, hover_pos.1, src_btn)
            {
                let rr = D2D1_ROUNDED_RECT {
                    rect: src_btn,
                    radiusX: 14.0,
                    radiusY: 14.0,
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
                    radiusX: 14.0,
                    radiusY: 14.0,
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
                let arrow = to_wide("→");
                target.DrawText(
                    &arrow,
                    &fmt,
                    &arrow_rect,
                    &muted_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );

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
            }

            // Dropdown list if open
            let items: Vec<(&str, bool)> = match dropdown {
                ActiveDropdown::Source => SourceLanguage::ALL
                    .iter()
                    .map(|l| (l.display_name(), *l == source))
                    .collect(),
                ActiveDropdown::Target => TargetLanguage::ALL
                    .iter()
                    .map(|l| (l.display_name(), l.as_code() == target_code))
                    .collect(),
                ActiveDropdown::None => Vec::new(),
            };

            if !items.is_empty() {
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

                if let Ok(item_fmt) = self.d2d.create_text_format(13.0, false, false) {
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
                OverlayMode::Select { hover_pos, .. } => {
                    if state.is_over_ui(hover_pos.0, hover_pos.1) {
                        IDC_HAND
                    } else {
                        IDC_CROSS
                    }
                }
                OverlayMode::InPlace { .. } => IDC_ARROW,
            };
            if let Ok(hcur) = LoadCursorW(None, cursor_id) {
                SetCursor(hcur);
            }
            LRESULT(1)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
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
                return LRESULT(0);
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

            match &mut state.mode {
                OverlayMode::InPlace { done, .. } => {
                    *done = true;
                }
                OverlayMode::Select {
                    source,
                    target,
                    dropdown,
                    dragging,
                    drag_start,
                    drag_end,
                    monitor_rect,
                    ..
                } => {
                    let (_pill, src_btn, dst_btn) = OverlayState::pill_layout(*monitor_rect);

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
        WM_MOUSEMOVE => {
            let (x, y) = lparam_to_xy(lparam);
            if let OverlayMode::Select {
                dragging,
                drag_end,
                hover_pos,
                ..
            } = &mut state.mode
            {
                *hover_pos = (x as f32, y as f32);
                if *dragging {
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
                drag_start,
                drag_end,
                result,
                done,
                ..
            } = &mut state_ref.mode
            {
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

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        Ok(state.into_inner().mode)
    }
}

/// Freezes the screen with a dim overlay and top-center Floating Language Pill,
/// allowing the user to pick languages or drag a region rectangle.
pub fn select_region_with_languages(
    snapshot: &ScreenSnapshot,
    initial_source: SourceLanguage,
    initial_target: &str,
) -> Result<Option<RegionSelection>, String> {
    let monitor_rect = active_monitor_local_rect(snapshot);
    let mode = OverlayMode::Select {
        source: initial_source,
        target: initial_target.to_string(),
        dropdown: ActiveDropdown::None,
        dragging: false,
        drag_start: (0, 0),
        drag_end: (0, 0),
        hover_pos: (0.0, 0.0),
        monitor_rect,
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
