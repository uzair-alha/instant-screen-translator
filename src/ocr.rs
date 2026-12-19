use crate::types::{CapturedRegion, OcrLine, OcrResult, ScreenRect, SourceLanguage};
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, IBuffer};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

/// Ensures WinRT is initialized on the calling thread without calling `RoUninitialize()`,
/// because `windows::core::FactoryCache` caches WinRT activation factories in process-wide statics.
fn ensure_winrt_initialized() -> Result<(), String> {
    unsafe {
        match RoInitialize(RO_INIT_MULTITHREADED) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == RPC_E_CHANGED_MODE => Ok(()),
            Err(e) => Err(format!("RoInitialize failed: {e}")),
        }
    }
}

/// Runs Windows.Media.Ocr on a cropped BGRA8 region.
///
/// Returns `OcrResult { text: "", detected_language: None }` when no text is detected.
pub fn recognize_text(
    region: &CapturedRegion,
    source_lang: SourceLanguage,
) -> Result<OcrResult, String> {
    if region.width == 0 || region.height == 0 {
        return Ok(OcrResult {
            text: String::new(),
            lines: Vec::new(),
            detected_language: None,
        });
    }

    let expected_len = (region.width as usize)
        .checked_mul(region.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "CapturedRegion dimensions overflow".to_string())?;

    if region.bgra_pixels.len() < expected_len {
        return Err(format!(
            "CapturedRegion buffer too small: expected {} bytes, got {}",
            expected_len,
            region.bgra_pixels.len()
        ));
    }

    ensure_winrt_initialized()?;

    let max_dim = OcrEngine::MaxImageDimension()
        .map_err(|e| format!("Failed to query OcrEngine::MaxImageDimension: {e}"))?;
    if region.width > max_dim || region.height > max_dim {
        return Err(format!(
            "Selected region ({}x{}) exceeds Windows OCR max dimension ({max_dim}px)",
            region.width, region.height
        ));
    }

    let (bitmap, scale) = if region.width < 600
        && region.height < 250
        && region.width.saturating_mul(2) <= max_dim
        && region.height.saturating_mul(2) <= max_dim
    {
        let upscaled = upscale_bgra_2x(&region.bgra_pixels, region.width, region.height);
        let bmp = create_software_bitmap(region.width * 2, region.height * 2, &upscaled)?;
        (bmp, 2.0_f32)
    } else {
        let bmp = create_software_bitmap(region.width, region.height, &region.bgra_pixels)?;
        (bmp, 1.0_f32)
    };

    match source_lang.as_bcp47() {
        Some(tag) => recognize_with_language_tag(&bitmap, tag, region.rect, scale),
        None => recognize_auto(&bitmap, region.rect, scale),
    }
}

