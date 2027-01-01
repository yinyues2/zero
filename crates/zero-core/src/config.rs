use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fs_unlock::read_bytes_unlocked;
use crate::i18n::{action_display, LanguagePref, UiLang};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Exit,
    CloseMedia,
    ToggleFullscreen,
    ZoomIn,
    ZoomOut,
    ZoomResetFit,
    ZoomActual100,
    ZoomScale50,
    ZoomScale150,
    ZoomScale200,
    CenterWindow,
    NextImage,
    PrevImage,
    FirstImage,
    LastImage,
    RotateCw,
    RotateCcw,
    FlipHorizontal,
    FlipVertical,
    ToggleAlwaysOnTop,
    ToggleOsd,
    TogglePlaylist,
    OpenPreferences,
    OpenProperties,
    PlayPause,
    NextFrame,
    PrevFrame,
    CopyImage,
    CopyPath,
    RevealInExplorer,
    OpenFile,
    OpenFolder,
    ReopenCurrent,
    ContextMenu,
    SetWallpaper,
    PrintImage,
    DeleteFile,
    #[serde(alias = "toggle_maximize")]
    None,
}

impl Action {
    pub fn display(&self, lang: UiLang) -> &'static str {
        action_display(*self, lang)
    }

    pub fn display_zh(&self) -> &'static str {
        action_display(*self, UiLang::ZhCn)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoHideMode {
    MoveShow,
    EdgeOnly,
    AlwaysHidden,
}

