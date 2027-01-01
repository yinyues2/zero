use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1RenderTarget, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use zero_core::{
    dynamic_wallpaper_index, parse_hex_color, strings, Action, AutoHideMode, BackdropStyle,
    LanguagePref, SortOrder, ThemeTone, UiLang, UiTheme, ZeroConfig, ACCENT_PRESETS,
    CARD_BG_PRESETS, DYNAMIC_WALLPAPERS,
};

use crate::glass::{draw_glass_text, GlassQuad, Spring1D, TactileSpring};
use crate::input::format_vk_combo;
use crate::integration::{
    is_context_menu_enabled, is_default_app_registered, is_shell_thumbnails_enabled,
    pick_accent_color_dialog, refresh_shell_thumbnails, set_context_menu_enabled_for_lang,
    set_default_app_registered_for_lang, set_shell_thumb_opt_out, set_shell_thumbnails_enabled,
};
use crate::typography::create_text_format_for_lang;
use crate::updater::{open_url_in_browser, UpdateManager, UpdateState, GITHUB_REPO_URL};

pub const PREFS_PANEL_W: f32 = 860.0;
pub const PREFS_PANEL_H: f32 = 620.0;

#[derive(Debug, Clone)]
pub struct PropGroup {
    pub title: &'static str,
    pub rows: Vec<(&'static str, String)>,
}

#[derive(Debug, Clone)]
pub struct StructuredProps {
    pub has_image: bool,
    pub groups: Vec<PropGroup>,
    pub plain_text: String,
    pub file_path: Option<PathBuf>,
}

impl StructuredProps {
    pub fn empty(lang: UiLang) -> Self {
        Self {
            has_image: false,
            groups: Vec::new(),
            plain_text: strings(lang).prop_empty_short.to_string(),
            file_path: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefsTab {
    General = 0,
    BrowseImage = 1,
    InputHotkeys = 2,
    Associations = 3,
    PropertiesAbout = 4,
}

#[derive(Debug, Clone)]
pub enum PrefsOutcome {
    Stay,
    StartWindowDrag,
    LivePreview(ZeroConfig),
    ApplySaved(ZeroConfig),
    CloseAccepted(ZeroConfig),
    CloseCancelled,
    StartUpdateAndExit,
}

const TAB_COUNT: usize = 5;

const MOUSE_ACTION_CHOICES: &[Action] = &[
    Action::None,
    Action::ContextMenu,
    Action::ToggleFullscreen,
    Action::Exit,
    Action::CloseMedia,
    Action::ZoomIn,
    Action::ZoomOut,
    Action::ZoomActual100,
    Action::ZoomResetFit,
    Action::NextImage,
    Action::PrevImage,
    Action::RotateCw,
    Action::ToggleOsd,
    Action::TogglePlaylist,
    Action::ToggleAlwaysOnTop,
    Action::PlayPause,
    Action::PrintImage,
    Action::DeleteFile,
    Action::OpenPreferences,
];

const KEYBOARD_EDIT_ACTIONS: &[Action] = &[
    Action::Exit,
    Action::ToggleFullscreen,
    Action::NextImage,
    Action::PrevImage,
    Action::ZoomIn,
    Action::ZoomOut,
    Action::ZoomResetFit,
    Action::ZoomActual100,
    Action::RotateCw,
    Action::RotateCcw,
    Action::FlipHorizontal,
    Action::FlipVertical,
    Action::ToggleAlwaysOnTop,
    Action::ToggleOsd,
    Action::OpenPreferences,
    Action::TogglePlaylist,
    Action::OpenProperties,
    Action::OpenFile,
    Action::OpenFolder,
    Action::CopyImage,
    Action::CopyPath,
    Action::SetWallpaper,
    Action::PrintImage,
    Action::DeleteFile,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GlassSliderKind {
    Refraction,
    Dispersion,
    Frost,
    Tint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HitId {
    HeaderClose,
    Tab(usize),
    ToggleLangDropdown,
    SelectLanguage(LanguagePref),
    UiThemeSel(UiTheme),
    ThemeToneSel(ThemeTone),
    DynWallpaperPrev,
    DynWallpaperNext,
    CardBgPreset(u8),
    PickWallpaper,
    ResetWallpaper,
    AccentPreset(usize),
    PickCustomAccent,
    ResetAccent,
    GlassSlider(GlassSliderKind),
    ResetGlassOptics,
    AutoHide(AutoHideMode),
    ToggleResizeOnZoom,
    ToggleLockAspect,
    ToggleRememberWindow,
    ToggleAlwaysOnTop,
    Opacity(u8),
    Backdrop(BackdropStyle),
    Sort(SortOrder),
    ToggleKeepWinSizeOnSwitch,
    ToggleLoopFolder,
    TogglePrefetch,
    ToggleIcc,
    ToggleExifOrient,
    ZoomStep(u32),
    ToggleMouseDropdown(usize),
    SelectMouseAction(usize, Action),
    MouseDropdownBg,
    DismissMouseDropdown,
    ToggleSwapSide,
    CaptureKey(Action),
    HotkeyScrollbar,
    ResetHotkeys,
    ToggleCtxMenu,
    ToggleDefaultApp,
    ToggleShellThumbs,
    RefreshShellThumbs,
    OpenWinDefaultApps,
    CopyPropsText,
    RevealPropFile,
    OpenExeDir,
    OpenGithub,
    CheckUpdate,
    StartUpdate,
    OpenReleaseNotes,
    ImportConfig,
    ExportConfig,
    ResetAllDefaults,
    Ok,
    Cancel,
    Apply,
}

struct HitZone {
    rect: D2D_RECT_F,
    id: HitId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BtnStyle {
    Segment,
    Chip,
    Action,
    Primary,
    Dropdown { open: bool },
}

#[derive(Clone)]
struct PillDraw {
    rect: D2D_RECT_F,
    label: String,
    selected: bool,
    hovered: bool,
    hover_amt: f32,
    press_amt: f32,
    style: BtnStyle,
    seg_track: Option<usize>,
    is_muted_none: bool,
}

#[derive(Clone)]
struct SwatchDraw {
    cx: f32,
    cy: f32,
    radius: f32,
    rgb: [u8; 3],
    selected: bool,
    hovered: bool,
    hover_amt: f32,
}

#[derive(Clone)]
struct SwitchDraw {
    row: D2D_RECT_F,
    track: D2D_RECT_F,
    label: String,
    progress: f32,
    hovered: bool,
    press_amt: f32,
}

#[derive(Clone)]
struct SegTrackAnim {
    x: Spring1D,
    w: Spring1D,
    init: bool,
}

impl SegTrackAnim {
    fn new() -> Self {
        Self {
            x: Spring1D::new(0.0),
            w: Spring1D::new(0.0),
            init: false,
        }
    }
}

#[derive(Clone)]
struct LabelDraw {
    rect: D2D_RECT_F,
    text: String,
    muted: bool,
    ok: bool,
    title: bool,
    para: bool,
    ellipsis: bool,
    align_right: bool,
    outer_chrome: bool,
}

#[derive(Clone)]
struct SliderDraw {
    track: D2D_RECT_F,
    fill_frac: f32,
    label_rect: D2D_RECT_F,
    label: String,
    val_rect: D2D_RECT_F,
    val_text: String,
    hovered: bool,
    dragging: bool,
}

#[derive(Clone)]
struct CardDraw {
    rect: D2D_RECT_F,
    radius: f32,
    is_track: bool,
}

struct PrefsFonts {
    dpi_key: u32,
    lang: UiLang,
    fmt_header: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_body_bold: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_para: IDWriteTextFormat,
    fmt_ellipsis: IDWriteTextFormat,
    fmt_right: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_center_bold: IDWriteTextFormat,
    fmt_tab: IDWriteTextFormat,
    fmt_tab_bold: IDWriteTextFormat,
}

impl PrefsFonts {
    fn dpi_key_for(s: f32) -> u32 {
        (s.clamp(1.0, 2.5) * 100.0).round() as u32
    }

    fn create(dw: &IDWriteFactory, s: f32, lang: UiLang) -> Option<Self> {
        let mk = |sz: f32, weight, center: bool, near_v: bool, ellipsis: bool| unsafe {
            create_text_format_for_lang(
                dw,
                lang,
                sz * s,
                weight,
                if center {
                    DWRITE_TEXT_ALIGNMENT_CENTER
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                },
                if near_v {
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR
                } else {
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER
                },
                ellipsis,
            )
        };
        Some(Self {
            dpi_key: Self::dpi_key_for(s),
            lang,
            fmt_header: mk(14.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false, true)?,
            fmt_title: mk(13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false, true)?,
            fmt_body: mk(12.2, DWRITE_FONT_WEIGHT_NORMAL, false, false, false)?,
            fmt_body_bold: mk(11.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false, true)?,
            fmt_small: mk(11.2, DWRITE_FONT_WEIGHT_NORMAL, false, false, false)?,
            fmt_para: mk(11.4, DWRITE_FONT_WEIGHT_NORMAL, false, true, false)?,
            fmt_ellipsis: mk(11.6, DWRITE_FONT_WEIGHT_NORMAL, false, false, true)?,
            fmt_right: unsafe {
                create_text_format_for_lang(
                    dw,
                    lang,
                    11.6 * s,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    true,
                )?
            },
            fmt_center: mk(11.3, DWRITE_FONT_WEIGHT_NORMAL, true, false, true)?,
            fmt_center_bold: mk(11.3, DWRITE_FONT_WEIGHT_SEMI_BOLD, true, false, true)?,
            fmt_tab: mk(12.8, DWRITE_FONT_WEIGHT_NORMAL, true, false, true)?,
            fmt_tab_bold: mk(12.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, true, false, true)?,
        })
    }
}

#[derive(Clone)]
struct DropdownItemDraw {
    rect: D2D_RECT_F,
    label: String,
    selected: bool,
    hovered: bool,
    is_muted_none: bool,
}

#[derive(Clone)]
struct DropdownDraw {
    menu_rect: D2D_RECT_F,
    items: Vec<DropdownItemDraw>,
}

struct PreparedLayout {
    ox: f32,
    oy: f32,
    pw: f32,
    s: f32,
    tab_bar: D2D_RECT_F,
    active_tab_r: D2D_RECT_F,
    sheet_r: D2D_RECT_F,
    close_r_draw: D2D_RECT_F,
    close_hov: bool,
    close_h: f32,
    hovered_tab: Option<usize>,
    foot_y: f32,
    cards: Vec<CardDraw>,
    pills: Vec<PillDraw>,
    swatches: Vec<SwatchDraw>,
    switches: Vec<SwitchDraw>,
    labels: Vec<LabelDraw>,
    seg_sliders: Vec<(D2D_RECT_F, f32)>,
    glass_sliders: Vec<SliderDraw>,
    hotkey_rows: Vec<(D2D_RECT_F, String, String, bool, bool, bool)>,
    hotkey_sb_draw: Option<(D2D_RECT_F, D2D_RECT_F, bool)>,
    prop_dividers: Vec<(f32, f32, f32)>,
    dropdown: Option<DropdownDraw>,
}

/// Unified in-window Preferences & Properties controller (no separate popup HWND).
pub struct EmbeddedPrefs {
    hwnd: HWND,
    exe_dir: PathBuf,
    exe_path: PathBuf,
    dpi_scale: f32,
    vp_w: f32,
    vp_h: f32,
    anchor_rect: Option<[f32; 4]>,
    ox: f32,
    oy: f32,
    pw: f32,
    ph: f32,
    pub tab: PrefsTab,
    tab_enter: Spring1D,
    tab_slide_dir: f32,
    dragging_tab_bar: bool,
    dragging_hotkey_sb: bool,
    dragging_glass_slider: Option<(GlassSliderKind, D2D_RECT_F)>,
    live_preview_dirty: bool,
    hotkey_sb_rect: D2D_RECT_F,
    hotkey_max_scroll: i32,
    lens_x: f32,
    lens_w: f32,
    lens_vx: f32,
    lens_vw: f32,
    lens_tx: f32,
    lens_tw: f32,
    lens_init: bool,
    lens_pulse: f32,
    lens_pulse_v: f32,
    lens_pulse_t: f32,
    switch_springs: Vec<(HitId, Spring1D)>,
    seg_tracks: Vec<SegTrackAnim>,
    hit_springs: Vec<(HitId, TactileSpring)>,
    hover_hit: Option<HitId>,
    pressed_hit: Option<HitId>,
    pub draft: ZeroConfig,
    ctx_menu_on: bool,
    default_app_on: bool,
    shell_thumbs_on: bool,
    capturing_action: Option<Action>,
    open_mouse_dropdown: Option<usize>,
    open_lang_dropdown: bool,
    hotkey_scroll: i32,
    hotkey_scroll_spring: Spring1D,
    status_note: String,
    props: StructuredProps,
    updater: UpdateManager,
    hover_pt: (f32, f32),
    hits: Vec<HitZone>,
    prepared: Option<PreparedLayout>,
    fonts: Option<PrefsFonts>,
}

fn scale_rect(r: D2D_RECT_F, sx: f32, sy: f32) -> D2D_RECT_F {
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    let hw = (r.right - r.left) * 0.5 * sx;
    let hh = (r.bottom - r.top) * 0.5 * sy;
    D2D_RECT_F {
        left: cx - hw,
        top: cy - hh,
        right: cx + hw,
        bottom: cy + hh,
    }
}

fn shift_rect(r: D2D_RECT_F, dx: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left + dx,
        top: r.top,
        right: r.right + dx,
        bottom: r.bottom,
    }
}

fn c(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn cf(rgb: [f32; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb[0],
        g: rgb[1],
        b: rgb[2],
        a,
    }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

fn pt_in(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn tab_bar_metrics(ox: f32, oy: f32, pw: f32, s: f32) -> (D2D_RECT_F, f32) {
    let margin = 20.0 * s;
    let bar = rect(
        ox + margin,
        oy + 46.0 * s,
        (ox + pw - margin).max(ox + margin + 120.0),
        oy + 90.0 * s,
    );
    let inner_w = (bar.right - bar.left - 10.0 * s).max(60.0);
    let slot_w = inner_w / TAB_COUNT as f32;
    (bar, slot_w)
}

fn tab_slot_rect(ox: f32, oy: f32, pw: f32, s: f32, idx: usize) -> D2D_RECT_F {
    let (bar, slot_w) = tab_bar_metrics(ox, oy, pw, s);
    let x0 = bar.left + 5.0 * s + idx as f32 * slot_w;
    rect(
        x0 + 1.0 * s,
        bar.top + 4.5 * s,
        x0 + slot_w - 1.0 * s,
        bar.bottom - 4.5 * s,
    )
}

fn step_spring(val: f32, vel: f32, target: f32, stiffness: f32, damping: f32, dt: f32) -> (f32, f32) {
    let mut nv = vel + (target - val) * stiffness * dt;
    nv *= (-damping * dt).exp();
    let nval = (val + nv * dt).clamp(0.0, 1.12);
    if (target - nval).abs() < 0.0025 && nv.abs() < 0.015 {
        (target, 0.0)
    } else {
        (nval, nv)
    }
}

impl EmbeddedPrefs {
    pub fn new(
        hwnd: HWND,
        exe_dir: &Path,
        current_cfg: &ZeroConfig,
        initial_tab: PrefsTab,
        props: StructuredProps,
        dpi_scale: f32,
        vp_w: f32,
        vp_h: f32,
    ) -> Self {
        let exe_path = std::env::current_exe().unwrap_or_else(|_| exe_dir.join("Zero.exe"));
        let s = dpi_scale.clamp(1.0, 2.5);
        let pw = (PREFS_PANEL_W * s).min(vp_w.max(320.0));
        let ph = (PREFS_PANEL_H * s).min(vp_h.max(300.0));
        let ox = ((vp_w - pw) * 0.5).max(0.0);
        let oy = ((vp_h - ph) * 0.5).max(0.0);
        let tr0 = tab_slot_rect(ox, oy, pw, s, initial_tab as usize);

        let mut st = Self {
            hwnd,
            exe_dir: exe_dir.to_path_buf(),
            exe_path,
            dpi_scale: s,
            vp_w,
            vp_h,
            anchor_rect: None,
            ox,
            oy,
            pw,
            ph,
            tab: initial_tab,
            tab_enter: Spring1D::new(1.0),
            tab_slide_dir: 1.0,
            dragging_tab_bar: false,
            dragging_hotkey_sb: false,
            dragging_glass_slider: None,
            live_preview_dirty: false,
            hotkey_sb_rect: D2D_RECT_F::default(),
            hotkey_max_scroll: 0,
            lens_x: tr0.left,
            lens_w: tr0.right - tr0.left,
            lens_vx: 0.0,
            lens_vw: 0.0,
            lens_tx: tr0.left,
            lens_tw: tr0.right - tr0.left,
            lens_init: true,
            lens_pulse: 0.0,
            lens_pulse_v: 0.0,
            lens_pulse_t: 0.0,
            switch_springs: Vec::new(),
            seg_tracks: (0..12).map(|_| SegTrackAnim::new()).collect(),
            hit_springs: Vec::new(),
            hover_hit: None,
            pressed_hit: None,
            draft: current_cfg.clone(),
            ctx_menu_on: false,
            default_app_on: false,
            shell_thumbs_on: false,
            capturing_action: None,
            open_mouse_dropdown: None,
            open_lang_dropdown: false,
            hotkey_scroll: 0,
            hotkey_scroll_spring: Spring1D::new(0.0),
            status_note: String::new(),
            props,
            updater: UpdateManager::new(hwnd, crate::window::WM_APP_ASYNC_READY),
            hover_pt: (-1.0, -1.0),
            hits: Vec::new(),
            prepared: None,
            fonts: None,
        };
        st.refresh_system_states();
        st
    }

    pub fn set_tab_and_props(&mut self, tab: PrefsTab, props: StructuredProps) {
        self.props = props;
        self.switch_tab(tab as usize);
    }

    pub fn set_props(&mut self, props: StructuredProps) {
        self.props = props;
    }

    pub fn take_update_exit_ready(&self) -> bool {
        self.updater.take_ready_to_exit()
    }

    fn lang(&self) -> UiLang {
        self.draft.general.effective_language()
    }

    pub fn panel_rect(&self) -> D2D_RECT_F {
        rect(self.ox, self.oy, self.ox + self.pw, self.oy + self.ph)
    }

    pub fn is_capturing_pointer(&self) -> bool {
        self.dragging_tab_bar
            || self.dragging_hotkey_sb
            || self.dragging_glass_slider.is_some()
            || self.pressed_hit.is_some()
    }

    pub fn take_live_preview(&mut self) -> Option<ZeroConfig> {
        if self.live_preview_dirty {
            self.live_preview_dirty = false;
            Some(self.draft.clone())
        } else {
            None
        }
    }

    fn update_glass_slider_from_x(&mut self, kind: GlassSliderKind, track: D2D_RECT_F, x: f32) -> bool {
        let frac = ((x - track.left) / (track.right - track.left).max(1.0)).clamp(0.0, 1.0);
        let pct = (frac * 100.0).round() as u8;
        let slot = match kind {
            GlassSliderKind::Refraction => &mut self.draft.general.glass_refraction,
            GlassSliderKind::Dispersion => &mut self.draft.general.glass_dispersion,
            GlassSliderKind::Frost => &mut self.draft.general.glass_frost,
            GlassSliderKind::Tint => &mut self.draft.general.glass_tint,
        };
        if *slot != pct {
            *slot = pct;
            self.live_preview_dirty = true;
            true
        } else {
            false
        }
    }

    pub fn set_anchor_rect(&mut self, anchor: Option<[f32; 4]>) {
        self.anchor_rect = anchor;
        self.recompute_panel_origin();
    }

    fn recompute_panel_origin(&mut self) {
        let s = self.dpi_scale;
        self.pw = (PREFS_PANEL_W * s).min(self.vp_w.max(320.0));
        self.ph = (PREFS_PANEL_H * s).min(self.vp_h.max(300.0));
        if let Some([al, at, ar, ab]) = self.anchor_rect {
            let acx = (al + ar) * 0.5;
            let acy = (at + ab) * 0.5;
            let pad = (8.0 * s).min(((self.vp_w - self.pw) * 0.5).max(0.0));
            let pad_y = (8.0 * s).min(((self.vp_h - self.ph) * 0.5).max(0.0));
            self.ox = (acx - self.pw * 0.5).clamp(pad, (self.vp_w - self.pw - pad).max(pad));
            self.oy = (acy - self.ph * 0.5).clamp(pad_y, (self.vp_h - self.ph - pad_y).max(pad_y));
        } else {
            self.ox = ((self.vp_w - self.pw) * 0.5).max(0.0);
            self.oy = ((self.vp_h - self.ph) * 0.5).max(0.0);
        }
        let tr = tab_slot_rect(self.ox, self.oy, self.pw, s, self.tab as usize);
        self.lens_x = tr.left;
        self.lens_w = tr.right - tr.left;
        self.lens_tx = tr.left;
        self.lens_tw = tr.right - tr.left;
        self.lens_init = true;
        for trk in &mut self.seg_tracks {
            trk.init = false;
        }
    }

    pub fn on_viewport_resized(&mut self, vp_w: f32, vp_h: f32, dpi_scale: f32) {
        let s = dpi_scale.clamp(1.0, 2.5);
        self.dpi_scale = s;
        self.vp_w = vp_w.max(1.0);
        self.vp_h = vp_h.max(1.0);
        self.recompute_panel_origin();
    }

    pub fn is_animating(&self) -> bool {
        let lens_moving = (self.lens_tx - self.lens_x).abs() > 0.25
            || self.lens_vx.abs() > 0.8
            || (self.lens_tw - self.lens_w).abs() > 0.25
            || self.lens_vw.abs() > 0.8
            || self.lens_pulse > 0.002
            || self.lens_pulse_t > 0.0
            || self.lens_pulse_v.abs() > 0.015;
        self.dragging_tab_bar
            || lens_moving
            || self.tab_enter.is_active()
            || self.hotkey_scroll_spring.is_active()
            || self.switch_springs.iter().any(|(_, sp)| sp.is_active())
            || self
                .seg_tracks
                .iter()
                .any(|t| t.init && (t.x.is_active() || t.w.is_active()))
            || self
                .hit_springs
                .iter()
                .any(|(_, sp)| sp.hover.is_active() || sp.press.is_active())
    }

    pub fn step_animations(&mut self, dt: f32) {
        let dt = dt.clamp(0.001, 0.034);
        let k = if self.dragging_tab_bar { 640.0f32 } else { 380.0f32 };
        let d = if self.dragging_tab_bar { 36.0f32 } else { 28.0f32 };
        self.lens_vx += ((self.lens_tx - self.lens_x) * k - self.lens_vx * d) * dt;
        self.lens_vw += ((self.lens_tw - self.lens_w) * k - self.lens_vw * d) * dt;
        self.lens_x += self.lens_vx * dt;
        self.lens_w += self.lens_vw * dt;

        let pos_settled = !self.dragging_tab_bar
            && (self.lens_tx - self.lens_x).abs() < 0.25
            && self.lens_vx.abs() < 0.8
            && (self.lens_tw - self.lens_w).abs() < 0.25
            && self.lens_vw.abs() < 0.8;
        if pos_settled {
            self.lens_x = self.lens_tx;
            self.lens_w = self.lens_tw;
            self.lens_vx = 0.0;
            self.lens_vw = 0.0;
            self.lens_pulse_t = 0.0;
        }

        if self.lens_pulse > 0.002 || self.lens_pulse_t > 0.0 || self.lens_pulse_v.abs() > 0.015 {
            let (stiff, damp) = if self.lens_pulse_t > 0.0 { (480.0, 26.0) } else { (320.0, 24.0) };
            let (pv, pvel) = step_spring(self.lens_pulse, self.lens_pulse_v, self.lens_pulse_t, stiff, damp, dt);
            self.lens_pulse = pv;
            self.lens_pulse_v = pvel;
            if self.lens_pulse_t > 0.0 && self.lens_pulse > 0.72 && pos_settled {
                self.lens_pulse_t = 0.0;
            }
        }

        self.tab_enter.step(420.0, 30.0, dt, 0.0, 1.0);
        self.hotkey_scroll_spring
            .step(380.0, 32.0, dt, 0.0, KEYBOARD_EDIT_ACTIONS.len() as f32);
        for (_, sp) in &mut self.switch_springs {
            sp.step(500.0, 27.0, dt, -0.05, 1.05);
        }
        for trk in &mut self.seg_tracks {
            if trk.init {
                trk.x.step(480.0, 29.0, dt, -500.0, 5000.0);
                trk.w.step(480.0, 29.0, dt, 10.0, 2000.0);
            }
        }
        for (_, sp) in &mut self.hit_springs {
            sp.step(dt);
        }
        self.hit_springs.retain(|(_, sp)| !sp.is_idle_zero());
    }

    fn refresh_system_states(&mut self) {
        self.ctx_menu_on = is_context_menu_enabled();
        self.default_app_on = is_default_app_registered();
        self.shell_thumbs_on = is_shell_thumbnails_enabled();
    }

    fn apply_config_to_disk(&mut self) {
        let lang = self.lang();
        let loc = strings(lang);
        if let Err(e) = self.draft.save(&self.exe_dir) {
            self.status_note = format!("{}{e}", loc.st_save_failed);
            return;
        }
        // Keep Explorer context menu verb in sync with the chosen UI language if enabled
        if is_context_menu_enabled() {
            let _ = set_context_menu_enabled_for_lang(true, &self.exe_path, lang);
        } else if is_default_app_registered() {
            let _ = set_default_app_registered_for_lang(true, &self.exe_path, lang);
        }
        self.refresh_system_states();
        self.status_note = loc.st_saved.to_string();
    }

    fn mouse_slot_mut(&mut self, slot: usize) -> (&'static str, &mut Action) {
        let names = strings(self.lang()).mouse_slots;
        match slot {
            0 => (names[0], &mut self.draft.mouse.left_click),
            1 => (names[1], &mut self.draft.mouse.left_double_click),
            2 => (names[2], &mut self.draft.mouse.right_click),
            3 => (names[3], &mut self.draft.mouse.middle_click),
            4 => (names[4], &mut self.draft.mouse.wheel_up),
            5 => (names[5], &mut self.draft.mouse.wheel_down),
            6 => (names[6], &mut self.draft.mouse.side_up),
            _ => (names[7], &mut self.draft.mouse.side_down),
        }
    }

    fn switch_tab(&mut self, i: usize) {
        self.open_mouse_dropdown = None;
        self.open_lang_dropdown = false;
        let old_idx = self.tab as usize;
        let new_tab = match i {
            0 => PrefsTab::General,
            1 => PrefsTab::BrowseImage,
            2 => PrefsTab::InputHotkeys,
            3 => PrefsTab::Associations,
            _ => PrefsTab::PropertiesAbout,
        };
        let changed = new_tab != self.tab;
        self.tab = new_tab;
        let tr = tab_slot_rect(self.ox, self.oy, self.pw, self.dpi_scale, self.tab as usize);
        self.lens_tx = tr.left;
        self.lens_tw = tr.right - tr.left;
        if !self.lens_init {
            self.lens_x = self.lens_tx;
            self.lens_w = self.lens_tw;
            self.lens_init = true;
        }
        if changed {
            self.lens_pulse_t = 1.0;
            self.tab_slide_dir = if (new_tab as usize) >= old_idx { 1.0 } else { -1.0 };
            self.tab_enter.val = 0.0;
            self.tab_enter.vel = 0.0;
            self.tab_enter.target = 1.0;
            for trk in &mut self.seg_tracks {
                trk.init = false;
            }
        }
        if self.tab == PrefsTab::Associations {
            self.refresh_system_states();
        }
    }

    fn sync_tactile_targets(&mut self) {
        for cand in [self.hover_hit.clone(), self.pressed_hit.clone()].into_iter().flatten() {
            if !self.hit_springs.iter().any(|(k, _)| *k == cand) {
                self.hit_springs.push((cand, TactileSpring::new()));
            }
        }
        for (k, sp) in &mut self.hit_springs {
            sp.hover.target = if self.hover_hit.as_ref() == Some(&*k) { 1.0 } else { 0.0 };
            sp.press.target = if self.pressed_hit.as_ref() == Some(&*k) { 1.0 } else { 0.0 };
        }
    }

    fn tactile_for(&self, id: &HitId) -> (f32, f32) {
        for (k, sp) in &self.hit_springs {
            if k == id {
                return (sp.hover.val, sp.press.val);
            }
        }
        (
            if self.hover_hit.as_ref() == Some(id) { 1.0 } else { 0.0 },
            if self.pressed_hit.as_ref() == Some(id) { 1.0 } else { 0.0 },
        )
    }

    fn switch_progress(&mut self, id: &HitId, checked: bool) -> f32 {
        let target = if checked { 1.0 } else { 0.0 };
        if let Some((_, sp)) = self.switch_springs.iter_mut().find(|(k, _)| k == id) {
            sp.target = target;
            return sp.val;
        }
        self.switch_springs.push((id.clone(), Spring1D::new(target)));
        target
    }

    fn sync_seg_track(&mut self, track_idx: usize, r: D2D_RECT_F) {
        if let Some(trk) = self.seg_tracks.get_mut(track_idx) {
            let w = r.right - r.left;
            if !trk.init {
                trk.x.snap(r.left);
                trk.w.snap(w);
                trk.init = true;
            } else {
                trk.x.target = r.left;
                trk.w.target = w;
            }
        }
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) -> bool {
        self.hover_pt = (x, y);
        if let Some((kind, track)) = self.dragging_glass_slider {
            return self.update_glass_slider_from_x(kind, track, x);
        }
        if self.dragging_hotkey_sb {
            let tr_h = (self.hotkey_sb_rect.bottom - self.hotkey_sb_rect.top).max(1.0);
            let t = ((y - self.hotkey_sb_rect.top) / tr_h).clamp(0.0, 1.0);
            let target = t * self.hotkey_max_scroll.max(0) as f32;
            self.hotkey_scroll_spring.snap(target);
            self.hotkey_scroll = target.round() as i32;
            return true;
        }
        if self.dragging_tab_bar {
            let (bar, slot_w) = tab_bar_metrics(self.ox, self.oy, self.pw, self.dpi_scale);
            let min_x = bar.left + 6.0 * self.dpi_scale;
            let max_x = (bar.right - 6.0 * self.dpi_scale - self.lens_w).max(min_x);
            self.lens_tx = (x - self.lens_w * 0.5).clamp(min_x, max_x);
            self.lens_pulse_t = 0.90;
            let idx = (((x - (bar.left + 5.0 * self.dpi_scale)) / slot_w).floor() as isize)
                .clamp(0, TAB_COUNT as isize - 1) as usize;
            if idx != self.tab as usize {
                self.switch_tab(idx);
                self.lens_tx = (x - self.lens_w * 0.5).clamp(min_x, max_x);
                self.lens_pulse_t = 0.90;
            }
            return true;
        }
        let new_hov = self.hits.iter().find(|h| pt_in(&h.rect, x, y)).map(|h| h.id.clone());
        if new_hov != self.hover_hit {
            self.hover_hit = new_hov;
            self.sync_tactile_targets();
            return true;
        }
        false
    }

    pub fn on_mouse_leave(&mut self) {
        self.hover_pt = (-1.0, -1.0);
        self.hover_hit = None;
        self.sync_tactile_targets();
    }

    pub fn on_lbutton_down(&mut self, x: f32, y: f32, has_image: bool) -> PrefsOutcome {
        let panel_r = self.panel_rect();
        if (self.open_mouse_dropdown.is_some() || self.open_lang_dropdown) && !pt_in(&panel_r, x, y) {
            self.open_mouse_dropdown = None;
            self.open_lang_dropdown = false;
            return PrefsOutcome::Stay;
        }
        // Clicking outside the centered 860x620 settings panel over an opened image dismisses Settings cleanly!
        if has_image && !pt_in(&panel_r, x, y) {
            return PrefsOutcome::CloseCancelled;
        }
        let hit_opt = self
            .hits
            .iter()
            .find(|h| pt_in(&h.rect, x, y))
            .map(|h| (h.id.clone(), h.rect));
        if let Some((HitId::ToggleLangDropdown, _)) = hit_opt {
            self.capturing_action = None;
            self.open_mouse_dropdown = None;
            self.open_lang_dropdown = !self.open_lang_dropdown;
            return PrefsOutcome::Stay;
        }
        if let Some((HitId::ToggleMouseDropdown(slot), _)) = hit_opt {
            self.capturing_action = None;
            self.open_lang_dropdown = false;
            self.open_mouse_dropdown = if self.open_mouse_dropdown == Some(slot) {
                None
            } else {
                Some(slot)
            };
            return PrefsOutcome::Stay;
        }
        if let Some((HitId::DismissMouseDropdown, _)) = hit_opt {
            self.open_mouse_dropdown = None;
            self.open_lang_dropdown = false;
            return PrefsOutcome::Stay;
        }
        if let Some((HitId::MouseDropdownBg, _)) = hit_opt {
            return PrefsOutcome::Stay;
        }
        if let Some((HitId::GlassSlider(kind), tr)) = hit_opt {
            self.dragging_glass_slider = Some((kind, tr));
            let _ = self.update_glass_slider_from_x(kind, tr, x);
            self.live_preview_dirty = false;
            return PrefsOutcome::LivePreview(self.draft.clone());
        }
        let hit_opt = hit_opt.map(|(id, _)| id);
        if let Some(HitId::Tab(idx)) = hit_opt {
            self.dragging_tab_bar = true;
            self.lens_pulse_t = 0.85;
            if idx != self.tab as usize {
                self.switch_tab(idx);
            }
            return PrefsOutcome::Stay;
        }
        if matches!(hit_opt, Some(HitId::HotkeyScrollbar)) {
            self.dragging_hotkey_sb = true;
            let tr_h = (self.hotkey_sb_rect.bottom - self.hotkey_sb_rect.top).max(1.0);
            let t = ((y - self.hotkey_sb_rect.top) / tr_h).clamp(0.0, 1.0);
            let target = t * self.hotkey_max_scroll.max(0) as f32;
            self.hotkey_scroll_spring.snap(target);
            self.hotkey_scroll = target.round() as i32;
            return PrefsOutcome::Stay;
        }
        if let Some(hit) = hit_opt {
            self.pressed_hit = Some(hit);
            self.sync_tactile_targets();
            return PrefsOutcome::Stay;
        }
        // Empty header / background area inside panel drags the main Zero window smoothly!
        PrefsOutcome::StartWindowDrag
    }

    pub fn on_lbutton_up(&mut self, x: f32, y: f32) -> PrefsOutcome {
        if self.dragging_glass_slider.take().is_some() {
            return PrefsOutcome::LivePreview(self.draft.clone());
        }
        if self.dragging_hotkey_sb {
            self.dragging_hotkey_sb = false;
            return PrefsOutcome::Stay;
        }
        if self.dragging_tab_bar {
            self.dragging_tab_bar = false;
            let tr = tab_slot_rect(self.ox, self.oy, self.pw, self.dpi_scale, self.tab as usize);
            self.lens_tx = tr.left;
            self.lens_tw = tr.right - tr.left;
            self.lens_pulse_t = 0.0;
            return PrefsOutcome::Stay;
        }
        if let Some(pressed) = self.pressed_hit.take() {
            self.sync_tactile_targets();
            if let Some(hit) = self.hits.iter().find(|h| pt_in(&h.rect, x, y)).map(|h| h.id.clone()) {
                if hit == pressed {
                    return self.handle_click(hit);
                }
            }
        }
        PrefsOutcome::Stay
    }

    pub fn on_rbutton_up(&mut self, x: f32, y: f32) -> bool {
        if let Some(hit) = self.hits.iter().find(|h| pt_in(&h.rect, x, y)).map(|h| h.id.clone()) {
            self.capturing_action = None;
            let lang = self.lang();
            let loc = strings(lang);
            match hit {
                HitId::CaptureKey(act) => {
                    self.draft.clear_key_for_action(act);
                    self.status_note = format!("{}{}", loc.st_key_disabled, act.display(lang));
                    return true;
                }
                HitId::ToggleMouseDropdown(slot) => {
                    self.open_mouse_dropdown = None;
                    let (lbl, target) = self.mouse_slot_mut(slot);
                    *target = Action::None;
                    self.status_note = format!("{}{lbl}", loc.st_mouse_cleared);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    pub fn on_mouse_wheel(&mut self, _x: f32, _y: f32, delta: i16) -> bool {
        if self.open_mouse_dropdown.is_some() || self.open_lang_dropdown {
            return true;
        }
        if self.tab == PrefsTab::InputHotkeys {
            let step = -(delta as f32 / 120.0) * 2.5;
            self.hotkey_scroll_spring.target =
                (self.hotkey_scroll_spring.target + step).clamp(0.0, self.hotkey_max_scroll.max(0) as f32);
            self.hotkey_scroll = self.hotkey_scroll_spring.target.round() as i32;
            return true;
        }
        false
    }

    pub fn on_key_down(&mut self, vk: u16) -> PrefsOutcome {
        let lang = self.lang();
        let loc = strings(lang);
        if let Some(act) = self.capturing_action {
            if vk == VK_ESCAPE.0 {
                self.capturing_action = None;
                self.status_note = loc.st_key_cancelled.into();
            } else if let Some(combo) = format_vk_combo(vk) {
                self.draft.set_key_for_action(act, combo.clone());
                self.capturing_action = None;
                self.status_note = format!("{}{} -> {combo}", loc.st_key_bound, act.display(lang));
            }
            return PrefsOutcome::Stay;
        }
        if vk == VK_ESCAPE.0 {
            if self.open_mouse_dropdown.take().is_some() || self.open_lang_dropdown {
                self.open_lang_dropdown = false;
                return PrefsOutcome::Stay;
            }
            return PrefsOutcome::CloseCancelled;
        }
        PrefsOutcome::Stay
    }

    fn handle_click(&mut self, id: HitId) -> PrefsOutcome {
        self.capturing_action = None;
        let mut live_preview = false;
        let lang = self.lang();
        let loc = strings(lang);
        match id {
            HitId::HeaderClose | HitId::Cancel => return PrefsOutcome::CloseCancelled,
            HitId::Tab(i) => self.switch_tab(i),
            HitId::ToggleLangDropdown => {}
            HitId::SelectLanguage(pref) => {
                self.draft.general.language = pref;
                self.open_lang_dropdown = false;
                let new_lang = self.draft.general.effective_language();
                let new_loc = strings(new_lang);
                self.status_note = format!("{}{}", new_loc.st_lang_changed, pref.selector_label(new_lang));
                live_preview = true;
            }
            HitId::UiThemeSel(theme) => {
                self.draft.general.ui_theme = theme;
                live_preview = true;
                self.status_note = match theme {
                    UiTheme::LightCard => loc.st_theme_light.into(),
                    UiTheme::LiquidGlass => loc.st_theme_glass.into(),
                };
            }
            HitId::ThemeToneSel(tone) => {
                self.draft.general.theme_tone = tone;
                live_preview = true;
                self.status_note = match tone {
                    ThemeTone::Auto => loc.st_tone_auto.into(),
                    ThemeTone::Light => loc.st_tone_light.into(),
                    ThemeTone::Dark => loc.st_tone_dark.into(),
                };
            }
            HitId::DynWallpaperPrev | HitId::DynWallpaperNext => {
                let n = DYNAMIC_WALLPAPERS.len();
                let cur = dynamic_wallpaper_index(&self.draft.general.dynamic_wallpaper);
                let next = if matches!(id, HitId::DynWallpaperNext) {
                    (cur + 1) % n
                } else {
                    (cur + n - 1) % n
                };
                self.draft.general.dynamic_wallpaper = DYNAMIC_WALLPAPERS[next].0.to_string();
                self.draft.general.wallpaper_path.clear();
                live_preview = true;
                self.status_note = format!(
                    "{}{} ({}/{})",
                    loc.st_dyn_wp,
                    loc.dyn_wp_names[next],
                    next + 1,
                    n
                );
            }
            HitId::CardBgPreset(idx) => {
                let idx = (idx as usize).min(CARD_BG_PRESETS.len() - 1);
                self.draft.general.card_bg_preset = idx as u8;
                self.draft.general.wallpaper_path.clear();
                live_preview = true;
                self.status_note = format!("{}{}", loc.st_card_bg, loc.card_bg_names[idx]);
            }
            HitId::PickWallpaper => {
                if let Some(picked) = crate::window::open_image_file_dialog(self.hwnd, lang) {
                    self.draft.general.wallpaper_path = picked.to_string_lossy().to_string();
                    live_preview = true;
                    let name = picked
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(loc.lbl_custom_wallpaper);
                    self.status_note = format!("{}{name}", loc.st_wp_picked);
                }
            }
            HitId::ResetWallpaper => {
                self.draft.general.wallpaper_path.clear();
                self.draft.general.card_bg_preset = 0;
                self.draft.general.dynamic_wallpaper = DYNAMIC_WALLPAPERS[0].0.to_string();
                live_preview = true;
                self.status_note = loc.st_wp_reset.into();
            }
            HitId::AccentPreset(idx) => {
                if let Some(&(_, hex)) = ACCENT_PRESETS.get(idx) {
                    self.draft.general.accent_hex = hex.to_string();
                    live_preview = true;
                    let name = loc.accent_names.get(idx).copied().unwrap_or(hex);
                    self.status_note = format!("{}{name} ({hex})", loc.st_accent_set);
                }
            }
            HitId::PickCustomAccent => {
                let cur = if self.draft.general.accent_hex.trim().is_empty() {
                    if self.draft.general.ui_theme == UiTheme::LiquidGlass {
                        "#0A84FF"
                    } else {
                        "#EB457D"
                    }
                } else {
                    self.draft.general.accent_hex.as_str()
                };
                if let Some(hex) = crate::window::with_hwnd_topmost_suspended(self.hwnd, || {
                    pick_accent_color_dialog(self.hwnd, cur)
                }) {
                    self.draft.general.accent_hex = hex.clone();
                    live_preview = true;
                    self.status_note = format!("{}{hex}", loc.st_accent_custom);
                }
            }
            HitId::ResetAccent => {
                self.draft.general.accent_hex.clear();
                live_preview = true;
                self.status_note = loc.st_accent_reset.into();
            }
            HitId::GlassSlider(_) => {}
            HitId::ResetGlassOptics => {
                let def = zero_core::GlassOptics::default();
                self.draft.general.glass_refraction = def.refraction_pct;
                self.draft.general.glass_dispersion = def.dispersion_pct;
                self.draft.general.glass_frost = def.frost_pct;
                self.draft.general.glass_tint = def.tint_pct;
                live_preview = true;
                self.status_note = loc.st_optics_reset.into();
            }
            HitId::AutoHide(m) => {
                self.draft.general.auto_hide_osc = m;
                live_preview = true;
            }
            HitId::ToggleResizeOnZoom => {
                self.draft.general.resize_window_on_zoom = !self.draft.general.resize_window_on_zoom;
            }
            HitId::ToggleLockAspect => {
                self.draft.general.lock_aspect_on_resize = !self.draft.general.lock_aspect_on_resize;
            }
            HitId::ToggleRememberWindow => {
                self.draft.general.remember_window = !self.draft.general.remember_window;
                if !self.draft.general.remember_window {
                    self.draft.general.clear_window_memory();
                    self.status_note = loc.st_mem_off.into();
                } else {
                    self.status_note = loc.st_mem_on.into();
                }
            }
            HitId::ToggleAlwaysOnTop => {
                self.draft.general.always_on_top = !self.draft.general.always_on_top;
                live_preview = true;
            }
            HitId::Opacity(v) => {
                self.draft.general.window_opacity = v;
                live_preview = true;
            }
            HitId::Backdrop(b) => {
                self.draft.general.backdrop_style = b;
                live_preview = true;
            }
            HitId::Sort(s) => self.draft.general.sort_order = s,
            HitId::ToggleKeepWinSizeOnSwitch => {
                self.draft.general.keep_window_size_on_switch =
                    !self.draft.general.keep_window_size_on_switch;
                live_preview = true;
            }
            HitId::ToggleLoopFolder => self.draft.general.loop_folder = !self.draft.general.loop_folder,
            HitId::TogglePrefetch => {
                self.draft.general.prefetch_neighbors = !self.draft.general.prefetch_neighbors;
            }
            HitId::ToggleIcc => self.draft.general.enable_icc = !self.draft.general.enable_icc,
            HitId::ToggleExifOrient => {
                self.draft.general.enable_exif_orient = !self.draft.general.enable_exif_orient;
            }
            HitId::ZoomStep(pct) => self.draft.general.zoom_step = pct as f64 / 100.0,
            HitId::ToggleMouseDropdown(_) | HitId::MouseDropdownBg | HitId::DismissMouseDropdown => {}
            HitId::SelectMouseAction(slot, act) => {
                let (lbl, target) = self.mouse_slot_mut(slot);
                *target = act;
                self.open_mouse_dropdown = None;
                self.status_note = format!("{}{lbl} -> {}", loc.st_mouse_set, act.display(lang));
            }
            HitId::ToggleSwapSide => {
                self.open_mouse_dropdown = None;
                self.draft.general.swap_side_buttons = !self.draft.general.swap_side_buttons;
            }
            HitId::CaptureKey(act) => {
                self.open_mouse_dropdown = None;
                self.capturing_action = Some(act);
                self.status_note = format!("{}{}", loc.st_key_capture, act.display(lang));
            }
            HitId::HotkeyScrollbar => {}
            HitId::ResetHotkeys => {
                self.open_mouse_dropdown = None;
                let def = ZeroConfig::default();
                self.draft.mouse = def.mouse;
                self.draft.keyboard = def.keyboard;
                self.draft.general.swap_side_buttons = false;
                self.status_note = loc.st_hotkeys_reset.to_string();
            }
            HitId::ToggleCtxMenu => {
                let next = !self.ctx_menu_on;
                match set_context_menu_enabled_for_lang(next, &self.exe_path, lang) {
                    Ok(()) => {
                        self.refresh_system_states();
                        self.status_note = if next {
                            loc.st_ctx_on.into()
                        } else {
                            loc.st_ctx_off.into()
                        };
                    }
                    Err(e) => self.status_note = e,
                }
            }
            HitId::ToggleDefaultApp => {
                let next = !self.default_app_on;
                match set_default_app_registered_for_lang(next, &self.exe_path, lang) {
                    Ok(()) => {
                        self.refresh_system_states();
                        self.status_note = if next {
                            loc.st_def_on.into()
                        } else {
                            loc.st_def_off.into()
                        };
                    }
                    Err(e) => self.status_note = e,
                }
            }
            HitId::ToggleShellThumbs => {
                let next = !self.shell_thumbs_on;
                if !next && self.default_app_on {
                    set_shell_thumb_opt_out(true);
                } else if next {
                    set_shell_thumb_opt_out(false);
                }
                match set_shell_thumbnails_enabled(next) {
                    Ok(count) => {
                        self.refresh_system_states();
                        self.status_note = if next {
                            format!("{}{count}{}", loc.st_thumb_on_prefix, loc.st_thumb_on_suffix)
                        } else {
                            loc.st_thumb_off.into()
                        };
                    }
                    Err(e) => self.status_note = e,
                }
            }
            HitId::RefreshShellThumbs => match refresh_shell_thumbnails() {
                Ok(count) => {
                    self.refresh_system_states();
                    self.status_note = if count > 0 {
                        format!(
                            "{}{count}{}",
                            loc.st_thumb_refreshed_prefix, loc.st_thumb_refreshed_suffix
                        )
                    } else {
                        loc.st_thumb_notified.into()
                    };
                }
                Err(e) => self.status_note = e,
            },
            HitId::OpenWinDefaultApps => {
                let _ = std::process::Command::new("cmd")
                    .args(["/C", "start", "", "ms-settings:defaultapps"])
                    .spawn();
            }
            HitId::CopyPropsText => {
                crate::window::copy_text_to_clipboard_pub(self.hwnd, &self.props.plain_text);
                self.status_note = loc.st_props_copied.into();
            }
            HitId::RevealPropFile => {
                if let Some(ref p) = self.props.file_path {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{}", p.display()))
                        .spawn();
                }
            }
            HitId::OpenExeDir => {
                let _ = std::process::Command::new("explorer.exe").arg(&self.exe_dir).spawn();
            }
            HitId::OpenGithub => {
                open_url_in_browser(GITHUB_REPO_URL);
            }
            HitId::CheckUpdate => {
                self.updater.check_for_updates(env!("CARGO_PKG_VERSION"));
            }
            HitId::OpenReleaseNotes => {
                if let UpdateState::Available(info) = self.updater.state() {
                    open_url_in_browser(&info.html_url);
                }
            }
            HitId::StartUpdate => {
                if let UpdateState::Available(info) = self.updater.state() {
                    self.updater.start_download_and_apply(
                        info,
                        self.exe_dir.clone(),
                        self.props.file_path.clone(),
                    );
                }
            }
            HitId::ExportConfig => {
                if let Some(dest) = crate::window::save_config_file_dialog(self.hwnd, lang) {
                    match self.draft.export_to_file(&dest) {
                        Ok(()) => {
                            let name = dest
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("zero-config.toml");
                            self.status_note = format!("{}{name}", loc.st_exported);
                        }
                        Err(e) => self.status_note = e,
                    }
                }
            }
            HitId::ImportConfig => {
                self.open_mouse_dropdown = None;
                self.open_lang_dropdown = false;
                if let Some(src) = crate::window::open_config_file_dialog(self.hwnd, lang) {
                    match ZeroConfig::import_from_file(&src, &self.exe_dir) {
                        Ok((imported, summary)) => {
                            let fname = src
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("zero.toml");
                            self.draft = imported;
                            let new_loc = strings(self.lang());
                            if let Err(e) = self.draft.save(&self.exe_dir) {
                                self.status_note = format!("{}{e}", new_loc.st_import_write_err);
                                return PrefsOutcome::LivePreview(self.draft.clone());
                            }
                            self.refresh_system_states();
                            self.status_note = if summary.contains("壁纸") {
                                format!("{}{fname}{}", new_loc.st_imported, new_loc.st_imported_wp_fallback)
                            } else {
                                format!("{}{fname}", new_loc.st_imported)
                            };
                            return PrefsOutcome::ApplySaved(self.draft.clone());
                        }
                        Err(e) => self.status_note = e,
                    }
                }
            }
            HitId::ResetAllDefaults => {
                self.open_mouse_dropdown = None;
                self.open_lang_dropdown = false;
                self.draft = ZeroConfig::default();
                self.refresh_system_states();
                live_preview = true;
                self.status_note = strings(self.lang()).st_defaults_restored.into();
            }
            HitId::Apply => {
                self.apply_config_to_disk();
                return PrefsOutcome::ApplySaved(self.draft.clone());
            }
            HitId::Ok => {
                self.apply_config_to_disk();
                return PrefsOutcome::CloseAccepted(self.draft.clone());
            }
        }
        if live_preview {
            PrefsOutcome::LivePreview(self.draft.clone())
        } else {
            PrefsOutcome::Stay
        }
    }

    /// Compute full layout, update hit-test zones, and return Liquid Glass quads (if `LiquidGlass` theme active).
    pub fn prepare_layout(
        &mut self,
        vp_w: f32,
        vp_h: f32,
        dpi_scale: f32,
        is_glass: bool,
        backdrop_is_light: bool,
        _has_image: bool,
    ) -> Vec<GlassQuad> {
        let s = dpi_scale.clamp(1.0, 2.5);
        if (vp_w - self.vp_w).abs() > 0.5
            || (vp_h - self.vp_h).abs() > 0.5
            || (s - self.dpi_scale).abs() > 0.01
        {
            self.on_viewport_resized(vp_w, vp_h, s);
        }

        self.hits.clear();
        let ox = self.ox;
        let oy = self.oy;
        let pw = self.pw;
        let ph = self.ph;
        let (hx, hy) = self.hover_pt;
        let content_alpha = self.tab_enter.val.clamp(0.0, 1.0);
        let content_dx = self.tab_slide_dir * (1.0 - content_alpha) * 18.0 * s;

        let mut quads: Vec<GlassQuad> = Vec::with_capacity(4);
        let mut cards: Vec<CardDraw> = Vec::with_capacity(24);
        let mut pills: Vec<PillDraw> = Vec::with_capacity(72);
        let mut swatches: Vec<SwatchDraw> = Vec::with_capacity(10);
        let mut switches: Vec<SwitchDraw> = Vec::with_capacity(12);
        let mut labels: Vec<LabelDraw> = Vec::with_capacity(64);
        let mut seg_sliders: Vec<(D2D_RECT_F, f32)> = Vec::with_capacity(12);
        let mut glass_sliders: Vec<SliderDraw> = Vec::with_capacity(4);
        let mut hotkey_rows: Vec<(D2D_RECT_F, String, String, bool, bool, bool)> = Vec::new();
        let mut hotkey_sb_draw: Option<(D2D_RECT_F, D2D_RECT_F, bool)> = None;
        let mut prop_dividers: Vec<(f32, f32, f32)> = Vec::new();
        let mut dropdown: Option<DropdownDraw> = None;
        let mut priority_hits: Vec<HitZone> = Vec::new();

        let glass_light = is_glass && backdrop_is_light;
        let lang = self.lang();
        let loc = strings(lang);

        // 1. Header Close Button
        let close_r = rect(ox + pw - 46.0 * s, oy + 10.0 * s, ox + pw - 18.0 * s, oy + 38.0 * s);
        let (close_h, close_p) = self.tactile_for(&HitId::HeaderClose);
        let close_r_draw = scale_rect(
            close_r,
            1.0 + close_h * 0.06 - close_p * 0.09,
            1.0 + close_h * 0.06 - close_p * 0.09,
        );
        let close_hov = pt_in(&close_r, hx, hy);
        self.hits.push(HitZone {
            rect: close_r,
            id: HitId::HeaderClose,
        });

        // 2. Horizontal Category Tab Bar
        let (tab_bar, _) = tab_bar_metrics(ox, oy, pw, s);
        let glass_opt = self.draft.general.glass_optics();
        if is_glass {
            let bar_q = GlassQuad::v2_clear_pill(
                tab_bar.left,
                tab_bar.top,
                tab_bar.right - tab_bar.left,
                tab_bar.bottom - tab_bar.top,
                1.0,
            )
            .with_user_optics(glass_opt, glass_light, 1.2);
            quads.push(bar_q);
        }

        let mut hovered_tab: Option<usize> = None;
        for idx in 0..TAB_COUNT {
            let tr = tab_slot_rect(ox, oy, pw, s, idx);
            if pt_in(&tr, hx, hy) {
                hovered_tab = Some(idx);
            }
            self.hits.push(HitZone {
                rect: tr,
                id: HitId::Tab(idx),
            });
        }

        // Layer-1 Sliding Active Tab Capsule
        let pulse = self.lens_pulse.clamp(0.0, 1.0);
        let vel_stretch = (self.lens_vx.abs() * 0.00018).min(0.09);
        let base_w = self.lens_w;
        let base_h = (tab_bar.bottom - tab_bar.top - 9.0 * s).max(26.0 * s);
        let lw = base_w * (1.0 + pulse * 0.075 + vel_stretch);
        let lh = base_h + pulse * 8.0 * s;
        let lx = self.lens_x - (lw - base_w) * 0.5;
        let ly = tab_bar.top + 4.5 * s - (lh - base_h) * 0.5;
        let active_tab_r = rect(lx, ly, lx + lw, ly + lh);
        if is_glass {
            let mut lq = GlassQuad::v2_active_lens(lx, ly, lw, lh, pulse, 0.22, 1.0)
                .with_user_optics(glass_opt, glass_light, 1.6);
            lq.layer = 1;
            lq.pressure = pulse * 0.78;
            if glass_opt.frost_pct == 0 {
                lq.frost = 0.0;
                lq.backdrop_blur = 0.0;
            }
            quads.push(lq);
        }

        // 3. Main Content Sheet
        let foot_h = 54.0 * s;
        let sheet_r = rect(
            ox + 20.0 * s,
            oy + 100.0 * s,
            (ox + pw - 20.0 * s).max(ox + 160.0),
            (oy + ph - foot_h - 8.0 * s).max(oy + 220.0),
        );
        if is_glass {
            let mut sq = GlassQuad::v2_frosted_sheet(
                sheet_r.left,
                sheet_r.top,
                sheet_r.right - sheet_r.left,
                sheet_r.bottom - sheet_r.top,
                22.0 * s,
                20.0 * s,
                if glass_light { 0.72 } else { 0.84 },
                0.22,
            );
            sq.tint_light = if glass_light { 1.0 } else { 0.0 };
            quads.push(sq);
        }

        let cx0 = sheet_r.left + 18.0 * s;
        let cw = (sheet_r.right - sheet_r.left - 36.0 * s).max(200.0);
        let mut y = sheet_r.top + 12.0 * s;

        let add_heading = |labels: &mut Vec<LabelDraw>, title: &str, y: &mut f32| {
            labels.push(LabelDraw {
                rect: shift_rect(rect(cx0, *y, cx0 + cw, *y + 21.0 * s), content_dx),
                text: title.to_string(),
                muted: false,
                ok: false,
                title: true,
                para: false,
                ellipsis: true,
                align_right: false,
                outer_chrome: false,
            });
            *y += 25.0 * s;
        };

        let add_label = |labels: &mut Vec<LabelDraw>,
                         text: &str,
                         lx: f32,
                         ly: f32,
                         lw: f32,
                         lh: f32,
                         muted: bool,
                         ok: bool,
                         slide: bool| {
            let dx = if slide { content_dx } else { 0.0 };
            labels.push(LabelDraw {
                rect: shift_rect(rect(lx, ly, lx + lw, ly + lh), dx),
                text: text.to_string(),
                muted,
                ok,
                title: false,
                para: false,
                ellipsis: false,
                align_right: false,
                outer_chrome: false,
            });
        };

        let add_ellipsis_label = |labels: &mut Vec<LabelDraw>,
                                  text: &str,
                                  lx: f32,
                                  ly: f32,
                                  lw: f32,
                                  lh: f32,
                                  muted: bool,
                                  ok: bool,
                                  slide: bool,
                                  outer: bool| {
            let dx = if slide { content_dx } else { 0.0 };
            labels.push(LabelDraw {
                rect: shift_rect(rect(lx, ly, lx + lw, ly + lh), dx),
                text: text.to_string(),
                muted,
                ok,
                title: false,
                para: false,
                ellipsis: true,
                align_right: false,
                outer_chrome: outer,
            });
        };

        let add_para = |labels: &mut Vec<LabelDraw>,
                        text: &str,
                        lx: f32,
                        ly: f32,
                        lw: f32,
                        lh: f32,
                        muted: bool,
                        slide: bool| {
            let dx = if slide { content_dx } else { 0.0 };
            labels.push(LabelDraw {
                rect: shift_rect(rect(lx, ly, lx + lw, ly + lh), dx),
                text: text.to_string(),
                muted,
                ok: false,
                title: false,
                para: true,
                ellipsis: false,
                align_right: false,
                outer_chrome: false,
            });
        };

        let add_card = |cards: &mut Vec<CardDraw>, r: D2D_RECT_F, radius: f32, is_track: bool| {
            cards.push(CardDraw {
                rect: shift_rect(r, content_dx),
                radius,
                is_track,
            });
        };

        let push_switch_in_rect = |st: &mut EmbeddedPrefs,
                                   switches: &mut Vec<SwitchDraw>,
                                   label: &str,
                                   checked: bool,
                                   id: HitId,
                                   row: D2D_RECT_F| {
            let sw_w = 40.0 * s;
            let sw_h = 22.0 * s;
            let cy = (row.top + row.bottom) * 0.5;
            let track = rect(row.right - sw_w, cy - sw_h * 0.5, row.right, cy + sw_h * 0.5);
            let prog = st.switch_progress(&id, checked);
            let (_, p_amt) = st.tactile_for(&id);
            switches.push(SwitchDraw {
                row: shift_rect(row, content_dx),
                track: shift_rect(track, content_dx),
                label: label.to_string(),
                progress: prog,
                hovered: pt_in(&row, hx, hy),
                press_amt: p_amt,
            });
            st.hits.push(HitZone { rect: row, id });
        };

        let push_switch = |st: &mut EmbeddedPrefs,
                           switches: &mut Vec<SwitchDraw>,
                           label: &str,
                           checked: bool,
                           id: HitId,
                           y: &mut f32| {
            let row = rect(cx0 + 12.0 * s, *y, cx0 + cw - 12.0 * s, *y + 30.0 * s);
            push_switch_in_rect(st, switches, label, checked, id, row);
            *y += 33.0 * s;
        };

        let push_btn = |st: &mut EmbeddedPrefs,
                        pills: &mut Vec<PillDraw>,
                        label: &str,
                        r: D2D_RECT_F,
                        selected: bool,
                        style: BtnStyle,
                        id: HitId,
                        seg_track: Option<usize>,
                        slide: bool| {
            if selected {
                if let Some(tid) = seg_track {
                    st.sync_seg_track(tid, r);
                }
            }
            let (h_amt, p_amt) = st.tactile_for(&id);
            let dx = if slide { content_dx } else { 0.0 };
            let any_dd = st.open_mouse_dropdown.is_some() || st.open_lang_dropdown;
            let allow_hov = !any_dd || matches!(id, HitId::ToggleMouseDropdown(_) | HitId::ToggleLangDropdown);
            pills.push(PillDraw {
                rect: shift_rect(r, dx),
                label: label.to_string(),
                selected,
                hovered: allow_hov && pt_in(&r, hx, hy),
                hover_amt: if allow_hov { h_amt } else { 0.0 },
                press_amt: if allow_hov { p_amt } else { 0.0 },
                style,
                seg_track,
                is_muted_none: false,
            });
            st.hits.push(HitZone { rect: r, id });
        };

        let push_seg_slider = |st: &EmbeddedPrefs, sliders: &mut Vec<(D2D_RECT_F, f32)>, tid: usize, top: f32, bot: f32| {
            if let Some(trk) = st.seg_tracks.get(tid) {
                if trk.init && trk.w.val > 4.0 {
                    let r = shift_rect(rect(trk.x.val, top, trk.x.val + trk.w.val, bot), content_dx);
                    sliders.push((r, (bot - top) * 0.5));
                }
            }
        };

        match self.tab {
            PrefsTab::General => {
                let heading_y = y;
                labels.push(LabelDraw {
                    rect: shift_rect(rect(cx0, heading_y, cx0 + cw - 270.0 * s, heading_y + 21.0 * s), content_dx),
                    text: loc.heading_appearance.to_string(),
                    muted: false,
                    ok: false,
                    title: true,
                    para: false,
                    ellipsis: true,
                    align_right: false,
                    outer_chrome: false,
                });
                let lang_trig_r = rect(cx0 + cw - 192.0 * s, heading_y - 2.0 * s, cx0 + cw, heading_y + 22.0 * s);
                labels.push(LabelDraw {
                    rect: shift_rect(
                        rect(lang_trig_r.left - 80.0 * s, heading_y - 2.0 * s, lang_trig_r.left - 8.0 * s, heading_y + 22.0 * s),
                        content_dx,
                    ),
                    text: loc.lbl_language.to_string(),
                    muted: true,
                    ok: false,
                    title: false,
                    para: false,
                    ellipsis: true,
                    align_right: true,
                    outer_chrome: false,
                });
                let cur_lang_pref = self.draft.general.language;
                let cur_lang_label = cur_lang_pref.selector_label(lang);
                push_btn(
                    self,
                    &mut pills,
                    &cur_lang_label,
                    lang_trig_r,
                    self.open_lang_dropdown,
                    BtnStyle::Dropdown { open: self.open_lang_dropdown },
                    HitId::ToggleLangDropdown,
                    None,
                    true,
                );
                if self.open_lang_dropdown {
                    let trig = shift_rect(lang_trig_r, content_dx);
                    let pad = 6.0 * s;
                    let gap_y = 2.0 * s;
                    let item_h = 26.0 * s;
                    let n = LanguagePref::ALL.len();
                    let menu_w = (trig.right - trig.left).max(198.0 * s);
                    let menu_h = pad * 2.0 + n as f32 * item_h + (n.saturating_sub(1)) as f32 * gap_y;
                    let menu_r = (trig.right).min(sheet_r.right - 6.0 * s);
                    let menu_l = (menu_r - menu_w).max(sheet_r.left + 6.0 * s);
                    let menu_t = trig.bottom + 4.0 * s;
                    let menu_rect = rect(menu_l, menu_t, menu_l + menu_w, menu_t + menu_h);
                    let mut dd_items = Vec::with_capacity(n);
                    for (i, &pref) in LanguagePref::ALL.iter().enumerate() {
                        let iy = menu_t + pad + i as f32 * (item_h + gap_y);
                        let ir = rect(menu_l + pad, iy, menu_l + menu_w - pad, iy + item_h);
                        dd_items.push(DropdownItemDraw {
                            rect: ir,
                            label: pref.selector_label(lang),
                            selected: pref == cur_lang_pref,
                            hovered: pt_in(&ir, hx, hy),
                            is_muted_none: false,
                        });
                        priority_hits.push(HitZone {
                            rect: ir,
                            id: HitId::SelectLanguage(pref),
                        });
                    }
                    priority_hits.push(HitZone {
                        rect: menu_rect,
                        id: HitId::MouseDropdownBg,
                    });
                    priority_hits.push(HitZone {
                        rect: lang_trig_r,
                        id: HitId::ToggleLangDropdown,
                    });
                    priority_hits.push(HitZone {
                        rect: rect(0.0, 0.0, self.vp_w, self.vp_h),
                        id: HitId::DismissMouseDropdown,
                    });
                    dropdown = Some(DropdownDraw {
                        menu_rect,
                        items: dd_items,
                    });
                }
                y += 26.0 * s;

                // Card 1: Theme + Tone + Dynamic/Card Wallpaper + Accent Swatches + (LiquidGlass Optics Sliders) + 2x2 Switches
                let theme_lc = self.draft.general.ui_theme == UiTheme::LightCard;
                let theme_lg = self.draft.general.ui_theme == UiTheme::LiquidGlass;
                let c1_top = y;
                let c1_h = if theme_lg { 244.0 * s } else { 204.0 * s };
                add_card(&mut cards, rect(cx0, c1_top, cx0 + cw, c1_top + c1_h), 16.0 * s, false);
                let in_l = cx0 + 14.0 * s;
                let in_w = cw - 28.0 * s;
                let lbl_w1 = 58.0 * s;
                let ctrl_x1 = in_l + 62.0 * s;
                y += if theme_lg { 8.0 * s } else { 10.0 * s };

                // Row 1: Theme + Light/Dark Tone on one clean row
                add_ellipsis_label(&mut labels, loc.lbl_theme, in_l, y, lbl_w1, 30.0 * s, false, false, true, false);
                let theme_bar = rect(ctrl_x1, y, ctrl_x1 + 216.0 * s, y + 30.0 * s);
                add_card(&mut cards, theme_bar, 15.0 * s, true);
                let tw = (theme_bar.right - theme_bar.left - 8.0 * s) * 0.5;
                push_btn(
                    self,
                    &mut pills,
                    loc.theme_light_card,
                    rect(theme_bar.left + 3.0 * s, theme_bar.top + 3.0 * s, theme_bar.left + 3.0 * s + tw, theme_bar.bottom - 3.0 * s),
                    theme_lc,
                    BtnStyle::Segment,
                    HitId::UiThemeSel(UiTheme::LightCard),
                    Some(0),
                    true,
                );
                push_btn(
                    self,
                    &mut pills,
                    loc.theme_liquid_glass,
                    rect(theme_bar.left + 5.0 * s + tw, theme_bar.top + 3.0 * s, theme_bar.right - 3.0 * s, theme_bar.bottom - 3.0 * s),
                    theme_lg,
                    BtnStyle::Segment,
                    HitId::UiThemeSel(UiTheme::LiquidGlass),
                    Some(0),
                    true,
                );
                push_seg_slider(self, &mut seg_sliders, 0, theme_bar.top + 3.0 * s, theme_bar.bottom - 3.0 * s);

                let tone_bar = rect(in_l + in_w - 238.0 * s, y, in_l + in_w, y + 30.0 * s);
                labels.push(LabelDraw {
                    rect: shift_rect(
                        rect(tone_bar.left - 66.0 * s, y, tone_bar.left - 10.0 * s, y + 30.0 * s),
                        content_dx,
                    ),
                    text: loc.lbl_tone.to_string(),
                    muted: false,
                    ok: false,
                    title: false,
                    para: false,
                    ellipsis: true,
                    align_right: true,
                    outer_chrome: false,
                });
                add_card(&mut cards, tone_bar, 15.0 * s, true);
                let tones = [
                    (loc.tone_auto, ThemeTone::Auto),
                    (loc.tone_light, ThemeTone::Light),
                    (loc.tone_dark, ThemeTone::Dark),
                ];
                let tnw = (tone_bar.right - tone_bar.left - 10.0 * s) / 3.0;
                let cur_tone = self.draft.general.theme_tone;
                for (i, (lbl, tn)) in tones.iter().enumerate() {
                    let x = tone_bar.left + 3.0 * s + i as f32 * (tnw + 2.0 * s);
                    push_btn(
                        self,
                        &mut pills,
                        lbl,
                        rect(x, tone_bar.top + 3.0 * s, x + tnw, tone_bar.bottom - 3.0 * s),
                        cur_tone == *tn,
                        BtnStyle::Segment,
                        HitId::ThemeToneSel(*tn),
                        Some(9),
                        true,
                    );
                }
                push_seg_slider(self, &mut seg_sliders, 9, tone_bar.top + 3.0 * s, tone_bar.bottom - 3.0 * s);
                y += if theme_lg { 34.0 * s } else { 37.0 * s };

                // Row 2: Contextual Wallpaper Picker (16 dynamic shaders in LiquidGlass, 6 studio backgrounds in LightCard)
                let has_custom_wp = !self.draft.general.wallpaper_path.trim().is_empty();
                let pick_btn_r = rect(in_l + in_w - 152.0 * s, y + 1.0 * s, in_l + in_w - 66.0 * s, y + 27.0 * s);
                let reset_btn_r = rect(in_l + in_w - 60.0 * s, y + 1.0 * s, in_l + in_w, y + 27.0 * s);
                if theme_lg {
                    add_ellipsis_label(&mut labels, loc.lbl_wallpaper, in_l, y, lbl_w1, 28.0 * s, false, false, true, false);
                    let dyn_idx = dynamic_wallpaper_index(&self.draft.general.dynamic_wallpaper);
                    let dyn_name = if has_custom_wp {
                        Path::new(self.draft.general.wallpaper_path.trim())
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| format!("{}{n}", loc.lbl_custom_prefix))
                            .unwrap_or_else(|| loc.lbl_custom_wallpaper.to_string())
                    } else {
                        format!(
                            "{}  ({}/{})",
                            loc.dyn_wp_names[dyn_idx],
                            dyn_idx + 1,
                            DYNAMIC_WALLPAPERS.len()
                        )
                    };
                    let prev_r = rect(ctrl_x1, y + 1.0 * s, ctrl_x1 + 30.0 * s, y + 27.0 * s);
                    let mid_r = rect(ctrl_x1 + 36.0 * s, y + 1.0 * s, ctrl_x1 + 240.0 * s, y + 27.0 * s);
                    let next_r = rect(ctrl_x1 + 246.0 * s, y + 1.0 * s, ctrl_x1 + 276.0 * s, y + 27.0 * s);
                    push_btn(self, &mut pills, "◀", prev_r, false, BtnStyle::Action, HitId::DynWallpaperPrev, None, true);
                    push_btn(self, &mut pills, &dyn_name, mid_r, !has_custom_wp, BtnStyle::Chip, HitId::DynWallpaperNext, None, true);
                    push_btn(self, &mut pills, "▶", next_r, false, BtnStyle::Action, HitId::DynWallpaperNext, None, true);
                    add_ellipsis_label(
                        &mut labels,
                        loc.lbl_builtin_16,
                        ctrl_x1 + 286.0 * s,
                        y,
                        (pick_btn_r.left - (ctrl_x1 + 294.0 * s)).max(40.0),
                        28.0 * s,
                        true,
                        false,
                        true,
                        false,
                    );
                } else {
                    add_ellipsis_label(&mut labels, loc.lbl_background, in_l, y, lbl_w1, 28.0 * s, false, false, true, false);
                    let chip_area_l = ctrl_x1;
                    let chip_area_w = (pick_btn_r.left - chip_area_l - 10.0 * s).max(180.0);
                    let gap = 5.0 * s;
                    let n = CARD_BG_PRESETS.len();
                    let cw_each = (chip_area_w - gap * (n as f32 - 1.0)) / n as f32;
                    let cur_preset = self.draft.general.card_bg_preset as usize;
                    for i in 0..n {
                        let rx = chip_area_l + i as f32 * (cw_each + gap);
                        let active = !has_custom_wp && cur_preset == i;
                        push_btn(
                            self,
                            &mut pills,
                            loc.card_bg_names[i],
                            rect(rx, y + 2.0 * s, rx + cw_each, y + 26.0 * s),
                            active,
                            BtnStyle::Chip,
                            HitId::CardBgPreset(i as u8),
                            None,
                            true,
                        );
                    }
                }
                push_btn(self, &mut pills, loc.btn_custom_dots, pick_btn_r, has_custom_wp, if has_custom_wp { BtnStyle::Chip } else { BtnStyle::Action }, HitId::PickWallpaper, None, true);
                push_btn(self, &mut pills, loc.btn_default, reset_btn_r, false, BtnStyle::Action, HitId::ResetWallpaper, None, true);
                y += if theme_lg { 34.0 * s } else { 37.0 * s };

                // Row 3: Professional Accent Color Swatches + Win32 ChooseColorW Picker
                add_ellipsis_label(&mut labels, loc.lbl_accent, in_l, y, lbl_w1, 28.0 * s, false, false, true, false);
                let cur_hex = self.draft.general.accent_hex.trim().to_string();
                let mut matched_name: Option<(&str, &str)> = None;
                let sw_x0 = ctrl_x1 + 12.0 * s;
                let sw_cy = y + 14.0 * s;
                let sw_step = 29.0 * s;
                let sw_rad = 9.5 * s;
                for (i, &(_, hex)) in ACCENT_PRESETS.iter().enumerate() {
                    let rgb = parse_hex_color(hex).unwrap_or([235, 69, 125]);
                    let selected = if cur_hex.is_empty() {
                        (theme_lc && i == 0) || (theme_lg && i == 1)
                    } else {
                        cur_hex.eq_ignore_ascii_case(hex)
                    };
                    if selected {
                        matched_name = Some((loc.accent_names[i], hex));
                    }
                    let scx = sw_x0 + i as f32 * sw_step;
                    let hr = rect(scx - 13.0 * s, sw_cy - 13.0 * s, scx + 13.0 * s, sw_cy + 13.0 * s);
                    let id = HitId::AccentPreset(i);
                    let (h_amt, _) = self.tactile_for(&id);
                    swatches.push(SwatchDraw {
                        cx: scx + content_dx,
                        cy: sw_cy,
                        radius: sw_rad,
                        rgb,
                        selected,
                        hovered: !self.open_lang_dropdown && pt_in(&hr, hx, hy),
                        hover_amt: h_amt,
                    });
                    self.hits.push(HitZone { rect: hr, id });
                }
                let tag_x = sw_x0 + ACCENT_PRESETS.len() as f32 * sw_step + 4.0 * s;
                let acc_desc = if let Some((name, hex)) = matched_name {
                    format!("{name} · {hex}")
                } else if !cur_hex.is_empty() {
                    format!("{} · {}", loc.lbl_custom_word, cur_hex.to_ascii_uppercase())
                } else {
                    loc.lbl_default_accent.to_string()
                };
                let pick_acc_r = rect(in_l + in_w - 152.0 * s, y + 1.0 * s, in_l + in_w - 66.0 * s, y + 27.0 * s);
                let rst_acc_r = rect(in_l + in_w - 60.0 * s, y + 1.0 * s, in_l + in_w, y + 27.0 * s);
                add_ellipsis_label(
                    &mut labels,
                    &acc_desc,
                    tag_x,
                    y,
                    (pick_acc_r.left - tag_x - 6.0 * s).max(40.0),
                    28.0 * s,
                    true,
                    false,
                    true,
                    false,
                );
                push_btn(self, &mut pills, loc.btn_custom_dots, pick_acc_r, false, BtnStyle::Action, HitId::PickCustomAccent, None, true);
                push_btn(self, &mut pills, loc.btn_default, rst_acc_r, false, BtnStyle::Action, HitId::ResetAccent, None, true);
                y += if theme_lg { 34.0 * s } else { 38.0 * s };

                // Row 3.5 (LiquidGlass only): 2x2 Optical Sliders
                if theme_lg {
                    let gopt = self.draft.general.glass_optics();
                    let rst_w = 60.0 * s;
                    let slider_area_w = (in_w - rst_w - 10.0 * s).max(260.0);
                    let s_gap = 16.0 * s;
                    let scol_w = (slider_area_w - s_gap) * 0.5;
                    let sl_defs: [(usize, usize, &str, u8, GlassSliderKind); 4] = [
                        (0, 0, loc.slider_refraction, gopt.refraction_pct, GlassSliderKind::Refraction),
                        (1, 0, loc.slider_dispersion, gopt.dispersion_pct, GlassSliderKind::Dispersion),
                        (0, 1, loc.slider_frost, gopt.frost_pct, GlassSliderKind::Frost),
                        (1, 1, loc.slider_tint, gopt.tint_pct, GlassSliderKind::Tint),
                    ];
                    let srow_h = 26.0 * s;
                    for (col, row, lbl, pct, kind) in sl_defs {
                        let sx = in_l + col as f32 * (scol_w + s_gap);
                        let sy = y + row as f32 * srow_h;
                        let lbl_r = rect(sx, sy, sx + 56.0 * s, sy + 24.0 * s);
                        let val_w = 38.0 * s;
                        let tr_l = sx + 60.0 * s;
                        let tr_r = (sx + scol_w - val_w - 4.0 * s).max(tr_l + 40.0 * s);
                        let tr_cy = sy + 12.0 * s;
                        let track_r = rect(tr_l, tr_cy - 3.0 * s, tr_r, tr_cy + 3.0 * s);
                        let hit_r = rect(tr_l - 6.0 * s, sy + 1.0 * s, tr_r + 6.0 * s, sy + 23.0 * s);
                        let val_r = rect(tr_r + 4.0 * s, sy, sx + scol_w, sy + 24.0 * s);
                        let is_drag = matches!(self.dragging_glass_slider, Some((k, _)) if k == kind);
                        let is_hov = (!self.open_lang_dropdown && pt_in(&hit_r, hx, hy)) || is_drag;
                        glass_sliders.push(SliderDraw {
                            track: shift_rect(track_r, content_dx),
                            fill_frac: (pct as f32 / 100.0).clamp(0.0, 1.0),
                            label_rect: shift_rect(lbl_r, content_dx),
                            label: lbl.to_string(),
                            val_rect: shift_rect(val_r, content_dx),
                            val_text: format!("{pct}%"),
                            hovered: is_hov,
                            dragging: is_drag,
                        });
                        self.hits.push(HitZone {
                            rect: rect(tr_l, sy + 1.0 * s, tr_r, sy + 23.0 * s),
                            id: HitId::GlassSlider(kind),
                        });
                    }
                    let rst_opt_r = rect(
                        in_l + in_w - rst_w,
                        y + 13.0 * s,
                        in_l + in_w,
                        y + 39.0 * s,
                    );
                    push_btn(
                        self,
                        &mut pills,
                        loc.btn_reset,
                        rst_opt_r,
                        false,
                        BtnStyle::Action,
                        HitId::ResetGlassOptics,
                        None,
                        true,
                    );
                    y += 55.0 * s;
                }

                // Row 4 & 5: 4 compact switches in balanced 2x2 grid
                let col_gap = 20.0 * s;
                let col_w = (in_w - col_gap) * 0.5;
                let v_rez = self.draft.general.resize_window_on_zoom;
                let v_asp = self.draft.general.lock_aspect_on_resize;
                let v_mem = self.draft.general.remember_window;
                let v_top = self.draft.general.always_on_top;
                let sw_h = if theme_lg { 28.0 * s } else { 30.0 * s };
                let sw_step = if theme_lg { 31.0 * s } else { 34.0 * s };
                push_switch_in_rect(
                    self,
                    &mut switches,
                    loc.sw_resize_on_zoom,
                    v_rez,
                    HitId::ToggleResizeOnZoom,
                    rect(in_l, y, in_l + col_w, y + sw_h),
                );
                push_switch_in_rect(
                    self,
                    &mut switches,
                    loc.sw_lock_aspect,
                    v_asp,
                    HitId::ToggleLockAspect,
                    rect(in_l + col_w + col_gap, y, in_l + in_w, y + sw_h),
                );
                y += sw_step;
                push_switch_in_rect(
                    self,
                    &mut switches,
                    loc.sw_remember_window,
                    v_mem,
                    HitId::ToggleRememberWindow,
                    rect(in_l, y, in_l + col_w, y + sw_h),
                );
                push_switch_in_rect(
                    self,
                    &mut switches,
                    loc.sw_always_on_top,
                    v_top,
                    HitId::ToggleAlwaysOnTop,
                    rect(in_l + col_w + col_gap, y, in_l + in_w, y + sw_h),
                );
                y = c1_top + c1_h + if theme_lg { 10.0 * s } else { 12.0 * s };

                // Card 2: OSC Auto-Hide, Opacity, Transparent Backdrop
                let c2_top = y;
                let c2_h = if theme_lg { 132.0 * s } else { 138.0 * s };
                add_card(&mut cards, rect(cx0, c2_top, cx0 + cw, c2_top + c2_h), 16.0 * s, false);
                y += if theme_lg { 10.0 * s } else { 12.0 * s };
                let c2_step = if theme_lg { 40.0 * s } else { 42.0 * s };
                let lbl_w2 = 88.0 * s;
                let bar_x2 = in_l + 94.0 * s;

                add_ellipsis_label(&mut labels, loc.lbl_controls, in_l, y, lbl_w2, 30.0 * s, false, false, true, false);
                let osc_bar = rect(bar_x2, y, in_l + in_w, y + 30.0 * s);
                add_card(&mut cards, osc_bar, 15.0 * s, true);
                let modes = [
                    (loc.ah_edge_only, AutoHideMode::EdgeOnly),
                    (loc.ah_move_show, AutoHideMode::MoveShow),
                    (loc.ah_always_hidden, AutoHideMode::AlwaysHidden),
                ];
                let bw = (osc_bar.right - osc_bar.left - 10.0 * s) / 3.0;
                let cur_ah = self.draft.general.auto_hide_osc;
                for (i, (lbl, m)) in modes.iter().enumerate() {
                    let x = osc_bar.left + 3.0 * s + i as f32 * (bw + 2.0 * s);
                    push_btn(
                        self,
                        &mut pills,
                        lbl,
                        rect(x, osc_bar.top + 3.0 * s, x + bw, osc_bar.bottom - 3.0 * s),
                        cur_ah == *m,
                        BtnStyle::Segment,
                        HitId::AutoHide(*m),
                        Some(1),
                        true,
                    );
                }
                push_seg_slider(self, &mut seg_sliders, 1, osc_bar.top + 3.0 * s, osc_bar.bottom - 3.0 * s);
                y += c2_step;

                add_ellipsis_label(&mut labels, loc.lbl_opacity, in_l, y, lbl_w2, 30.0 * s, false, false, true, false);
                let op_bar = rect(bar_x2, y, in_l + in_w, y + 30.0 * s);
                add_card(&mut cards, op_bar, 15.0 * s, true);
                let ops = [100u8, 90, 80, 70, 50];
                let obw = (op_bar.right - op_bar.left - 14.0 * s) / ops.len() as f32;
                let cur_op = self.draft.general.window_opacity;
                for (i, &op) in ops.iter().enumerate() {
                    let x = op_bar.left + 3.0 * s + i as f32 * (obw + 2.0 * s);
                    push_btn(
                        self,
                        &mut pills,
                        &format!("{op}%"),
                        rect(x, op_bar.top + 3.0 * s, x + obw, op_bar.bottom - 3.0 * s),
                        cur_op == op,
                        BtnStyle::Segment,
                        HitId::Opacity(op),
                        Some(2),
                        true,
                    );
                }
                push_seg_slider(self, &mut seg_sliders, 2, op_bar.top + 3.0 * s, op_bar.bottom - 3.0 * s);
                y += c2_step;

                add_ellipsis_label(&mut labels, loc.lbl_backdrop, in_l, y, lbl_w2, 30.0 * s, false, false, true, false);
                let bg_bar = rect(bar_x2, y, in_l + in_w, y + 30.0 * s);
                add_card(&mut cards, bg_bar, 15.0 * s, true);
                let bgs = [
                    (loc.bg_transparent, BackdropStyle::Transparent),
                    (loc.bg_checker, BackdropStyle::Checkerboard),
                    (loc.bg_dark_gray, BackdropStyle::DarkGray),
                    (loc.bg_pure_black, BackdropStyle::PureBlack),
                    (loc.bg_pure_white, BackdropStyle::PureWhite),
                ];
                let bbw = (bg_bar.right - bg_bar.left - 14.0 * s) / 5.0;
                let cur_bg = self.draft.general.backdrop_style;
                for (i, (lbl, b)) in bgs.iter().enumerate() {
                    let x = bg_bar.left + 3.0 * s + i as f32 * (bbw + 2.0 * s);
                    push_btn(
                        self,
                        &mut pills,
                        lbl,
                        rect(x, bg_bar.top + 3.0 * s, x + bbw, bg_bar.bottom - 3.0 * s),
                        cur_bg == *b,
                        BtnStyle::Segment,
                        HitId::Backdrop(*b),
                        Some(3),
                        true,
                    );
                }
                push_seg_slider(self, &mut seg_sliders, 3, bg_bar.top + 3.0 * s, bg_bar.bottom - 3.0 * s);
            }

            PrefsTab::BrowseImage => {
                add_heading(&mut labels, loc.heading_browse, &mut y);

                let c1_top = y;
                let c1_h = 104.0 * s;
                add_card(&mut cards, rect(cx0, c1_top, cx0 + cw, c1_top + c1_h), 16.0 * s, false);
                y += 14.0 * s;

                add_ellipsis_label(&mut labels, loc.lbl_sort, cx0 + 14.0 * s, y, 88.0 * s, 32.0 * s, false, false, true, false);
                let sbar = rect(cx0 + 108.0 * s, y, cx0 + cw - 12.0 * s, y + 32.0 * s);
                add_card(&mut cards, sbar, 16.0 * s, true);
                let sorts = [
                    (loc.menu_sort_name, SortOrder::NaturalName),
                    (loc.menu_sort_time, SortOrder::ModifiedTime),
                    (loc.menu_sort_size, SortOrder::FileSize),
                ];
                let sbw = (sbar.right - sbar.left - 10.0 * s) / 3.0;
                let cur_sort = self.draft.general.sort_order;
                for (i, (lbl, so)) in sorts.iter().enumerate() {
                    let x = sbar.left + 3.0 * s + i as f32 * (sbw + 2.0 * s);
                    push_btn(
                        self,
                        &mut pills,
                        lbl,
                        rect(x, sbar.top + 3.0 * s, x + sbw, sbar.bottom - 3.0 * s),
                        cur_sort == *so,
                        BtnStyle::Segment,
                        HitId::Sort(*so),
                        Some(4),
                        true,
                    );
                }
                push_seg_slider(self, &mut seg_sliders, 4, sbar.top + 3.0 * s, sbar.bottom - 3.0 * s);
                y += 46.0 * s;

                add_ellipsis_label(&mut labels, loc.lbl_zoom_step, cx0 + 14.0 * s, y, 88.0 * s, 32.0 * s, false, false, true, false);
                let zbar = rect(cx0 + 108.0 * s, y, cx0 + cw - 12.0 * s, y + 32.0 * s);
                add_card(&mut cards, zbar, 16.0 * s, true);
                let cur_pct = (self.draft.general.zoom_step * 100.0).round() as u32;
                let steps = [(110u32, "10%"), (115, "15%"), (120, "20%"), (125, "25%")];
                let zbw = (zbar.right - zbar.left - 12.0 * s) / 4.0;
                for (i, (pct, lbl)) in steps.iter().enumerate() {
                    let x = zbar.left + 3.0 * s + i as f32 * (zbw + 2.0 * s);
                    push_btn(
                        self,
                        &mut pills,
                        lbl,
                        rect(x, zbar.top + 3.0 * s, x + zbw, zbar.bottom - 3.0 * s),
                        cur_pct == *pct,
                        BtnStyle::Segment,
                        HitId::ZoomStep(*pct),
                        Some(5),
                        true,
                    );
                }
                push_seg_slider(self, &mut seg_sliders, 5, zbar.top + 3.0 * s, zbar.bottom - 3.0 * s);
                y = c1_top + c1_h + 14.0 * s;

                let c2_top = y;
                let c2_h = 186.0 * s;
                add_card(&mut cards, rect(cx0, c2_top, cx0 + cw, c2_top + c2_h), 16.0 * s, false);
                y += 10.0 * s;
                let v_keep_win = self.draft.general.keep_window_size_on_switch;
                let v_loop = self.draft.general.loop_folder;
                let v_pre = self.draft.general.prefetch_neighbors;
                let v_icc = self.draft.general.enable_icc;
                let v_exif = self.draft.general.enable_exif_orient;
                push_switch(self, &mut switches, loc.sw_keep_win_size, v_keep_win, HitId::ToggleKeepWinSizeOnSwitch, &mut y);
                push_switch(self, &mut switches, loc.sw_loop_folder, v_loop, HitId::ToggleLoopFolder, &mut y);
                push_switch(self, &mut switches, loc.sw_prefetch, v_pre, HitId::TogglePrefetch, &mut y);
                push_switch(self, &mut switches, loc.sw_icc, v_icc, HitId::ToggleIcc, &mut y);
                push_switch(self, &mut switches, loc.sw_exif_orient, v_exif, HitId::ToggleExifOrient, &mut y);
            }

            PrefsTab::InputHotkeys => {
                let heading_y = y;
                labels.push(LabelDraw {
                    rect: shift_rect(rect(cx0, heading_y, cx0 + 190.0 * s, heading_y + 21.0 * s), content_dx),
                    text: loc.heading_controls.to_string(),
                    muted: false,
                    ok: false,
                    title: true,
                    para: false,
                    ellipsis: true,
                    align_right: false,
                    outer_chrome: false,
                });
                add_ellipsis_label(
                    &mut labels,
                    loc.hint_mouse,
                    cx0 + 196.0 * s,
                    heading_y,
                    (cw - 196.0 * s).max(80.0),
                    21.0 * s,
                    true,
                    false,
                    true,
                    false,
                );
                y += 25.0 * s;
                let m_top = y;
                let m_h = 136.0 * s;
                add_card(&mut cards, rect(cx0, m_top, cx0 + cw, m_top + m_h), 16.0 * s, false);
                y += 9.0 * s;

                let ms = loc.mouse_slots;
                let mouse_rows: [(usize, &str, Action); 8] = [
                    (0, ms[0], self.draft.mouse.left_click),
                    (4, ms[4], self.draft.mouse.wheel_up),
                    (1, ms[1], self.draft.mouse.left_double_click),
                    (5, ms[5], self.draft.mouse.wheel_down),
                    (2, ms[2], self.draft.mouse.right_click),
                    (6, ms[6], self.draft.mouse.side_up),
                    (3, ms[3], self.draft.mouse.middle_click),
                    (7, ms[7], self.draft.mouse.side_down),
                ];
                let inner_w = cw - 24.0 * s;
                let col_w = (inner_w - 18.0 * s) * 0.5;
                let mlbl_w = 110.0 * s;
                let mut mouse_triggers: Vec<(usize, D2D_RECT_F, Action)> = Vec::with_capacity(8);
                for (grid_i, (slot_id, lbl, act)) in mouse_rows.iter().enumerate() {
                    let col = grid_i % 2;
                    let row = grid_i / 2;
                    let rx = cx0 + 12.0 * s + col as f32 * (col_w + 18.0 * s);
                    let ry = y + row as f32 * 30.0 * s;
                    let trig_r = rect(rx + mlbl_w + 4.0 * s, ry, rx + col_w, ry + 26.0 * s);
                    let is_open = self.open_mouse_dropdown == Some(*slot_id);
                    mouse_triggers.push((*slot_id, trig_r, *act));
                    add_ellipsis_label(&mut labels, lbl, rx, ry, mlbl_w, 26.0 * s, true, false, true, false);
                    push_btn(
                        self,
                        &mut pills,
                        act.display(lang),
                        trig_r,
                        is_open,
                        BtnStyle::Dropdown { open: is_open },
                        HitId::ToggleMouseDropdown(*slot_id),
                        None,
                        true,
                    );
                    if let Some(last_pill) = pills.last_mut() {
                        last_pill.is_muted_none = *act == Action::None;
                    }
                }
                y = m_top + m_h + 10.0 * s;

                if let Some(open_slot) = self.open_mouse_dropdown {
                    if let Some(&(_, trig_raw, cur_act)) = mouse_triggers.iter().find(|(sid, _, _)| *sid == open_slot) {
                        let trig = shift_rect(trig_raw, content_dx);
                        let pad = 6.0 * s;
                        let gap_x = 4.0 * s;
                        let gap_y = 2.0 * s;
                        let item_h = 25.0 * s;
                        let cols = 2usize;
                        let rows = (MOUSE_ACTION_CHOICES.len() + cols - 1) / cols;
                        let menu_w = (trig.right - trig.left).max(296.0 * s);
                        let menu_h = pad * 2.0 + rows as f32 * item_h + (rows.saturating_sub(1)) as f32 * gap_y;
                        let menu_l = trig.left.clamp(
                            sheet_r.left + 6.0 * s,
                            (sheet_r.right - 6.0 * s - menu_w).max(sheet_r.left + 6.0 * s),
                        );
                        let avail_down = (oy + ph - 8.0 * s) - (trig.bottom + 4.0 * s);
                        let menu_t = if menu_h <= avail_down {
                            trig.bottom + 4.0 * s
                        } else {
                            (trig.top - 4.0 * s - menu_h).max(oy + 8.0 * s)
                        };
                        let menu_rect = rect(menu_l, menu_t, menu_l + menu_w, menu_t + menu_h);
                        let cell_w = (menu_w - pad * 2.0 - gap_x) * 0.5;
                        let mut dd_items = Vec::with_capacity(MOUSE_ACTION_CHOICES.len());
                        for (i, &choice) in MOUSE_ACTION_CHOICES.iter().enumerate() {
                            let col = i % cols;
                            let row = i / cols;
                            let ix = menu_l + pad + col as f32 * (cell_w + gap_x);
                            let iy = menu_t + pad + row as f32 * (item_h + gap_y);
                            let ir = rect(ix, iy, ix + cell_w, iy + item_h);
                            dd_items.push(DropdownItemDraw {
                                rect: ir,
                                label: choice.display(lang).to_string(),
                                selected: choice == cur_act,
                                hovered: pt_in(&ir, hx, hy),
                                is_muted_none: choice == Action::None,
                            });
                            priority_hits.push(HitZone {
                                rect: ir,
                                id: HitId::SelectMouseAction(open_slot, choice),
                            });
                        }
                        priority_hits.push(HitZone {
                            rect: menu_rect,
                            id: HitId::MouseDropdownBg,
                        });
                        for &(sid, tr, _) in &mouse_triggers {
                            priority_hits.push(HitZone {
                                rect: tr,
                                id: HitId::ToggleMouseDropdown(sid),
                            });
                        }
                        priority_hits.push(HitZone {
                            rect: rect(0.0, 0.0, self.vp_w, self.vp_h),
                            id: HitId::DismissMouseDropdown,
                        });
                        dropdown = Some(DropdownDraw {
                            menu_rect,
                            items: dd_items,
                        });
                    }
                }

                add_ellipsis_label(
                    &mut labels,
                    loc.lbl_hotkeys_hint,
                    cx0 + 4.0 * s,
                    y,
                    cw - 216.0 * s,
                    26.0 * s,
                    true,
                    false,
                    true,
                    false,
                );
                let sw_side = self.draft.general.swap_side_buttons;
                push_btn(
                    self,
                    &mut pills,
                    if sw_side { loc.btn_side_swapped } else { loc.btn_swap_side },
                    rect(cx0 + cw - 204.0 * s, y, cx0 + cw - 106.0 * s, y + 26.0 * s),
                    sw_side,
                    if sw_side { BtnStyle::Chip } else { BtnStyle::Action },
                    HitId::ToggleSwapSide,
                    None,
                    true,
                );
                push_btn(
                    self,
                    &mut pills,
                    loc.btn_reset_hotkeys,
                    rect(cx0 + cw - 98.0 * s, y, cx0 + cw, y + 26.0 * s),
                    false,
                    BtnStyle::Action,
                    HitId::ResetHotkeys,
                    None,
                    true,
                );
                y += 32.0 * s;

                let list_h = (sheet_r.bottom - y - 10.0 * s).max(110.0);
                let list_r = rect(cx0, y, cx0 + cw, y + list_h);
                add_card(&mut cards, list_r, 15.0 * s, false);

                let row_h = 28.0 * s;
                let max_vis = ((list_h - 10.0 * s) / row_h).floor().max(1.0) as usize;
                let max_scroll = KEYBOARD_EDIT_ACTIONS.len().saturating_sub(max_vis) as i32;
                self.hotkey_max_scroll = max_scroll;
                self.hotkey_scroll = self.hotkey_scroll.clamp(0, max_scroll);
                self.hotkey_scroll_spring.target =
                    self.hotkey_scroll_spring.target.clamp(0.0, max_scroll as f32);
                let start = self
                    .hotkey_scroll_spring
                    .val
                    .round()
                    .clamp(0.0, max_scroll as f32) as usize;
                let has_sb = max_scroll > 0;
                let row_right = if has_sb { cx0 + cw - 18.0 * s } else { cx0 + cw - 6.0 * s };

                for i in 0..max_vis {
                    let idx = start + i;
                    if idx >= KEYBOARD_EDIT_ACTIONS.len() {
                        break;
                    }
                    let act = KEYBOARD_EDIT_ACTIONS[idx];
                    let ry = y + 5.0 * s + i as f32 * row_h;
                    let rr = rect(cx0 + 6.0 * s, ry, row_right, ry + row_h - 2.0);
                    let is_cap = self.capturing_action == Some(act);
                    let hov = self.open_mouse_dropdown.is_none() && pt_in(&rr, hx, hy);
                    let bound = self.draft.key_for_action(act);
                    let disabled = bound.is_none() && !is_cap;
                    let key_str = if is_cap {
                        loc.key_press_new.to_string()
                    } else {
                        bound.unwrap_or_else(|| loc.key_disabled.to_string())
                    };
                    hotkey_rows.push((
                        shift_rect(rr, content_dx),
                        act.display(lang).to_string(),
                        key_str,
                        is_cap,
                        hov,
                        disabled,
                    ));
                    self.hits.push(HitZone {
                        rect: rr,
                        id: HitId::CaptureKey(act),
                    });
                }

                if has_sb {
                    let sb_track = rect(cx0 + cw - 12.0 * s, list_r.top + 8.0 * s, cx0 + cw - 6.0 * s, list_r.bottom - 8.0 * s);
                    let sb_hit = rect(cx0 + cw - 18.0 * s, list_r.top + 4.0 * s, cx0 + cw - 2.0 * s, list_r.bottom - 4.0 * s);
                    self.hotkey_sb_rect = sb_track;
                    let tr_h = (sb_track.bottom - sb_track.top).max(16.0);
                    let min_th = (24.0 * s).min(tr_h);
                    let th_h = (tr_h * (max_vis as f32 / KEYBOARD_EDIT_ACTIONS.len() as f32)).clamp(min_th, tr_h);
                    let frac = (self.hotkey_scroll_spring.val / max_scroll.max(1) as f32).clamp(0.0, 1.0);
                    let th_y = sb_track.top + (tr_h - th_h) * frac;
                    let sb_thumb = rect(sb_track.left, th_y, sb_track.right, th_y + th_h);
                    let sb_hot = self.open_mouse_dropdown.is_none()
                        && (pt_in(&sb_hit, hx, hy) || self.dragging_hotkey_sb);
                    hotkey_sb_draw = Some((shift_rect(sb_track, content_dx), shift_rect(sb_thumb, content_dx), sb_hot));
                    self.hits.push(HitZone {
                        rect: sb_hit,
                        id: HitId::HotkeyScrollbar,
                    });
                }
            }

            PrefsTab::Associations => {
                add_heading(&mut labels, loc.heading_system, &mut y);
                let c1_top = y;
                let c1_h = 124.0 * s;
                add_card(&mut cards, rect(cx0, c1_top, cx0 + cw, c1_top + c1_h), 16.0 * s, false);
                y += 10.0 * s;
                let v_ctx = self.ctx_menu_on;
                let v_def = self.default_app_on;
                let v_th = self.shell_thumbs_on;
                push_switch(self, &mut switches, loc.sw_ctx_menu, v_ctx, HitId::ToggleCtxMenu, &mut y);
                push_switch(self, &mut switches, loc.sw_default_app, v_def, HitId::ToggleDefaultApp, &mut y);
                push_switch(self, &mut switches, loc.sw_shell_thumbs, v_th, HitId::ToggleShellThumbs, &mut y);
                y = c1_top + c1_h + 16.0 * s;

                push_btn(
                    self,
                    &mut pills,
                    loc.btn_win_default_apps,
                    rect(cx0, y, cx0 + 216.0 * s, y + 34.0 * s),
                    false,
                    BtnStyle::Primary,
                    HitId::OpenWinDefaultApps,
                    None,
                    true,
                );
                push_btn(
                    self,
                    &mut pills,
                    loc.btn_refresh_thumbs,
                    rect(cx0 + 226.0 * s, y, cx0 + 408.0 * s, y + 34.0 * s),
                    false,
                    BtnStyle::Action,
                    HitId::RefreshShellThumbs,
                    None,
                    true,
                );
                y += 50.0 * s;

                add_card(&mut cards, rect(cx0, y, cx0 + cw, y + 92.0 * s), 16.0 * s, false);
                add_para(
                    &mut labels,
                    loc.system_desc,
                    cx0 + 14.0 * s,
                    y + 11.0 * s,
                    cw - 28.0 * s,
                    72.0 * s,
                    true,
                    true,
                );
            }

            PrefsTab::PropertiesAbout => {
                add_heading(&mut labels, loc.heading_props_about, &mut y);

                let about_h = 92.0 * s;
                let action_h = 30.0 * s;
                let footer_reserve = about_h + action_h + 22.0 * s;

                if self.props.has_image && !self.props.groups.is_empty() {
                    let row_h = 23.0 * s;
                    let max_y = sheet_r.bottom - footer_reserve;
                    for grp in &self.props.groups {
                        if y + 46.0 * s > max_y {
                            break;
                        }
                        let card_h = (27.0 * s + grp.rows.len() as f32 * row_h + 5.0 * s).min(max_y - y);
                        let card_r = rect(cx0, y, cx0 + cw, y + card_h);
                        add_card(&mut cards, card_r, 14.0 * s, false);

                        add_label(&mut labels, grp.title, cx0 + 14.0 * s, y + 4.0 * s, cw - 28.0 * s, 20.0 * s, true, false, true);
                        let mut ry = y + 26.0 * s;
                        for (ri, (k, v)) in grp.rows.iter().enumerate() {
                            if ry + row_h > card_r.bottom - 2.0 * s {
                                break;
                            }
                            if ri > 0 {
                                prop_dividers.push((cx0 + 14.0 * s + content_dx, cx0 + cw - 14.0 * s + content_dx, ry));
                            }
                            add_ellipsis_label(&mut labels, k, cx0 + 14.0 * s, ry, 86.0 * s, row_h, true, false, true, false);
                            add_ellipsis_label(&mut labels, v, cx0 + 104.0 * s, ry, cw - 118.0 * s, row_h, false, false, true, false);
                            ry += row_h;
                        }
                        y += card_h + 8.0 * s;
                    }
                } else {
                    let empty_h = 84.0 * s;
                    add_card(&mut cards, rect(cx0, y, cx0 + cw, y + empty_h), 16.0 * s, false);
                    add_para(
                        &mut labels,
                        loc.prop_empty_long,
                        cx0 + 16.0 * s,
                        y + 18.0 * s,
                        cw - 32.0 * s,
                        50.0 * s,
                        true,
                        true,
                    );
                    y += empty_h + 12.0 * s;
                }

                let act_y = y.min(sheet_r.bottom - about_h - action_h - 14.0 * s);
                let mut bx = cx0;
                let abw = 122.0 * s;
                if self.props.has_image {
                    push_btn(self, &mut pills, loc.btn_copy_props, rect(bx, act_y, bx + abw, act_y + action_h), false, BtnStyle::Action, HitId::CopyPropsText, None, true);
                    bx += abw + 8.0 * s;
                }
                if self.props.file_path.is_some() {
                    push_btn(self, &mut pills, loc.btn_reveal_file, rect(bx, act_y, bx + abw, act_y + action_h), false, BtnStyle::Action, HitId::RevealPropFile, None, true);
                    bx += abw + 8.0 * s;
                }
                push_btn(self, &mut pills, loc.btn_open_exe_dir, rect(bx, act_y, bx + abw, act_y + action_h), false, BtnStyle::Action, HitId::OpenExeDir, None, true);

                // Dedicated About & One-Click Update Card
                let about_y = (act_y + action_h + 10.0 * s).min(sheet_r.bottom - about_h - 4.0 * s);
                let about_card = rect(cx0, about_y, cx0 + cw, about_y + about_h);
                add_card(&mut cards, about_card, 15.0 * s, false);

                let line1 = format!(
                    "{} v{} · {}",
                    loc.app_title_blank,
                    env!("CARGO_PKG_VERSION"),
                    loc.about_line1_tail
                );
                add_ellipsis_label(
                    &mut labels,
                    &line1,
                    cx0 + 14.0 * s,
                    about_y + 8.0 * s,
                    cw - 28.0 * s,
                    22.0 * s,
                    false,
                    false,
                    true,
                    false,
                );

                let upd_state = self.updater.state();
                let (line2, line2_ok) = match &upd_state {
                    UpdateState::Idle => (loc.about_line2.to_string(), false),
                    UpdateState::Checking => (loc.upd_checking.to_string(), false),
                    UpdateState::UpToDate { current } => {
                        (format!("{} (v{current})", loc.upd_up_to_date), true)
                    }
                    UpdateState::Available(info) => (
                        format!(
                            "{}{}{}",
                            loc.upd_available_prefix, info.tag, loc.upd_available_suffix
                        ),
                        true,
                    ),
                    UpdateState::Downloading { version, pct } => (
                        format!("{}v{version} ... {pct}%", loc.upd_downloading_prefix),
                        true,
                    ),
                    UpdateState::Applying { .. } => (loc.upd_applying.to_string(), true),
                    UpdateState::Error(e) => (format!("{}{e}", loc.upd_failed_prefix), false),
                };
                add_ellipsis_label(
                    &mut labels,
                    &line2,
                    cx0 + 14.0 * s,
                    about_y + 30.0 * s,
                    cw - 28.0 * s,
                    20.0 * s,
                    !line2_ok,
                    line2_ok,
                    true,
                    false,
                );

                let btn_y = about_y + 56.0 * s;
                let btn_h = 28.0 * s;
                let mut ubx = cx0 + 14.0 * s;
                let gh_w = 114.0 * s;
                push_btn(
                    self,
                    &mut pills,
                    loc.btn_github,
                    rect(ubx, btn_y, ubx + gh_w, btn_y + btn_h),
                    false,
                    BtnStyle::Action,
                    HitId::OpenGithub,
                    None,
                    true,
                );
                ubx += gh_w + 8.0 * s;

                match &upd_state {
                    UpdateState::Available(info) => {
                        let upd_lbl = format!("{} {}", loc.btn_update_now, info.tag);
                        let uw = 152.0 * s;
                        push_btn(
                            self,
                            &mut pills,
                            &upd_lbl,
                            rect(ubx, btn_y, ubx + uw, btn_y + btn_h),
                            false,
                            BtnStyle::Primary,
                            HitId::StartUpdate,
                            None,
                            true,
                        );
                        ubx += uw + 8.0 * s;
                        let rn_w = 112.0 * s;
                        push_btn(
                            self,
                            &mut pills,
                            loc.btn_release_notes,
                            rect(ubx, btn_y, ubx + rn_w, btn_y + btn_h),
                            false,
                            BtnStyle::Action,
                            HitId::OpenReleaseNotes,
                            None,
                            true,
                        );
                    }
                    UpdateState::Checking => {
                        let cw_btn = 120.0 * s;
                        push_btn(
                            self,
                            &mut pills,
                            loc.btn_checking_update,
                            rect(ubx, btn_y, ubx + cw_btn, btn_y + btn_h),
                            true,
                            BtnStyle::Chip,
                            HitId::CheckUpdate,
                            None,
                            true,
                        );
                    }
                    UpdateState::Downloading { pct, .. } => {
                        let lbl = format!("{} {pct}%", loc.btn_updating);
                        let cw_btn = 142.0 * s;
                        push_btn(
                            self,
                            &mut pills,
                            &lbl,
                            rect(ubx, btn_y, ubx + cw_btn, btn_y + btn_h),
                            true,
                            BtnStyle::Chip,
                            HitId::CheckUpdate,
                            None,
                            true,
                        );
                    }
                    UpdateState::Applying { .. } => {
                        let cw_btn = 132.0 * s;
                        push_btn(
                            self,
                            &mut pills,
                            loc.btn_updating,
                            rect(ubx, btn_y, ubx + cw_btn, btn_y + btn_h),
                            true,
                            BtnStyle::Chip,
                            HitId::CheckUpdate,
                            None,
                            true,
                        );
                    }
                    UpdateState::Idle | UpdateState::UpToDate { .. } | UpdateState::Error(_) => {
                        let cw_btn = 124.0 * s;
                        push_btn(
                            self,
                            &mut pills,
                            loc.btn_check_update,
                            rect(ubx, btn_y, ubx + cw_btn, btn_y + btn_h),
                            false,
                            BtnStyle::Action,
                            HitId::CheckUpdate,
                            None,
                            true,
                        );
                    }
                }
            }
        }

        // 4. Bottom Footer Action Pills
        let foot_y = oy + ph - foot_h;
        let b_top = foot_y + 10.0 * s;
        let b_bot = foot_y + 40.0 * s;
        let status_copy = self.status_note.clone();
        push_btn(self, &mut pills, loc.btn_defaults, rect(ox + 20.0 * s, b_top, ox + 104.0 * s, b_bot), false, BtnStyle::Action, HitId::ResetAllDefaults, None, false);
        push_btn(self, &mut pills, loc.btn_import, rect(ox + 110.0 * s, b_top, ox + 194.0 * s, b_bot), false, BtnStyle::Action, HitId::ImportConfig, None, false);
        push_btn(self, &mut pills, loc.btn_export, rect(ox + 200.0 * s, b_top, ox + 284.0 * s, b_bot), false, BtnStyle::Action, HitId::ExportConfig, None, false);
        if !status_copy.is_empty() {
            add_ellipsis_label(
                &mut labels,
                &status_copy,
                ox + 292.0 * s,
                b_top,
                (pw - 596.0 * s).max(60.0),
                30.0 * s,
                true,
                false,
                false,
                true,
            );
        }
        push_btn(self, &mut pills, loc.btn_ok, rect(ox + pw - 294.0 * s, b_top, ox + pw - 208.0 * s, b_bot), false, BtnStyle::Primary, HitId::Ok, None, false);
        push_btn(self, &mut pills, loc.btn_cancel, rect(ox + pw - 200.0 * s, b_top, ox + pw - 114.0 * s, b_bot), false, BtnStyle::Action, HitId::Cancel, None, false);
        push_btn(self, &mut pills, loc.btn_apply, rect(ox + pw - 106.0 * s, b_top, ox + pw - 20.0 * s, b_bot), false, BtnStyle::Action, HitId::Apply, None, false);

        if !priority_hits.is_empty() {
            priority_hits.append(&mut self.hits);
            self.hits = priority_hits;
        }

        self.prepared = Some(PreparedLayout {
            ox,
            oy,
            pw,
            s,
            tab_bar,
            active_tab_r,
            sheet_r,
            close_r_draw,
            close_hov,
            close_h,
            hovered_tab,
            foot_y,
            cards,
            pills,
            swatches,
            switches,
            labels,
            seg_sliders,
            glass_sliders,
            hotkey_rows,
            hotkey_sb_draw,
            prop_dividers,
            dropdown,
        });

        quads
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_d2d(
        &mut self,
        rt: &ID2D1RenderTarget,
        dw: &IDWriteFactory,
        is_glass: bool,
        backdrop_is_light: bool,
        card_is_dark: bool,
        accent_rgb: [f32; 3],
        accent_fg_dark: bool,
        _has_image: bool,
    ) {
        let Some(ref p) = self.prepared else {
            return;
        };
        let lang = self.lang();
        let loc = strings(lang);
        let need_key = PrefsFonts::dpi_key_for(p.s);
        if self.fonts.as_ref().map(|f| (f.dpi_key, f.lang)) != Some((need_key, lang)) {
            self.fonts = PrefsFonts::create(dw, p.s, lang);
        }
        let Some(ref fonts) = self.fonts else {
            return;
        };

        let s = p.s;
        let ca = self.tab_enter.val.clamp(0.15, 1.0);
        let tab_active_idx = self.tab as usize;

        // Adaptive polarity flags (identical whether opened from blank welcome page or over an opened image)
        let glass_light = is_glass && backdrop_is_light;
        let dark_surface = if is_glass { !glass_light } else { card_is_dark };
        let outer_light = backdrop_is_light;

        let acc_hov = [
            (accent_rgb[0] + 0.08).min(1.0),
            (accent_rgb[1] + 0.08).min(1.0),
            (accent_rgb[2] + 0.08).min(1.0),
        ];

        unsafe {
            let Ok(sheet_card) = rt.CreateSolidColorBrush(
                &if dark_surface { c(28, 31, 40, 0.96) } else { c(255, 255, 255, 0.96) },
                None,
            ) else { return; };
            let Ok(tabbar_card) = rt.CreateSolidColorBrush(
                &if dark_surface { c(28, 31, 40, 0.93) } else { c(255, 255, 255, 0.93) },
                None,
            ) else { return; };
            let Ok(card_shadow) = rt.CreateSolidColorBrush(
                &if dark_surface { c(0, 0, 0, 0.32) } else { c(15, 23, 42, 0.11) },
                None,
            ) else { return; };
            let Ok(card_inset) = rt.CreateSolidColorBrush(
                &if is_glass {
                    if glass_light { c(15, 23, 42, 0.048 * ca) } else { c(255, 255, 255, 0.055 * ca) }
                } else if dark_surface {
                    c(38, 43, 54, 0.96 * ca)
                } else {
                    c(243, 245, 248, 0.96 * ca)
                },
                None,
            ) else { return; };
            let Ok(card_border) = rt.CreateSolidColorBrush(
                &if is_glass {
                    if glass_light { c(15, 23, 42, 0.11 * ca) } else { c(255, 255, 255, 0.095 * ca) }
                } else if dark_surface {
                    c(255, 255, 255, 0.09 * ca)
                } else {
                    c(15, 23, 42, 0.07 * ca)
                },
                None,
            ) else { return; };
            let Ok(chrome_border) = rt.CreateSolidColorBrush(
                &if dark_surface { c(255, 255, 255, 0.12) } else { c(15, 23, 42, 0.11) },
                None,
            ) else { return; };
            let Ok(seg_bg) = rt.CreateSolidColorBrush(
                &if is_glass {
                    if glass_light { c(15, 23, 42, 0.08 * ca) } else { c(255, 255, 255, 0.085 * ca) }
                } else if dark_surface {
                    c(20, 23, 32, ca)
                } else {
                    c(231, 235, 241, ca)
                },
                None,
            ) else { return; };
            let Ok(seg_active) = rt.CreateSolidColorBrush(
                &if is_glass {
                    if glass_light { c(255, 255, 255, 0.88 * ca) } else { c(255, 255, 255, 0.22 * ca) }
                } else if dark_surface {
                    c(56, 64, 80, ca)
                } else {
                    c(255, 255, 255, ca)
                },
                None,
            ) else { return; };
            let Ok(pill_bg) = rt.CreateSolidColorBrush(
                &if is_glass {
                    if glass_light { c(255, 255, 255, 0.72) } else { c(255, 255, 255, 0.10) }
                } else if dark_surface {
                    c(44, 50, 62, 0.94)
                } else {
                    c(255, 255, 255, 0.94)
                },
                None,
            ) else { return; };
            let Ok(pill_hov) = rt.CreateSolidColorBrush(
                &if is_glass {
                    if glass_light { c(255, 255, 255, 0.92) } else { c(255, 255, 255, 0.18) }
                } else if dark_surface {
                    c(56, 64, 79, 0.98)
                } else {
                    c(241, 243, 247, 0.98)
                },
                None,
            ) else { return; };
            let Ok(primary_bg) = rt.CreateSolidColorBrush(&cf(accent_rgb, 1.0), None) else { return; };
            let Ok(primary_hov) = rt.CreateSolidColorBrush(&cf(acc_hov, 1.0), None) else { return; };
            let Ok(primary_fg) = rt.CreateSolidColorBrush(
                &if accent_fg_dark { c(15, 23, 42, 0.98) } else { c(255, 255, 255, 0.98) },
                None,
            ) else { return; };
            let Ok(chip_active_bg) = rt.CreateSolidColorBrush(&cf(accent_rgb, ca), None) else { return; };
            let Ok(chip_active_fg) = rt.CreateSolidColorBrush(
                &if accent_fg_dark { c(15, 23, 42, ca) } else { c(255, 255, 255, ca) },
                None,
            ) else { return; };
            let Ok(danger_fg) = rt.CreateSolidColorBrush(
                &if dark_surface { c(252, 165, 165, ca) } else { c(220, 38, 38, ca) },
                None,
            ) else { return; };
            let Ok(ok_green) = rt.CreateSolidColorBrush(
                &if dark_surface { c(74, 222, 128, ca) } else { c(21, 128, 61, ca) },
                None,
            ) else { return; };
            let Ok(white_br) = rt.CreateSolidColorBrush(&c(255, 255, 255, 0.98), None) else { return; };
            let Ok(outer_br) = rt.CreateSolidColorBrush(
                &if outer_light { c(24, 32, 44, 0.96) } else { c(255, 255, 255, 0.98) },
                None,
            ) else { return; };
            let Ok(ink_br) = rt.CreateSolidColorBrush(
                &if dark_surface { c(248, 250, 252, 0.98) } else { c(17, 24, 39, 0.96) },
                None,
            ) else { return; };
            let Ok(ink_c) = rt.CreateSolidColorBrush(
                &if dark_surface { c(248, 250, 252, 0.98 * ca) } else { c(17, 24, 39, 0.96 * ca) },
                None,
            ) else { return; };
            let Ok(muted_br) = rt.CreateSolidColorBrush(
                &if dark_surface { c(203, 213, 225, 0.78) } else { c(92, 102, 116, 0.94) },
                None,
            ) else { return; };
            let Ok(muted_c) = rt.CreateSolidColorBrush(
                &if dark_surface { c(203, 213, 225, 0.78 * ca) } else { c(92, 102, 116, 0.94 * ca) },
                None,
            ) else { return; };
            let Ok(row_hov) = rt.CreateSolidColorBrush(
                &if dark_surface { c(255, 255, 255, 0.06 * ca) } else { c(15, 23, 42, 0.045 * ca) },
                None,
            ) else { return; };
            let Ok(divider_br) = rt.CreateSolidColorBrush(
                &if dark_surface { c(255, 255, 255, 0.10 * ca) } else { c(15, 23, 42, 0.08 * ca) },
                None,
            ) else { return; };
            let Ok(knob_br) = rt.CreateSolidColorBrush(&c(255, 255, 255, ca), None) else { return; };

            let sh_a = if is_glass && !glass_light { 0.24 } else { 0.0 };
            let outer_sh = if outer_light { 0.0 } else { 0.32 };

            // LightCard / DarkCard floating surfaces
            if !is_glass {
                let tab_sh = rect(p.tab_bar.left, p.tab_bar.top + 3.0 * s, p.tab_bar.right, p.tab_bar.bottom + 4.0 * s);
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tab_sh, radiusX: 21.0 * s, radiusY: 21.0 * s }, &card_shadow);
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: p.tab_bar, radiusX: 21.0 * s, radiusY: 21.0 * s }, &tabbar_card);
                rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: p.tab_bar, radiusX: 21.0 * s, radiusY: 21.0 * s }, &chrome_border, 1.0, None);
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: p.active_tab_r, radiusX: 16.0 * s, radiusY: 16.0 * s }, &primary_bg);

                let sheet_sh = rect(p.sheet_r.left, p.sheet_r.top + 4.0 * s, p.sheet_r.right, p.sheet_r.bottom + 5.0 * s);
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sheet_sh, radiusX: 19.0 * s, radiusY: 19.0 * s }, &card_shadow);
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: p.sheet_r, radiusX: 19.0 * s, radiusY: 19.0 * s }, &sheet_card);
                rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: p.sheet_r, radiusX: 19.0 * s, radiusY: 19.0 * s }, &chrome_border, 1.0, None);
            }