fn upscale_bgra_2x(pixels: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let dst_w = w * 2;
    let dst_h = h * 2;
    let mut out = vec![0u8; dst_w * dst_h * 4];
    if w == 0 || h == 0 || pixels.len() < w * h * 4 {
        return out;
    }

    for dy in 0..dst_h {
        let sy_f = (dy as f32 + 0.5) * 0.5 - 0.5;
        let y0 = (sy_f.floor().max(0.0) as usize).min(h - 1);
        let y1 = (y0 + 1).min(h - 1);
        let fy = (sy_f - y0 as f32).clamp(0.0, 1.0);

        for dx in 0..dst_w {
            let sx_f = (dx as f32 + 0.5) * 0.5 - 0.5;
            let x0 = (sx_f.floor().max(0.0) as usize).min(w - 1);
            let x1 = (x0 + 1).min(w - 1);
            let fx = (sx_f - x0 as f32).clamp(0.0, 1.0);

            let i00 = (y0 * w + x0) * 4;
            let i10 = (y0 * w + x1) * 4;
            let i01 = (y1 * w + x0) * 4;
            let i11 = (y1 * w + x1) * 4;
            let dst_idx = (dy * dst_w + dx) * 4;

            for c in 0..4 {
                let top = pixels[i00 + c] as f32 * (1.0 - fx) + pixels[i10 + c] as f32 * fx;
                let bot = pixels[i01 + c] as f32 * (1.0 - fx) + pixels[i11 + c] as f32 * fx;
                let val = top * (1.0 - fy) + bot * fy;
                out[dst_idx + c] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn create_software_bitmap(
    width: u32,
    height: u32,
    bgra_pixels: &[u8],
) -> Result<SoftwareBitmap, String> {
    let writer = DataWriter::new().map_err(|e| format!("DataWriter::new failed: {e}"))?;
    writer
        .WriteBytes(bgra_pixels)
        .map_err(|e| format!("DataWriter::WriteBytes failed: {e}"))?;
    let buffer: IBuffer = writer
        .DetachBuffer()
        .map_err(|e| format!("DataWriter::DetachBuffer failed: {e}"))?;

    let bitmap = SoftwareBitmap::CreateWithAlpha(
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
        BitmapAlphaMode::Ignore,
    )
    .map_err(|e| format!("SoftwareBitmap::CreateWithAlpha failed: {e}"))?;

    bitmap
        .CopyFromBuffer(&buffer)
        .map_err(|e| format!("SoftwareBitmap::CopyFromBuffer failed: {e}"))?;

    Ok(bitmap)
}

fn recognize_with_language_tag(
    bitmap: &SoftwareBitmap,
    tag: &str,
    region_rect: ScreenRect,
    scale: f32,
) -> Result<OcrResult, String> {
    let lang = Language::CreateLanguage(&HSTRING::from(tag))
        .map_err(|e| format!("Language::CreateLanguage('{tag}') failed: {e}"))?;

    let supported = OcrEngine::IsLanguageSupported(&lang)
        .map_err(|e| format!("OcrEngine::IsLanguageSupported('{tag}') failed: {e}"))?;

    if !supported {
        return Err(format!(
            "Windows OCR language pack for '{tag}' is not installed. Switch source to Auto or install it in Windows Settings."
        ));
    }

    let engine = OcrEngine::TryCreateFromLanguage(&lang)
        .map_err(|e| format!("OcrEngine::TryCreateFromLanguage('{tag}') failed: {e}"))?;

    run_engine(&engine, bitmap, tag, region_rect, scale)
}

fn recognize_auto(
    bitmap: &SoftwareBitmap,
    region_rect: ScreenRect,
    scale: f32,
) -> Result<OcrResult, String> {
    let mut engines: Vec<(String, OcrEngine)> = Vec::new();
    let mut seen_tags: Vec<String> = Vec::new();

    if let Ok(profile_engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        let tag = profile_engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .map(|h| h.to_string())
            .unwrap_or_else(|_| "user".to_string());
        seen_tags.push(tag.to_ascii_lowercase());
        engines.push((tag, profile_engine));
    }

    if let Ok(available) = OcrEngine::AvailableRecognizerLanguages() {
        // Collect available languages and prioritize common game languages.
        let mut candidates: Vec<(u8, String, Language)> = Vec::new();
        if let Ok(count) = available.Size() {
            for i in 0..count {
                if let Ok(lang) = available.GetAt(i) {
                    if let Ok(tag_h) = lang.LanguageTag() {
                        let tag = tag_h.to_string();
                        let lower = tag.to_ascii_lowercase();
                        if seen_tags.iter().any(|s| s == &lower) {
                            continue;
                        }
                        let priority = auto_language_priority(&lower);
                        candidates.push((priority, tag, lang));
                    }
                }
            }
        }
        candidates.sort_by_key(|(prio, _, _)| *prio);

        for (_, tag, lang) in candidates {
            if engines.len() >= 5 {
                break;
            }
            let lower = tag.to_ascii_lowercase();
            if seen_tags.iter().any(|s| s == &lower) {
                continue;
            }
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                seen_tags.push(lower);
                engines.push((tag, engine));
            }
        }
    }

    if engines.is_empty() {
        return Err("No Windows OCR recognizer languages are installed".to_string());
    }

    let mut best_score = 0i32;
    let mut best_result: Option<OcrResult> = None;

    for (tag, engine) in &engines {
        if let Ok(res) = run_engine(engine, bitmap, tag, region_rect, scale) {
            if res.text.is_empty() {
                continue;
            }
            let score = score_ocr_text(&res.text, tag);
            if score > best_score {
                best_score = score;
                best_result = Some(res);
            }
        }
    }

    Ok(best_result.unwrap_or(OcrResult {
        text: String::new(),
        lines: Vec::new(),
        detected_language: None,
    }))
}

fn run_engine(
    engine: &OcrEngine,
    bitmap: &SoftwareBitmap,
    lang_tag: &str,
    region_rect: ScreenRect,
    scale: f32,
) -> Result<OcrResult, String> {
    let async_op = engine
        .RecognizeAsync(bitmap)
        .map_err(|e| format!("OcrEngine::RecognizeAsync failed: {e}"))?;
    let winrt_result = async_op
        .get()
        .map_err(|e| format!("OCR recognition failed: {e}"))?;

    let lines_view = winrt_result
        .Lines()
        .map_err(|e| format!("OcrResult::Lines failed: {e}"))?;
    let count = lines_view
        .Size()
        .map_err(|e| format!("OcrResult::Lines::Size failed: {e}"))?;

    let mut ocr_lines = Vec::with_capacity(count as usize);
    let mut joined_lines = Vec::with_capacity(count as usize);

    for i in 0..count {
        if let Ok(line) = lines_view.GetAt(i) {
            let raw_text = match line.Text() {
                Ok(h) => h.to_string(),
                Err(_) => continue,
            };
            let normalized_line = normalize_ocr_lines(&[raw_text]);
            if normalized_line.is_empty() {
                continue;
            }

            let line_rect = compute_line_virtual_rect(&line, region_rect, scale);
            joined_lines.push(normalized_line.clone());
            ocr_lines.push(OcrLine {
                text: normalized_line,
                rect: line_rect,
            });
        }
    }

    let normalized = joined_lines.join("\n");
    if normalized.is_empty() {
        Ok(OcrResult {
            text: String::new(),
            lines: Vec::new(),
            detected_language: None,
        })
    } else {
        Ok(OcrResult {
            text: normalized,
            lines: ocr_lines,
            detected_language: Some(lang_tag.to_string()),
        })
    }
}

fn compute_line_virtual_rect(
    line: &windows::Media::Ocr::OcrLine,
    region_rect: ScreenRect,
    scale: f32,
) -> ScreenRect {
    let Ok(words) = line.Words() else {
        return region_rect;
    };
    let Ok(word_count) = words.Size() else {
        return region_rect;
    };
    if word_count == 0 {
        return region_rect;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for w_idx in 0..word_count {
        if let Ok(word) = words.GetAt(w_idx) {
            if let Ok(r) = word.BoundingRect() {
                if r.Width > 0.0 && r.Height > 0.0 {
                    min_x = min_x.min(r.X);
                    min_y = min_y.min(r.Y);
                    max_x = max_x.max(r.X + r.Width);
                    max_y = max_y.max(r.Y + r.Height);
                }
            }
        }
    }

    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return region_rect;
    }

    let inv_scale = if scale > 0.0 { 1.0 / scale } else { 1.0 };
    let rel_x = ((min_x * inv_scale).floor().max(0.0) as u32).min(region_rect.width);
    let rel_y = ((min_y * inv_scale).floor().max(0.0) as u32).min(region_rect.height);
    let rel_right = ((max_x * inv_scale).ceil().max(0.0) as u32).min(region_rect.width);
    let rel_bottom = ((max_y * inv_scale).ceil().max(0.0) as u32).min(region_rect.height);

    let width = rel_right.saturating_sub(rel_x).max(1);
    let height = rel_bottom.saturating_sub(rel_y).max(1);

    ScreenRect {
        x: region_rect.x + rel_x as i32,
        y: region_rect.y + rel_y as i32,
        width,
        height,
    }
}

fn auto_language_priority(lower_tag: &str) -> u8 {
    if lower_tag.starts_with("en") {
        0
    } else if lower_tag.starts_with("ja") {
        1
    } else if lower_tag.starts_with("zh") {
        2
    } else if lower_tag.starts_with("ko") {
        3
    } else if lower_tag.starts_with("ar") {
        4
    } else {
        5
    }
}

/// Normalizes OCR lines by trimming whitespace, collapsing internal runs of spaces,
/// and dropping empty lines.
pub(crate) fn normalize_ocr_lines(lines: &[String]) -> String {
    let cleaned: Vec<String> = lines
        .iter()
        .map(|line| {
            line.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect();

    cleaned.join("\n")
}

/// Heuristic score used in `SourceLanguage::Auto` mode to pick the most plausible
/// OCR output across multiple installed recognizer languages.
pub(crate) fn score_ocr_text(text: &str, lang_tag: &str) -> i32 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }

    let lower_tag = lang_tag.to_ascii_lowercase();
    let mut score = 0i32;
    let mut has_kana = false;
    let mut has_hangul = false;
    let mut has_cjk = false;
    let mut has_arabic = false;
    let mut ascii_alpha = 0i32;
    let mut non_ws = 0i32;

    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            continue;
        }
        non_ws += 1;

        if ('\u{3040}'..='\u{30FF}').contains(&ch) || ('\u{FF65}'..='\u{FF9F}').contains(&ch) {
            has_kana = true;
            score += 4;
        } else if ('\u{AC00}'..='\u{D7AF}').contains(&ch)
            || ('\u{1100}'..='\u{11FF}').contains(&ch)
            || ('\u{3130}'..='\u{318F}').contains(&ch)
        {
            has_hangul = true;
            score += 4;
        } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch)
            || ('\u{3400}'..='\u{4DBF}').contains(&ch)
        {
            has_cjk = true;
            score += 3;
        } else if ('\u{0600}'..='\u{06FF}').contains(&ch)
            || ('\u{0750}'..='\u{077F}').contains(&ch)
            || ('\u{08A0}'..='\u{08FF}').contains(&ch)
        {
            has_arabic = true;
            score += 4;
        } else if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_alphabetic() {
                ascii_alpha += 1;
            }
            score += 2;
        } else if ch.is_alphanumeric() {
            score += 2;
        } else {
            // Punctuation/symbols contribute minimally.
            score += 0;
        }
    }

    if non_ws == 0 {
        return 0;
    }

    if lower_tag.starts_with("ja") && has_kana {
        score += 12;
    } else if lower_tag.starts_with("ko") && has_hangul {
        score += 12;
    } else if lower_tag.starts_with("zh") && has_cjk && !has_kana {
        score += 10;
    } else if lower_tag.starts_with("ar") && has_arabic {
        score += 12;
    } else if lower_tag.starts_with("en") && ascii_alpha >= 2 {
        score += 8;
    }

    score.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_ocr_lines_trims_and_drops_empty_lines() {
        let lines = vec![
            "   ".to_string(),
            "  Press   Start  ".to_string(),
            "".to_string(),
            "\tNew   Game \n".to_string(),
        ];
        assert_eq!(normalize_ocr_lines(&lines), "Press Start\nNew Game");
    }

    #[test]
    fn normalize_ocr_lines_returns_empty_for_whitespace_only() {
        let lines = vec!["   ".to_string(), "\t\n".to_string()];
        assert_eq!(normalize_ocr_lines(&lines), "");
    }

    #[test]
    fn score_ocr_text_prefers_matching_script_language() {
        let jp_text = "クエストを受注しますか？";
        assert!(score_ocr_text(jp_text, "ja") > score_ocr_text(jp_text, "en-US"));

        let ko_text = "게임을 시작합니다";
        assert!(score_ocr_text(ko_text, "ko") > score_ocr_text(ko_text, "en-US"));

        let zh_text = "开始新游戏";
        assert!(score_ocr_text(zh_text, "zh-Hans") > score_ocr_text(zh_text, "en-US"));

        let en_text = "Attack Power +15";
        assert!(score_ocr_text(en_text, "en-US") > score_ocr_text(en_text, "ja"));

        let ar_text = "مرحبا بكم في اللعبة";
        assert!(score_ocr_text(ar_text, "ar") > score_ocr_text(ar_text, "en-US"));
    }

    #[test]
    fn score_ocr_text_zero_for_empty() {
        assert_eq!(score_ocr_text("   \n\t ", "en-US"), 0);
    }

    #[test]
    fn upscale_bgra_2x_doubles_dimensions_and_preserves_solid_color() {
        let pixels = vec![10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255];
        let out = upscale_bgra_2x(&pixels, 2, 2);
        assert_eq!(out.len(), 4 * 4 * 4);
        for chunk in out.chunks_exact(4) {
            assert_eq!(chunk, &[10, 20, 30, 255]);
        }
    }
}
