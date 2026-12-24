![Instant Screen Translator](assets/banner.png)

# Instant Screen Translator (IST)

A lightweight, zero-clutter Windows desktop screen translator built with **Rust**, **Win32**, **Direct2D / DirectWrite**, and **Windows.Media.Ocr**. Designed for translating dialogue, UI text, and any on-screen content instantaneously—inspired by Samsung **Circle to Search**.

## Features

- **Raycast Dark UI (`#12141A`) & Direct2D Vector Icons:** Crisp `#12141A` surfaces, `#0B0D12` recessed input/output boxes, `#FFFFFF26` / `#FFFFFF14` borders, `#0EA5E9` / `#38BDF8` sky-blue accents, and custom Direct2D vector icons (2×3 grip dots, arrows, pencil, speaker + arcs, copy, emerald checkmark, and `[Enter]` / `[Esc]` keycaps), plus a matching dark custom **System Tray** menu (`src/tray.rs`).
- **Zero Clutter & Near-Zero Idle Overhead:** Lives in the Windows System Tray (with custom embedded app icon `assets/app.ico`, single-instance mutex guard, optional **Start with Windows**, and automatic tray recovery on `TaskbarCreated` / sleep resume) with no main window and no `Alt + Tab` entry (`~0%` idle CPU).
- **Circle-to-Search Style In-Place Translation:**
  1. Press the global hotkey (default: **`Alt + T`**) to freeze the screen with a subtle dark dim overlay (`~25%` opacity).
  2. Pick source & target languages directly from the **compact draggable Floating Language Pill** (`304×40px`, `[ ⋮⋮ Source ▾ → Target ▾ | Ketik ]`) or drag a box around any text region.
  3. OCR extracts per-line text and bounding boxes (automatically applying **2x bilinear upscaling** for small UI regions `< 600x250`), translates the selection in **full sentence context**, and renders **in-place** over the frozen screen—drawing all background masks first and fitting text cleanly on top.
  4. Press **`Esc`**, click anywhere, or press the hotkey again to dismiss immediately and return control to your game or app.
- **Quick Reply (`Ketik`) with Multi-Line Auto-Expand, Romanization & Voice:**
  - Click **`Ketik`** on the Floating Pill to open the draggable Quick Reply panel without leaving the overlay.
  - Supports multi-line auto-expand input & output with mouse-wheel scrolling and custom scrollbars, `Auto`, `ID`, `EN`, `EN-S` (**English Slang**), `JA`, `ZH`, `KO`, and `AR` with swap arrows and localized placeholders.
  - Press **`Enter`** to translate and **auto-copy** to the Windows Clipboard (inline emerald **`Copied`** button state), display **pronunciation / romanization** (`dt=rm`) below the result, and play non-blocking **TTS audio** on a background thread (automatically disabled above 180 characters to avoid API limits).
- **English Slang (`EN-S`) + Optional BYO Gemini API:** Built-in natural English Slang normalization/stylization, enhanced when you optionally configure your own **Gemini API key** via **Gemini API Settings...** in the System Tray (dark Direct2D modal with masked key input and eye show/hide toggle).
- **Online + Offline Fallback:** Uses Google Translate over HTTPS (`5s` global / `3s` connect timeout with persistent HTTP/TLS connection reuse and automatic retry on stale sockets) and falls back to a lazy-loaded local dictionary (`Offline` badge) when offline or timed out.
- **HiDPI / Multi-Monitor Aware:** `PerMonitorV2` DPI awareness embedded via `app.manifest` and `SetProcessDpiAwarenessContext`.
- **Auto-Saved Settings & Diagnostics:** Language, hotkey, offline mode, and optional Gemini API key preferences are saved automatically to `%APPDATA%\InstantScreenTranslator\config.json`, while panics, startup/message-loop errors, and network/TTS errors are logged to `%APPDATA%\InstantScreenTranslator\crash.log`.

## Release (`v1.0.0`)

1. Download `ist-v1.0.0-win64.zip` from Releases.
2. Extract `ist.exe` to any folder and run it (no installer required; an icon appears in the Windows System Tray).
3. Press **`Alt + T`** to drag-select a screen region or click **`Ketik`** to type, translate, hear pronunciation, and auto-copy your reply.

## Requirements

