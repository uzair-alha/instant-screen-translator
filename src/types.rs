use serde::{Deserialize, Serialize};

/// Virtual screen coordinates rectangle (in physical pixels, PerMonitorV2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl ScreenRect {
    /// Minimum width/height in pixels for a valid OCR selection.
    pub const MIN_SELECTION_SIZE: u32 = 8;

    pub fn is_too_small(&self) -> bool {
        self.width < Self::MIN_SELECTION_SIZE || self.height < Self::MIN_SELECTION_SIZE
    }
}

/// Full virtual-screen BGRA8 snapshot in memory.
#[derive(Debug, Clone)]
pub struct ScreenSnapshot {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    /// Top-down BGRA8 pixel buffer (`width * height * 4` bytes).
    pub pixels: Vec<u8>,
}

/// Cropped region ready for OCR.
#[derive(Debug, Clone)]
pub struct CapturedRegion {
    pub rect: ScreenRect,
    pub width: u32,
    pub height: u32,
    /// Top-down BGRA8 pixel buffer (`width * height * 4` bytes).
    pub bgra_pixels: Vec<u8>,
}

/// Supported source languages for OCR and translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceLanguage {
    Auto,
    English,
    EnglishSlang,
    Japanese,
    ChineseSimplified,
    Korean,
    Arabic,
}

impl Default for SourceLanguage {
    fn default() -> Self {
        Self::Auto
    }
}

impl SourceLanguage {
    pub const ALL: [SourceLanguage; 7] = [
        SourceLanguage::Auto,
        SourceLanguage::English,
        SourceLanguage::EnglishSlang,
        SourceLanguage::Japanese,
        SourceLanguage::ChineseSimplified,
        SourceLanguage::Korean,
        SourceLanguage::Arabic,
    ];

    /// BCP-47 language tag for Windows.Media.Ocr (`None` for Auto).
    pub fn as_bcp47(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::English | Self::EnglishSlang => Some("en-US"),
            Self::Japanese => Some("ja"),
            Self::ChineseSimplified => Some("zh-Hans"),
            Self::Korean => Some("ko"),
            Self::Arabic => Some("ar"),
        }
    }

    /// Language code for Google Translate (`auto`, `en`, `ja`, `zh-CN`, `ko`, `ar`).
    pub fn as_translate_code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::English | Self::EnglishSlang => "en",
            Self::Japanese => "ja",
            Self::ChineseSimplified => "zh-CN",
            Self::Korean => "ko",
            Self::Arabic => "ar",
        }
    }

    /// Human-readable label for tray menu & language pill.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto Detect",
            Self::English => "English (EN)",
            Self::EnglishSlang => "English Slang (EN-S)",
            Self::Japanese => "Japanese (JA)",
            Self::ChineseSimplified => "Chinese (ZH)",
            Self::Korean => "Korean (KO)",
            Self::Arabic => "Arabic (AR)",
        }
    }

    /// Compact short label for the Floating Language Pill.
    pub fn short_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::English => "EN",
            Self::EnglishSlang => "EN-S",
            Self::Japanese => "JA",
            Self::ChineseSimplified => "ZH",
            Self::Korean => "KO",
            Self::Arabic => "AR",
        }
    }
}

/// Supported target languages for translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetLanguage {
    Indonesian,
    English,
    EnglishSlang,
    Japanese,
    ChineseSimplified,
    Korean,
    Arabic,
}

impl Default for TargetLanguage {
    fn default() -> Self {
        Self::Indonesian
    }
}

impl TargetLanguage {
    pub const ALL: [TargetLanguage; 7] = [
        TargetLanguage::Indonesian,
        TargetLanguage::English,
        TargetLanguage::EnglishSlang,
        TargetLanguage::Japanese,
        TargetLanguage::ChineseSimplified,
        TargetLanguage::Korean,
        TargetLanguage::Arabic,
    ];

