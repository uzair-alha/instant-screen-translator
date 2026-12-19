# Instant Screen Translator `v0.1.0-beta.2`

A lightweight, zero-clutter Windows desktop screen translator built with **Rust**, **Win32**, **Direct2D / DirectWrite**, and **Windows.Media.Ocr**.

---

## What's New in `v0.1.0-beta.2`

### New Features
- **Quick Reply (`✎ Ketik`) Overlay Panel (`src/overlay.rs`, `src/clipboard.rs`, `src/translate.rs`):**
  - Type replies directly inside the `Alt + T` overlay, press **`Enter`** to translate and **auto-copy** to the Windows Clipboard (`✓ Copied`), and press **`Esc`** to close and immediately paste (`Ctrl + V`).
  - Supports multi-language input & output (`Auto`, `ID`, `EN`, `JA`, `ZH`, `KO`, `AR`), `⇄` language swap, localized input placeholders, and `Copy` button.
- **Pronunciation / Romanization (`dt=rm`) & Voice (`🔊` TTS) (`src/translate.rs`, `src/tts.rs`, `src/overlay.rs`):**
  - Displays target-language romanization/pronunciation in muted italic below the Quick Reply output.
  - Adds a non-blocking `🔊` speaker button that plays Google Translate TTS audio on a background thread via Windows MCI (`mciSendStringW`).
- **Arabic (`AR`) Language Support (`src/types.rs`, `src/ocr.rs`, `src/translate.rs`):**
  - Full `Arabic (AR)` support across Screen Translate (with Arabic script scoring in `Auto` OCR mode) and Quick Reply (`dt=rm` + `🔊` TTS).
- **Draggable Floating Pill & Quick Reply Panel (`src/overlay.rs`):**
  - Drag the Floating Pill (`⋮⋮`) or Quick Reply header anywhere within the monitor bounds (`8px` padding), with automatic bottom-edge flip.
- **Single-Instance Guard & Start with Windows (`src/main.rs`, `src/startup.rs`, `src/tray.rs`):**
  - Named Win32 mutex (`Local\InstantScreenTranslator_SingleInstance`) prevents duplicate instances.
  - Tray menu **"Start with Windows"** toggle manages `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\InstantScreenTranslator`.

### Stability & Reliability Fixes
- **Fixed `0xc0000005` WinRT `FactoryCache` Access Violation (`src/main.rs`, `src/ocr.rs`):** Initialized WinRT STA once for the process lifetime and removed `RoUninitialize()` from per-call OCR teardown so `windows::core::FactoryCache` statics never reference an uninitialized apartment.
- **Fixed Stale Keep-Alive Socket Failures (`os error 10054`) (`src/translate.rs`, `src/tts.rs`):** Added `.max_idle_age(15s)` on the pooled `ureq::Agent` and automatic single-retry with a fresh unpooled agent (`max_idle_connections(0)`) on pooled transport errors after idle/sleep.
- **Tray Icon Recovery After Explorer Restart / Sleep (`src/main.rs`, `src/tray.rs`):** Registered `TaskbarCreated` (`RegisterWindowMessageW`) and `WM_POWERBROADCAST` (`PBT_APMRESUMEAUTOMATIC`) to automatically re-add/verify the tray icon, and logged unexpected `WM_DESTROY` events to `crash.log`.
- **Actionable Missing OCR Pack Error (`src/ocr.rs`):** Clearer message when a specifically chosen OCR language pack is missing.

---

## Requirements

- **OS:** Windows 10 or Windows 11 (64-bit).
- **Display Mode:** **Borderless Windowed** or **Windowed** mode is recommended for games.
- **OCR Language Packs:** Install desired language packs in **Windows Settings → Time & language → Language & region** for non-English recognition.

---

## Quick Start & Packaging

1. Download `ist-v0.1.0-beta.2-win64.zip` (`1,136,087` bytes) containing `ist.exe`, `README.md`, and `LICENSE`.
2. Extract and run `ist.exe`.
3. Press **`Alt + T`** to drag-select a region or click **`✎ Ketik`** to type, translate, hear pronunciation (`🔊`), and auto-copy. Right-click the System Tray icon to configure languages, hotkey, offline mode, or **Start with Windows**.

### Checksums (SHA-256)

| File | Size (bytes) | SHA-256 |
| :--- | ---: | :--- |
| `ist.exe` | 1,986,048 | `49F7E30F147EC07450D75D235F4C4B0CF8353A3563FA882EA0BDFFBB52F245C2` |
| `ist-v0.1.0-beta.2-win64.zip` | 1,136,087 | `D81B12EF5740F6B0AC32FE68C72A08FA36BEB65D774FBF429DBF663F167E09B8` |