impl Default for AutoHideMode {
    fn default() -> Self {
        Self::EdgeOnly
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackdropStyle {
    Transparent,
    Checkerboard,
    DarkGray,
    PureBlack,
    PureWhite,
}

impl Default for BackdropStyle {
    fn default() -> Self {
        Self::Transparent
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    NaturalName,
    ModifiedTime,
    FileSize,
}

impl Default for SortOrder {
    fn default() -> Self {
        Self::NaturalName
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    #[serde(alias = "telegram_k", alias = "classic_dark")]
    LightCard,
    LiquidGlass,
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::LightCard
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeTone {
    Auto,
    Light,
    Dark,
}

impl Default for ThemeTone {
    fn default() -> Self {
        Self::Auto
    }
}

/// 16 procedural animated wallpapers ported across 8 dynamic shader engines:
/// `(id, display_zh, default_is_light_backdrop)`.
pub const DYNAMIC_WALLPAPERS: &[(&str, &str, bool)] = &[
    ("warp_default", "紫曜丝绸", false),
    ("warp_nectar", "流金丝绸", false),
    ("warp_passion", "绯焰丝绸", false),
    ("mesh_default", "霓虹流光", false),
    ("mesh_purple", "暮紫流光", false),
    ("mesh_beach", "晴海流光", true),
    ("grain_aurora", "幻紫微粒", false),
    ("grain_wave", "金浪微粒", false),
    ("godrays_aurora", "极夜光幕", false),
    ("godrays_ether", "苍穹光幕", false),
    ("panels_prism", "霓彩棱镜", false),
    ("panels_glass", "晶透棱镜", true),
    ("neuro_electric", "电光脉络", false),
    ("smoke_solar", "曜金日冕", false),
    ("smoke_cloud", "晴空流云", true),
    ("swirl_candy", "糖果漩涡", true),
];

pub fn dynamic_wallpaper_index(id: &str) -> usize {
    DYNAMIC_WALLPAPERS
        .iter()
        .position(|(slug, _, _)| slug.eq_ignore_ascii_case(id.trim()))
        .unwrap_or(0)
}

/// 6 curated studio backgrounds for the LightCard theme: `(id, display_zh, is_light_backdrop)`.
pub const CARD_BG_PRESETS: &[(&str, &str, bool)] = &[
    ("pastel_dawn", "粉霞", true),
    ("glacier_mist", "冰川", true),
    ("warm_sand", "暖砂", true),
    ("mint_sage", "薄荷", true),
    ("twilight_iris", "暮紫", true),
    ("obsidian_slate", "曜石", false),
];

/// 8 professionally color-graded accent swatches for LightCard (plus native custom color picker).
pub const ACCENT_PRESETS: &[(&str, &str)] = &[
    ("胭脂粉", "#EB457D"),
    ("科技蓝", "#2563EB"),
    ("靛青紫", "#6366F1"),
    ("松石绿", "#0D9488"),
    ("琥珀橙", "#EA580C"),
    ("珊瑚红", "#E11D48"),
    ("青柠翠", "#16A34A"),
    ("石板灰", "#334155"),
];

pub fn parse_hex_color(hex: &str) -> Option<[u8; 3]> {
    let s = hex.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Resolve `[r, g, b]` in `0.0..=1.0` plus `on_accent_text_is_dark` for WCAG-safe button contrast.
pub fn resolve_accent_rgb_f32(hex: &str, dark_card: bool) -> ([f32; 3], bool) {
    let mut rgb = parse_hex_color(hex).unwrap_or([235, 69, 125]);
    let mut r = rgb[0] as f32 / 255.0;
    let mut g = rgb[1] as f32 / 255.0;
    let mut b = rgb[2] as f32 / 255.0;
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    // Lift very dark custom/slate accents on DarkCard surfaces so primary pills remain vibrant & legible.
    if dark_card && lum < 0.18 {
        rgb = [96, 165, 250]; // #60A5FA crisp sky accent on dark surface
        r = rgb[0] as f32 / 255.0;
        g = rgb[1] as f32 / 255.0;
        b = rgb[2] as f32 / 255.0;
    }
    let final_lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    ([r, g, b], final_lum >= 0.64)
}

/// Fast (<0.1 ms) strided BT.709 perceptual luminance estimator (`0.0` black .. `1.0` white) for RGBA8 images.
pub fn estimate_rgba_luminance(rgba: &[u8], w: u32, h: u32) -> f32 {
    let total_px = (w as usize).saturating_mul(h as usize);
    if total_px == 0 || rgba.len() < total_px * 4 {
        return 0.5;
    }
    let step = (total_px / 2048).max(1);
    let mut sum = 0.0f64;
    let mut count = 0u64;
    let mut idx = 0usize;
    while idx < total_px {
        let o = idx * 4;
        let a = rgba[o + 3] as f64 / 255.0;
        if a > 0.05 {
            let r = rgba[o] as f64 / 255.0;
            let g = rgba[o + 1] as f64 / 255.0;
            let b = rgba[o + 2] as f64 / 255.0;
            sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
            count += 1;
        }
        idx += step;
    }
    if count == 0 {
        0.5
    } else {
        (sum / count as f64).clamp(0.0, 1.0) as f32
    }
}

/// User-tunable optical parameters for LiquidGlass panels & hero cards (each `0..=100`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlassOptics {
    pub refraction_pct: u8,
    pub dispersion_pct: u8,
    pub frost_pct: u8,
    pub tint_pct: u8,
}

impl Default for GlassOptics {
    fn default() -> Self {
        Self {
            refraction_pct: 68,
            dispersion_pct: 65,
            frost_pct: 0,
            tint_pct: 12,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub language: LanguagePref,
    pub ui_theme: UiTheme,
    pub theme_tone: ThemeTone,
    pub dynamic_wallpaper: String,
    pub card_bg_preset: u8,
    pub accent_hex: String,
    pub wallpaper_path: String,
    pub glass_refraction: u8,
    pub glass_dispersion: u8,
    pub glass_frost: u8,
    pub glass_tint: u8,
    pub remember_window: bool,
    pub last_win_x: Option<i32>,
    pub last_win_y: Option<i32>,
    pub last_win_w: Option<i32>,
    pub last_win_h: Option<i32>,
    pub last_welcome_w: Option<i32>,
    pub last_welcome_h: Option<i32>,
    pub swap_side_buttons: bool,
    pub canvas_bg_hex: String,
    pub backdrop_style: BackdropStyle,
    pub zoom_step: f64,
    pub always_on_top: bool,
    pub window_opacity: u8,
    pub auto_hide_osc: AutoHideMode,
    pub resize_window_on_zoom: bool,
    pub keep_window_size_on_switch: bool,
    pub lock_aspect_on_resize: bool,
    pub enable_icc: bool,
    pub enable_exif_orient: bool,
    pub sort_order: SortOrder,
    pub loop_folder: bool,
    pub prefetch_neighbors: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: LanguagePref::Auto,
            ui_theme: UiTheme::LightCard,
            theme_tone: ThemeTone::Auto,
            dynamic_wallpaper: "warp_default".to_string(),
            card_bg_preset: 0,
            accent_hex: "#EB457D".to_string(),
            wallpaper_path: String::new(),
            glass_refraction: 68,
            glass_dispersion: 65,
            glass_frost: 0,
            glass_tint: 12,
            remember_window: true,
            last_win_x: None,
            last_win_y: None,
            last_win_w: None,
            last_win_h: None,
            last_welcome_w: None,
            last_welcome_h: None,
            swap_side_buttons: false,
            canvas_bg_hex: "#141414".to_string(),
            backdrop_style: BackdropStyle::Transparent,
            zoom_step: 1.15,
            always_on_top: false,
            window_opacity: 100,
            auto_hide_osc: AutoHideMode::EdgeOnly,
            resize_window_on_zoom: true,
            keep_window_size_on_switch: true,
            lock_aspect_on_resize: true,
            enable_icc: true,
            enable_exif_orient: true,
            sort_order: SortOrder::NaturalName,
            loop_folder: true,
            prefetch_neighbors: true,
        }
    }
}

impl GeneralConfig {
    pub fn effective_language(&self) -> UiLang {
        self.language.resolve()
    }

    pub fn glass_optics(&self) -> GlassOptics {
        GlassOptics {
            refraction_pct: self.glass_refraction.min(100),
            dispersion_pct: self.glass_dispersion.min(100),
            frost_pct: self.glass_frost.min(100),
            tint_pct: self.glass_tint.min(100),
        }
    }

    pub fn clear_window_memory(&mut self) {
        self.last_win_x = None;
        self.last_win_y = None;
        self.last_win_w = None;
        self.last_win_h = None;
        self.last_welcome_w = None;
        self.last_welcome_h = None;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseConfig {
    pub wheel_up: Action,
    pub wheel_down: Action,
    pub middle_click: Action,
    pub side_up: Action,
    pub side_down: Action,
    pub left_click: Action,
    pub left_double_click: Action,
    pub right_click: Action,
}

impl Default for MouseConfig {
    fn default() -> Self {
        Self {
            wheel_up: Action::ZoomIn,
            wheel_down: Action::ZoomOut,
            middle_click: Action::Exit,
            side_up: Action::NextImage,
            side_down: Action::PrevImage,
            left_click: Action::None,
            left_double_click: Action::ToggleFullscreen,
            right_click: Action::ContextMenu,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ZeroConfig {
    pub general: GeneralConfig,
    pub mouse: MouseConfig,
    pub keyboard: BTreeMap<String, Action>,
}

impl Default for ZeroConfig {
    fn default() -> Self {
        let mut keyboard = BTreeMap::new();
        keyboard.insert("Escape".into(), Action::Exit);
        keyboard.insert("Enter".into(), Action::ToggleFullscreen);
        keyboard.insert("F".into(), Action::ToggleFullscreen);
        keyboard.insert("F11".into(), Action::ToggleFullscreen);
        keyboard.insert("F2".into(), Action::OpenFolder);
        keyboard.insert("F3".into(), Action::OpenFile);
        keyboard.insert("F4".into(), Action::CloseMedia);
        keyboard.insert("F5".into(), Action::OpenPreferences);
        keyboard.insert("F6".into(), Action::TogglePlaylist);
        keyboard.insert("Ctrl+F1".into(), Action::OpenProperties);
        keyboard.insert("Right".into(), Action::NextImage);
        keyboard.insert("PageDown".into(), Action::NextImage);
        keyboard.insert("Left".into(), Action::PrevImage);
        keyboard.insert("PageUp".into(), Action::PrevImage);
        keyboard.insert("Home".into(), Action::FirstImage);
        keyboard.insert("End".into(), Action::LastImage);
        keyboard.insert("Up".into(), Action::ZoomIn);
        keyboard.insert("Plus".into(), Action::ZoomIn);
        keyboard.insert("Down".into(), Action::ZoomOut);
        keyboard.insert("Minus".into(), Action::ZoomOut);
        keyboard.insert("0".into(), Action::ZoomResetFit);
        keyboard.insert("Backtick".into(), Action::ZoomResetFit);
        keyboard.insert("1".into(), Action::ZoomScale50);
        keyboard.insert("2".into(), Action::ZoomActual100);
        keyboard.insert("3".into(), Action::ZoomScale150);
        keyboard.insert("4".into(), Action::ZoomScale200);
        keyboard.insert("R".into(), Action::RotateCw);
        keyboard.insert("L".into(), Action::RotateCcw);
        keyboard.insert("H".into(), Action::FlipHorizontal);
        keyboard.insert("V".into(), Action::FlipVertical);
        keyboard.insert("Tab".into(), Action::ToggleOsd);
        keyboard.insert("Space".into(), Action::PlayPause);
        keyboard.insert("Period".into(), Action::NextFrame);
        keyboard.insert("Comma".into(), Action::PrevFrame);
        keyboard.insert("Ctrl+T".into(), Action::ToggleAlwaysOnTop);
        keyboard.insert("Ctrl+C".into(), Action::CopyImage);
        keyboard.insert("Ctrl+Shift+C".into(), Action::CopyPath);
        keyboard.insert("Ctrl+E".into(), Action::RevealInExplorer);
        keyboard.insert("Ctrl+P".into(), Action::PrintImage);
        keyboard.insert("Delete".into(), Action::DeleteFile);
        keyboard.insert("Ctrl+O".into(), Action::OpenFile);
        keyboard.insert("Ctrl+Y".into(), Action::ReopenCurrent);

        Self {
            general: GeneralConfig::default(),
            mouse: MouseConfig::default(),
            keyboard,
        }
    }
}

impl ZeroConfig {
    pub fn config_path(exe_dir: &Path) -> PathBuf {
        exe_dir.join("zero.toml")
    }

    pub fn load_or_default(exe_dir: &Path) -> Self {
        let path = Self::config_path(exe_dir);
        if !path.exists() {
            return Self::default();
        }
        let Ok(bytes) = read_bytes_unlocked(&path) else {
            return Self::default();
        };
        let Ok(raw) = String::from_utf8(bytes) else {
            return Self::default();
        };
        let text = raw.trim_start_matches('\u{feff}');
        Self::parse_compatible(text, exe_dir).unwrap_or_default()
    }

    /// Parse a `zero.toml` string with lossless backward & forward compatibility:
    /// - Missing newer fields automatically receive current defaults.
    /// - Unknown / removed legacy sections or fields are ignored safely.
    /// - If any single field in an older or hand-edited config has an unrecognized value,
    ///   ONLY that invalid field falls back to default while all other user settings stay intact!
    pub fn parse_compatible(text: &str, _exe_dir: &Path) -> Result<Self, String> {
        let mut cfg = match toml::from_str::<ZeroConfig>(text) {
            Ok(c) => c,
            Err(direct_err) => {
                let root: toml::Value = toml::from_str(text)
                    .map_err(|e| format!("配置文件格式解析失败：{e}"))?;
                let Some(root_tbl) = root.as_table() else {
                    return Err(format!("配置文件格式解析失败：{direct_err}"));
                };
                let mut merged = ZeroConfig::default();

                // Merge `[general]` key-by-key so one obsolete/invalid field never resets the rest
                if let Some(gen_tbl) = root_tbl.get("general").and_then(|v| v.as_table()) {
                    if let Ok(mut def_gen) = toml::Value::try_from(&merged.general) {
                        if let Some(def_tbl) = def_gen.as_table_mut() {
                            for (k, v) in gen_tbl {
                                let mut probe = toml::map::Map::new();
                                probe.insert(k.clone(), v.clone());
                                if toml::Value::Table(probe).try_into::<GeneralConfig>().is_ok() {
                                    def_tbl.insert(k.clone(), v.clone());
                                }
                            }
                            if let Ok(g) = def_gen.try_into::<GeneralConfig>() {
                                merged.general = g;
                            }
                        }
                    }
                }

                // Merge `[mouse]` key-by-key
                if let Some(mouse_tbl) = root_tbl.get("mouse").and_then(|v| v.as_table()) {
                    if let Ok(mut def_m) = toml::Value::try_from(&merged.mouse) {
                        if let Some(def_tbl) = def_m.as_table_mut() {
                            for (k, v) in mouse_tbl {
                                let mut probe = toml::map::Map::new();
                                probe.insert(k.clone(), v.clone());
                                if toml::Value::Table(probe).try_into::<MouseConfig>().is_ok() {
                                    def_tbl.insert(k.clone(), v.clone());
                                }
                            }
                            if let Ok(m) = def_m.try_into::<MouseConfig>() {
                                merged.mouse = m;
                            }
                        }
                    }
                }

                // Merge `[keyboard]` entry-by-entry (if present in file, keep every valid binding)
                if let Some(kb_tbl) = root_tbl.get("keyboard").and_then(|v| v.as_table()) {
                    let mut parsed_kb = BTreeMap::new();
                    for (k, v) in kb_tbl {
                        if let Ok(act) = v.clone().try_into::<Action>() {
                            parsed_kb.insert(k.clone(), act);
                        }
                    }
                    merged.keyboard = parsed_kb;
                }

                merged
            }
        };
        cfg.sanitize_bounds();
        Ok(cfg)
    }

    /// Defensively clamp numeric ranges & preset IDs for cross-version / hand-edited configs.
    pub fn sanitize_bounds(&mut self) {
        self.general.window_opacity = self.general.window_opacity.clamp(30, 100);
        self.general.zoom_step = if self.general.zoom_step.is_finite() {
            self.general.zoom_step.clamp(1.05, 1.50)
        } else {
            1.15
        };
        self.general.card_bg_preset = self
            .general
            .card_bg_preset
            .min(CARD_BG_PRESETS.len().saturating_sub(1) as u8);
        self.general.glass_refraction = self.general.glass_refraction.min(100);
        self.general.glass_dispersion = self.general.glass_dispersion.min(100);
        self.general.glass_frost = self.general.glass_frost.min(100);
        self.general.glass_tint = self.general.glass_tint.min(100);
        if !DYNAMIC_WALLPAPERS
            .iter()
            .any(|(slug, _, _)| slug.eq_ignore_ascii_case(self.general.dynamic_wallpaper.trim()))
        {
            self.general.dynamic_wallpaper = "warp_default".to_string();
        }
        if parse_hex_color(&self.general.accent_hex).is_none() {
            self.general.accent_hex = "#EB457D".to_string();
        }
    }

    pub fn save(&self, exe_dir: &Path) -> std::io::Result<PathBuf> {
        let path = Self::config_path(exe_dir);
        let header = "# Zero (零) 便携配置文件\n# 所有主题外观、窗口行为、控制栏及键鼠快捷键均可自定义。\n\n";
        let body = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = exe_dir.join("zero.toml.tmp");
        std::fs::write(&tmp, format!("{header}{body}"))?;
        if let Err(err) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&path);
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_file(&tmp);
                return Err(err);
            }
        }
        Ok(path)
    }

    /// Export full global configuration to an arbitrary `.toml` file atomically for cross-device backup/transfer.
    pub fn export_to_file(&self, dest: &Path) -> Result<(), String> {
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("无法创建目标目录：{e}"))?;
            }
        }
        let header = "# Zero (零) 全局配置备份（可直接导入至其它设备）\n# 导入时若本机不存在原自定义壁纸路径，将自动安全回退默认背景。\n\n";
        let body = toml::to_string_pretty(self)
            .map_err(|e| format!("配置序列化失败：{e}"))?;
        let tmp = PathBuf::from(format!("{}.tmp", dest.display()));
        std::fs::write(&tmp, format!("{header}{body}"))
            .map_err(|e| format!("写入临时配置文件失败：{e}"))?;
        if let Err(err) = std::fs::rename(&tmp, dest) {
            let _ = std::fs::remove_file(dest);
            if std::fs::rename(&tmp, dest).is_err() {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("保存导出配置文件失败：{err}"));
            }
        }
        Ok(())
    }

    /// Import full global configuration from an external `.toml` file with zero file locking,
    /// cross-version backward/forward compatibility, numeric safety clamping, and cross-device path fallback.
    pub fn import_from_file(src: &Path, exe_dir: &Path) -> Result<(Self, String), String> {
        let bytes = read_bytes_unlocked(src)
            .map_err(|e| format!("读取配置文件失败：{e}"))?;
        let raw = String::from_utf8(bytes)
            .map_err(|_| "配置文件不是有效的 UTF-8 文本".to_string())?;
        let text = raw.trim_start_matches('\u{feff}');
        let mut cfg = Self::parse_compatible(text, exe_dir)?;

        let mut notes: Vec<&'static str> = Vec::new();
        let wp = cfg.general.wallpaper_path.trim().to_string();
        if !wp.is_empty() && !Path::new(&wp).is_file() {
            let relocated = Path::new(&wp)
                .file_name()
                .map(|name| exe_dir.join(name))
                .filter(|cand| cand.is_file());
            if let Some(local_wp) = relocated {
                cfg.general.wallpaper_path = local_wp.to_string_lossy().to_string();
            } else {
                cfg.general.wallpaper_path.clear();
                notes.push("原设备壁纸路径在本机不存在，已自动回退默认背景");
            }
        }

        let fname = src
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("zero.toml");
        let summary = if notes.is_empty() {
            format!("已导入配置：{fname}")
        } else {
            format!("已导入配置：{fname}（{}）", notes.join("；"))
        };
        Ok((cfg, summary))
    }

    pub fn resolve_side_up(&self) -> Action {
        if self.general.swap_side_buttons {
            self.mouse.side_down
        } else {
            self.mouse.side_up
        }
    }

    pub fn resolve_side_down(&self) -> Action {
        if self.general.swap_side_buttons {
            self.mouse.side_up
        } else {
            self.mouse.side_down
        }
    }

    /// Returns `[r, g, b, mode]` where:
    /// - `mode == 0.0`: opaque solid backdrop `rgb`
    /// - `mode == 1.0`: alpha checkerboard backdrop
    /// - `mode == 2.0`: real per-pixel transparent backdrop (DirectComposition premultiplied alpha)
    pub fn canvas_bg_rgba_mode(&self) -> [f32; 4] {
        match self.general.backdrop_style {
            BackdropStyle::Transparent => [0.0, 0.0, 0.0, 2.0],
            BackdropStyle::PureBlack => [0.0, 0.0, 0.0, 0.0],
            BackdropStyle::PureWhite => [1.0, 1.0, 1.0, 0.0],
            BackdropStyle::Checkerboard => [0.14, 0.14, 0.16, 1.0],
            BackdropStyle::DarkGray => {
                let hex = self.general.canvas_bg_hex.trim().trim_start_matches('#');
                if hex.len() == 6 {
                    if let (Ok(r), Ok(g), Ok(b)) = (
                        u8::from_str_radix(&hex[0..2], 16),
                        u8::from_str_radix(&hex[2..4], 16),
                        u8::from_str_radix(&hex[4..6], 16),
                    ) {
                        return [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 0.0];
                    }
                }
                [0x14 as f32 / 255.0, 0x14 as f32 / 255.0, 0x14 as f32 / 255.0, 0.0]
            }
        }
    }

    pub fn lookup_key(&self, key_combo: &str) -> Action {
        if let Some(&act) = self.keyboard.get(key_combo) {
            return act;
        }
        for (k, &act) in &self.keyboard {
            if k.eq_ignore_ascii_case(key_combo) {
                return act;
            }
        }
        Action::None
    }

    pub fn key_for_action(&self, target: Action) -> Option<String> {
        self.keyboard
            .iter()
            .find(|(_, &a)| a == target)
            .map(|(k, _)| k.clone())
    }

    pub fn set_key_for_action(&mut self, action: Action, new_combo: String) {
        self.keyboard.retain(|_, v| *v != action);
        self.keyboard.insert(new_combo, action);
    }

    pub fn clear_key_for_action(&mut self, action: Action) {
        self.keyboard.retain(|_, v| *v != action);
    }
}

/// Pure borderless auto-fit sizing:
/// - If image <= monitor work area: exact original pixels (window wraps image with zero black bars).
/// - If image > monitor work area: aspect-ratio inscribed so window NEVER exceeds monitor work area.
pub fn compute_autofit_window_size(img_w: u32, img_h: u32, work_w: i32, work_h: i32) -> (i32, i32, f64) {
    let iw = img_w.max(1) as f64;
    let ih = img_h.max(1) as f64;
    let max_w = work_w.max(128) as f64;
    let max_h = work_h.max(128) as f64;

    let fit_scale = (max_w / iw).min(max_h / ih).min(1.0);
    let rendered_w = (iw * fit_scale).round() as i32;
    let rendered_h = (ih * fit_scale).round() as i32;

    let win_w = rendered_w.clamp(1, work_w);
    let win_h = rendered_h.clamp(1, work_h);
    (win_w, win_h, fit_scale)
}

pub const MAX_WINDOW_ZOOM_DIM: i32 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WinRect {
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(1)
    }
    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(1)
    }
}

/// Magnetic screen-edge snapping: snaps a dragged window rect flush to monitor work-area
/// (or full monitor) edges whenever within `snap_px`, preserving exact width and height.
pub fn snap_window_rect(mut rc: WinRect, work: WinRect, mon: WinRect, snap_px: i32) -> WinRect {
    if snap_px <= 0 {
        return rc;
    }
    let w = rc.width();
    let h = rc.height();

    if (rc.left - work.left).abs() <= snap_px {
        rc.left = work.left;
        rc.right = work.left + w;
    } else if (rc.right - work.right).abs() <= snap_px {
        rc.right = work.right;
        rc.left = work.right - w;
    } else if (rc.left - mon.left).abs() <= snap_px {
        rc.left = mon.left;
        rc.right = mon.left + w;
    } else if (rc.right - mon.right).abs() <= snap_px {
        rc.right = mon.right;
        rc.left = mon.right - w;
    }

    if (rc.top - work.top).abs() <= snap_px {
        rc.top = work.top;
        rc.bottom = work.top + h;
    } else if (rc.bottom - work.bottom).abs() <= snap_px {
        rc.bottom = work.bottom;
        rc.top = work.bottom - h;
    } else if (rc.top - mon.top).abs() <= snap_px {
        rc.top = mon.top;
        rc.bottom = mon.top + h;
    } else if (rc.bottom - mon.bottom).abs() <= snap_px {
        rc.bottom = mon.bottom;
        rc.top = mon.bottom - h;
    }

    rc
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeSnapEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn nearest_snap_target(val: f64, targets: &[f64], snap_px: f64) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64)> = None;
    for &t in targets {
        let d = (val - t).abs();
        if d <= snap_px && best.map(|(_, bd)| d < bd).unwrap_or(true) {
            best = Some((t, d));
        }
    }
    best
}