    pub fn as_code(self) -> &'static str {
        match self {
            Self::Indonesian => "id",
            Self::English => "en",
            Self::EnglishSlang => "en-slang",
            Self::Japanese => "ja",
            Self::ChineseSimplified => "zh-CN",
            Self::Korean => "ko",
            Self::Arabic => "ar",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "en" => Self::English,
            "en-slang" | "en-s" | "en-S" => Self::EnglishSlang,
            "ja" => Self::Japanese,
            "zh-CN" | "zh" | "zh-Hans" => Self::ChineseSimplified,
            "ko" => Self::Korean,
            "ar" | "ar-SA" => Self::Arabic,
            _ => Self::Indonesian,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Indonesian => "Indonesian (ID)",
            Self::English => "English (EN)",
            Self::EnglishSlang => "English Slang (EN-S)",
            Self::Japanese => "Japanese (JA)",
            Self::ChineseSimplified => "Chinese (ZH)",
            Self::Korean => "Korean (KO)",
            Self::Arabic => "Arabic (AR)",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Indonesian => "ID",
            Self::English => "EN",
            Self::EnglishSlang => "EN-S",
            Self::Japanese => "JA",
            Self::ChineseSimplified => "ZH",
            Self::Korean => "KO",
            Self::Arabic => "AR",
        }
    }
}

/// A single recognized OCR line with its bounding box in virtual screen coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrLine {
    pub text: String,
    pub rect: ScreenRect,
}

/// Output from Windows.Media.Ocr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrResult {
    pub text: String,
    pub lines: Vec<OcrLine>,
    pub detected_language: Option<String>,
}

/// Result returned by `overlay::select_region_with_languages` (includes any language changes made on the pill).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionSelection {
    pub rect: ScreenRect,
    pub source_language: SourceLanguage,
    pub target_language: String,
}

/// Output from online or offline translator (whole-text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationResult {
    pub original_text: String,
    pub translated_text: String,
    pub romanization: Option<String>,
    pub source_language: Option<String>,
    pub target_language: String,
    pub is_offline: bool,
}

/// One translated line positioned over its original screen rect with sampled masking colors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslatedLine {
    pub original: String,
    pub translated: String,
    pub rect: ScreenRect,
    /// Packed `0xAARRGGBB` background masking color.
    pub bg_color: u32,
    /// Packed `0xAARRGGBB` foreground text color.
    pub fg_color: u32,
}

/// Context-aware in-place translation payload rendered over the frozen screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InPlaceTranslation {
    pub lines: Vec<TranslatedLine>,
    pub full_original: String,
    pub full_translated: String,
    pub source_language: Option<String>,
    pub target_language: String,
    pub is_offline: bool,
}

/// Global hotkey modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyModifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub win: bool,
}

impl Default for HotkeyModifiers {
    fn default() -> Self {
        Self {
            alt: true,
            ctrl: false,
            shift: false,
            win: false,
        }
    }
}

/// Customizable global hotkey configuration (default: Alt + T).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyConfig {
    pub modifiers: HotkeyModifiers,
    /// Win32 Virtual-Key code (default: 0x54 = 'T').
    pub vk_code: u32,
    /// Human-readable label (e.g. "Alt + T").
    pub label: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            modifiers: HotkeyModifiers::default(),
            vk_code: 0x54, // 'T'
            label: "Alt + T".to_string(),
        }
    }
}

/// Persisted application configuration stored in `%APPDATA%`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub source_language: SourceLanguage,
    pub target_language: String,
    pub hotkey: HotkeyConfig,
    pub offline_mode: bool,
    #[serde(default)]
    pub gemini_api_key: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            source_language: SourceLanguage::Auto,
            target_language: "id".to_string(),
            hotkey: HotkeyConfig::default(),
            offline_mode: false,
            gemini_api_key: None,
        }
    }
}

/// Commands emitted from the System Tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    SetSourceLanguage(SourceLanguage),
    SetTargetLanguage(String),
    SetHotkey(HotkeyConfig),
    ToggleOfflineMode,
    ToggleStartWithWindows,
    ConfigureGeminiKey,
    CheckConnection,
    Exit,
}
