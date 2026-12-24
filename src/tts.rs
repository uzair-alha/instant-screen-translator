use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use windows::core::PCWSTR;
use windows::Win32::Media::Multimedia::mciSendStringW;

pub const MAX_TTS_CHARS: usize = 180;
const TTS_ENDPOINT: &str = "https://translate.google.com/translate_tts";
static TTS_LOCK: Mutex<()> = Mutex::new(());
static TTS_SEQ: AtomicU64 = AtomicU64::new(0);

/// Returns `true` when `text` is non-empty and within Google TTS's character limit (`MAX_TTS_CHARS`).
pub fn is_tts_supported(text: &str) -> bool {
    let len = text.trim().chars().count();
    len > 0 && len <= MAX_TTS_CHARS
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn mci_command(cmd: &str) -> Result<(), String> {
    let wide = to_wide_null(cmd);
    let err = unsafe { mciSendStringW(PCWSTR(wide.as_ptr()), None, None) };
    if err == 0 {
        Ok(())
    } else {
        Err(format!("mciSendStringW('{cmd}') failed with code {err}"))
    }
}

/// Speaks `text` in `lang_code` asynchronously on a background thread using Google Translate TTS
/// and Windows MCI (`mciSendStringW`), without blocking the UI thread.
pub fn speak_async(text: String, lang_code: String, force_offline: bool) {
    let trimmed = text.trim().to_string();
    if force_offline || !is_tts_supported(&trimmed) {
        return;
    }

    std::thread::spawn(move || {
        if let Err(err) = speak_blocking(&trimmed, &lang_code) {
            crate::config::append_log("TTS", &err);
        }
    });
}

pub(crate) fn normalize_tts_lang(lang_code: &str) -> &str {
    match lang_code.trim().to_ascii_lowercase().as_str() {
        "en-slang" | "en-s" => "en",
        _ => lang_code.trim(),
    }
}

fn fetch_tts_audio(agent: &ureq::Agent, text: &str, lang_code: &str) -> Result<Vec<u8>, String> {
    let tl = normalize_tts_lang(lang_code);
    let mut response = agent
        .get(TTS_ENDPOINT)
        .header("User-Agent", "Mozilla/5.0")
        .query("ie", "UTF-8")
        .query("client", "tw-ob")
        .query("tl", tl)
        .query("q", text)
        .call()
        .map_err(|e| format!("TTS HTTP request failed: {e}"))?;

    let bytes = response
        .body_mut()
        .read_to_vec()
        .map_err(|e| format!("Failed to read TTS audio body: {e}"))?;

    if bytes.is_empty() {
        return Err("TTS returned empty audio".to_string());
    }
    Ok(bytes)
}

fn speak_blocking(text: &str, lang_code: &str) -> Result<(), String> {
    if !is_tts_supported(text) {
        return Err("TTS text exceeds character limit".to_string());
    }
    let _guard = TTS_LOCK
        .lock()
        .map_err(|_| "TTS mutex poisoned".to_string())?;

    let bytes = match fetch_tts_audio(crate::translate::http_agent(), text, lang_code) {
        Ok(b) => b,
        Err(_) => fetch_tts_audio(&crate::translate::fresh_http_agent(), text, lang_code)?,
    };

    let seq = TTS_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_path = std::env::temp_dir().join(format!("ist_tts_{}_{seq}.mp3", std::process::id()));
    fs::write(&temp_path, &bytes).map_err(|e| format!("Failed to write TTS temp file: {e}"))?;

    let _ = mci_command("close ist_tts");
    let open_cmd = format!(
        "open \"{}\" type mpegvideo alias ist_tts",
        temp_path.display()
    );
    let play_res = mci_command(&open_cmd).and_then(|()| mci_command("play ist_tts wait"));
    let _ = mci_command("close ist_tts");
    let _ = fs::remove_file(&temp_path);

    play_res
}

#[cfg(test)]
mod tests {
    use super::{is_tts_supported, normalize_tts_lang, MAX_TTS_CHARS};

    #[test]
    fn normalize_tts_lang_maps_en_slang_to_en() {
        assert_eq!(normalize_tts_lang("en-slang"), "en");
        assert_eq!(normalize_tts_lang("en-s"), "en");
        assert_eq!(normalize_tts_lang("EN-S"), "en");
        assert_eq!(normalize_tts_lang("ar"), "ar");
        assert_eq!(normalize_tts_lang("ja"), "ja");
    }

    #[test]
    fn is_tts_supported_enforces_char_limit() {
        assert!(!is_tts_supported(""));
        assert!(!is_tts_supported("   \n\t "));
        assert!(is_tts_supported(&"a".repeat(MAX_TTS_CHARS)));
        assert!(!is_tts_supported(&"a".repeat(MAX_TTS_CHARS + 1)));
    }
}