/// Magnetic screen-edge snapping when dragging window borders or corners to resize.
/// Supports both aspect-locked image windows (`aspect_ratio = Some(iw / ih)`) and free-aspect windows
/// (`aspect_ratio = None`). Pass `snap_px <= 0.0` when `Shift` is held to temporarily bypass snapping.
#[allow(clippy::too_many_arguments)]
pub fn compute_snapped_resize_rect(
    start: [f64; 4],
    edge: ResizeSnapEdge,
    dx: f64,
    dy: f64,
    work: WinRect,
    mon: WinRect,
    snap_px: f64,
    aspect_ratio: Option<f64>,
    min_w: f64,
    min_h: f64,
    max_w: f64,
    max_h: f64,
) -> [f64; 4] {
    let [sl, st, sr, sb] = start;
    let work_l = work.left as f64;
    let work_t = work.top as f64;
    let work_r = work.right as f64;
    let work_b = work.bottom as f64;
    let mon_l = mon.left as f64;
    let mon_t = mon.top as f64;
    let mon_r = mon.right as f64;
    let mon_b = mon.bottom as f64;
    let snap = snap_px.max(0.0);

    let left_targets = [work_l, mon_l];
    let right_targets = [work_r, mon_r];
    let top_targets = [work_t, mon_t];
    let bottom_targets = [work_b, mon_b];

    let has_l = matches!(
        edge,
        ResizeSnapEdge::Left | ResizeSnapEdge::TopLeft | ResizeSnapEdge::BottomLeft
    );
    let has_r = matches!(
        edge,
        ResizeSnapEdge::Right | ResizeSnapEdge::TopRight | ResizeSnapEdge::BottomRight
    );
    let has_t = matches!(
        edge,
        ResizeSnapEdge::Top | ResizeSnapEdge::TopLeft | ResizeSnapEdge::TopRight
    );
    let has_b = matches!(
        edge,
        ResizeSnapEdge::Bottom | ResizeSnapEdge::BottomLeft | ResizeSnapEdge::BottomRight
    );

    let mut nl = if has_l { (sl + dx).min(sr - min_w) } else { sl };
    let mut nr = if has_r { (sr + dx).max(sl + min_w) } else { sr };
    let mut nt = if has_t { (st + dy).min(sb - min_h) } else { st };
    let mut nb = if has_b { (sb + dy).max(st + min_h) } else { sb };

    let Some(ratio) = aspect_ratio.filter(|r| r.is_finite() && *r > 1e-4) else {
        if snap > 0.0 {
            if has_l {
                if let Some((t, _)) = nearest_snap_target(nl, &left_targets, snap) {
                    if sr - t >= min_w && sr - t <= max_w {
                        nl = t;
                    }
                }
            } else if has_r {
                if let Some((t, _)) = nearest_snap_target(nr, &right_targets, snap) {
                    if t - sl >= min_w && t - sl <= max_w {
                        nr = t;
                    }
                }
            }
            if has_t {
                if let Some((t, _)) = nearest_snap_target(nt, &top_targets, snap) {
                    if sb - t >= min_h && sb - t <= max_h {
                        nt = t;
                    }
                }
            } else if has_b {
                if let Some((t, _)) = nearest_snap_target(nb, &bottom_targets, snap) {
                    if t - st >= min_h && t - st <= max_h {
                        nb = t;
                    }
                }
            }
        }
        if has_l {
            nl = nl.clamp(sr - max_w, sr - min_w);
        } else if has_r {
            nr = nr.clamp(sl + min_w, sl + max_w);
        }
        if has_t {
            nt = nt.clamp(sb - max_h, sb - min_h);
        } else if has_b {
            nb = nb.clamp(st + min_h, st + max_h);
        }
        return [nl, nt, nr, nb];
    };

    let eff_min_w = min_w.max(min_h * ratio);
    let eff_max_w = max_w.min(max_h * ratio).max(eff_min_w);

    let place_for_w = |w_raw: f64| -> [f64; 4] {
        let fw = w_raw.clamp(eff_min_w, eff_max_w);
        let fh = fw / ratio;
        let fl = if has_l {
            sr - fw
        } else if has_r {
            sl
        } else {
            (sl + sr) * 0.5 - fw * 0.5
        };
        let ft = if has_t {
            sb - fh
        } else if has_b {
            st
        } else {
            (st + sb) * 0.5 - fh * 0.5
        };
        [fl, ft, fl + fw, ft + fh]
    };

    let raw_w = match edge {
        ResizeSnapEdge::Left | ResizeSnapEdge::Right => nr - nl,
        ResizeSnapEdge::Top | ResizeSnapEdge::Bottom => (nb - nt) * ratio,
        _ => {
            let rw = (nr - nl).max(min_w);
            let rh = (nb - nt).max(min_h);
            let proj_h = (rw * ratio + rh) / (ratio * ratio + 1.0);
            proj_h * ratio
        }
    };

    let mut rect = place_for_w(raw_w);
    if snap > 0.0 {
        let mut best_snap: Option<(f64, f64)> = None;
        let consider = |best: &mut Option<(f64, f64)>, cand_w: f64, dist: f64| {
            if cand_w >= eff_min_w - 0.5 && cand_w <= eff_max_w + 0.5 {
                if best.map(|(_, bd)| dist < bd - 1e-4).unwrap_or(true) {
                    *best = Some((cand_w, dist));
                }
            }
        };

        if has_l {
            if let Some((t, d)) = nearest_snap_target(rect[0], &left_targets, snap) {
                consider(&mut best_snap, sr - t, d);
            }
        }
        if has_r {
            if let Some((t, d)) = nearest_snap_target(rect[2], &right_targets, snap) {
                consider(&mut best_snap, t - sl, d);
            }
        }
        if has_t {
            if let Some((t, d)) = nearest_snap_target(rect[1], &top_targets, snap) {
                consider(&mut best_snap, (sb - t) * ratio, d);
            }
        }
        if has_b {
            if let Some((t, d)) = nearest_snap_target(rect[3], &bottom_targets, snap) {
                consider(&mut best_snap, (t - st) * ratio, d);
            }
        }

        // Only snap passive perpendicular edges if no actively dragged edge snapped!
        if best_snap.is_none() {
            if !has_t && !has_b {
                let cy = (st + sb) * 0.5;
                if st > work_t + 0.5 {
                    if let Some((t, d)) = nearest_snap_target(rect[1], &top_targets, snap) {
                        if cy > t {
                            consider(&mut best_snap, 2.0 * (cy - t) * ratio, d);
                        }
                    }
                }
                if sb < work_b - 0.5 {
                    if let Some((t, d)) = nearest_snap_target(rect[3], &bottom_targets, snap) {
                        if t > cy {
                            consider(&mut best_snap, 2.0 * (t - cy) * ratio, d);
                        }
                    }
                }
            } else if !has_l && !has_r {
                let cx = (sl + sr) * 0.5;
                if sl > work_l + 0.5 {
                    if let Some((t, d)) = nearest_snap_target(rect[0], &left_targets, snap) {
                        if cx > t {
                            consider(&mut best_snap, 2.0 * (cx - t), d);
                        }
                    }
                }
                if sr < work_r - 0.5 {
                    if let Some((t, d)) = nearest_snap_target(rect[2], &right_targets, snap) {
                        if t > cx {
                            consider(&mut best_snap, 2.0 * (t - cx), d);
                        }
                    }
                }
            }
        }

        if let Some((sw, _)) = best_snap {
            rect = place_for_w(sw);
        }
    }

    rect
}

