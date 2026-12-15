# Instant Screen Translator `v0.1.0-beta.1`

A lightweight, zero-clutter Windows desktop screen translator built with **Rust**, **Win32**, **Direct2D / DirectWrite**, and **Windows.Media.Ocr**.

---

## Key Features

- **System Tray Native App:** No main window, no `Alt + Tab` entry, and near-zero idle CPU overhead, with a custom embedded app icon (`assets/app.ico`) in both Explorer and the Windows System Tray.
- **Circle-to-Search Style Overlay (`Alt + T`):** Freezes the screen with a subtle dark dim overlay, provides a top-center **Floating Language Pill** (`[ Source ▾ -> Target ▾ ]`), and lets you drag any region to translate.
- **In-Place Masked Rendering:** Extracts per-line text via `Windows.Media.Ocr`, translates in full sentence context, masks original lines with sampled background colors, and renders translated text cleanly in place.
- **Online + Offline Fallback:** Translates via Google Translate over HTTPS (`5s` global / `3s` connect timeout with persistent HTTP/TLS connection reuse) and falls back to a lazy-loaded local dictionary (`[Offline]` badge) when offline or timed out.
- **HiDPI / Multi-Monitor Support:** `PerMonitorV2` DPI awareness via `app.manifest` and `SetProcessDpiAwarenessContext`.
- **Persistent Config & Diagnostics:** Saves preferences to `%APPDATA%\InstantScreenTranslator\config.json` and logs panics/errors to `%APPDATA%\InstantScreenTranslator\crash.log`.

---

## Fixes Included in `v0.1.0-beta.1`

- **Win32 `WM_QUIT` Queue Poisoning (`src/overlay.rs`):** Removed `PostQuitMessage(0)` from `overlay_wnd_proc` and `toast_wnd_proc`; modal overlay and toast loops now exit cleanly via `done: bool` (preserving any external `WM_QUIT` for the host loop) and release mouse capture on cancel.
- **Silent Exit & Re-entrancy Hardening (`src/main.rs`, `src/config.rs`, `src/overlay.rs`):** Added a panic hook logging to `crash.log`, `std::panic::catch_unwind` + `state.busy` re-entrancy guards around hotkey and tray handlers, `GetMessageW` error checking, and `RefCell<OverlayState>` with `try_borrow_mut()` in `overlay_wnd_proc`.
- **Two-Pass In-Place Rendering (`src/overlay.rs`):** Draws all background masks before drawing text layouts on top, fits font size (`8.5`pt–`34`pt) against both width and height with `DWRITE_WORD_WRAPPING_NO_WRAP`, and expands mask width within screen bounds so adjacent lines never cover or clip translated text.
- **Online Translation & Small-Text OCR (`src/translate.rs`, `src/ocr.rs`):** Reuses a persistent `OnceLock<ureq::Agent>` with a `5s` timeout (`3s` connect), logs online errors to `crash.log`, and applies 2x bilinear upscaling to small captured regions (`< 600x250`) before OCR.

---

## Requirements

- **OS:** Windows 10 or Windows 11 (64-bit).
- **Display Mode:** **Borderless Windowed** or **Windowed** mode is recommended for games.
- **OCR Language Packs:** Install desired language packs in **Windows Settings → Time & language → Language & region** for non-English recognition.

---

## Quick Start & Packaging

1. Download `ist-v0.1.0-beta.1-win64.zip` (`1,101,675` bytes) containing `ist.exe`, `README.md`, and `LICENSE`.
2. Extract and run `ist.exe`.
3. Press **`Alt + T`** to select a region and translate; press **`Esc`** or click to dismiss. Right-click the System Tray icon to configure languages, hotkey, or offline mode.

### Checksums (SHA-256)

| File | Size (bytes) | SHA-256 |
| :--- | ---: | :--- |
| `ist.exe` | 1,920,512 | `CFF2451A1EF486047809898A0A507DE75512CD73784A64E99A5E75855AC0FC73` |
| `ist-v0.1.0-beta.1-win64.zip` | 1,101,675 | `0429F7EA918660BBE054BDC48BEB8F5112F0DD044AABC16D9DF7248A2F774FB8` |
