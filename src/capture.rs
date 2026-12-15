use crate::types::{CapturedRegion, ScreenRect, ScreenSnapshot};
use std::mem::size_of;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

struct ScreenDcGuard(HDC);

impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
}

struct MemoryDcGuard(HDC);

impl Drop for MemoryDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);

impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

struct SelectObjectGuard {
    hdc: HDC,
    prev: HGDIOBJ,
}

impl Drop for SelectObjectGuard {
    fn drop(&mut self) {
        if !self.hdc.is_invalid() && !self.prev.is_invalid() {
            unsafe {
                let _ = SelectObject(self.hdc, self.prev);
            }
        }
    }
}

/// Captures the entire multi-monitor virtual screen into an in-memory top-down BGRA8 buffer.
///
/// Relies on the process manifest (`PerMonitorV2`) so `GetSystemMetrics` and `BitBlt`
/// operate in physical virtual-screen pixels. All GDI handles are released before returning.
pub fn capture_virtual_screen() -> Result<ScreenSnapshot, String> {
    unsafe {
        let origin_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let origin_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width_i32 = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height_i32 = GetSystemMetrics(SM_CYVIRTUALSCREEN);

        if width_i32 <= 0 || height_i32 <= 0 {
            return Err(format!(
                "Invalid virtual screen dimensions: {}x{}",
                width_i32, height_i32
            ));
        }

        let width = width_i32 as u32;
        let height = height_i32 as u32;

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("GetDC(None) failed".to_string());
        }
        let _screen_guard = ScreenDcGuard(screen_dc);

        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC failed".to_string());
        }
        let _mem_guard = MemoryDcGuard(mem_dc);

        let bitmap = CreateCompatibleBitmap(screen_dc, width_i32, height_i32);
        if bitmap.is_invalid() {
            return Err("CreateCompatibleBitmap failed".to_string());
        }
        let _bmp_guard = BitmapGuard(bitmap);

        let prev_obj = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
        if prev_obj.is_invalid() {
            return Err("SelectObject failed".to_string());
        }
        let _select_guard = SelectObjectGuard {
            hdc: mem_dc,
            prev: prev_obj,
        };

        BitBlt(
            mem_dc,
            0,
            0,
            width_i32,
            height_i32,
            screen_dc,
            origin_x,
            origin_y,
            SRCCOPY,
        )
        .map_err(|e| format!("BitBlt failed: {e}"))?;

        let buf_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| "Virtual screen buffer size overflow".to_string())?;

        let mut pixels = vec![0u8; buf_len];

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width_i32,
                // Negative height requests a top-down DIB matching ScreenSnapshot layout.
                biHeight: -height_i32,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let copied_lines = GetDIBits(
            mem_dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        if copied_lines == 0 {
            return Err("GetDIBits failed to copy screen pixels".to_string());
        }

        Ok(ScreenSnapshot {
            origin_x,
            origin_y,
            width,
            height,
            pixels,
        })
    }
}