/// Decompose a desired screen-space image origin (`desired_img_origin`, where `img_pixel 0` sits
/// on screen) into `(win_origin, pan)` for a window of length `win_len` displaying an image of
/// scaled length `scaled_len`, keeping `win_origin` as close as possible to `preferred_win_origin`
/// without clipping the image inside the window buffer.
pub fn decompose_oversized_axis(
    desired_img_origin: f64,
    scaled_len: f64,
    win_len: i32,
    preferred_win_origin: i32,
    min_win_origin: i32,
    max_win_origin: i32,
) -> (i32, f64) {
    let max_pan = ((scaled_len - win_len as f64) * 0.5).max(0.0);
    let lo = desired_img_origin;
    let hi = desired_img_origin + 2.0 * max_pan;
    let raw_win = (preferred_win_origin as f64).clamp(lo, hi).round() as i32;
    let win_origin = raw_win.clamp(min_win_origin, max_win_origin.max(min_win_origin));
    let pan = (desired_img_origin - win_origin as f64 + max_pan).clamp(-max_pan, max_pan);
    (win_origin, pan)
}

/// Whole-window zoom without picture-frame borders:
/// - Resizes the ENTIRE window to exact image aspect ratio `(iw * new_zoom, ih * new_zoom)` cleanly,
///   even beyond the monitor work area up to `MAX_WINDOW_ZOOM_DIM` (`4096px`), with ZERO black bars!
/// Compute the valid zoom range `[min_zoom, 32.0]` for whole-window zooming.
pub fn clamp_window_zoom(img_w: u32, img_h: u32, desired_zoom: f64) -> f64 {
    let iw = img_w.max(1) as f64;
    let ih = img_h.max(1) as f64;
    // Compact zoom-out floor: allows shrinking down to a crisp small desktop reference window
    // (where Tier 0 shows only the Close button) without ever collapsing to an unusable dot.
    let min_long = 120.0_f64.min(iw.max(ih));
    let min_short = 80.0_f64.min(iw.min(ih));
    let min_zoom = if iw / ih > 4.0 || ih / iw > 4.0 {
        (min_long / iw.max(ih)).min(1.0).max(0.02)
    } else {
        (min_long / iw.max(ih))
            .max(min_short / iw.min(ih))
            .min(1.0)
            .max(0.02)
    };
    desired_zoom.clamp(min_zoom.min(32.0), 32.0)
}