            // Header Title
            draw_glass_text(
                rt,
                loc.prefs_header,
                &fonts.fmt_header,
                &rect(p.ox + 24.0 * s, p.oy + 10.0 * s, p.ox + p.pw - 64.0 * s, p.oy + 38.0 * s),
                &outer_br,
                outer_sh,
                s,
            );

            // Close Button
            let cr_rad = (p.close_r_draw.bottom - p.close_r_draw.top) * 0.5;
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: p.close_r_draw, radiusX: cr_rad, radiusY: cr_rad },
                if p.close_hov || p.close_h > 0.3 { &pill_hov } else { &pill_bg },
            );
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: p.close_r_draw, radiusX: cr_rad, radiusY: cr_rad },
                &chrome_border,
                1.0,
                None,
            );
            let ccx = (p.close_r_draw.left + p.close_r_draw.right) * 0.5;
            let ccy = (p.close_r_draw.top + p.close_r_draw.bottom) * 0.5;
            let cd = 4.3 * s;
            let x_br = if p.close_hov { &ink_br } else { &muted_br };
            rt.DrawLine(D2D_POINT_2F { x: ccx - cd, y: ccy - cd }, D2D_POINT_2F { x: ccx + cd, y: ccy + cd }, x_br, 1.5 * s, None);
            rt.DrawLine(D2D_POINT_2F { x: ccx + cd, y: ccy - cd }, D2D_POINT_2F { x: ccx - cd, y: ccy + cd }, x_br, 1.5 * s, None);

            // Tab Labels
            for (idx, lbl) in loc.tabs.iter().enumerate() {
                let tr = tab_slot_rect(p.ox, p.oy, p.pw, s, idx);
                let active = idx == tab_active_idx;
                let hov = p.hovered_tab == Some(idx);
                let tab_br = if active {
                    if is_glass {
                        &ink_br
                    } else {
                        &primary_fg
                    }
                } else if hov {
                    &ink_br
                } else {
                    &muted_br
                };
                draw_glass_text(
                    rt,
                    lbl,
                    if active { &fonts.fmt_tab_bold } else { &fonts.fmt_tab },
                    &tr,
                    tab_br,
                    sh_a,
                    s,
                );
            }

            // Cards & Segmented Tracks
            for cd in &p.cards {
                let rr = D2D1_ROUNDED_RECT { rect: cd.rect, radiusX: cd.radius, radiusY: cd.radius };
                rt.FillRoundedRectangle(&rr, if cd.is_track { &seg_bg } else { &card_inset });
                rt.DrawRoundedRectangle(&rr, &card_border, 1.0, None);
            }

            // Segmented Sliders
            for (sr, rad) in &p.seg_sliders {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: *sr, radiusX: *rad, radiusY: *rad },
                    &seg_active,
                );
            }

            // Continuous Liquid Glass Optical Sliders (折射 / 色散 / 磨砂 / 浓度)
            for sl in &p.glass_sliders {
                draw_glass_text(rt, &sl.label, &fonts.fmt_small, &sl.label_rect, &muted_c, sh_a * 0.35 * ca, s);
                draw_glass_text(rt, &sl.val_text, &fonts.fmt_center, &sl.val_rect, &ink_c, sh_a * 0.35 * ca, s);
                let tr = sl.track;
                let rad = (tr.bottom - tr.top) * 0.5;
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr, radiusX: rad, radiusY: rad }, &seg_bg);
                let tr_w = (tr.right - tr.left).max(0.0);
            let fill_w = (tr_w * sl.fill_frac).clamp(0.0, tr_w);
                if fill_w > 1.0 {
                    let fr = rect(tr.left, tr.top, tr.left + fill_w, tr.bottom);
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fr, radiusX: rad, radiusY: rad }, &primary_bg);
                }
                let knob_x = tr.left + fill_w;
                let knob_y = (tr.top + tr.bottom) * 0.5;
                let knob_r = if sl.dragging { 7.6 * s } else if sl.hovered { 6.8 * s } else { 5.8 * s };
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: knob_x, y: knob_y },
                    radiusX: knob_r,
                    radiusY: knob_r,
                };
                rt.FillEllipse(&ell, &knob_br);
                rt.DrawEllipse(&ell, &primary_bg, if sl.dragging { 2.0 * s } else { 1.4 * s }, None);
            }

            // Labels
            for l in &p.labels {
                let fmt = if l.title {
                    &fonts.fmt_title
                } else if l.para {
                    &fonts.fmt_para
                } else if l.align_right {
                    &fonts.fmt_right
                } else if l.ellipsis {
                    &fonts.fmt_ellipsis
                } else if l.muted {
                    &fonts.fmt_small
                } else {
                    &fonts.fmt_body
                };
                let br = if l.outer_chrome {
                    &outer_br
                } else if l.ok {
                    &ok_green
                } else if l.muted {
                    &muted_c
                } else {
                    &ink_c
                };
                draw_glass_text(
                    rt,
                    &l.text,
                    fmt,
                    &l.rect,
                    br,
                    if l.outer_chrome { outer_sh } else { sh_a * 0.45 * ca },
                    s,
                );
            }

            // Color Swatches
            for sw in &p.swatches {
                let r = sw.radius * (1.0 + sw.hover_amt * 0.14);
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: sw.cx, y: sw.cy },
                    radiusX: r,
                    radiusY: r,
                };
                if let Ok(br) = rt.CreateSolidColorBrush(&c(sw.rgb[0], sw.rgb[1], sw.rgb[2], ca), None) {
                    rt.FillEllipse(&ell, &br);
                    if sw.selected {
                        let outer_ell = D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: sw.cx, y: sw.cy },
                            radiusX: r + 3.0 * s,
                            radiusY: r + 3.0 * s,
                        };
                        rt.DrawEllipse(&outer_ell, &br, 2.0 * s, None);
                        rt.DrawEllipse(&ell, &white_br, 1.4 * s, None);
                    } else if sw.hovered {
                        rt.DrawEllipse(&ell, &ink_br, 1.2 * s, None);
                    }
                }
            }

            // Property Group Dividers
            for &(x0, x1, dy) in &p.prop_dividers {
                rt.DrawLine(D2D_POINT_2F { x: x0, y: dy }, D2D_POINT_2F { x: x1, y: dy }, &divider_br, 0.8, None);
            }

            // Spring Toggle Switches (uses custom accent color!)
            for sw in &p.switches {
                if sw.hovered {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: sw.row, radiusX: 8.0 * s, radiusY: 8.0 * s },
                        &row_hov,
                    );
                }
                draw_glass_text(
                    rt,
                    &sw.label,
                    &fonts.fmt_body,
                    &rect(sw.row.left + 4.0 * s, sw.row.top, sw.track.left - 10.0 * s, sw.row.bottom),
                    &ink_c,
                    sh_a * 0.35 * ca,
                    s,
                );
                let t = sw.progress.clamp(0.0, 1.0);
                let tr_rad = (sw.track.bottom - sw.track.top) * 0.5;
                let off_rgb = if dark_surface { [0.42f32, 0.46, 0.54] } else { [0.80, 0.83, 0.87] };
                let off_a = if is_glass { 0.28 } else { 1.0 };
                let tr_col = D2D1_COLOR_F {
                    r: off_rgb[0] * (1.0 - t) + accent_rgb[0] * t,
                    g: off_rgb[1] * (1.0 - t) + accent_rgb[1] * t,
                    b: off_rgb[2] * (1.0 - t) + accent_rgb[2] * t,
                    a: (off_a * (1.0 - t) + 1.0 * t) * ca,
                };
                if let Ok(tr_br) = rt.CreateSolidColorBrush(&tr_col, None) {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: sw.track, radiusX: tr_rad, radiusY: tr_rad },
                        &tr_br,
                    );
                }
                let knob_r = tr_rad - 2.2 * s;
                let travel = (sw.track.right - sw.track.left) - tr_rad * 2.0;
                let knob_x = sw.track.left + tr_rad + travel * sw.progress.clamp(-0.04, 1.04);
                let knob_y = (sw.track.top + sw.track.bottom) * 0.5;
                let transit = (4.0 * t * (1.0 - t)).clamp(0.0, 1.0);
                let stretch = transit * 0.30 + sw.press_amt.clamp(0.0, 1.0) * 0.24;
                let half_w = knob_r * (1.0 + stretch);
                let kr = D2D_RECT_F {
                    left: (knob_x - half_w).max(sw.track.left + 2.2 * s),
                    top: knob_y - knob_r,
                    right: (knob_x + half_w).min(sw.track.right - 2.2 * s),
                    bottom: knob_y + knob_r,
                };
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: kr, radiusX: knob_r, radiusY: knob_r },
                    &knob_br,
                );
            }

            // Pills, Chips, Segments & Action Buttons
            for pl in &p.pills {
                let sc = match pl.style {
                    BtnStyle::Segment => 1.0 - pl.press_amt * 0.045,
                    _ => 1.0 + pl.hover_amt * 0.03 - pl.press_amt * 0.06,
                };
                let pr = scale_rect(pl.rect, sc, sc);
                let rad = (pr.bottom - pr.top) * 0.5;
                let rr = D2D1_ROUNDED_RECT { rect: pr, radiusX: rad, radiusY: rad };
                match pl.style {
                    BtnStyle::Segment => {
                        if pl.seg_track.is_none() && pl.selected {
                            rt.FillRoundedRectangle(&rr, &seg_active);
                        } else if !pl.selected && pl.hover_amt > 0.02 {
                            let hc = if dark_surface {
                                c(255, 255, 255, 0.07 * pl.hover_amt * ca)
                            } else {
                                c(15, 23, 42, 0.05 * pl.hover_amt * ca)
                            };
                            if let Ok(hb) = rt.CreateSolidColorBrush(&hc, None) {
                                rt.FillRoundedRectangle(&rr, &hb);
                            }
                        }
                        draw_glass_text(
                            rt,
                            &pl.label,
                            if pl.selected { &fonts.fmt_center_bold } else { &fonts.fmt_center },
                            &pr,
                            if pl.selected || pl.hovered { &ink_c } else { &muted_c },
                            0.0,
                            s,
                        );
                    }
                    BtnStyle::Chip => {
                        if pl.selected {
                            rt.FillRoundedRectangle(&rr, &chip_active_bg);
                        } else {
                            let col = if dark_surface {
                                c(255, 255, 255, (0.09 + 0.07 * pl.hover_amt + 0.05 * pl.press_amt).clamp(0.0, 0.24) * ca)
                            } else if pl.hovered || pl.hover_amt > 0.3 {
                                c(226, 232, 240, ca)
                            } else {
                                c(236, 240, 246, ca)
                            };
                            if let Ok(cb) = rt.CreateSolidColorBrush(&col, None) {
                                rt.FillRoundedRectangle(&rr, &cb);
                            }
                        }
                        draw_glass_text(
                            rt,
                            &pl.label,
                            if pl.selected { &fonts.fmt_center_bold } else { &fonts.fmt_center },
                            &pr,
                            if pl.selected { &chip_active_fg } else if pl.hovered { &ink_c } else { &muted_c },
                            0.0,
                            s,
                        );
                    }
                    BtnStyle::Action => {
                        let on_footer = pl.rect.top >= p.foot_y;
                        let col = if is_glass {
                            if glass_light {
                                c(255, 255, 255, (0.68 + 0.22 * pl.hover_amt).clamp(0.0, 0.94))
                            } else {
                                c(255, 255, 255, (0.10 + 0.07 * pl.hover_amt + 0.06 * pl.press_amt).clamp(0.0, 0.26))
                            }
                        } else if dark_surface {
                            if pl.hovered || pl.hover_amt > 0.3 {
                                c(58, 66, 82, 0.98)
                            } else if on_footer {
                                c(34, 38, 48, 0.94)
                            } else {
                                c(46, 52, 66, 0.96)
                            }
                        } else if on_footer {
                            if pl.hovered || pl.hover_amt > 0.3 { c(255, 255, 255, 0.99) } else { c(255, 255, 255, 0.92) }
                        } else if pl.hovered || pl.hover_amt > 0.3 {
                            c(229, 233, 239, 1.0)
                        } else {
                            c(241, 243, 246, 1.0)
                        };
                        if let Ok(ab) = rt.CreateSolidColorBrush(&col, None) {
                            rt.FillRoundedRectangle(&rr, &ab);
                        }
                        rt.DrawRoundedRectangle(&rr, &chrome_border, 1.0, None);
                        draw_glass_text(rt, &pl.label, &fonts.fmt_center, &pr, &ink_br, 0.0, s);
                    }
                    BtnStyle::Primary => {
                        rt.FillRoundedRectangle(
                            &rr,
                            if pl.hovered || pl.hover_amt > 0.35 { &primary_hov } else { &primary_bg },
                        );
                        draw_glass_text(rt, &pl.label, &fonts.fmt_center_bold, &pr, &primary_fg, 0.0, s);
                    }
                    BtnStyle::Dropdown { open } => {
                        let dr_rad = 8.0 * s;
                        let dr_rr = D2D1_ROUNDED_RECT {
                            rect: pl.rect,
                            radiusX: dr_rad,
                            radiusY: dr_rad,
                        };
                        let col = if is_glass {
                            if glass_light {
                                c(255, 255, 255, if open || pl.hovered { 0.90 } else { 0.72 })
                            } else {
                                c(255, 255, 255, if open { 0.22 } else if pl.hovered { 0.16 } else { 0.10 })
                            }
                        } else if dark_surface {
                            if open {
                                c(56, 65, 82, 0.98)
                            } else if pl.hovered {
                                c(52, 60, 76, 0.98)
                            } else {
                                c(44, 50, 64, 0.96)
                            }
                        } else if open {
                            c(255, 255, 255, 1.0)
                        } else if pl.hovered {
                            c(244, 246, 250, 1.0)
                        } else {
                            c(255, 255, 255, 0.96)
                        };
                        if let Ok(db) = rt.CreateSolidColorBrush(&col, None) {
                            rt.FillRoundedRectangle(&dr_rr, &db);
                        }
                        rt.DrawRoundedRectangle(
                            &dr_rr,
                            if open { &primary_bg } else { &chrome_border },
                            if open { 1.4 * s } else { 1.0 },
                            None,
                        );
                        let is_none = pl.is_muted_none;
                        draw_glass_text(
                            rt,
                            &pl.label,
                            &fonts.fmt_ellipsis,
                            &rect(
                                pl.rect.left + 11.0 * s,
                                pl.rect.top,
                                pl.rect.right - 25.0 * s,
                                pl.rect.bottom,
                            ),
                            if is_none { &muted_br } else { &ink_br },
                            0.0,
                            s,
                        );
                        let ch_x = pl.rect.right - 13.0 * s;
                        let ch_y = (pl.rect.top + pl.rect.bottom) * 0.5;
                        let ch_w = 3.6 * s;
                        let ch_h = 2.0 * s;
                        let ch_br = if open {
                            &primary_bg
                        } else if pl.hovered {
                            &ink_br
                        } else {
                            &muted_br
                        };
                        if open {
                            rt.DrawLine(
                                D2D_POINT_2F { x: ch_x - ch_w, y: ch_y + ch_h * 0.55 },
                                D2D_POINT_2F { x: ch_x, y: ch_y - ch_h * 0.95 },
                                ch_br,
                                1.45 * s,
                                None,
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: ch_x, y: ch_y - ch_h * 0.95 },
                                D2D_POINT_2F { x: ch_x + ch_w, y: ch_y + ch_h * 0.55 },
                                ch_br,
                                1.45 * s,
                                None,
                            );
                        } else {
                            rt.DrawLine(
                                D2D_POINT_2F { x: ch_x - ch_w, y: ch_y - ch_h * 0.55 },
                                D2D_POINT_2F { x: ch_x, y: ch_y + ch_h * 0.95 },
                                ch_br,
                                1.45 * s,
                                None,
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: ch_x, y: ch_y + ch_h * 0.95 },
                                D2D_POINT_2F { x: ch_x + ch_w, y: ch_y - ch_h * 0.55 },
                                ch_br,
                                1.45 * s,
                                None,
                            );
                        }
                    }
                }
            }

            // Hotkey Rows
            for (i, (rr, act_lbl, key_str, is_cap, hov, disabled)) in p.hotkey_rows.iter().enumerate() {
                if *is_cap {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: *rr, radiusX: 8.0 * s, radiusY: 8.0 * s }, &primary_bg);
                } else if *hov {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: *rr, radiusX: 8.0 * s, radiusY: 8.0 * s }, &row_hov);
                }
                if i > 0 && !*is_cap {
                    rt.DrawLine(
                        D2D_POINT_2F { x: rr.left + 8.0 * s, y: rr.top },
                        D2D_POINT_2F { x: rr.right - 8.0 * s, y: rr.top },
                        &divider_br,
                        0.8,
                        None,
                    );
                }
                let rw = rr.right - rr.left;
                draw_glass_text(
                    rt,
                    act_lbl,
                    &fonts.fmt_body,
                    &rect(rr.left + 10.0 * s, rr.top, rr.left + rw * 0.58, rr.bottom),
                    if *is_cap { &primary_fg } else { &ink_br },
                    0.0,
                    s,
                );
                draw_glass_text(
                    rt,
                    key_str,
                    if *disabled { &fonts.fmt_small } else { &fonts.fmt_body },
                    &rect(rr.left + rw * 0.60, rr.top, rr.right - 10.0 * s, rr.bottom),
                    if *is_cap { &primary_fg } else if *disabled { &danger_fg } else { &muted_br },
                    0.0,
                    s,
                );
            }

            // Hotkey Scrollbar
            if let Some((trk_r, th_r, hot)) = p.hotkey_sb_draw {
                let rad = (trk_r.right - trk_r.left) * 0.5;
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: trk_r, radiusX: rad, radiusY: rad }, &seg_bg);
                let th_col = if dark_surface {
                    c(255, 255, 255, if hot { 0.65 } else { 0.36 })
                } else {
                    c(100, 110, 125, if hot { 0.72 } else { 0.42 })
                };
                if let Ok(th_br) = rt.CreateSolidColorBrush(&th_col, None) {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: th_r, radiusX: rad, radiusY: rad }, &th_br);
                }
            }

            // Elevated Mouse Action Dropdown Popover (drawn LAST on top of all sheet content!)
            if let Some(ref dd) = p.dropdown {
                let rad = 12.0 * s;
                let sh1 = rect(
                    dd.menu_rect.left - 1.0 * s,
                    dd.menu_rect.top + 4.0 * s,
                    dd.menu_rect.right + 1.0 * s,
                    dd.menu_rect.bottom + 7.0 * s,
                );
                let sh2 = rect(
                    dd.menu_rect.left,
                    dd.menu_rect.top + 1.5 * s,
                    dd.menu_rect.right,
                    dd.menu_rect.bottom + 3.0 * s,
                );
                if let Ok(sh_br1) = rt.CreateSolidColorBrush(
                    &if dark_surface { c(0, 0, 0, 0.36) } else { c(15, 23, 42, 0.14) },
                    None,
                ) {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sh1, radiusX: rad + 1.0 * s, radiusY: rad + 1.0 * s }, &sh_br1);
                }
                if let Ok(sh_br2) = rt.CreateSolidColorBrush(
                    &if dark_surface { c(0, 0, 0, 0.24) } else { c(15, 23, 42, 0.08) },
                    None,
                ) {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sh2, radiusX: rad, radiusY: rad }, &sh_br2);
                }
                if let Ok(dd_bg) = rt.CreateSolidColorBrush(
                    &if dark_surface { c(26, 30, 40, 0.985) } else { c(255, 255, 255, 0.992) },
                    None,
                ) {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: dd.menu_rect, radiusX: rad, radiusY: rad },
                        &dd_bg,
                    );
                }
                rt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: dd.menu_rect, radiusX: rad, radiusY: rad },
                    &chrome_border,
                    1.0,
                    None,
                );

                let dd_sel_bg = rt.CreateSolidColorBrush(
                    &cf(accent_rgb, if dark_surface { 0.24 } else { 0.14 }),
                    None,
                ).ok();
                let dd_sel_hov_bg = rt.CreateSolidColorBrush(
                    &cf(accent_rgb, if dark_surface { 0.34 } else { 0.20 }),
                    None,
                ).ok();
                let dd_hov_bg = rt.CreateSolidColorBrush(
                    &if dark_surface { c(255, 255, 255, 0.10) } else { c(15, 23, 42, 0.06) },
                    None,
                ).ok();

                for item in &dd.items {
                    let ir_rr = D2D1_ROUNDED_RECT {
                        rect: item.rect,
                        radiusX: 6.5 * s,
                        radiusY: 6.5 * s,
                    };
                    if item.selected {
                        if let Some(ref br) = if item.hovered { &dd_sel_hov_bg } else { &dd_sel_bg } {
                            rt.FillRoundedRectangle(&ir_rr, br);
                        }
                        let ck_x = item.rect.left + 9.5 * s;
                        let ck_y = (item.rect.top + item.rect.bottom) * 0.5 + 0.5 * s;
                        rt.DrawLine(
                            D2D_POINT_2F { x: ck_x - 3.0 * s, y: ck_y - 0.3 * s },
                            D2D_POINT_2F { x: ck_x - 0.6 * s, y: ck_y + 2.4 * s },
                            &primary_bg,
                            1.65 * s,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F { x: ck_x - 0.6 * s, y: ck_y + 2.4 * s },
                            D2D_POINT_2F { x: ck_x + 3.8 * s, y: ck_y - 2.9 * s },
                            &primary_bg,
                            1.65 * s,
                            None,
                        );
                    } else if item.hovered {
                        if let Some(ref br) = dd_hov_bg {
                            rt.FillRoundedRectangle(&ir_rr, br);
                        }
                    }
                    draw_glass_text(
                        rt,
                        &item.label,
                        if item.selected { &fonts.fmt_body_bold } else { &fonts.fmt_ellipsis },
                        &rect(
                            item.rect.left + 20.0 * s,
                            item.rect.top,
                            item.rect.right - 5.0 * s,
                            item.rect.bottom,
                        ),
                        if item.selected { &ink_br } else if item.is_muted_none { &muted_br } else { &ink_br },
                        0.0,
                        s,
                    );
                }
            }

            let _ = D2D1_DRAW_TEXT_OPTIONS_CLIP;
        }
    }
}