- **OS:** Windows 10 or Windows 11 (64-bit).
- **Game Display Mode:** **Borderless Windowed** or **Windowed** mode is recommended. *Exclusive Fullscreen* games may minimize when a topmost overlay window appears.
- **Windows OCR Language Packs:** Uses the built-in `Windows.Media.Ocr` engine. To recognize non-English text (e.g., Japanese, Chinese Simplified, Korean, Arabic), ensure the corresponding Windows Language Pack / OCR capability is installed in **Windows Settings → Time & language → Language & region**.
- **Toolchain (for building from source):**
  - Rust (`cargo` / `rustc`) targeting either **`x86_64-pc-windows-msvc`** (requires Windows SDK `rc.exe` or `llvm-rc`) or **`x86_64-pc-windows-gnullvm`** (requires `llvm-windres` or `windres`).

## Build & Run

```powershell
# Run unit tests
cargo test

# Build optimized release binary
cargo build --release
```

The compiled single executable will be at:

```text
target\release\ist.exe
```

### Usage

1. Run `target\release\ist.exe` (an icon appears in the System Tray).
2. Press **`Alt + T`** over any game or window.
3. Drag the **Floating Language Pill** anywhere on screen if needed, adjust languages, drag a rectangle to translate on-screen text, or click **`✎ Ketik`** for Quick Reply.
4. Read the in-place translation; press **`Esc`** or click anywhere to dismiss.
5. Right-click the **System Tray** icon to:
   - Change **Source Language** (`Auto Detect`, `English`, `English Slang`, `Japanese`, `Chinese`, `Korean`, `Arabic`)
   - Change **Target Language** (`Indonesian`, `English`, `English Slang`, `Japanese`, `Chinese`, `Korean`, `Arabic`)
   - Switch **Hotkey** (`Alt + T`, `Alt + Q`, `Alt + X`, `Ctrl + Alt + T`, `Ctrl + Shift + T`, `F9`)
   - Open **Gemini API Settings...** (optional BYO Gemini API key for enhanced `EN-S` slang translation)
   - Toggle **Offline Mode**, **Start with Windows**, or **Check Connection Status**
   - **Exit**

## Architecture

| Module / Asset | Responsibility |
| :--- | :--- |
| `src/main.rs` | Win32 message loop (`GetMessageW`), single-instance mutex, WinRT STA init, `TaskbarCreated` / power-resume tray recovery, panic hook, `catch_unwind` + `busy` guards |
| `src/capture.rs` | Virtual-screen GDI `BitBlt` BGRA8 snapshot, region cropping, and border-ring background/foreground color sampling |
| `src/ocr.rs` | `Windows.Media.Ocr` (`OcrEngine`) wrapper with 2x bilinear upscaling for small UI regions, Arabic/CJK/Latin script scoring, and virtual-screen bounding boxes |
| `src/translate.rs` | Context-aware translation via Google Translate (persistent HTTP/TLS agent with `max_idle_age(15s)` + stale-socket retry, `dt=rm` romanization), optional Gemini API (`EN-S` slang), and offline dictionary fallback |
| `src/tts.rs` | Non-blocking background Google Translate TTS playback via `mciSendStringW` with 180-char limit check and stale-socket retry |
| `src/clipboard.rs` | Native Win32 `CF_UNICODETEXT` clipboard read/write with RAII `CloseClipboard` guard |
| `src/overlay.rs` | `WS_EX_TOOLWINDOW \| WS_EX_TOPMOST` Direct2D/DirectWrite Raycast Dark overlay: dim freeze, compact draggable Floating Pill, Quick Reply (`Ketik`) with multi-line scroll & vector icons, region drag, two-pass in-place text, and toast feedback |
| `src/tray.rs` | Native Win32 `Shell_NotifyIconW` tray icon (embedded resource ID `1`), `re_add`/`ensure_present`, and custom dark Direct2D context menu & submenus |
| `src/settings_dialog.rs` | Custom dark Direct2D modal dialog for **Gemini API Settings...** with masked input and eye show/hide toggle |
| `src/startup.rs` | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` management for **Start with Windows** |
| `src/hotkey.rs` | Global `RegisterHotKey` / `UnregisterHotKey` management and presets |
| `src/config.rs` | JSON persistence in `%APPDATA%\InstantScreenTranslator\config.json` and diagnostic logging to `crash.log` |
| `src/types.rs` | Shared structs and enums across all modules |
| `build.rs` | Embeds `assets/app.ico` (`1 ICON`) and `app.manifest` (`PerMonitorV2` DPI awareness) for both MSVC and GNU/LLVM toolchains |
| `assets/` | App branding assets (`app.ico`, `logo.png`, `banner.png`) |

> [!NOTE]
> **A Friendly Reminder:** Instant Screen Translator is meant to be a quick **helper tool**, not a replacement for actually learning a language. Use it to bridge gaps when you're stuck, and keep practicing seriously—nothing beats understanding another language on your own.

## License

Licensed under the [MIT License](LICENSE).