/// Pure 64-bit map-style cursor-anchored zoom for DirectComposition stage mode (ZERO integer rounding drift!).
/// Keeps the exact image texel under `(cursor_screen_x, cursor_screen_y)` pinned motionless on BOTH axes
/// across ALL scales (zooming IN or OUT, on left/right/top/bottom/center), applying only a gentle visibility
/// floor so the image can never vanish completely off-screen.
#[allow(clippy::too_many_arguments)]
pub fn compute_cursor_anchored_zoom_f64(
    img_w: u32,
    img_h: u32,
    old_zoom: f64,
    desired_zoom: f64,
    old_center: (f64, f64),
    cursor_screen_x: f64,
    cursor_screen_y: f64,
    work: WinRect,
) -> ((f64, f64), f64) {
    let iw = img_w.max(1) as f64;
    let ih = img_h.max(1) as f64;
    let old_z = old_zoom.max(1e-6);
    let new_zoom = clamp_window_zoom(img_w, img_h, desired_zoom);

    let old_sw = (iw * old_z).max(1.0);
    let old_sh = (ih * old_z).max(1.0);
    let old_l = old_center.0 - old_sw * 0.5;
    let old_r = old_center.0 + old_sw * 0.5;
    let old_t = old_center.1 - old_sh * 0.5;
    let old_b = old_center.1 + old_sh * 0.5;

    // Clamp pivot smoothly inside image bounds so stray outside cursor never flings the image away
    let ax = cursor_screen_x.clamp(old_l, old_r);
    let ay = cursor_screen_y.clamp(old_t, old_b);

    // Exact map-zoom invariant: texel at (ax, ay) stays pinned to 0.000000 px!
    let ratio = new_zoom / old_z;
    let mut new_cx = ax + (old_center.0 - ax) * ratio;
    let mut new_cy = ay + (old_center.1 - ay) * ratio;

    // Gentle screen-visibility safety floor ONLY so image cannot vanish off-screen
    let new_sw = (iw * new_zoom).max(1.0);
    let new_sh = (ih * new_zoom).max(1.0);
    let work_w = work.width().max(128) as f64;
    let work_h = work.height().max(128) as f64;
    let min_vis_x = 80.0_f64.min(new_sw).min(work_w);
    let min_vis_y = 60.0_f64.min(new_sh).min(work_h);
    let min_cx = work.left as f64 + min_vis_x - new_sw * 0.5;
    let max_cx = (work.right as f64 - min_vis_x + new_sw * 0.5).max(min_cx);
    let min_cy = work.top as f64 + min_vis_y - new_sh * 0.5;
    let max_cy = (work.bottom as f64 - min_vis_y + new_sh * 0.5).max(min_cy);
    new_cx = new_cx.clamp(min_cx, max_cx);
    new_cy = new_cy.clamp(min_cy, max_cy);

    ((new_cx, new_cy), new_zoom)
}

