use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub(crate) fn encode_utf16_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn decode_utf16_null(slice: &[u16]) -> String {
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
}

/// Copies `text` to the Windows Clipboard as `CF_UNICODETEXT`.
pub fn set_text(text: &str) -> Result<(), String> {
    let wide = encode_utf16_null(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, byte_len)
            .map_err(|e| format!("GlobalAlloc failed: {e}"))?;

        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return Err("GlobalLock failed".to_string());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);

        if OpenClipboard(None).is_err() {
            let _ = GlobalFree(hmem);
            return Err("OpenClipboard failed".to_string());
        }
        let _guard = ClipboardGuard;

        if EmptyClipboard().is_err() {
            let _ = GlobalFree(hmem);
            return Err("EmptyClipboard failed".to_string());
        }

        if SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_err() {
            let _ = GlobalFree(hmem);
            return Err("SetClipboardData failed".to_string());
        }

        Ok(())
    }
}

/// Reads `CF_UNICODETEXT` from the Windows Clipboard, if available.
pub fn get_text() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let _guard = ClipboardGuard;

        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hmem = HGLOBAL(handle.0);
        let ptr = GlobalLock(hmem) as *const u16;
        if ptr.is_null() {
            return None;
        }

        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
            if len > 1_000_000 {
                break;
            }
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let result = decode_utf16_null(slice);
        let _ = GlobalUnlock(hmem);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_null_roundtrip() {
        let s = "Halo dunia! 👋";
        let encoded = encode_utf16_null(s);
        assert_eq!(encoded.last(), Some(&0));
        assert_eq!(decode_utf16_null(&encoded), s);
    }
}
