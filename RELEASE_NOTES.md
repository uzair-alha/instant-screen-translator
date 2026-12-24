# Instant Screen Translator `v1.0.0` (Stable Release)

A lightweight, zero-clutter Windows desktop screen translator built with **Rust**, **Win32**, **Direct2D / DirectWrite**, and **Windows.Media.Ocr**.

---

## Highlights & What's New Since `v0.1.0-beta.2`

### Raycast Dark UI & Direct2D Vector Icons
- **Raycast Dark Theme (`#12141A`) (`src/overlay.rs`, `src/tray.rs`, `src/settings_dialog.rs`):**
  - Unified `#12141A` panel/pill/menu surfaces, `#0B0D12` recessed input/output boxes, crisp `#FFFFFF26` / `#FFFFFF14` borders, and `#0EA5E9` / `#38BDF8` sky-blue accents across the Floating Pill, Quick Reply panel, System Tray menu, and Gemini API Settings modal.
  - **Compact Floating Language Pill (`304×40px`):** Sleek centered pill with `8px` button radii, `20px` pill-to-panel gap, and proper dropdown Z-order on top of all overlay controls.
  - **Direct2D Vector Icons (`src/overlay.rs`):** Replaced emoji/text glyphs with crisp vector geometry: `2×3` grip dots, right arrow, swap arrows, pencil (`Ketik`), speaker + sound-wave arcs (with diagonal slash when TTS is disabled), overlapping-rects `Copy` icon, emerald (`#34D399`) checkmark, `[Enter] Translate · [Esc] Close` keycaps, and `AI` / `Offline` micro status badges.
- **Custom Dark System Tray Menu (`src/tray.rs`):**
  - Replaced the light Win32 `TrackPopupMenu` with a custom Direct2D dark popup menu and cascading submenus matching the `#12141A` Raycast Dark aesthetic.

### Quick Reply (`Ketik`) & Language Enhancements
- **Multi-Line Auto-Expand & Scrolling (`src/overlay.rs`):**
  - Quick Reply input and output boxes auto-expand up to monitor limits and support `WM_MOUSEWHEEL` scrolling with custom scrollbar thumbs.
- **Inline `Copy` / `Copied` State (`src/overlay.rs`):**
  - Clicking `Copy` (or pressing `Enter`) copies the translation to the Windows Clipboard and toggles the button inline to an emerald-tinted `✓ Copied` state while remaining clickable.
- **TTS Character Limit Guard (`src/tts.rs`, `src/overlay.rs`):**
  - Disables the speaker button (with diagonal slash and `IDC_ARROW` cursor) when output exceeds `180` characters (`MAX_TTS_CHARS = 180`).
- **English Slang (`EN-S`) + Optional BYO Gemini API (`src/translate.rs`, `src/settings_dialog.rs`):**
  - Added `English Slang (EN-S)` with natural slang normalization/stylization and optional user-provided Gemini API key support (with automatic model fallback on 404).
  - Added **Gemini API Settings...** in the System Tray menu opening a dark Direct2D modal with masked key input and an eye show/hide toggle.

### Included from `v0.1.0-beta.2`
- Circle-to-Search style in-place screen translation (`Alt + T`, 2x bilinear upscaling for small UI regions, context-aware translation + offline dictionary fallback).
- Pronunciation / romanization (`dt=rm`) and non-blocking background TTS (`mciSendStringW`).
- Full `Arabic (AR)` support, single-instance mutex guard, **Start with Windows**, `TaskbarCreated` / sleep-resume tray recovery, and `crash.log` diagnostics.

---

## Requirements

- **OS:** Windows 10 or Windows 11 (64-bit).
- **Display Mode:** **Borderless Windowed** or **Windowed** mode is recommended for games (*Exclusive Fullscreen* may minimize when a topmost overlay appears).
- **OCR Language Packs:** Install desired language packs in **Windows Settings → Time & language → Language & region** for non-English recognition.

> **Windows SmartScreen Note:** Because `ist.exe` is an unsigned indie binary, Windows Defender SmartScreen may show *"Windows protected your PC"* on first launch. Click **More info → Run anyway** (or verify the SHA-256 checksums below).

---

## Quick Start & Packaging

1. Download `ist-v1.0.0-win64.zip` (`1,170,378` bytes) containing `ist.exe`, `README.md`, and `LICENSE`.
2. Extract and run `ist.exe` (no installer required; an icon appears in the Windows System Tray).
3. Press **`Alt + T`** to drag-select a region or click **`Ketik`** to type, translate, hear pronunciation, and auto-copy. Right-click the System Tray icon to configure languages, hotkey, **Gemini API Settings...**, offline mode, or **Start with Windows**.

### Checksums (SHA-256)

| File | Size (bytes) | SHA-256 |
| :--- | ---: | :--- |
| `ist.exe` | 2,060,288 | `4764156ED28E07C2F686307244B872DDB061688FC7EEE3469EF72A6BF55D055D` |
| `ist-v1.0.0-win64.zip` | 1,170,378 | `3F71B769C0EB8EA8B20D387C8DC7C31077188D184D410B06E7410BFEED7A5CE6` |

> [!NOTE]
> **A Friendly Reminder:** Instant Screen Translator is meant to be a quick **helper tool**, not a replacement for actually learning a language. Use it to bridge gaps when you're stuck, and keep practicing seriously—nothing beats understanding another language on your own.