/// Compute whole-window map-style cursor-anchored zoom geometry (NO black bars/frame):
/// - Grows/shrinks the entire borderless window cleanly around the exact pixel under the mouse cursor
///   on BOTH X and Y axes (zooming in OR out, left/right/top/bottom/center), just like a map!
/// - For ultra-large/long images exceeding `MAX_WINDOW_ZOOM_DIM` (`4096px`), decomposes `(new_origin, new_pan)`
///   via `decompose_oversized_axis` so the top (`0px`) and bottom (`ih`) never get clipped off-screen!
/// Returns `(new_window_rect, clamped_new_zoom, new_pan_x, new_pan_y)`.
#[allow(clippy::too_many_arguments)]
pub fn compute_window_zoom_rect(
    img_w: u32,
    img_h: u32,
    old_zoom: f64,
    desired_zoom: f64,
    old_win: WinRect,
    old_pan_x: f64,
    old_pan_y: f64,
    cursor_screen_x: i32,
    cursor_screen_y: i32,
    work: WinRect,
) -> (WinRect, f64, f64, f64) {
    let iw = img_w.max(1) as f64;
    let ih = img_h.max(1) as f64;
    let work_w = work.width().max(128);
    let work_h = work.height().max(128);

    let old_z = old_zoom.max(1e-6);
    let new_zoom = clamp_window_zoom(img_w, img_h, desired_zoom);

    let sw_f = (iw * new_zoom).max(1.0);
    let sh_f = (ih * new_zoom).max(1.0);
    let max_dim = MAX_WINDOW_ZOOM_DIM as f64;

    // Independent per-axis MAX_WINDOW_ZOOM_DIM cap: keeps full readable width on ultra-long images
    // (e.g. 960x9600 at 100% -> 960x4096 instead of shrinking width) with zero black bars!
    let new_w = sw_f.round().clamp(1.0, max_dim) as i32;
    let new_h = sh_f.round().clamp(1.0, max_dim) as i32;

    let min_vis_x = 80.min(new_w).min(work_w);
    let min_vis_y = 60.min(new_h).min(work_h);
    let min_win_x = work.left - new_w + min_vis_x;
    let max_win_x = (work.right - min_vis_x).max(min_win_x);
    let min_win_y = work.top - new_h + min_vis_y;
    let max_win_y = (work.bottom - min_vis_y).max(min_win_y);

    let old_w = old_win.width() as f64;
    let old_h = old_win.height() as f64;
    let old_img_left = old_win.left as f64 + (old_w - iw * old_z) * 0.5 + old_pan_x;
    let old_img_top = old_win.top as f64 + (old_h - ih * old_z) * 0.5 + old_pan_y;

    // True map-style cursor anchoring on BOTH X and Y across all scales (zoom-in AND zoom-out!)
    let cx_lo = old_img_left.max(old_win.left as f64);
    let cx_hi = (old_img_left + iw * old_z).min(old_win.right as f64).max(cx_lo);
    let cx_cur = (cursor_screen_x as f64).clamp(cx_lo, cx_hi);
    let u = ((cx_cur - old_img_left) / old_z).clamp(0.0, iw);
    let desired_img_left = cx_cur - u * new_zoom;

    let (new_left, new_pan_x) = if sw_f <= max_dim {
        let nl = (desired_img_left.round() as i32).clamp(min_win_x, max_win_x);
        (nl, 0.0)
    } else {
        let pref_left = work.left + (work_w - new_w) / 2;
        decompose_oversized_axis(
            desired_img_left,
            sw_f,
            new_w,
            pref_left,
            min_win_x,
            max_win_x,
        )
    };

    let cy_lo = old_img_top.max(old_win.top as f64);
    let cy_hi = (old_img_top + ih * old_z).min(old_win.bottom as f64).max(cy_lo);
    let cy_cur = (cursor_screen_y as f64).clamp(cy_lo, cy_hi);
    let v = ((cy_cur - old_img_top) / old_z).clamp(0.0, ih);
    let desired_img_top = cy_cur - v * new_zoom;

    let (new_top, new_pan_y) = if sh_f <= max_dim {
        let nt = (desired_img_top.round() as i32).clamp(min_win_y, max_win_y);
        (nt, 0.0)
    } else {
        let pref_top = work.top + (work_h - new_h) / 2;
        decompose_oversized_axis(
            desired_img_top,
            sh_f,
            new_h,
            pref_top,
            min_win_y,
            max_win_y,
        )
    };

    (
        WinRect {
            left: new_left,
            top: new_top,
            right: new_left + new_w,
            bottom: new_top + new_h,
        },
        new_zoom,
        new_pan_x,
        new_pan_y,
    )
}

