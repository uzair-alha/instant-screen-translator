![Instant Screen Translator](assets/banner.png)

# Instant Screen Translator (IST)

A lightweight, zero-clutter Windows desktop screen translator built with **Rust**, **Win32**, **Direct2D / DirectWrite**, and **Windows.Media.Ocr**. Designed for translating dialogue, UI text, and any on-screen content instantaneously—inspired by Samsung **Circle to Search**.

## Features

- **Zero Clutter & Near-Zero Idle Overhead:** Lives in the Windows System Tray (with custom embedded app icon `assets/app.ico`) with no main window and no `Alt + Tab` entry (`~0%` idle CPU, native Win32 message loop).
- **Circle-to-Search Style In-Place Translation:**
  1. Press the global hotkey (default: **`Alt + T`**) to freeze the screen with a subtle dark dim overlay (`~25%` opacity).
  2. Pick source & target languages directly from the top-center **Floating Language Pill** (`[ Source ▾ -> Target ▾ ]`) or drag a box around any text region.
  3. OCR extracts per-line text and bounding boxes (automatically applying **2x bilinear upscaling** for small UI regions `< 600x250`), translates the selection in **full sentence context**, and renders **in-place** over the frozen screen—drawing all background masks first and fitting text cleanly on top.
  4. Press **`Esc`**, click anywhere, or press the hotkey again to dismiss immediately and return control to your game or app.
- **Online + Offline Fallback:** Uses Google Translate over HTTPS (`5s` global / `3s` connect timeout with persistent HTTP/TLS connection reuse) for speed and accuracy, and automatically falls back to a lazy-loaded local dictionary (`[Offline]` badge) when offline or timed out.
- **HiDPI / Multi-Monitor Aware:** `PerMonitorV2` DPI awareness embedded via `app.manifest` and `SetProcessDpiAwarenessContext`.
- **Auto-Saved Settings & Diagnostics:** Language, hotkey, and offline mode preferences are saved automatically to `%APPDATA%\InstantScreenTranslator\config.json`, while panics, startup/message-loop errors, and online translation errors are logged to `%APPDATA%\InstantScreenTranslator\crash.log`.

## Beta Release (`v0.1.0-beta.1`)

1. Download `ist-v0.1.0-beta.1-win64.zip` from Releases.
2. Extract `ist.exe` to any folder and run it (no installer required; an icon appears in the Windows System Tray).
3. Press **`Alt + T`**, drag a region over any text, and press **`Esc`** or click to dismiss.

## Requirements

- **OS:** Windows 10 or Windows 11 (64-bit).
- **Game Display Mode:** **Borderless Windowed** or **Windowed** mode is recommended. *Exclusive Fullscreen* games may minimize when a topmost overlay window appears.
- **Windows OCR Language Packs:** Uses the built-in `Windows.Media.Ocr` engine. To recognize non-English text (e.g., Japanese, Chinese Simplified, Korean), ensure the corresponding Windows Language Pack / OCR capability is installed in **Windows Settings → Time & language → Language & region**.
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
3. Optionally adjust the source/target language in the **Floating Language Pill** at the top of the screen, then click and drag a rectangle around the text.
4. Read the in-place translation; press **`Esc`** or click anywhere to dismiss.
5. Right-click the **System Tray** icon to:
   - Change **Source Language** (`Auto Detect`, `English`, `Japanese`, `Chinese`, `Korean`)
   - Change **Target Language** (`Indonesian`, `English`, `Japanese`, `Chinese`, `Korean`)
   - Switch **Hotkey** (`Alt + T`, `Alt + Q`, `Alt + X`, `Ctrl + Alt + T`, `Ctrl + Shift + T`, `F9`)
   - Toggle **Offline Mode** or **Check Connection Status**
   - **Exit**

## Architecture

| Module / Asset | Responsibility |
| :--- | :--- |
| `src/main.rs` | Win32 message loop (`GetMessageW`), `PerMonitorV2` init, panic hook, `catch_unwind` + `busy` re-entrancy guards, hotkey/tray dispatch |
| `src/capture.rs` | Virtual-screen GDI `BitBlt` BGRA8 snapshot, region cropping, and border-ring background/foreground color sampling |
| `src/ocr.rs` | `Windows.Media.Ocr` (`OcrEngine`) wrapper with 2x bilinear upscaling for small UI regions and per-line virtual-screen bounding boxes |
| `src/translate.rs` | Context-aware sentence-block translation via Google Translate (persistent HTTP/TLS agent, `5s` timeout) + lazy-loaded offline dictionary fallback |
| `src/overlay.rs` | `WS_EX_TOOLWINDOW \| WS_EX_TOPMOST` Direct2D/DirectWrite overlay: dim freeze, Floating Language Pill, region drag, two-pass in-place masked text, and toast feedback |
| `src/tray.rs` | Native Win32 `Shell_NotifyIconW` tray icon (loaded from embedded resource ID `1`) and context menu |
| `src/hotkey.rs` | Global `RegisterHotKey` / `UnregisterHotKey` management and presets |
| `src/config.rs` | JSON persistence in `%APPDATA%\InstantScreenTranslator\config.json` and diagnostic logging to `crash.log` |
| `src/types.rs` | Shared structs and enums across all modules |
| `build.rs` | Embeds `assets/app.ico` (`1 ICON`) and `app.manifest` (`PerMonitorV2` DPI awareness) for both MSVC and GNU/LLVM toolchains |
| `assets/` | App branding assets (`app.ico`, `logo.png`, `banner.png`) |

## License

Licensed under the [MIT License](LICENSE).