/// Crops a virtual-screen rectangle from `snapshot` into a standalone BGRA8 `CapturedRegion`.
///
/// Coordinates outside the snapshot bounds are clamped; returns an error if the resulting
/// region is smaller than `ScreenRect::MIN_SELECTION_SIZE` or if the snapshot buffer is malformed.
pub fn crop_region(snapshot: &ScreenSnapshot, rect: ScreenRect) -> Result<CapturedRegion, String> {
    if rect.is_too_small() {
        return Err(format!(
            "Selected region ({}x{}) is smaller than minimum {}x{}",
            rect.width,
            rect.height,
            ScreenRect::MIN_SELECTION_SIZE,
            ScreenRect::MIN_SELECTION_SIZE
        ));
    }

    let expected_len = (snapshot.width as usize)
        .checked_mul(snapshot.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Snapshot dimensions overflow".to_string())?;

    if snapshot.pixels.len() < expected_len {
        return Err(format!(
            "Snapshot buffer too small: expected {} bytes, got {}",
            expected_len,
            snapshot.pixels.len()
        ));
    }

    let snap_left = snapshot.origin_x as i64;
    let snap_top = snapshot.origin_y as i64;
    let snap_right = snap_left + snapshot.width as i64;
    let snap_bottom = snap_top + snapshot.height as i64;

    let req_left = rect.x as i64;
    let req_top = rect.y as i64;
    let req_right = req_left + rect.width as i64;
    let req_bottom = req_top + rect.height as i64;

    let clamped_left = req_left.max(snap_left);
    let clamped_top = req_top.max(snap_top);
    let clamped_right = req_right.min(snap_right);
    let clamped_bottom = req_bottom.min(snap_bottom);

    let crop_w_i64 = clamped_right - clamped_left;
    let crop_h_i64 = clamped_bottom - clamped_top;

    if crop_w_i64 < ScreenRect::MIN_SELECTION_SIZE as i64
        || crop_h_i64 < ScreenRect::MIN_SELECTION_SIZE as i64
    {
        return Err(format!(
            "Clamped region ({}x{}) is smaller than minimum {}x{}",
            crop_w_i64.max(0),
            crop_h_i64.max(0),
            ScreenRect::MIN_SELECTION_SIZE,
            ScreenRect::MIN_SELECTION_SIZE
        ));
    }

    let crop_w = crop_w_i64 as u32;
    let crop_h = crop_h_i64 as u32;
    let rel_x = (clamped_left - snap_left) as usize;
    let rel_y = (clamped_top - snap_top) as usize;

    let src_stride = snapshot.width as usize * 4;
    let dst_stride = crop_w as usize * 4;
    let mut bgra_pixels = vec![0u8; dst_stride * crop_h as usize];

    for row in 0..crop_h as usize {
        let src_start = (rel_y + row) * src_stride + rel_x * 4;
        let dst_start = row * dst_stride;
        bgra_pixels[dst_start..dst_start + dst_stride]
            .copy_from_slice(&snapshot.pixels[src_start..src_start + dst_stride]);
    }

    Ok(CapturedRegion {
        rect: ScreenRect {
            x: clamped_left as i32,
            y: clamped_top as i32,
            width: crop_w,
            height: crop_h,
        },
        width: crop_w,
        height: crop_h,
        bgra_pixels,
    })
}

/// Samples surrounding border pixels around `rect` in `snapshot` to estimate
/// `(bg_color, fg_color)` packed as `0xFFRRGGBB` for in-place text masking.
pub fn sample_line_colors(snapshot: &ScreenSnapshot, rect: ScreenRect) -> (u32, u32) {
    const FALLBACK_BG: u32 = 0xFF1E1E1E;
    const LIGHT_FG: u32 = 0xFFFFFFFF;
    const DARK_FG: u32 = 0xFF141414;

    let expected_len = match (snapshot.width as usize)
        .checked_mul(snapshot.height as usize)
        .and_then(|px| px.checked_mul(4))
    {
        Some(len) if len > 0 && snapshot.pixels.len() >= len => len,
        _ => return (FALLBACK_BG, LIGHT_FG),
    };
    let _ = expected_len;

    let snap_left = snapshot.origin_x as i64;
    let snap_top = snapshot.origin_y as i64;
    let snap_right = snap_left + snapshot.width as i64;
    let snap_bottom = snap_top + snapshot.height as i64;

    let r_left = rect.x as i64;
    let r_top = rect.y as i64;
    let r_right = r_left + rect.width as i64;
    let r_bottom = r_top + rect.height as i64;

    let mut rs: Vec<u8> = Vec::new();
    let mut gs: Vec<u8> = Vec::new();
    let mut bs: Vec<u8> = Vec::new();

    let push_pixel = |vx: i64,
                      vy: i64,
                      rs: &mut Vec<u8>,
                      gs: &mut Vec<u8>,
                      bs: &mut Vec<u8>| {
        if vx < snap_left || vx >= snap_right || vy < snap_top || vy >= snap_bottom {
            return;
        }
        let rx = (vx - snap_left) as usize;
        let ry = (vy - snap_top) as usize;
        let idx = (ry * snapshot.width as usize + rx) * 4;
        bs.push(snapshot.pixels[idx]);
        gs.push(snapshot.pixels[idx + 1]);
        rs.push(snapshot.pixels[idx + 2]);
    };

    // Sample a 2px ring just outside the text bounding box.
    let x_start = (r_left - 2).max(snap_left);
    let x_end = (r_right + 2).min(snap_right);
    let y_start = (r_top - 2).max(snap_top);
    let y_end = (r_bottom + 2).min(snap_bottom);

    let step_x = ((x_end - x_start) / 32).max(1);
    let step_y = ((y_end - y_start) / 16).max(1);

    for offset in 1..=2 {
        let mut x = x_start;
        while x < x_end {
            push_pixel(x, r_top - offset, &mut rs, &mut gs, &mut bs);
            push_pixel(x, r_bottom - 1 + offset, &mut rs, &mut gs, &mut bs);
            x += step_x;
        }
        let mut y = y_start;
        while y < y_end {
            push_pixel(r_left - offset, y, &mut rs, &mut gs, &mut bs);
            push_pixel(r_right - 1 + offset, y, &mut rs, &mut gs, &mut bs);
            y += step_y;
        }
    }

    // Fallback: if rect touches all snapshot edges, sample its inner 1px perimeter.
    if rs.is_empty() {
        let mut x = r_left.max(snap_left);
        let x_lim = r_right.min(snap_right);
        while x < x_lim {
            push_pixel(x, r_top.max(snap_top), &mut rs, &mut gs, &mut bs);
            push_pixel(x, (r_bottom - 1).min(snap_bottom - 1), &mut rs, &mut gs, &mut bs);
            x += step_x;
        }
    }

    if rs.is_empty() {
        return (FALLBACK_BG, LIGHT_FG);
    }

    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();

    let mid = rs.len() / 2;
    let r = rs[mid];
    let g = gs[mid];
    let b = bs[mid];

    let bg_color = 0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    // Relative luminance (scaled by 10000): 0.2126*R + 0.7152*G + 0.0722*B
    let lum_x10000 = 2126 * (r as u32) + 7152 * (g as u32) + 722 * (b as u32);
    let fg_color = if lum_x10000 > 1_400_000 {
        DARK_FG
    } else {
        LIGHT_FG
    };

    (bg_color, fg_color)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_snapshot(origin_x: i32, origin_y: i32, width: u32, height: u32) -> ScreenSnapshot {
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) * 4) as usize;
                pixels[idx] = (x & 0xFF) as u8; // B
                pixels[idx + 1] = (y & 0xFF) as u8; // G
                pixels[idx + 2] = 0xAA; // R
                pixels[idx + 3] = 0xFF; // A
            }
        }
        ScreenSnapshot {
            origin_x,
            origin_y,
            width,
            height,
            pixels,
        }
    }

    #[test]
    fn crop_region_extracts_exact_pixels_with_negative_origin() {
        // Simulates a secondary monitor to the left of primary (-1920, 0).
        let snap = make_test_snapshot(-1920, -100, 100, 80);
        let rect = ScreenRect {
            x: -1910,
            y: -90,
            width: 12,
            height: 10,
        };

        let cropped = crop_region(&snap, rect).expect("crop should succeed");
        assert_eq!(cropped.width, 12);
        assert_eq!(cropped.height, 10);
        assert_eq!(cropped.rect, rect);
        assert_eq!(cropped.bgra_pixels.len(), 12 * 10 * 4);

        // Top-left pixel of crop corresponds to (x=10, y=10) in snapshot.
        assert_eq!(cropped.bgra_pixels[0], 10);
        assert_eq!(cropped.bgra_pixels[1], 10);
        assert_eq!(cropped.bgra_pixels[2], 0xAA);
        assert_eq!(cropped.bgra_pixels[3], 0xFF);
    }

    #[test]
    fn crop_region_clamps_to_snapshot_bounds() {
        let snap = make_test_snapshot(0, 0, 40, 40);
        let rect = ScreenRect {
            x: -5,
            y: 30,
            width: 20,
            height: 25,
        };

        let cropped = crop_region(&snap, rect).expect("clamped crop should be valid");
        assert_eq!(
            cropped.rect,
            ScreenRect {
                x: 0,
                y: 30,
                width: 15,
                height: 10,
            }
        );
    }

    #[test]
    fn crop_region_rejects_too_small_selection() {
        let snap = make_test_snapshot(0, 0, 100, 100);
        let rect = ScreenRect {
            x: 10,
            y: 10,
            width: 4,
            height: 20,
        };
        assert!(crop_region(&snap, rect).is_err());
    }

    #[test]
    fn sample_line_colors_detects_dark_and_light_backgrounds() {
        let make_solid = |origin_x: i32, origin_y: i32, b: u8, g: u8, r: u8| {
            let mut pixels = vec![0u8; 40 * 40 * 4];
            for chunk in pixels.chunks_exact_mut(4) {
                chunk[0] = b;
                chunk[1] = g;
                chunk[2] = r;
                chunk[3] = 0xFF;
            }
            ScreenSnapshot {
                origin_x,
                origin_y,
                width: 40,
                height: 40,
                pixels,
            }
        };

        let dark_snap = make_solid(-100, -50, 0x20, 0x15, 0x10);
        let (bg_dark, fg_dark) = sample_line_colors(
            &dark_snap,
            ScreenRect {
                x: -90,
                y: -40,
                width: 20,
                height: 12,
            },
        );
        assert_eq!(bg_dark, 0xFF101520);
        assert_eq!(fg_dark, 0xFFFFFFFF);

        let light_snap = make_solid(0, 0, 0xF0, 0xF5, 0xFA);
        let (bg_light, fg_light) = sample_line_colors(
            &light_snap,
            ScreenRect {
                x: 5,
                y: 5,
                width: 20,
                height: 12,
            },
        );
        assert_eq!(bg_light, 0xFFFAF5F0);
        assert_eq!(fg_light, 0xFF141414);
    }
}