/// Normalize a window rect before persisting it for window-position memory:
/// - Normal windows (`<= work`) are preserved bit-for-bit (0px drift).
/// - Oversized zoomed / long-strip windows (`> work` along an axis) intersect with the
///   visible monitor slice so the remembered position reflects where the user was actually viewing.
pub fn normalize_window_rect_for_memory(rc: WinRect, work: WinRect, mon: WinRect) -> WinRect {
    let work_w = (work.right - work.left).max(128);
    let work_h = (work.bottom - work.top).max(128);

    let (left, right) = if rc.width() > work_w {
        let vl = rc.left.max(mon.left);
        let vr = rc.right.min(mon.right);
        if vr - vl >= 120 {
            (vl, vr)
        } else {
            (work.left, work.right)
        }
    } else {
        (rc.left, rc.right)
    };

    let (top, bottom) = if rc.height() > work_h {
        let vt = rc.top.max(work.top);
        let vb = rc.bottom.min(work.bottom);
        if vb - vt >= 80 {
            (vt, vb)
        } else {
            (work.top, work.bottom)
        }
    } else {
        (rc.top, rc.bottom)
    };

    WinRect {
        left,
        top,
        right,
        bottom,
    }
}

/// Restore window `(x, y)` from remembered `(saved_x, saved_y, saved_w, saved_h)` without drift:
/// - When `(target_w, target_h) == (saved_w, saved_h)`, returns exact `(saved_x, saved_y)` (0px error).
/// - When dimensions differ (e.g. switching between different-sized images or welcome page),
///   anchors visual center `(saved_x + saved_w/2, saved_y + saved_h/2)` cleanly with zero cumulative walk.
/// - Prevents edge-snapped small windows from spilling a larger next image off-screen, while
///   preserving intentionally partially-offscreen placements and enforcing minimum on-screen visibility.
#[allow(clippy::too_many_arguments)]
pub fn compute_restored_window_pos(
    saved_x: i32,
    saved_y: i32,
    saved_w: Option<i32>,
    saved_h: Option<i32>,
    target_w: i32,
    target_h: i32,
    work: WinRect,
    mon: WinRect,
) -> (i32, i32) {
    let lw = saved_w.filter(|&w| w > 0).unwrap_or(target_w);
    let lh = saved_h.filter(|&h| h > 0).unwrap_or(target_h);

    let raw_x = saved_x + ((lw - target_w) as f64 * 0.5).round() as i32;
    let raw_y = saved_y + ((lh - target_h) as f64 * 0.5).round() as i32;

    let allow_min_x = work.left.min(saved_x);
    let allow_max_x = (work.right - target_w)
        .max(work.left)
        .max(saved_x + lw - target_w);
    let allow_min_y = work.top.min(saved_y);
    let allow_max_y = (work.bottom - target_h)
        .max(work.top)
        .max(saved_y + lh - target_h);

    let cx = raw_x.clamp(allow_min_x, allow_max_x.max(allow_min_x));
    let cy = raw_y.clamp(allow_min_y, allow_max_y.max(allow_min_y));

    let mon_w = (mon.right - mon.left).max(128);
    let span_h = (work.bottom - mon.top).max(128);
    let min_vx = 80.min(target_w).min(mon_w);
    let min_vy = 60.min(target_h).min(span_h);
    let vis_min_x = mon.left - target_w + min_vx;
    let vis_max_x = (mon.right - min_vx).max(vis_min_x);
    let vis_min_y = mon.top - target_h + min_vy;
    let vis_max_y = (work.bottom - min_vy).max(vis_min_y);

    (
        cx.clamp(vis_min_x, vis_max_x),
        cy.clamp(vis_min_y, vis_max_y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_image_zoom_preserves_top_center_and_bottom_without_clipping() {
        let work = WinRect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1392,
        };
        let (fw, fh, fit_z) = compute_autofit_window_size(960, 9600, 2560, 1392);
        let init_x = (2560 - fw) / 2;
        let old_win = WinRect {
            left: init_x,
            top: 0,
            right: init_x + fw,
            bottom: fh,
        };

        // 1. Zoom to 100% with cursor at very top (y = 0) -> top pixel v=0 must sit at screen y = 0!
        let (rc_top, z_top, _, py_top) =
            compute_window_zoom_rect(960, 9600, fit_z, 1.0, old_win, 0.0, 0.0, 1280, 0, work);
        assert_eq!(rc_top.width(), 960);
        assert_eq!(rc_top.height(), MAX_WINDOW_ZOOM_DIM);
        let max_py = (9600.0 * z_top - rc_top.height() as f64) * 0.5;
        let img_top_screen = rc_top.top as f64 + (py_top - max_py);
        assert!(
            img_top_screen.abs() <= 1.0,
            "top of 960x9600 must stay at y=0, got {img_top_screen} (rc.top={}, py={py_top})",
            rc_top.top
        );

        // 2. Zoom to 100% with cursor at vertical center (y = 696) -> v=4800 stays at y = 696!
        let (rc_mid, z_mid, _, py_mid) =
            compute_window_zoom_rect(960, 9600, fit_z, 1.0, old_win, 0.0, 0.0, 1280, 696, work);
        let max_py_mid = (9600.0 * z_mid - rc_mid.height() as f64) * 0.5;
        let v_mid_screen = rc_mid.top as f64 + (py_mid - max_py_mid) + 4800.0 * z_mid;
        assert!(
            (v_mid_screen - 696.0).abs() <= 2.0,
            "center pixel should stay near 696, got {v_mid_screen}"
        );

        // 3. Zoom to 100% with cursor at bottom (y = 1392) -> v=9600 stays at y = 1392!
        let (rc_bot, z_bot, _, py_bot) =
            compute_window_zoom_rect(960, 9600, fit_z, 1.0, old_win, 0.0, 0.0, 1280, 1392, work);
        let max_py_bot = (9600.0 * z_bot - rc_bot.height() as f64) * 0.5;
        let img_bot_screen = rc_bot.top as f64 + (py_bot - max_py_bot) + 9600.0 * z_bot;
        assert!(
            (img_bot_screen - 1392.0).abs() <= 2.0,
            "bottom pixel should stay near 1392, got {img_bot_screen}"
        );
    }

    #[test]
    fn edge_and_corner_resize_snaps_to_all_four_edges_and_respects_shift_bypass() {
        let work = WinRect { left: 0, top: 0, right: 1920, bottom: 1040 };
        let mon = WinRect { left: 0, top: 0, right: 1920, bottom: 1080 };
        let start = [400.0, 200.0, 1200.0, 650.0]; // 800x450 (16:9)
        let ratio = 16.0 / 9.0;

        // 1. Right edge dragged within 6px of work.right (1920) -> snaps exact to 1920
        let r_right = compute_snapped_resize_rect(
            start, ResizeSnapEdge::Right, 714.0, 0.0, work, mon, 10.0, Some(ratio), 120.0, 80.0, 4096.0, 4096.0,
        );
        assert!((r_right[2] - 1920.0).abs() < 1e-3, "right edge should snap to 1920, got {:?}", r_right);
        assert!(((r_right[2] - r_right[0]) / (r_right[3] - r_right[1]) - ratio).abs() < 1e-4);

        // 2. Left edge dragged within 5px of work.left (0) -> snaps exact to 0
        let r_left = compute_snapped_resize_rect(
            start, ResizeSnapEdge::Left, -395.0, 0.0, work, mon, 10.0, Some(ratio), 120.0, 80.0, 4096.0, 4096.0,
        );
        assert!(r_left[0].abs() < 1e-3, "left edge should snap to 0, got {:?}", r_left);

        // 3. Top edge dragged within 7px of work.top (0) -> snaps exact to 0
        let r_top = compute_snapped_resize_rect(
            start, ResizeSnapEdge::Top, 0.0, -193.0, work, mon, 10.0, Some(ratio), 120.0, 80.0, 4096.0, 4096.0,
        );
        assert!(r_top[1].abs() < 1e-3, "top edge should snap to 0, got {:?}", r_top);

        // 4. Bottom edge dragged within 6px of taskbar top (work.bottom = 1040) -> snaps exact to 1040
        let r_bot = compute_snapped_resize_rect(
            start, ResizeSnapEdge::Bottom, 0.0, 384.0, work, mon, 10.0, Some(ratio), 120.0, 80.0, 4096.0, 4096.0,
        );
        assert!((r_bot[3] - 1040.0).abs() < 1e-3, "bottom edge should snap to 1040, got {:?}", r_bot);

        // 5. BottomRight corner dragged close to work.bottom -> snaps exact to 1040 while preserving 16:9
        let r_br = compute_snapped_resize_rect(
            start, ResizeSnapEdge::BottomRight, 680.0, 385.0, work, mon, 10.0, Some(ratio), 120.0, 80.0, 4096.0, 4096.0,
        );
        assert!((r_br[3] - 1040.0).abs() < 1e-3, "corner bottom should snap to 1040, got {:?}", r_br);
        assert!(((r_br[2] - r_br[0]) / (r_br[3] - r_br[1]) - ratio).abs() < 1e-4);

        // 6. Shift bypass (`snap_px = 0.0`) does NOT snap
        let r_nosnap = compute_snapped_resize_rect(
            start, ResizeSnapEdge::Right, 714.0, 0.0, work, mon, 0.0, Some(ratio), 120.0, 80.0, 4096.0, 4096.0,
        );
        assert!((r_nosnap[2] - 1914.0).abs() < 1e-3, "shift bypass should remain 1914, got {:?}", r_nosnap);

        // 7. Free-aspect welcome window snaps both Right and Bottom independently
        let r_free = compute_snapped_resize_rect(
            start, ResizeSnapEdge::BottomRight, 715.0, 386.0, work, mon, 10.0, None, 420.0, 300.0, 4096.0, 4096.0,
        );
        assert!((r_free[2] - 1920.0).abs() < 1e-3 && (r_free[3] - 1040.0).abs() < 1e-3);
    }

    #[test]
    fn old_or_partial_config_migrates_losslessly_without_losing_user_settings() {
        let exe_dir = Path::new(".");
        // Simulate an older v1.0 config with renamed aliases, removed legacy sections,
        // missing newer fields, and one unrecognized future/legacy enum value!
        let legacy_toml = r#"
[thumbnails]
cache_dir = "D:\\OldCache"
enabled = true

[general]
ui_theme = "telegram_k"
zoom_step = 1.25
always_on_top = true
loop_folder = false
window_opacity = 85
removed_old_flag = "legacy_value"

[mouse]
left_click = "toggle_maximize"
side_up = "prev_image"
middle_click = "unknown_future_action_v9"

[keyboard]
Escape = "exit"
Space = "next_image"
F9 = "nonexistent_old_action"
"#;
        let cfg = ZeroConfig::parse_compatible(legacy_toml, exe_dir).expect("must migrate cleanly");
        assert_eq!(cfg.general.ui_theme, UiTheme::LightCard);
        assert!((cfg.general.zoom_step - 1.25).abs() < 1e-6);
        assert!(cfg.general.always_on_top);
        assert!(!cfg.general.loop_folder);
        assert_eq!(cfg.general.window_opacity, 85);
        // Newer missing fields receive modern defaults seamlessly
        assert!(cfg.general.keep_window_size_on_switch);
        assert_eq!(cfg.general.language, LanguagePref::Auto);
        // Valid mouse bindings preserved; obsolete alias mapped to None; unrecognized value falls back cleanly
        assert_eq!(cfg.mouse.left_click, Action::None);
        assert_eq!(cfg.mouse.side_up, Action::PrevImage);
        assert_eq!(cfg.mouse.middle_click, Action::Exit);
        // Valid keyboard bindings preserved; invalid one skipped without wiping valid bindings
        assert_eq!(cfg.keyboard.get("Space"), Some(&Action::NextImage));
        assert_eq!(cfg.keyboard.get("Escape"), Some(&Action::Exit));
        assert!(!cfg.keyboard.contains_key("F9"));
    }
}
