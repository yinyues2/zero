use std::collections::HashMap;

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1Brush, ID2D1RenderTarget, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use zero_core::{strings, GlassOptics, UiLang, UiTheme};

use crate::glass::{draw_glass_text, GlassQuad};
use crate::typography::create_text_format_for_lang;

#[derive(Debug, Clone)]
pub struct ImageHudData {
    pub title: String,
    pub index_badge: String,
    pub format_badge: String,
    pub rows: Vec<(&'static str, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OscHit {
    None,
    TopTitleDrag,
    BtnMainMenu,
    BtnPin,
    BtnMinimize,
    BtnFullscreen,
    BtnClose,
    ScrubBar(f32),
    BtnPlayPause,
    BtnPrev,
    BtnNext,
    BtnOpen,
    BtnActual100,
    BtnRotateCw,
    BtnDelete,
    BtnOsd,
    BtnPreferences,
    BtnPlaylist,
    BtnClosePlaylist,
    PlaylistHeader,
    PlaylistItem(usize),
    PlaylistScrollbar(f32),
    ThumbDockBg,
    ThumbDockItem(usize),
    BottomBarBg,
    WelcomeOpenFile,
    WelcomeOpenFolder,
    WelcomeOpenPrefs,
}

#[derive(Debug, Clone)]
pub struct OscViewData<'a> {
    /// Visible monitor-clamped client rectangle `[l, t, r, b]` so zoomed >screen windows keep OSC visible on screen!
    pub vis_rect: [f32; 4],
    pub dpi_scale: f32,
    pub lang: UiLang,
    pub ui_theme: UiTheme,
    pub glass_optics: GlassOptics,
    pub backdrop_is_light: bool,
    pub card_is_dark: bool,
    pub accent_rgb: [f32; 3],
    pub accent_fg_dark: bool,
    pub has_image: bool,
    pub can_delete: bool,
    pub top_alpha: f32,
    pub top_slide: f32,
    pub bot_alpha: f32,
    pub bot_slide: f32,
    pub welcome_enter: f32,
    pub playlist_visible: bool,
    pub playlist_anim: f32,
    pub osd_anim: f32,
    pub is_fullscreen: bool,
    pub always_on_top: bool,
    pub show_osd: bool,
    pub is_animated: bool,
    pub anim_playing: bool,
    pub filename: &'a str,
    pub format_badge: &'a str,
    pub img_w: u32,
    pub img_h: u32,
    pub zoom: f64,
    pub library_id: u64,
    pub item_index: usize,
    pub item_count: usize,
    pub frame_index: usize,
    pub frame_count: usize,
    pub hover_hit: OscHit,
    pub pressed_hit: OscHit,
    pub hit_springs: &'a [(OscHit, f32, f32)],
    pub hover_x: f32,
    pub playlist_names: &'a [String],
    pub thumb_aspects: &'a [f32],
    pub playlist_scroll_pos: f32,
    pub dock_scroll_pos: f32,
    pub dock_wrap_shake_px: f32,
    pub dock_tip_item: Option<usize>,
    pub dock_tip_alpha: f32,
    pub loop_folder: bool,
}

#[inline]
fn safe_clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if !v.is_finite() {
        return lo;
    }
    if lo >= hi {
        lo
    } else {
        v.clamp(lo, hi)
    }
}

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let x = safe_clamp_f32(t, 0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl<'a> OscViewData<'a> {
    fn spring_for(&self, hit: OscHit) -> (f32, f32) {
        for &(h, hv, pv) in self.hit_springs {
            if h == hit {
                return (hv, pv);
            }
        }
        (
            if self.hover_hit == hit { 1.0 } else { 0.0 },
            if self.pressed_hit == hit { 1.0 } else { 0.0 },
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OscMetrics {
    pub top_h: f32,
    pub scrub_h: f32,
    pub playlist_row_h: f32,
}

impl OscMetrics {
    pub fn for_dpi(dpi_scale: f32) -> Self {
        let s = dpi_scale.clamp(1.0, 2.5);
        let top_h = (36.0 * s).round();
        let scrub_h = (14.0 * s).round();
        Self {
            top_h,
            scrub_h,
            playlist_row_h: (31.0 * s).round(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Rect4 {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl Rect4 {
    fn w(self) -> f32 {
        (self.r - self.l).max(0.0)
    }
    fn h(self) -> f32 {
        (self.b - self.t).max(0.0)
    }
    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.l && x <= self.r && y >= self.t && y <= self.b
    }
    fn scale_centered(self, sx: f32, sy: f32) -> Self {
        let cx = (self.l + self.r) * 0.5;
        let cy = (self.t + self.b) * 0.5;
        let hw = self.w() * 0.5 * sx;
        let hh = self.h() * 0.5 * sy;
        Self {
            l: cx - hw,
            t: cy - hh,
            r: cx + hw,
            b: cy + hh,
        }
    }
    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.l,
            top: self.t,
            right: self.r,
            bottom: self.b,
        }
    }
}

struct WelcomeLayout {
    card: Rect4,
    btn_open_file: Rect4,
    btn_open_folder: Rect4,
    btn_prefs: Rect4,
    hint_y: f32,
}

#[derive(Debug, Clone, Copy)]
struct ThumbDockItemGeom {
    idx: usize,
    card: Rect4,
    scale: f32,
    alpha: f32,
}

struct ThumbDockLayout {
    shelf: Rect4,
    inner_clip: Rect4,
    avail_l: f32,
    avail_r: f32,
    base_slot: f32,
    min_scroll: f32,
    max_scroll: f32,
    cx: f32,
    dot_cy: f32,
    is_cyclic: bool,
    k_lo: isize,
    k_hi: isize,
    item_count: usize,
    items: Vec<ThumbDockItemGeom>,
}

pub struct OscLayout {
    s: f32,
    m: OscMetrics,
    vl: f32,
    vt: f32,
    vr: f32,
    vb: f32,
    avail_l: f32,
    avail_r: f32,
    // Single authoritative button lists shared 1:1 between hit_test() and draw_osc() -> ZERO divergence or overlap!
    top_left: Option<Rect4>,
    top_menu_w: f32,
    top_title_rect: Option<Rect4>,
    top_right: Option<Rect4>,
    top_btns: Vec<(OscHit, Rect4)>,
    thumb_dock: Option<ThumbDockLayout>,
    bot: Option<Rect4>,
    bot_has_scrub: bool,
    scrub_l: f32,
    scrub_r: f32,
    bot_btns: Vec<(OscHit, Rect4)>,
    bot_info_rect: Option<Rect4>,
    playlist: Option<Rect4>,
    welcome: Option<WelcomeLayout>,
}

fn dock_item_base_dims(aspect: f32, base_h: f32, s: f32, gap: f32) -> (f32, f32, f32) {
    let a = if aspect.is_finite() && aspect > 0.01 {
        aspect.clamp(0.08, 8.0)
    } else {
        1.33
    };
    let max_w = (base_h * 1.90).round().max(base_h);
    let (draw_w, draw_h) = if base_h * a <= max_w {
        ((base_h * a).max(4.0 * s), base_h)
    } else {
        (max_w, (max_w / a).max(10.0 * s))
    };
    let slot_w = draw_w.max(18.0 * s) + gap;
    (draw_w, draw_h, slot_w)
}

impl OscLayout {
    pub fn compute(data: &OscViewData<'_>) -> Self {
        let s = data.dpi_scale.clamp(1.0, 2.5);
        let m = OscMetrics::for_dpi(s);
        let [vl, vt, vr, vb] = data.vis_rect;
        let vw = (vr - vl).max(1.0);
        let vh = (vb - vt).max(1.0);
        let dw = vw / s;
        let dh = vh / s;

        let top_dy = if data.has_image {
            -(1.0 - data.top_slide) * 14.0 * s
        } else {
            0.0
        };
        let bot_dy = if data.has_image {
            (1.0 - data.bot_slide) * 18.0 * s
        } else {
            0.0
        };

        // ========== 4-TIER RESPONSIVE TOP BAR ==========
        let mut top_left = None;
        let mut top_menu_w = (72.0 * s).round();
        let mut top_title_rect = None;
        let mut top_right = None;
        let mut top_btns = Vec::with_capacity(5);

        if vw >= 34.0 && vh >= 30.0 {
            if data.has_image && (dw < 190.0 || dh < 125.0) {
                // Tier 0 (Micro window): ONLY a single compact Close (×) pill in top-right!
                let pill_sz = (28.0 * s).round().min((vw - 4.0).max(20.0)).min((vh - 4.0).max(20.0));
                let inset = (5.0 * s).round().min(((vw - pill_sz) * 0.5).max(2.0));
                let tr = Rect4 {
                    l: vr - inset - pill_sz,
                    t: vt + inset + top_dy,
                    r: vr - inset,
                    b: vt + inset + pill_sz + top_dy,
                };
                top_right = Some(tr);
                top_btns.push((OscHit::BtnClose, tr));
            } else if data.has_image && (dw < 330.0 || dh < 195.0) {
                // Tier 1 (Compact): compact "Zero ▾" + [Fullscreen, Close]
                let inset = (8.0 * s).round();
                let top_h = (32.0 * s).round();
                let btn_w = (30.0 * s).round();
                let pad_x = (4.0 * s).round();
                let rw = btn_w * 2.0 + pad_x * 2.0;
                top_menu_w = (68.0 * s).round();
                top_left = Some(Rect4 {
                    l: vl + inset,
                    t: vt + inset + top_dy,
                    r: vl + inset + top_menu_w,
                    b: vt + inset + top_h + top_dy,
                });
                let tr = Rect4 {
                    l: vr - inset - rw,
                    t: vt + inset + top_dy,
                    r: vr - inset,
                    b: vt + inset + top_h + top_dy,
                };
                top_right = Some(tr);
                let mut rx = tr.r - pad_x;
                for hit in [OscHit::BtnClose, OscHit::BtnFullscreen] {
                    rx -= btn_w;
                    top_btns.push((hit, Rect4 { l: rx, t: tr.t, r: rx + btn_w, b: tr.b }));
                }
            } else {
                // Tier 2 (Medium: 330..520dp -> 3 buttons) & Tier 3 (Full: >=520dp or Welcome -> 4 buttons)
                let tier3 = !data.has_image || (dw >= 520.0 && dh >= 195.0);
                let inset = if tier3 { (14.0 * s).round() } else { (11.0 * s).round() };
                let top_h = if tier3 { (36.0 * s).round() } else { (34.0 * s).round() };
                let btn_w = (31.0 * s).round();
                let pad_x = (5.0 * s).round();
                let btn_list: &[OscHit] = if tier3 {
                    &[
                        OscHit::BtnClose,
                        OscHit::BtnFullscreen,
                        OscHit::BtnMinimize,
                        OscHit::BtnPin,
                    ]
                } else {
                    &[OscHit::BtnClose, OscHit::BtnFullscreen, OscHit::BtnPin]
                };
                let rw = btn_w * (btn_list.len() as f32) + pad_x * 2.0;
                let tr = Rect4 {
                    l: vr - inset - rw,
                    t: vt + inset + top_dy,
                    r: vr - inset,
                    b: vt + inset + top_h + top_dy,
                };
                top_right = Some(tr);
                let mut rx = tr.r - pad_x;
                for &hit in btn_list {
                    rx -= btn_w;
                    top_btns.push((hit, Rect4 { l: rx, t: tr.t, r: rx + btn_w, b: tr.b }));
                }

                top_menu_w = (74.0 * s).round();
                let max_left_w = (tr.l - (vl + inset) - 12.0 * s).max(top_menu_w);
                let desired_left_w = if data.has_image {
                    let chars = data.filename.chars().count() as f32 + 16.0;
                    (top_menu_w + 18.0 * s + chars * 7.5 * s).clamp(top_menu_w, max_left_w)
                } else {
                    (90.0 * s).min(max_left_w)
                };
                let tl = Rect4 {
                    l: vl + inset,
                    t: vt + inset + top_dy,
                    r: vl + inset + desired_left_w,
                    b: vt + inset + top_h + top_dy,
                };
                top_left = Some(tl);
                if data.has_image && tl.w() > top_menu_w + 40.0 * s {
                    top_title_rect = Some(Rect4 {
                        l: tl.l + top_menu_w + 8.0 * s,
                        t: tl.t,
                        r: tl.r - 12.0 * s,
                        b: tl.b,
                    });
                }
            }
        }

        // ========== 1. FULL-WIDTH HORIZONTAL BUDGET (NEVER squeezed by F6 File List!) ==========
        let inset = if dw >= 520.0 { (14.0 * s).round() } else { (10.0 * s).round() };
        let top_bar_bottom = top_left
            .or(top_right)
            .map(|r| r.b - top_dy)
            .unwrap_or(vt + inset + m.top_h);
        let pl_top = top_bar_bottom + (10.0 * s).round();

        let avail_l = vl + inset;
        let avail_r = (vr - inset).max(avail_l + 1.0);
        let avail_w = (avail_r - avail_l).max(1.0);
        let avail_dw = avail_w / s;
        let bot_cx = (avail_l + avail_r) * 0.5;

        // ========== 2. BOTTOM CONTROL MENU BAR (Always centered on full [avail_l, avail_r]!) ==========
        let mut bot = None;
        let mut bot_has_scrub = false;
        let mut scrub_l = 0.0;
        let mut scrub_r = 1.0;
        let mut bot_btns = Vec::with_capacity(10);
        let mut bot_info_rect = None;

        if data.has_image && avail_dw >= 190.0 && dh >= 160.0 {
            let bot_bottom = vb - inset + bot_dy;
            let anim_scrub = data.is_animated && data.frame_count > 1 && avail_dw >= 330.0 && dh >= 220.0;
            if avail_dw < 330.0 || dh < 220.0 {
                // Tier 1 Compact Bottom: single-row essential buttons fitted cleanly inside avail_w
                bot_has_scrub = false;
                let bot_h = (34.0 * s).round();
                let bw = (30.0 * s).round();
                let mut candidates: Vec<(OscHit, f32)> = Vec::with_capacity(6);
                if data.is_animated {
                    candidates.push((OscHit::BtnPlayPause, bw));
                }
                candidates.push((OscHit::BtnPrev, bw));
                candidates.push((OscHit::BtnNext, bw));
                candidates.push((OscHit::BtnActual100, (60.0 * s).round()));
                if data.can_delete {
                    candidates.push((OscHit::BtnDelete, bw));
                }
                candidates.push((OscHit::BtnPreferences, bw));
                candidates.push((OscHit::BtnPlaylist, bw));

                let pad_x = (8.0 * s).round();
                let max_btn_budget = (avail_w - pad_x * 2.0).max(bw * 2.0);
                let mut items: Vec<(OscHit, f32)> = Vec::with_capacity(candidates.len());
                let mut used_w = 0.0f32;
                for (hit, w_i) in candidates {
                    if used_w + w_i <= max_btn_budget + 0.5 {
                        items.push((hit, w_i));
                        used_w += w_i;
                    }
                }
                let dock_w = (used_w + pad_x * 2.0).min(avail_w);
                let b = Rect4 {
                    l: (bot_cx - dock_w * 0.5).round().max(avail_l),
                    t: bot_bottom - bot_h,
                    r: (bot_cx + dock_w * 0.5).round().min(avail_r),
                    b: bot_bottom,
                };
                if b.t > top_bar_bottom + 6.0 * s && b.r > b.l + 40.0 * s {
                    bot = Some(b);
                    let mut lx = b.l + ((b.w() - used_w) * 0.5).max(4.0 * s);
                    for (hit, w_i) in items {
                        if lx + w_i <= b.r - 2.0 * s {
                            bot_btns.push((hit, Rect4 { l: lx, t: b.t, r: lx + w_i, b: b.b }));
                        }
                        lx += w_i;
                    }
                }
            } else {
                // Tier 2 (Medium: 330..480dp) & Tier 3 (Full: >=480dp)
                bot_has_scrub = anim_scrub;
                let tier3 = avail_dw >= 480.0;
                let bot_h = if bot_has_scrub {
                    (50.0 * s).round()
                } else {
                    (36.0 * s).round()
                };
                let dock_w = avail_w.min(610.0 * s);
                let b = Rect4 {
                    l: (bot_cx - dock_w * 0.5).round().max(avail_l),
                    t: bot_bottom - bot_h,
                    r: (bot_cx + dock_w * 0.5).round().min(avail_r),
                    b: bot_bottom,
                };
                if b.t > top_bar_bottom + 6.0 * s {
                    bot = Some(b);
                    let sc_pad = (20.0 * s).round();
                    scrub_l = b.l + sc_pad;
                    scrub_r = (b.r - sc_pad).max(scrub_l + 1.0);

                    let row_t = if bot_has_scrub { b.t + m.scrub_h } else { b.t };
                    let row_b = b.b;
                    let lbtn_w = if tier3 { (32.0 * s).round() } else { (30.0 * s).round() };
                    let rbtn_w = if tier3 { (30.0 * s).round() } else { (28.0 * s).round() };
                    let mut lx = b.l + (12.0 * s).round();
                    let mut rx = b.r - (12.0 * s).round();

                    if data.is_animated {
                        bot_btns.push((OscHit::BtnPlayPause, Rect4 { l: lx, t: row_t, r: lx + lbtn_w, b: row_b }));
                        lx += lbtn_w;
                    }
                    for hit in [OscHit::BtnPrev, OscHit::BtnNext, OscHit::BtnOpen] {
                        bot_btns.push((hit, Rect4 { l: lx, t: row_t, r: lx + lbtn_w, b: row_b }));
                        lx += lbtn_w;
                    }

                    let mut right_hits: Vec<(OscHit, f32)> = Vec::with_capacity(6);
                    right_hits.push((OscHit::BtnPlaylist, rbtn_w));
                    right_hits.push((OscHit::BtnPreferences, rbtn_w));
                    if tier3 {
                        right_hits.push((OscHit::BtnOsd, rbtn_w));
                    }
                    if data.can_delete {
                        right_hits.push((OscHit::BtnDelete, rbtn_w));
                    }
                    right_hits.push((OscHit::BtnRotateCw, rbtn_w));
                    right_hits.push((
                        OscHit::BtnActual100,
                        if tier3 { (68.0 * s).round() } else { (64.0 * s).round() },
                    ));
                    for (hit, rw_i) in right_hits {
                        if rx - rw_i >= lx + 8.0 * s {
                            rx -= rw_i;
                            bot_btns.push((hit, Rect4 { l: rx, t: row_t, r: rx + rw_i, b: row_b }));
                        }
                    }
                    if rx - lx >= 96.0 * s {
                        bot_info_rect = Some(Rect4 {
                            l: lx + 8.0 * s,
                            t: row_t,
                            r: rx - 8.0 * s,
                            b: row_b,
                        });
                    }
                }
            }
        }

        // ========== 3. BORDERLESS UNCROPPED macOS DOCK THUMBNAIL BAR (Always centered above Bottom Control Bar!) ==========
        let mut thumb_dock: Option<ThumbDockLayout> = None;
        let bot_static_top = bot.map(|b| b.t - bot_dy).unwrap_or(vb - inset);
        let mut bot_chrome_static_top = bot_static_top;

        if data.has_image && data.item_count > 1 && avail_dw >= 240.0 && dh >= 235.0 {
            let full_dock = dh >= 320.0 && avail_dw >= 400.0;
            let base_h = if full_dock { (42.0 * s).round() } else { (32.0 * s).round() };
            let gap = if full_dock { (7.0 * s).round() } else { (5.0 * s).round() };
            let dock_bottom = bot
                .map(|b| b.t - (6.0 * s).round())
                .unwrap_or(vb - inset + bot_dy);
            let dock_static_bottom = if bot.is_some() {
                bot_static_top - (6.0 * s).round()
            } else {
                vb - inset
            };
            let baseline_y = dock_bottom - (7.0 * s).round();
            let baseline_static = dock_static_bottom - (7.0 * s).round();
            let dot_cy = dock_bottom - 2.5 * s;
            let safe_top = top_bar_bottom + (8.0 * s).round();
            let headroom_for_cards = (baseline_y - safe_top).max(0.0);
            let static_headroom = (baseline_static - safe_top).max(0.0);

            if headroom_for_cards >= base_h + 6.0 * s {
                let raw_peak = if full_dock { 0.58f32 } else { 0.40f32 };
                // Dynamically cap center spotlight magnification on short windows so it never touches Top Bar
                let max_allowed_mag_h = (headroom_for_cards - 4.0 * s).max(base_h);
                let peak_mag = safe_clamp_f32((max_allowed_mag_h / base_h) - 1.0, 0.0, raw_peak);

                let static_max_mag_h = (static_headroom - 4.0 * s).max(base_h);
                let static_peak_mag = safe_clamp_f32((static_max_mag_h / base_h) - 1.0, 0.0, raw_peak);
                let static_peak_h = base_h * (1.0 + static_peak_mag) + 3.0 * s * static_peak_mag;
                let dock_static_top = (baseline_static - static_peak_h).max(safe_top);
                bot_chrome_static_top = bot_chrome_static_top.min(dock_static_top);

                let dock_pad = (4.0 * s).round();
                let max_dock_w = (avail_w - dock_pad * 2.0)
                    .min(760.0 * s)
                    .max(base_h + 24.0 * s);
                let dock_l = (bot_cx - max_dock_w * 0.5).max(avail_l + dock_pad);
                let dock_r = (bot_cx + max_dock_w * 0.5)
                    .min(avail_r - dock_pad)
                    .max(dock_l + 1.0);
                let dock_cx = (dock_l + dock_r) * 0.5;
                let eff_dock_w = (dock_r - dock_l).max(base_h + 16.0 * s);

                let n = data.item_count;
                let is_cyclic = data.loop_folder && n > 1;
                let min_scroll = 0.5f32;
                let max_scroll = (n as f32 - 0.5).max(0.5);
                let raw_scroll = if data.dock_scroll_pos.is_finite() {
                    data.dock_scroll_pos
                } else {
                    min_scroll
                };
                let scroll = if is_cyclic {
                    raw_scroll
                } else {
                    safe_clamp_f32(raw_scroll, min_scroll, max_scroll)
                };

                let k0 = scroll.floor() as isize;
                let min_slot_w = (18.0 * s + gap).max(16.0 * s);
                let max_half = ((eff_dock_w * 0.5) / min_slot_w).ceil() as isize + 4;

                let (k_lo, k_hi) = if is_cyclic {
                    // Include 1 extra boundary slot on each side so outgoing/incoming cyclic cards
                    // smoothly fade out on one end and fade in on the other (ZERO hard 1-frame popping!).
                    let half_n = n as f32 * 0.5;
                    let bias = if n % 2 == 0 { 0.5f32 } else { 0.0f32 };
                    let left_seam = scroll + bias - half_n;
                    let right_seam = scroll + bias + half_n;
                    let k_lo_uniq = (left_seam - 0.5).floor() as isize - 1;
                    let k_hi_uniq = (right_seam - 0.5).ceil() as isize + 1;
                    let lo = k_lo_uniq.max(k0 - max_half);
                    let hi = k_hi_uniq.min(k0 + max_half).max(lo);
                    (lo, hi)
                } else {
                    let lo = 0isize.max(k0 - max_half);
                    let hi = ((n as isize) - 1).min(k0 + max_half).max(lo);
                    (lo, hi)
                };
                let count = (k_hi - k_lo + 1) as usize;

                let mut scales = Vec::with_capacity(count);
                let mut draw_dims = Vec::with_capacity(count);
                let mut mag_slot_ws = Vec::with_capacity(count);
                let mut real_indices = Vec::with_capacity(count);
                let mut cyclic_fades = Vec::with_capacity(count);
                let mut sum_base_slot = 0.0f32;
                let radius_u = 1.85f32;
                let half_n = n as f32 * 0.5;
                let seam_bias = if n % 2 == 0 { 0.5f32 } else { 0.0f32 };
                let left_seam = scroll + seam_bias - half_n;
                let right_seam = scroll + seam_bias + half_n;

                // Center-locked magnification strictly around `scroll` (dock_cx): mouse hover NEVER alters scale!
                for k in k_lo..=k_hi {
                    let idx = k.rem_euclid(n as isize) as usize;
                    let a = data.thumb_aspects.get(idx).copied().unwrap_or(1.33);
                    let (dw_i, dh_i, sw_i) = dock_item_base_dims(a, base_h, s, gap);
                    sum_base_slot += sw_i;
                    let ck = k as f32 + 0.5;
                    let d = (ck - scroll).abs();
                    let sc = if peak_mag > 0.001 && d < radius_u {
                        let c = (std::f32::consts::FRAC_PI_2 * d / radius_u).cos();
                        1.0 + peak_mag * c * c
                    } else {
                        1.0
                    };
                    // Smooth cyclic wrap seam fade for small folders:
                    // At rest (`scroll = idx + 0.5`), every real photo has margin >= +0.50 (alpha=1.0)
                    // and outside duplicates have margin <= -0.50 (alpha=0.0 -> ZERO duplicates at rest!).
                    // During scrolling, outgoing left card smoothly fades 1->0 while incoming right card fades 0->1!
                    let cyc_t = if is_cyclic {
                        let margin = (ck - left_seam).min(right_seam - ck);
                        if margin >= 0.44 {
                            1.0
                        } else if margin <= -0.44 {
                            0.0
                        } else {
                            smoothstep01((margin + 0.44) / 0.88)
                        }
                    } else {
                        1.0
                    };
                    real_indices.push(idx);
                    scales.push(sc);
                    draw_dims.push((dw_i, dh_i));
                    mag_slot_ws.push(sw_i * sc);
                    cyclic_fades.push(cyc_t);
                }
                let avg_slot = (sum_base_slot / count.max(1) as f32).max(20.0 * s);

                let mut slot_l = vec![0.0f32; count];
                let mut slot_r = vec![0.0f32; count];
                let anchor_k = k0.clamp(k_lo, k_hi);
                let ak = (anchor_k - k_lo) as usize;
                let frac = safe_clamp_f32(scroll - anchor_k as f32, 0.0, 1.0);
                let shake_dx = if data.dock_wrap_shake_px.is_finite() {
                    data.dock_wrap_shake_px
                } else {
                    0.0
                };
                slot_l[ak] = dock_cx + shake_dx - frac * mag_slot_ws[ak];
                slot_r[ak] = dock_cx + shake_dx + (1.0 - frac) * mag_slot_ws[ak];
                for j in (ak + 1)..count {
                    slot_l[j] = slot_r[j - 1];
                    slot_r[j] = slot_l[j] + mag_slot_ws[j];
                }
                for j in (0..ak).rev() {
                    slot_r[j] = slot_l[j + 1];
                    slot_l[j] = slot_r[j] - mag_slot_ws[j];
                }

                // Shift outer aperture rigidly with `shake_dx` during wrap micro-shake so outermost
                // cards shake cleanly as one cohesive unit without popping at the edges!
                let win_l = (dock_l + shake_dx).max(avail_l + dock_pad);
                let win_r = (dock_r + shake_dx).min(avail_r - dock_pad).max(win_l + 1.0);

                // Smooth outer fade wings: cards fully inside [inner_l, inner_r] stay 100% crisp full-size;
                // entering/exiting cards smoothly dissolve (opacity 0<->1 + gentle 0.80<->1.0 scale, ZERO cropping!)
                let fade_wing = ((win_r - win_l) * 0.14).clamp(24.0 * s, 58.0 * s);
                let inner_l = (win_l + fade_wing).min(dock_cx);
                let inner_r = (win_r - fade_wing).max(dock_cx);

                let content_l = slot_l.first().copied().unwrap_or(dock_cx - avg_slot * 0.5);
                let content_r = slot_r.last().copied().unwrap_or(dock_cx + avg_slot * 0.5);
                let shelf_l = safe_clamp_f32(content_l, win_l, dock_cx.min(win_r));
                let shelf_r = safe_clamp_f32(content_r, dock_cx.max(win_l), win_r).max(shelf_l);
                let shelf_t = (baseline_y - base_h).max(safe_top);
                let shelf = Rect4 {
                    l: shelf_l,
                    t: shelf_t,
                    r: shelf_r,
                    b: dock_bottom,
                };
                let inner_clip = Rect4 {
                    l: win_l,
                    t: safe_top,
                    r: win_r,
                    b: dock_bottom + 4.0 * s,
                };

                let mut items = Vec::with_capacity(count);
                for j in 0..count {
                    let cyc_t = cyclic_fades[j];
                    if cyc_t <= 0.015 {
                        continue;
                    }
                    let i = real_indices[j];
                    let sc = scales[j];
                    let (dw_i, dh_i) = draw_dims[j];
                    let base_cw = (dw_i * sc).max(2.0 * s);
                    let base_ch = (dh_i * sc).max(2.0 * s);
                    let scx = (slot_l[j] + slot_r[j]) * 0.5;
                    let raw_l = scx - base_cw * 0.5;
                    let raw_r = scx + base_cw * 0.5;
                    if raw_r <= win_l || raw_l >= win_r {
                        continue;
                    }

                    // Smooth full-card-width boundary fade (opacity + gentle aspect-preserving scale, ZERO hard pop!)
                    let edge_t = if raw_l >= inner_l && raw_r <= inner_r {
                        1.0f32
                    } else if raw_l < win_l && raw_r > win_r {
                        1.0f32
                    } else {
                        let span_l = (inner_l - win_l).max(16.0 * s);
                        let span_r = (win_r - inner_r).max(16.0 * s);
                        let tl = if raw_l < inner_l {
                            // Fades smoothly from 1.0 (raw_l == inner_l) down to 0.0 (scx <= win_l + 6*s)
                            let dist = (raw_l - (win_l - base_cw * 0.35)) / (span_l + base_cw * 0.35);
                            smoothstep01(dist)
                        } else {
                            1.0
                        };
                        let tr = if raw_r > inner_r {
                            let dist = ((win_r + base_cw * 0.35) - raw_r) / (span_r + base_cw * 0.35);
                            smoothstep01(dist)
                        } else {
                            1.0
                        };
                        tl.min(tr)
                    };

                    let combined_t = (cyc_t * edge_t).clamp(0.0, 1.0);
                    if combined_t <= 0.02 {
                        continue;
                    }
                    // Gentle 0.80 -> 1.0 aspect-preserving bloom/recede as thumbnails enter/leave edges
                    let fade_sc = 0.80 + 0.20 * combined_t;
                    let mut cw = (base_cw * fade_sc).max(2.0 * s);
                    let mut ch = (base_ch * fade_sc).max(2.0 * s);
                    let mut card_l = scx - cw * 0.5;
                    let mut card_r = scx + cw * 0.5;
                    // Keep visible fading card cleanly uncropped inside [win_l, win_r]
                    if card_l < win_l {
                        let avail = (card_r - win_l).max(0.0);
                        if avail < cw * 0.45 {
                            continue;
                        }
                        let ratio = (avail / cw).clamp(0.45, 1.0);
                        cw = avail;
                        ch *= ratio;
                        card_l = win_l;
                        card_r = win_l + cw;
                    } else if card_r > win_r {
                        let avail = (win_r - card_l).max(0.0);
                        if avail < cw * 0.45 {
                            continue;
                        }
                        let ratio = (avail / cw).clamp(0.45, 1.0);
                        cw = avail;
                        ch *= ratio;
                        card_r = win_r;
                        card_l = win_r - cw;
                    }

                    let lift = (3.0 * s * (sc - 1.0).max(0.0) * combined_t)
                        .min((baseline_y - ch - safe_top).max(0.0));
                    let cb = baseline_y - lift;
                    let ct = (cb - ch).max(safe_top);
                    let card = Rect4 {
                        l: card_l,
                        t: ct,
                        r: card_r,
                        b: cb,
                    };
                    items.push(ThumbDockItemGeom {
                        idx: i,
                        card,
                        scale: sc,
                        alpha: combined_t,
                    });
                }

                thumb_dock = Some(ThumbDockLayout {
                    shelf,
                    inner_clip,
                    avail_l,
                    avail_r,
                    base_slot: avg_slot,
                    min_scroll,
                    max_scroll,
                    cx: dock_cx,
                    dot_cy,
                    is_cyclic,
                    k_lo,
                    k_hi,
                    item_count: n,
                    items,
                });
            }
        }

        // ========== 4. F6 FLOATING PLAYLIST DRAWER (Strictly BETWEEN Top Bar & Bottom Menus — ZERO squeezing!) ==========
        let mut playlist: Option<Rect4> = None;
        if data.has_image && data.playlist_anim > 0.005 && dw >= 180.0 && dh >= 150.0 {
            let pa = safe_clamp_f32(data.playlist_anim, 0.0, 1.0);
            let max_pl_w = (vw - inset * 2.0).max(120.0 * s);
            let pl_w = if dw >= 540.0 {
                (safe_clamp_f32(dw * 0.265, 210.0, 252.0) * s)
                    .round()
                    .min(max_pl_w)
            } else if dw >= 330.0 {
                let hi = (236.0 * s).min(max_pl_w);
                let lo = (184.0 * s).min(hi);
                safe_clamp_f32(((vw - inset * 2.0) * 0.64).round(), lo, hi)
            } else {
                max_pl_w
            };
            let pl_b = bot_chrome_static_top - (10.0 * s).round();
            if pl_b >= pl_top + 64.0 * s {
                let pl_dx = (1.0 - pa) * (pl_w + inset + 8.0 * s);
                playlist = Some(Rect4 {
                    l: (vr - inset - pl_w + pl_dx).max(vl + inset),
                    t: pl_top,
                    r: vr - inset + pl_dx,
                    b: pl_b,
                });
            }
        }

        // ========== BLANK WELCOME HERO CARD ==========
        let welcome = if !data.has_image && vw >= 280.0 * s && vh >= 220.0 * s {
            let we = data.welcome_enter;
            let w_dy = (1.0 - we) * 14.0 * s;
            let w_scale = 0.96 + 0.04 * we;
            let card_w = ((496.0 * s).min(vw - 40.0 * s).max(260.0 * s)) * w_scale;
            let card_h = ((256.0 * s).min(vh - (64.0 * s) - 68.0 * s).max(176.0 * s)) * w_scale;
            let cx = (vl + vr) * 0.5;
            let cy = (vt + 50.0 * s + vb - 32.0 * s) * 0.5 - 4.0 * s + w_dy;
            let card = Rect4 {
                l: (cx - card_w * 0.5).round(),
                t: (cy - card_h * 0.5).round(),
                r: (cx + card_w * 0.5).round(),
                b: (cy + card_h * 0.5).round(),
            };

            let gap = (12.0 * s).round();
            let inner_pad = (28.0 * s).round();
            let btn_total = (card.w() - inner_pad * 2.0 - gap * 2.0).max(150.0);
            let bw = (btn_total / 3.0).floor();
            let bh = (40.0 * s).round();
            let by = (card.b - inner_pad - bh).max(card.t + 120.0 * s);
            let bx0 = card.l + inner_pad;

            Some(WelcomeLayout {
                card,
                btn_open_file: Rect4 { l: bx0, t: by, r: bx0 + bw, b: by + bh },
                btn_open_folder: Rect4 { l: bx0 + bw + gap, t: by, r: bx0 + bw * 2.0 + gap, b: by + bh },
                btn_prefs: Rect4 { l: bx0 + (bw + gap) * 2.0, t: by, r: card.r - inner_pad, b: by + bh },
                hint_y: (card.b + 18.0 * s).min(vb - 24.0 * s),
            })
        } else {
            None
        };

        Self {
            s,
            m,
            vl,
            vt,
            vr,
            vb,
            avail_l,
            avail_r,
            top_left,
            top_menu_w,
            top_title_rect,
            top_right,
            top_btns,
            thumb_dock,
            bot,
            bot_has_scrub,
            scrub_l,
            scrub_r,
            bot_btns,
            bot_info_rect,
            playlist,
            welcome,
        }
    }
}

/// Returns unobstructed `[left, top, right, bottom]` rectangle for the `Tab` OSD info card
/// so it never collides with Top Bar, F6 File List, Borderless Thumbnail Dock, or Bottom Control Bar.
pub fn hud_safe_bounds_with_layout(lay: &OscLayout, data: &OscViewData<'_>) -> Option<[f32; 4]> {
    let s = lay.s;
    let l = lay.vl + (14.0 * s).round();
    let t = top_safe_offset_with_layout(lay, data);
    let mut r = lay.vr - (14.0 * s).round();
    if let Some(pl) = lay.playlist {
        if data.playlist_anim > 0.02 {
            r = r.min(pl.l - (12.0 * s).round());
        }
    }
    let mut b = lay.vb - (14.0 * s).round();
    if data.bot_alpha > 0.02 {
        if let Some(ref td) = lay.thumb_dock {
            let dock_top = td
                .items
                .iter()
                .map(|it| it.card.t)
                .fold(td.shelf.t, f32::min);
            b = b.min(dock_top - (10.0 * s).round());
        } else if let Some(bot) = lay.bot {
            b = b.min(bot.t - (10.0 * s).round());
        }
    }
    if r - l < 160.0 * s || b - t < 64.0 * s {
        return None;
    }
    Some([l, t, r, b])
}

pub fn scrub_track_bounds(data: &OscViewData<'_>) -> (f32, f32) {
    let lay = OscLayout::compute(data);
    (lay.scrub_l, lay.scrub_r)
}

/// Returns `(shelf_l, shelf_t, shelf_r, shelf_b, base_slot, min_scroll, max_scroll, is_cyclic, cx)` when Thumbnail Dock is active.
pub fn dock_metrics(data: &OscViewData<'_>) -> Option<(f32, f32, f32, f32, f32, f32, f32, bool, f32)> {
    let lay = OscLayout::compute(data);
    let td = lay.thumb_dock?;
    Some((
        td.shelf.l,
        td.shelf.t,
        td.shelf.r,
        td.shelf.b,
        td.base_slot,
        td.min_scroll,
        td.max_scroll,
        td.is_cyclic,
        td.cx,
    ))
}

/// Returns all visible (plus lookahead) unique item indices in the Dock, including wrapped cyclic neighbors,
/// plus a compact `(k_lo, k_hi)` key for fast change detection before GPU bitmap sync.
pub fn dock_visible_indices(data: &OscViewData<'_>) -> Option<(isize, isize, Vec<usize>)> {
    let lay = OscLayout::compute(data);
    let td = lay.thumb_dock?;
    let n = td.item_count;
    if n == 0 {
        return None;
    }
    let mut out = Vec::with_capacity((td.k_hi - td.k_lo + 1) as usize);
    for k in td.k_lo..=td.k_hi {
        let idx = k.rem_euclid(n as isize) as usize;
        if !out.contains(&idx) {
            out.push(idx);
        }
    }
    Some((td.k_lo, td.k_hi, out))
}

/// Returns `true` when `(x, y)` lies inside the borderless Thumbnail Dock wheel-interactive band.
pub fn is_in_thumb_dock_hover_band(data: &OscViewData<'_>, x: f32, y: f32) -> bool {
    if data.bot_alpha < 0.05 {
        return false;
    }
    let lay = OscLayout::compute(data);
    let Some(td) = lay.thumb_dock else {
        return false;
    };
    let top_guard = (td.shelf.t - 34.0 * lay.s - 6.0 * lay.s).max(td.inner_clip.t);
    x >= td.inner_clip.l - 4.0 * lay.s
        && x <= td.inner_clip.r + 4.0 * lay.s
        && y >= top_guard
        && y <= td.shelf.b + 6.0 * lay.s
}

/// Returns `(track_top, track_bottom, max_scroll_rows)` for interactive playlist scrollbar dragging.
pub fn playlist_scrollbar_metrics(data: &OscViewData<'_>) -> Option<(f32, f32, usize)> {
    let lay = OscLayout::compute(data);
    let pl = lay.playlist?;
    let s = lay.s;
    let hdr_h = (36.0 * s).round();
    let list_top = pl.t + hdr_h + 4.0 * s;
    let list_bot = pl.b - 6.0 * s;
    let list_h = (list_bot - list_top).max(1.0);
    let vis_rows = (list_h / lay.m.playlist_row_h).floor().max(1.0) as usize;
    let max_scroll = data.playlist_names.len().saturating_sub(vis_rows);
    Some((list_top + 4.0 * s, (list_bot - 4.0 * s).max(list_top + 8.0 * s), max_scroll))
}

fn compute_playlist_hover_tip(lay: &OscLayout, data: &OscViewData<'_>) -> Option<(Rect4, String)> {
    if !data.playlist_visible || data.playlist_anim < 0.5 {
        return None;
    }
    let OscHit::PlaylistItem(idx) = data.hover_hit else {
        return None;
    };
    let pl = lay.playlist?;
    let name = data.playlist_names.get(idx)?;
    let s = lay.s;
    let hdr_h = (36.0 * s).round();
    let list_top = pl.t + hdr_h + 4.0 * s;
    let scroll_pos = data.playlist_scroll_pos.max(0.0);
    let row_y = list_top + (idx as f32 - scroll_pos) * lay.m.playlist_row_h;
    if row_y + lay.m.playlist_row_h < list_top || row_y > pl.b {
        return None;
    }
    let avail_left = pl.l - lay.vl - 22.0 * s;
    if avail_left < 96.0 * s {
        return None;
    }
    let text = format!("[{}/{}]  {name}", idx + 1, data.playlist_names.len());
    let est_w = (text.chars().count() as f32) * 7.6 * s + 26.0 * s;
    let max_w = (360.0 * s).min(avail_left);
    let min_w = (112.0 * s).min(max_w);
    let tip_w = safe_clamp_f32(est_w, min_w, max_w);
    let wrapped_lines = safe_clamp_f32(((est_w - 20.0 * s) / (tip_w - 20.0 * s).max(40.0)).ceil(), 1.0, 3.0);
    let tip_h = (wrapped_lines * 18.0 * s + 14.0 * s).round();
    let tr = pl.l - 10.0 * s;
    let tl = (tr - tip_w).max(lay.vl + 12.0 * s);
    let cy = row_y + lay.m.playlist_row_h * 0.5;
    let tt = safe_clamp_f32(cy - tip_h * 0.5, lay.vt + 12.0 * s, (lay.vb - tip_h - 12.0 * s).max(lay.vt + 12.0 * s));
    Some((Rect4 { l: tl, t: tt, r: tr, b: tt + tip_h }, text))
}

pub fn top_safe_offset_with_layout(lay: &OscLayout, data: &OscViewData<'_>) -> f32 {
    if data.top_alpha > 0.02 {
        lay.top_left
            .or(lay.top_right)
            .map(|r| r.b + 10.0 * lay.s)
            .unwrap_or(lay.vt + 14.0 * lay.s)
    } else {
        lay.vt + 14.0 * lay.s
    }
}

/// Collect frosted backdrop GPU quads:
/// - `LiquidGlass` Blank Page: crystal-clear hero card + 3 Layer-1 active lenses + clear top pills.
/// - `LightCard` Blank Page: `Vec::new()` (feather-light pure Direct2D floating white cards directly over cover wallpaper!).
/// - Image Viewing (BOTH themes): high-contrast smoky charcoal-gray 18px frosted blur pills/sheets ONLY for visible overlays!
pub fn collect_glass_quads_with_layout(
    lay: &OscLayout,
    data: &OscViewData<'_>,
    osd_rect: Option<[f32; 4]>,
) -> Vec<GlassQuad> {
    let is_glass = data.ui_theme == UiTheme::LiquidGlass;
    let s = lay.s;
    let mut quads = Vec::with_capacity(9);

    // 1. Blank Welcome Page (LiquidGlass only; LightCard renders pure airy white cards in Direct2D!)
    if !data.has_image {
        if !is_glass {
            return quads;
        }
        if let Some(ref wl) = lay.welcome {
            let wa = data.welcome_enter.clamp(0.0, 1.0);
            if wa > 0.005 {
                let card_q = GlassQuad::v2_clear_card(
                    wl.card.l,
                    wl.card.t,
                    wl.card.w(),
                    wl.card.h(),
                    28.0 * s,
                    wa,
                )
                .with_user_optics(data.glass_optics, data.backdrop_is_light, 1.0);
                quads.push(card_q);
                let btns = [
                    (wl.btn_open_file, OscHit::WelcomeOpenFile, 1.35f32),
                    (wl.btn_open_folder, OscHit::WelcomeOpenFolder, 1.15f32),
                    (wl.btn_prefs, OscHit::WelcomeOpenPrefs, 1.15f32),
                ];
                for (br, hit_id, tint_mul) in btns {
                    let (h_amt, p_amt) = data.spring_for(hit_id);
                    let r = br.scale_centered(
                        1.0 + h_amt * 0.042 - p_amt * 0.048,
                        1.0 + h_amt * 0.075 - p_amt * 0.055,
                    );
                    let pulse = (h_amt * 0.36 + p_amt * 0.88).clamp(0.0, 1.0);
                    let mut lq = GlassQuad::v2_active_lens(r.l, r.t, r.w(), r.h(), pulse, 0.14, wa)
                        .with_user_optics(data.glass_optics, data.backdrop_is_light, tint_mul);
                    lq.layer = 1;
                    lq.pressure = pulse * 0.78;
                    if h_amt > 0.01 {
                        lq.tint = (lq.tint + h_amt * 0.08).clamp(0.0, 0.45);
                    }
                    if data.glass_optics.frost_pct == 0 {
                        lq.frost = 0.0;
                        lq.backdrop_blur = 0.0;
                    }
                    quads.push(lq);
                }
            }
        }
        let ta = data.top_alpha.clamp(0.0, 1.0);
        if ta > 0.004 {
            if let Some(tl0) = lay.top_left {
                let (mh, mp) = data.spring_for(OscHit::BtnMainMenu);
                let tl = tl0.scale_centered(1.0 + mh * 0.04 - mp * 0.05, 1.0 + mh * 0.07 - mp * 0.05);
                let mut ql = GlassQuad::v2_clear_pill(tl.l, tl.t, tl.w(), tl.h(), ta)
                    .with_user_optics(data.glass_optics, data.backdrop_is_light, 1.0);
                ql.pressure = (mh * 0.26 + mp * 0.72).clamp(0.0, 1.0);
                quads.push(ql);
            }
            if let Some(tr) = lay.top_right {
                let qr = GlassQuad::v2_clear_pill(tr.l, tr.t, tr.w(), tr.h(), ta)
                    .with_user_optics(data.glass_optics, data.backdrop_is_light, 1.0);
                quads.push(qr);
            }
        }
        return quads;
    }

    // 2. Image Viewing Overlays (BOTH themes): smoky-gray 18px frosted blur for 100% contrast on white & black!
    let mk_pill = |r: Rect4, alpha: f32| -> GlassQuad {
        if is_glass {
            GlassQuad::v2_frosted_pill(r.l, r.t, r.w(), r.h(), s, alpha)
        } else {
            GlassQuad::tg_frosted_media_pill(r.l, r.t, r.w(), r.h(), r.h() * 0.5, true, s, alpha)
        }
    };
    let mk_sheet = |x: f32, y: f32, w: f32, h: f32, rad: f32, alpha: f32| -> GlassQuad {
        if is_glass {
            let mut q = GlassQuad::v2_frosted_sheet(x, y, w, h, rad, 18.0 * s, 1.12, 0.22);
            q.opacity = alpha;
            q
        } else {
            GlassQuad::tg_frosted_media_pill(x, y, w, h, rad, false, s, alpha)
        }
    };

    if let Some([ox, oy, ow, oh]) = osd_rect {
        let oa = data.osd_anim.clamp(0.0, 1.0);
        if oa > 0.005 {
            quads.push(mk_sheet(ox, oy, ow, oh, 16.0 * s, oa));
        }
    }

    if let Some(pl) = lay.playlist {
        let pa = data.playlist_anim.clamp(0.0, 1.0);
        if pa > 0.005 {
            quads.push(mk_sheet(pl.l, pl.t, pl.w(), pl.h(), 16.0 * s, pa));
            if let Some((tip_r, _)) = compute_playlist_hover_tip(&lay, data) {
                quads.push(mk_sheet(tip_r.l, tip_r.t, tip_r.w(), tip_r.h(), 12.0 * s, pa));
            }
        }
    }

    let ta = data.top_alpha.clamp(0.0, 1.0);
    if ta > 0.004 {
        if let Some(tl) = lay.top_left {
            quads.push(mk_pill(tl, ta));
        }
        if let Some(tr) = lay.top_right {
            quads.push(mk_pill(tr, ta));
        }
    }

    let ba = safe_clamp_f32(data.bot_alpha, 0.0, 1.0);
    if ba > 0.004 {
        // Borderless macOS Dock: NO outer frosted shelf box! Only the delayed 1s fade-in filename tooltip pill gets a glass quad.
        if let Some(ref td) = lay.thumb_dock {
            let tip_eased = smoothstep01(data.dock_tip_alpha);
            let tip_a = (ba * tip_eased).clamp(0.0, 1.0);
            if tip_a > 0.004 {
                if let Some(hidx) = data.dock_tip_item {
                    if let Some(it) = td.items.iter().find(|it| it.idx == hidx) {
                        if let Some((tip_r, _)) = compute_thumb_dock_tip(lay, data, td, it, tip_eased) {
                            quads.push(mk_sheet(
                                tip_r.l,
                                tip_r.t,
                                tip_r.w(),
                                tip_r.h(),
                                tip_r.h() * 0.5,
                                tip_a,
                            ));
                        }
                    }
                }
            }
        }
        if let Some(bot) = lay.bot {
            quads.push(mk_pill(bot, ba));
            if lay.bot_has_scrub {
                if let OscHit::ScrubBar(t) = data.hover_hit {
                    if let Some(tip_text) = format_scrub_tip(data, t) {
                        let tip_w = ((tip_text.chars().count() as f32) * 7.4 * s + 24.0 * s)
                            .clamp(84.0 * s, ((lay.avail_r - lay.avail_l) - 8.0 * s).max(84.0 * s));
                        let tip_h = 28.0 * s;
                        let tx = (data.hover_x - tip_w * 0.5)
                            .clamp(lay.avail_l, (lay.avail_r - tip_w).max(lay.avail_l));
                        let ty = bot.t - tip_h - 10.0 * s;
                        if ty > lay.vt + 4.0 * s {
                            quads.push(mk_sheet(tx, ty, tip_w, tip_h, tip_h * 0.5, ba));
                        }
                    }
                }
            }
        }
    }

    quads
}

fn compute_thumb_dock_tip(
    lay: &OscLayout,
    data: &OscViewData<'_>,
    td: &ThumbDockLayout,
    it: &ThumbDockItemGeom,
    eased_alpha: f32,
) -> Option<(Rect4, String)> {
    let s = lay.s;
    let name = data.playlist_names.get(it.idx).map(|n| n.as_str()).unwrap_or("");
    let tip_text = format!("{} / {}  {}", it.idx + 1, data.item_count.max(1), name);
    let tip_h = (26.0 * s).round();
    let slide_dy = (1.0 - safe_clamp_f32(eased_alpha, 0.0, 1.0)) * 4.0 * s;
    // Always float strictly ABOVE the tallest thumbnail in the entire Dock (including the centered
    // spotlight card!) so hovering any shorter side thumbnail is NEVER obscured by taller neighbors!
    let dock_peak_top = td.items.iter().map(|c| c.card.t).fold(td.shelf.t, f32::min);
    let ty = dock_peak_top.min(it.card.t) - tip_h - 10.0 * s + slide_dy;
    if ty <= lay.vt + 4.0 * s {
        return None;
    }
    let min_l = td.avail_l + 4.0 * s;
    let mut max_r = (td.avail_r - 4.0 * s).max(min_l + 60.0 * s);
    if let Some(pl) = lay.playlist {
        if data.playlist_anim > 0.05 && ty < pl.b + 4.0 * s && pl.l - min_l >= 100.0 * s {
            max_r = max_r.min(pl.l - 10.0 * s);
        }
    }
    let max_w = (max_r - min_l).min(380.0 * s).max(60.0 * s);
    let min_w = (72.0 * s).min(max_w);
    let tip_w = safe_clamp_f32((tip_text.chars().count() as f32) * 7.3 * s + 24.0 * s, min_w, max_w);
    let cx = (it.card.l + it.card.r) * 0.5;
    let tx = safe_clamp_f32(cx - tip_w * 0.5, min_l, (max_r - tip_w).max(min_l));
    Some((
        Rect4 {
            l: tx,
            t: ty,
            r: tx + tip_w,
            b: ty + tip_h,
        },
        tip_text,
    ))
}

fn format_scrub_tip(data: &OscViewData<'_>, t: f32) -> Option<String> {
    if data.is_animated && data.frame_count > 1 {
        let s = strings(data.lang);
        let target_f = ((t * (data.frame_count - 1) as f32).round() as usize) + 1;
        Some(format!(
            "{}{} / {}{}",
            s.scrub_frame_prefix, target_f, data.frame_count, s.scrub_frame_suffix
        ))
    } else if data.item_count > 1 {
        let target_i = (t * (data.item_count - 1) as f32).round() as usize;
        let name = data.playlist_names.get(target_i).map(|s| s.as_str()).unwrap_or("");
        Some(format!("{} / {}  {}", target_i + 1, data.item_count, name))
    } else {
        None
    }
}

pub struct OscFonts {
    pub dpi_key: u32,
    pub lang: UiLang,
    pub ui_12_ellipsis: IDWriteTextFormat,
    pub ui_12_bold: IDWriteTextFormat,
    pub ui_12_bold_left: IDWriteTextFormat,
    pub ui_11_center: IDWriteTextFormat,
    pub ui_11_right: IDWriteTextFormat,
    pub ui_11_tip: IDWriteTextFormat,
    pub ui_16_bold_center: IDWriteTextFormat,
    pub hero_brand: IDWriteTextFormat,
    pub hero_sub: IDWriteTextFormat,
    pub hero_btn: IDWriteTextFormat,
    pub hero_hint: IDWriteTextFormat,
}

impl OscFonts {
    pub fn dpi_key_for(dpi_scale: f32) -> u32 {
        (dpi_scale.clamp(1.0, 2.5) * 100.0).round() as u32
    }

    pub fn create(dw: &IDWriteFactory, dpi_scale: f32, lang: UiLang) -> Option<Self> {
        let s = dpi_scale.clamp(1.0, 2.5);
        let dpi_key = Self::dpi_key_for(s);
        unsafe {
            let mk = |sz: f32, weight, align, ellipsis: bool| {
                create_text_format_for_lang(
                    dw,
                    lang,
                    sz * s,
                    weight,
                    align,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    ellipsis,
                )
            };

            Some(Self {
                dpi_key,
                lang,
                ui_12_ellipsis: mk(12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
                ui_12_bold: mk(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
                ui_12_bold_left: mk(13.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
                ui_11_center: mk(10.8, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
                ui_11_right: mk(10.8, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, true)?,
                ui_11_tip: mk(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
                ui_16_bold_center: mk(15.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
                hero_brand: mk(34.0, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
                hero_sub: mk(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
                hero_btn: mk(13.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
                hero_hint: mk(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
            })
        }
    }
}

pub fn hit_test(data: &OscViewData<'_>, x: f32, y: f32) -> OscHit {
    let lay = OscLayout::compute(data);
    let s = lay.s;

    // 1. F6 Playlist drawer (header close button + interactive scrollbar + single-line rows)
    if data.playlist_visible {
        if let Some(pl) = lay.playlist {
            if pl.contains(x, y) {
                let hdr_h = (36.0 * s).round();
                let close_r = Rect4 {
                    l: pl.r - 30.0 * s,
                    t: pl.t + 6.0 * s,
                    r: pl.r - 6.0 * s,
                    b: pl.t + hdr_h - 6.0 * s,
                };
                if close_r.contains(x, y) {
                    return OscHit::BtnClosePlaylist;
                }
                if y < pl.t + hdr_h {
                    return OscHit::PlaylistHeader;
                }
                let list_top = pl.t + hdr_h + 4.0 * s;
                let list_bot = pl.b - 6.0 * s;
                let vis_rows = (((list_bot - list_top) / lay.m.playlist_row_h).floor().max(1.0)) as usize;
                let has_scroll = data.playlist_names.len() > vis_rows;
                if has_scroll && x >= pl.r - 16.0 * s {
                    let t_top = list_top + 4.0 * s;
                    let t_bot = (list_bot - 4.0 * s).max(t_top + 8.0 * s);
                    let t = ((y - t_top) / (t_bot - t_top)).clamp(0.0, 1.0);
                    return OscHit::PlaylistScrollbar(t);
                }
                let rel_y = y - list_top + data.playlist_scroll_pos.max(0.0) * lay.m.playlist_row_h;
                let row = (rel_y / lay.m.playlist_row_h).floor() as i32;
                if row >= 0 && (row as usize) < data.playlist_names.len() {
                    return OscHit::PlaylistItem(row as usize);
                }
                return OscHit::PlaylistHeader;
            }
        }
    }

    // 2. Blank Welcome buttons
    if let Some(ref wl) = lay.welcome {
        if wl.btn_open_file.contains(x, y) {
            return OscHit::WelcomeOpenFile;
        }
        if wl.btn_open_folder.contains(x, y) {
            return OscHit::WelcomeOpenFolder;
        }
        if wl.btn_prefs.contains(x, y) {
            return OscHit::WelcomeOpenPrefs;
        }
    }

    // 3. Top Bar (ONLY interactive when top_alpha > 0.05!)
    if data.top_alpha > 0.05 {
        for &(hit, r) in &lay.top_btns {
            if r.contains(x, y) {
                return hit;
            }
        }
        if let Some(tl) = lay.top_left {
            if tl.contains(x, y) {
                if x < tl.l + lay.top_menu_w || !data.has_image {
                    return OscHit::BtnMainMenu;
                }
                return OscHit::TopTitleDrag;
            }
        }
        if let Some(tr) = lay.top_right {
            if tr.contains(x, y) {
                return OscHit::TopTitleDrag;
            }
        }
    }

    // 4. Bottom macOS Thumbnail Dock & Separated Control Capsule (ONLY interactive when bot_alpha > 0.05!)
    if data.bot_alpha > 0.05 {
        if let Some(ref td) = lay.thumb_dock {
            if x >= td.inner_clip.l && x <= td.inner_clip.r {
                for it in td.items.iter().rev() {
                    if it.card.contains(x, y) {
                        return OscHit::ThumbDockItem(it.idx);
                    }
                }
            }
            if td.shelf.contains(x, y) {
                return OscHit::ThumbDockBg;
            }
        }
        if let Some(bot) = lay.bot {
            if bot.contains(x, y) {
                if lay.bot_has_scrub && y < bot.t + lay.m.scrub_h {
                    let track_w = (lay.scrub_r - lay.scrub_l).max(1.0);
                    let t = ((x - lay.scrub_l) / track_w).clamp(0.0, 1.0);
                    return OscHit::ScrubBar(t);
                }
                for &(hit, r) in &lay.bot_btns {
                    if r.contains(x, y) {
                        return hit;
                    }
                }
                return OscHit::BottomBarBg;
            }
        }
    }

    OscHit::None
}

fn c(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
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

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

unsafe fn draw_line_s(
    rt: &ID2D1RenderTarget,
    p0: D2D_POINT_2F,
    p1: D2D_POINT_2F,
    br: &ID2D1Brush,
    sh_br: Option<&ID2D1Brush>,
    w: f32,
    s: f32,
) {
    if let Some(sb) = sh_br {
        rt.DrawLine(
            pt(p0.x + 0.7 * s, p0.y + 0.9 * s),
            pt(p1.x + 0.7 * s, p1.y + 0.9 * s),
            sb,
            w,
            None,
        );
    }
    rt.DrawLine(p0, p1, br, w, None);
}

#[allow(dead_code)]
unsafe fn draw_rect_s(
    rt: &ID2D1RenderTarget,
    r: &D2D_RECT_F,
    br: &ID2D1Brush,
    sh_br: Option<&ID2D1Brush>,
    w: f32,
    s: f32,
) {
    if let Some(sb) = sh_br {
        rt.DrawRectangle(
            &rect(r.left + 0.7 * s, r.top + 0.9 * s, r.right + 0.7 * s, r.bottom + 0.9 * s),
            sb,
            w,
            None,
        );
    }
    rt.DrawRectangle(r, br, w, None);
}

/// Draw crisp Direct2D UI for both `LightCard` (adaptive Light/Dark floating card + custom studio accent)
/// and `LiquidGlass` (adaptive bright/dark optical glass), with independent Top/Bottom frosted gray media bars
/// and a separated macOS Dock-style thumbnail bar.
pub unsafe fn draw_osc_with_layout(
    rt: &ID2D1RenderTarget,
    fonts: &OscFonts,
    lay: &OscLayout,
    data: &OscViewData<'_>,
    thumb_bitmaps: Option<&HashMap<(u64, usize), (ID2D1Bitmap, f32)>>,
) {
    let s = lay.s;
    let loc = strings(data.lang);
    let is_glass = data.ui_theme == UiTheme::LiquidGlass;
    let [ar, ag, ab] = if is_glass {
        [10.0 / 255.0, 132.0 / 255.0, 1.0]
    } else {
        data.accent_rgb
    };
    let cf = |r: f32, g: f32, b: f32, a: f32| D2D1_COLOR_F { r, g, b, a };

    // ========== 1. BLANK WELCOME HERO CONTENT ==========
    if let Some(ref wl) = lay.welcome {
        let wa = data.welcome_enter.clamp(0.0, 1.0);
        if wa > 0.005 {
            if !is_glass {
                let dark_c = data.card_is_dark;
                if let (Ok(sh), Ok(card_bg), Ok(card_bd)) = (
                    rt.CreateSolidColorBrush(
                        &if dark_c { c(0, 0, 0, 0.34 * wa) } else { c(15, 23, 42, 0.11 * wa) },
                        None,
                    ),
                    rt.CreateSolidColorBrush(
                        &if dark_c { c(28, 31, 40, 0.94 * wa) } else { c(255, 255, 255, 0.95 * wa) },
                        None,
                    ),
                    rt.CreateSolidColorBrush(
                        &if dark_c {
                            c(255, 255, 255, 0.12 * wa)
                        } else if data.backdrop_is_light {
                            c(15, 23, 42, 0.13 * wa)
                        } else {
                            c(15, 23, 42, 0.08 * wa)
                        },
                        None,
                    ),
                ) {
                    let sr = rect(
                        wl.card.l - 1.0 * s,
                        wl.card.t + 4.0 * s,
                        wl.card.r + 1.0 * s,
                        wl.card.b + 5.0 * s,
                    );
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: sr, radiusX: 22.0 * s, radiusY: 22.0 * s },
                        &sh,
                    );
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: wl.card.d2d(), radiusX: 20.0 * s, radiusY: 20.0 * s },
                        &card_bg,
                    );
                    rt.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: wl.card.d2d(), radiusX: 20.0 * s, radiusY: 20.0 * s },
                        &card_bd,
                        1.0,
                        None,
                    );
                }
                let Ok(ink_br) = rt.CreateSolidColorBrush(
                    &if dark_c { c(244, 247, 252, wa) } else { c(17, 24, 39, wa) },
                    None,
                ) else { return; };
                let Ok(muted_br) = rt.CreateSolidColorBrush(
                    &if dark_c { c(178, 188, 204, wa) } else { c(91, 97, 104, wa) },
                    None,
                ) else { return; };
                let Ok(faint_br) = rt.CreateSolidColorBrush(
                    &if dark_c { c(138, 149, 168, wa) } else { c(122, 128, 135, wa) },
                    None,
                ) else { return; };
                let Ok(primary_fg) = rt.CreateSolidColorBrush(
                    &if data.accent_fg_dark { c(17, 24, 39, 0.98 * wa) } else { c(255, 255, 255, 0.98 * wa) },
                    None,
                ) else { return; };
                let Ok(outer_hint_br) = rt.CreateSolidColorBrush(
                    &if data.backdrop_is_light { c(24, 32, 44, 0.82 * wa) } else { c(255, 255, 255, 0.95 * wa) },
                    None,
                ) else { return; };

                let brand_r = rect(wl.card.l + 20.0 * s, wl.card.t + 34.0 * s, wl.card.r - 20.0 * s, wl.card.t + 82.0 * s);
                draw_glass_text(rt, "Zero", &fonts.hero_brand, &brand_r, &ink_br, 0.0, s);

                let sub1_r = rect(wl.card.l + 20.0 * s, wl.card.t + 84.0 * s, wl.card.r - 20.0 * s, wl.card.t + 110.0 * s);
                draw_glass_text(rt, loc.welcome_sub1, &fonts.hero_sub, &sub1_r, &muted_br, 0.0, s);

                let sub2_r = rect(wl.card.l + 24.0 * s, wl.card.t + 114.0 * s, wl.card.r - 24.0 * s, wl.card.t + 140.0 * s);
                draw_glass_text(
                    rt,
                    loc.welcome_sub2,
                    &fonts.hero_hint,
                    &sub2_r,
                    &faint_br,
                    0.0,
                    s,
                );

                let btns = [
                    (wl.btn_open_file, loc.welcome_open_file, OscHit::WelcomeOpenFile, true),
                    (wl.btn_open_folder, loc.welcome_open_folder, OscHit::WelcomeOpenFolder, false),
                    (wl.btn_prefs, loc.welcome_prefs, OscHit::WelcomeOpenPrefs, false),
                ];
                for (br, lbl, hit_id, primary) in btns {
                    let (h_amt, p_amt) = data.spring_for(hit_id);
                    let r = br.scale_centered(
                        1.0 + h_amt * 0.03 - p_amt * 0.04,
                        1.0 + h_amt * 0.04 - p_amt * 0.04,
                    );
                    let col = if primary {
                        if h_amt > 0.3 {
                            cf((ar * 1.07).min(1.0), (ag * 1.07).min(1.0), (ab * 1.07).min(1.0), wa)
                        } else {
                            cf(ar, ag, ab, wa)
                        }
                    } else if dark_c {
                        if h_amt > 0.3 { c(54, 62, 78, wa) } else { c(42, 48, 60, wa) }
                    } else if h_amt > 0.3 {
                        c(229, 233, 239, wa)
                    } else {
                        c(241, 243, 246, wa)
                    };
                    if let Ok(fb) = rt.CreateSolidColorBrush(&col, None) {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: r.h() * 0.5, radiusY: r.h() * 0.5 },
                            &fb,
                        );
                    }
                    draw_glass_text(
                        rt,
                        lbl,
                        &fonts.hero_btn,
                        &r.d2d(),
                        if primary { &primary_fg } else { &ink_br },
                        0.0,
                        s,
                    );
                }

                if wl.hint_y + 20.0 * s < lay.vb {
                    let hr = rect(lay.vl + 24.0 * s, wl.hint_y, lay.vr - 24.0 * s, wl.hint_y + 20.0 * s);
                    draw_glass_text(
                        rt,
                        loc.welcome_hint,
                        &fonts.hero_hint,
                        &hr,
                        &outer_hint_br,
                        if data.backdrop_is_light { 0.0 } else { 0.32 * wa },
                        s,
                    );
                }
            } else {
                // Liquid Glass Blank Welcome Hero (automatically adapts ink polarity on light/white vs dark wallpapers!)
                let light_bg = data.backdrop_is_light;
                let Ok(ink_br) = rt.CreateSolidColorBrush(
                    &if light_bg { c(20, 25, 35, 0.96 * wa) } else { c(248, 250, 252, 0.98 * wa) },
                    None,
                ) else { return; };
                let Ok(muted_br) = rt.CreateSolidColorBrush(
                    &if light_bg { c(52, 62, 76, 0.88 * wa) } else { c(241, 245, 249, 0.78 * wa) },
                    None,
                ) else { return; };
                let Ok(faint_br) = rt.CreateSolidColorBrush(
                    &if light_bg { c(68, 78, 94, 0.78 * wa) } else { c(241, 245, 249, 0.62 * wa) },
                    None,
                ) else { return; };
                let gsh = if light_bg { 0.0 } else { 0.24 * wa };

                let brand_r = rect(wl.card.l + 20.0 * s, wl.card.t + 34.0 * s, wl.card.r - 20.0 * s, wl.card.t + 82.0 * s);
                draw_glass_text(rt, "Zero", &fonts.hero_brand, &brand_r, &ink_br, gsh, s);

                let sub1_r = rect(wl.card.l + 20.0 * s, wl.card.t + 84.0 * s, wl.card.r - 20.0 * s, wl.card.t + 110.0 * s);
                draw_glass_text(rt, loc.welcome_sub1, &fonts.hero_sub, &sub1_r, &muted_br, gsh * 0.7, s);

                let sub2_r = rect(wl.card.l + 24.0 * s, wl.card.t + 114.0 * s, wl.card.r - 24.0 * s, wl.card.t + 140.0 * s);
                draw_glass_text(
                    rt,
                    loc.welcome_sub2,
                    &fonts.hero_hint,
                    &sub2_r,
                    &faint_br,
                    gsh * 0.5,
                    s,
                );

                let btns = [
                    (wl.btn_open_file, loc.welcome_open_file, OscHit::WelcomeOpenFile),
                    (wl.btn_open_folder, loc.welcome_open_folder, OscHit::WelcomeOpenFolder),
                    (wl.btn_prefs, loc.welcome_prefs, OscHit::WelcomeOpenPrefs),
                ];
                for (br, lbl, hit_id) in btns {
                    let (h_amt, p_amt) = data.spring_for(hit_id);
                    let r = br.scale_centered(
                        1.0 + h_amt * 0.042 - p_amt * 0.048,
                        1.0 + h_amt * 0.075 - p_amt * 0.055,
                    );
                    draw_glass_text(rt, lbl, &fonts.hero_btn, &r.d2d(), &ink_br, gsh * 0.85, s);
                }

                if wl.hint_y + 20.0 * s < lay.vb {
                    let hr = rect(lay.vl + 24.0 * s, wl.hint_y, lay.vr - 24.0 * s, wl.hint_y + 20.0 * s);
                    draw_glass_text(
                        rt,
                        loc.welcome_hint,
                        &fonts.hero_hint,
                        &hr,
                        &faint_br,
                        gsh * 0.8,
                        s,
                    );
                }
            }
        }
    }

    // ========== 2. INDEPENDENT FLOATING TOP BAR ==========
    let ta = data.top_alpha.clamp(0.0, 1.0);
    if ta > 0.004 && (lay.top_left.is_some() || lay.top_right.is_some()) {
        // Welcome top capsules adapt cleanly to LightCard (light/dark card) and LiquidGlass (light/dark wallpaper)!
        let welcome_card_top = !data.has_image && !is_glass;
        let dark_ink_top = (!data.has_image && !is_glass && !data.card_is_dark)
            || (!data.has_image && is_glass && data.backdrop_is_light);
        let Ok(text_br) = rt.CreateSolidColorBrush(
            &if dark_ink_top { c(24, 32, 44, 0.96 * ta) } else { c(248, 250, 252, 0.98 * ta) },
            None,
        ) else { return; };
        let Ok(muted_br) = rt.CreateSolidColorBrush(
            &if dark_ink_top { c(82, 92, 106, 0.92 * ta) } else { c(241, 245, 249, 0.80 * ta) },
            None,
        ) else { return; };
        let Ok(white_br) = rt.CreateSolidColorBrush(&c(255, 255, 255, 0.98 * ta), None) else { return; };
        let Ok(accent_br) = rt.CreateSolidColorBrush(&cf(ar, ag, ab, 0.98 * ta), None) else { return; };
        let Ok(border_br) = rt.CreateSolidColorBrush(
            &if dark_ink_top { c(15, 23, 42, 0.13 * ta) } else { c(255, 255, 255, 0.16 * ta) },
            None,
        ) else { return; };
        let Ok(active_pill) = rt.CreateSolidColorBrush(
            &if welcome_card_top { cf(ar, ag, ab, 0.18 * ta) } else { c(255, 255, 255, 0.24 * ta) },
            None,
        ) else { return; };
        let icon_sh_owned = if dark_ink_top {
            None
        } else {
            rt.CreateSolidColorBrush(&c(0, 0, 0, 0.44 * ta), None).ok()
        };
        let icon_sh: Option<&ID2D1Brush> = icon_sh_owned.as_ref().map(|b| b as &ID2D1Brush);
        let sh_a = if dark_ink_top { 0.0 } else { 0.56 * ta };

        if welcome_card_top {
            let dark_c = data.card_is_dark;
            if let (Ok(sh), Ok(bg)) = (
                rt.CreateSolidColorBrush(
                    &if dark_c { c(0, 0, 0, 0.30 * ta) } else { c(15, 23, 42, 0.10 * ta) },
                    None,
                ),
                rt.CreateSolidColorBrush(
                    &if dark_c { c(30, 34, 44, 0.92 * ta) } else { c(255, 255, 255, 0.93 * ta) },
                    None,
                ),
            ) {
                for r_opt in [lay.top_left, lay.top_right] {
                    if let Some(r) = r_opt {
                        let rr = r.h() * 0.5;
                        let sr = rect(r.l, r.t + 2.0 * s, r.r, r.b + 3.0 * s);
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sr, radiusX: rr, radiusY: rr }, &sh);
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: rr, radiusY: rr }, &bg);
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: rr, radiusY: rr }, &border_br, 1.0, None);
                    }
                }
            }
        }

        // Top Left Pill ("Zero ▾" + Filename/Zoom when space allows)
        if let Some(tl) = lay.top_left {
            let (mh, mp) = data.spring_for(OscHit::BtnMainMenu);
            if mh > 0.01 || mp > 0.01 {
                let pad = 4.0 * s;
                let mr4 = if lay.top_title_rect.is_some() {
                    Rect4 { l: tl.l + pad, t: tl.t + pad, r: tl.l + lay.top_menu_w - 2.0 * s, b: tl.b - pad }
                } else {
                    Rect4 { l: tl.l + pad, t: tl.t + pad, r: tl.r - pad, b: tl.b - pad }
                }
                .scale_centered(1.0 + mh * 0.03 - mp * 0.06, 1.0 + mh * 0.03 - mp * 0.06);
                let mr = mr4.d2d();
                let rr = (mr.bottom - mr.top) * 0.5;
                let hcol = if dark_ink_top {
                    c(15, 23, 42, (0.07 * mh + 0.05 * mp).clamp(0.0, 0.14) * ta)
                } else {
                    c(255, 255, 255, (0.16 * mh + 0.10 * mp).clamp(0.0, 0.30) * ta)
                };
                if let Ok(hb) = rt.CreateSolidColorBrush(&hcol, None) {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: mr, radiusX: rr, radiusY: rr }, &hb);
                }
            }
            let brand_box = if lay.top_title_rect.is_some() {
                rect(tl.l + 4.0 * s, tl.t, tl.l + lay.top_menu_w, tl.b)
            } else {
                tl.d2d()
            };
            draw_glass_text(rt, "Zero ▾", &fonts.ui_12_bold, &brand_box, &text_br, sh_a, s);

            if let Some(tr_txt) = lay.top_title_rect {
                rt.DrawLine(
                    pt(tl.l + lay.top_menu_w, tl.t + 9.0 * s),
                    pt(tl.l + lay.top_menu_w, tl.b - 9.0 * s),
                    &border_br,
                    1.0,
                    None,
                );
                let title_str = format!(
                    "{}  [{}/{}]  {:.0}%",
                    data.filename,
                    data.item_index + 1,
                    data.item_count.max(1),
                    data.zoom * 100.0
                );
                draw_glass_text(rt, &title_str, &fonts.ui_12_ellipsis, &tr_txt.d2d(), &text_br, sh_a, s);
            }
        }

        // Top Right Window Buttons (strictly driven by `lay.top_btns`!)
        for &(hit, br_slot) in &lay.top_btns {
            let (h_amt, p_amt) = data.spring_for(hit);
            let danger = hit == OscHit::BtnClose;
            let active = match hit {
                OscHit::BtnPin => data.always_on_top,
                OscHit::BtnFullscreen => data.is_fullscreen,
                _ => false,
            };
            if active || h_amt > 0.01 || p_amt > 0.01 {
                let pad = (3.5 * s).min(br_slot.h() * 0.14);
                let br4 = Rect4 {
                    l: br_slot.l + 2.0 * s,
                    t: br_slot.t + pad,
                    r: br_slot.r - 2.0 * s,
                    b: br_slot.b - pad,
                }
                .scale_centered(1.0 + h_amt * 0.06 - p_amt * 0.12, 1.0 + h_amt * 0.06 - p_amt * 0.12);
                let br = br4.d2d();
                let rr = (br.bottom - br.top) * 0.5;
                if danger && (h_amt > 0.01 || p_amt > 0.01) {
                    if let Ok(db) = rt.CreateSolidColorBrush(&c(239, 68, 68, (0.86 * h_amt + 0.14 * p_amt).clamp(0.0, 0.96) * ta), None) {
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: rr, radiusY: rr }, &db);
                    }
                } else if active {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: rr, radiusY: rr }, &active_pill);
                } else {
                    let hcol = if dark_ink_top {
                        c(15, 23, 42, (0.08 * h_amt + 0.05 * p_amt).clamp(0.0, 0.16) * ta)
                    } else {
                        c(255, 255, 255, (0.18 * h_amt + 0.12 * p_amt).clamp(0.0, 0.32) * ta)
                    };
                    if let Ok(hb) = rt.CreateSolidColorBrush(&hcol, None) {
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: rr, radiusY: rr }, &hb);
                    }
                }
            }

            let cx = (br_slot.l + br_slot.r) * 0.5;
            let cy = (br_slot.t + br_slot.b) * 0.5;
            let t_ref: &ID2D1Brush = &text_br;
            let a_ref: &ID2D1Brush = &accent_br;
            let m_ref: &ID2D1Brush = &muted_br;
            let w_ref: &ID2D1Brush = &white_br;

            match hit {
                OscHit::BtnClose => {
                    let d = (4.2 * s).min(br_slot.w() * 0.22);
                    let cb = if dark_ink_top && (h_amt > 0.35 || p_amt > 0.35) { w_ref } else { t_ref };
                    draw_line_s(rt, pt(cx - d, cy - d), pt(cx + d, cy + d), cb, icon_sh, 1.45 * s, s);
                    draw_line_s(rt, pt(cx + d, cy - d), pt(cx - d, cy + d), cb, icon_sh, 1.45 * s, s);
                }
                OscHit::BtnFullscreen => {
                    let fbr = if data.is_fullscreen { a_ref } else { t_ref };
                    let k = 4.6 * s;
                    let arm = 2.6 * s;
                    draw_line_s(rt, pt(cx - k, cy - k), pt(cx - k + arm, cy - k), fbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx - k, cy - k), pt(cx - k, cy - k + arm), fbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx + k, cy - k), pt(cx + k - arm, cy - k), fbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx + k, cy - k), pt(cx + k, cy - k + arm), fbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx - k, cy + k), pt(cx - k + arm, cy + k), fbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx - k, cy + k), pt(cx - k, cy + k - arm), fbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx + k, cy + k), pt(cx + k - arm, cy + k), fbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx + k, cy + k), pt(cx + k, cy + k - arm), fbr, icon_sh, 1.3 * s, s);
                }
                OscHit::BtnMinimize => {
                    draw_line_s(rt, pt(cx - 4.6 * s, cy), pt(cx + 4.6 * s, cy), t_ref, icon_sh, 1.45 * s, s);
                }
                OscHit::BtnPin => {
                    let pbr = if data.always_on_top { a_ref } else { m_ref };
                    draw_line_s(rt, pt(cx - 3.6 * s, cy - 3.6 * s), pt(cx + 3.6 * s, cy - 3.6 * s), pbr, icon_sh, 1.45 * s, s);
                    draw_line_s(rt, pt(cx - 2.3 * s, cy - 3.6 * s), pt(cx - 3.1 * s, cy + 0.9 * s), pbr, icon_sh, 1.25 * s, s);
                    draw_line_s(rt, pt(cx + 2.3 * s, cy - 3.6 * s), pt(cx + 3.1 * s, cy + 0.9 * s), pbr, icon_sh, 1.25 * s, s);
                    draw_line_s(rt, pt(cx - 4.1 * s, cy + 0.9 * s), pt(cx + 4.1 * s, cy + 0.9 * s), pbr, icon_sh, 1.3 * s, s);
                    draw_line_s(rt, pt(cx, cy + 0.9 * s), pt(cx, cy + 5.0 * s), pbr, icon_sh, 1.4 * s, s);
                }
                _ => {}
            }
        }
    }

    // ========== 3. BORDERLESS UNCROPPED macOS DOCK THUMBNAIL BAR & BOTTOM CONTROL CAPSULE ==========
    let ba = data.bot_alpha.clamp(0.0, 1.0);
    if ba > 0.004 {
        if let Some(ref td) = lay.thumb_dock {
            if let (Ok(text_br), Ok(muted_br), Ok(tile_bg), Ok(dot_br), Ok(dot_halo)) = (
                rt.CreateSolidColorBrush(&c(248, 250, 252, 0.98 * ba), None),
                rt.CreateSolidColorBrush(&c(226, 232, 240, 0.72 * ba), None),
                rt.CreateSolidColorBrush(&c(24, 28, 38, 0.76 * ba), None),
                rt.CreateSolidColorBrush(&c(255, 255, 255, 0.98 * ba), None),
                rt.CreateSolidColorBrush(&c(0, 0, 0, 0.42 * ba), None),
            ) {
                // Clip horizontally to [avail_l, avail_r] (strictly left of F6 File List!) while keeping top open for magnification
                rt.PushAxisAlignedClip(&td.inner_clip.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                // Sort drawing order by ascending scale so the largest hovered thumbnail always draws on top!
                let mut draw_order: Vec<usize> = (0..td.items.len()).collect();
                draw_order.sort_by(|&a, &b| {
                    td.items[a]
                        .scale
                        .partial_cmp(&td.items[b].scale)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });

                for k in draw_order {
                    let it = td.items[k];
                    let item_a = (ba * it.alpha).clamp(0.0, 1.0);
                    if item_a <= 0.004 {
                        continue;
                    }
                    let is_pressed = data.pressed_hit == OscHit::ThumbDockItem(it.idx);
                    let card = if is_pressed {
                        it.card.scale_centered(0.93, 0.93)
                    } else {
                        it.card
                    };
                    let min_side = card.w().min(card.h());
                    let rad = safe_clamp_f32(min_side * 0.11, 2.5 * s, 11.0 * s).min(min_side * 0.45);

                    // Draw pure, clean uncropped aspect-preserving ID2D1Bitmap with ZERO border strokes or hard bottom gray shadow
                    let bmp_opt = thumb_bitmaps
                        .and_then(|m| m.get(&(data.library_id, it.idx)))
                        .map(|(b, _)| b);
                    if let Some(bmp) = bmp_opt {
                        rt.DrawBitmap(
                            bmp,
                            Some(&card.d2d()),
                            item_a,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    } else if it.alpha >= 0.99 {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: card.d2d(), radiusX: rad, radiusY: rad },
                            &tile_bg,
                        );
                        let num_str = format!("{}", it.idx + 1);
                        draw_glass_text(
                            rt,
                            &num_str,
                            &fonts.ui_11_center,
                            &card.d2d(),
                            &muted_br,
                            0.30 * item_a,
                            s,
                        );
                    } else if let (Ok(t_br), Ok(m_br)) = (
                        rt.CreateSolidColorBrush(&c(24, 28, 38, 0.76 * item_a), None),
                        rt.CreateSolidColorBrush(&c(226, 232, 240, 0.72 * item_a), None),
                    ) {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: card.d2d(), radiusX: rad, radiusY: rad },
                            &t_br,
                        );
                        let num_str = format!("{}", it.idx + 1);
                        draw_glass_text(
                            rt,
                            &num_str,
                            &fonts.ui_11_center,
                            &card.d2d(),
                            &m_br,
                            0.30 * item_a,
                            s,
                        );
                    }
                }

                // Fixed center active indicator dot anchored strictly beneath the centered largest thumbnail
                if !td.items.is_empty() {
                    let dot_x = td.cx + data.dock_wrap_shake_px;
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(dot_x, td.dot_cy + 0.5 * s),
                            radiusX: 3.2 * s,
                            radiusY: 3.2 * s,
                        },
                        &dot_halo,
                    );
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(dot_x, td.dot_cy),
                            radiusX: 2.3 * s,
                            radiusY: 2.3 * s,
                        },
                        &dot_br,
                    );
                }

                rt.PopAxisAlignedClip();
                let _ = &text_br;
            }
        }

        if let Some(bot) = lay.bot {
            let Ok(text_br) = rt.CreateSolidColorBrush(&c(248, 250, 252, 0.98 * ba), None) else { return; };
            let Ok(muted_br) = rt.CreateSolidColorBrush(&c(241, 245, 249, 0.80 * ba), None) else { return; };
            let Ok(active_pill) = rt.CreateSolidColorBrush(&c(255, 255, 255, 0.24 * ba), None) else { return; };
            let Ok(track_bg) = rt.CreateSolidColorBrush(&c(255, 255, 255, 0.24 * ba), None) else { return; };
            let Ok(track_fill) = rt.CreateSolidColorBrush(&c(248, 250, 252, 0.94 * ba), None) else { return; };
            let icon_sh_owned = rt.CreateSolidColorBrush(&c(0, 0, 0, 0.44 * ba), None).ok();
            let icon_sh: Option<&ID2D1Brush> = icon_sh_owned.as_ref().map(|b| b as &ID2D1Brush);
            let sh_a = 0.56 * ba;

            if lay.bot_has_scrub {
                let track_y = bot.t + lay.m.scrub_h * 0.5 + 2.0 * s;
                let track_h = 3.2 * s;
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(lay.scrub_l, track_y - track_h * 0.5, lay.scrub_r, track_y + track_h * 0.5),
                        radiusX: track_h * 0.5,
                        radiusY: track_h * 0.5,
                    },
                    &track_bg,
                );
                let progress = if data.is_animated && data.frame_count > 1 {
                    data.frame_index as f32 / (data.frame_count - 1) as f32
                } else if data.item_count > 1 {
                    data.item_index as f32 / (data.item_count - 1) as f32
                } else {
                    1.0
                };
                let fill_x = lay.scrub_l + (lay.scrub_r - lay.scrub_l) * progress.clamp(0.0, 1.0);
                if fill_x > lay.scrub_l + 1.0 {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: rect(lay.scrub_l, track_y - track_h * 0.5, fill_x, track_y + track_h * 0.5),
                            radiusX: track_h * 0.5,
                            radiusY: track_h * 0.5,
                        },
                        &track_fill,
                    );
                }
                let thumb_r = if matches!(data.hover_hit, OscHit::ScrubBar(_)) { 5.0 * s } else { 3.8 * s };
                rt.FillEllipse(&D2D1_ELLIPSE { point: pt(fill_x, track_y), radiusX: thumb_r, radiusY: thumb_r }, &text_br);

                if let OscHit::ScrubBar(t) = data.hover_hit {
                    if let Some(tip_text) = format_scrub_tip(data, t) {
                        let tip_w = ((tip_text.chars().count() as f32) * 7.4 * s + 24.0 * s)
                            .clamp(84.0 * s, ((lay.avail_r - lay.avail_l) - 8.0 * s).max(84.0 * s));
                        let tip_h = 28.0 * s;
                        let tx = (data.hover_x - tip_w * 0.5)
                            .clamp(lay.avail_l, (lay.avail_r - tip_w).max(lay.avail_l));
                        let ty = bot.t - tip_h - 10.0 * s;
                        if ty > lay.vt + 4.0 * s {
                            draw_glass_text(rt, &tip_text, &fonts.ui_11_center, &rect(tx + 6.0, ty, tx + tip_w - 6.0, ty + tip_h), &text_br, sh_a, s);
                        }
                    }
                }
            }

            let t_ref: &ID2D1Brush = &text_br;
            for &(hit, br_slot) in &lay.bot_btns {
                let (h_amt, p_amt) = data.spring_for(hit);
                let is_100 = data.has_image && (data.zoom - 1.0).abs() < 0.01;
                let active = match hit {
                    OscHit::BtnPlaylist => data.playlist_visible,
                    OscHit::BtnOsd => data.show_osd,
                    OscHit::BtnActual100 => is_100,
                    _ => false,
                };
                if active || h_amt > 0.01 || p_amt > 0.01 {
                    let br4 = Rect4 {
                        l: br_slot.l + 2.0 * s,
                        t: br_slot.t + 4.0 * s,
                        r: br_slot.r - 2.0 * s,
                        b: br_slot.b - 4.0 * s,
                    }
                    .scale_centered(1.0 + h_amt * 0.06 - p_amt * 0.12, 1.0 + h_amt * 0.06 - p_amt * 0.12);
                    let br = br4.d2d();
                    let rr = (br.bottom - br.top) * 0.5;
                    if active {
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: rr, radiusY: rr }, &active_pill);
                    } else if hit == OscHit::BtnDelete {
                        if let Ok(hb) = rt.CreateSolidColorBrush(&c(239, 68, 68, (0.28 * h_amt + 0.16 * p_amt).clamp(0.0, 0.44) * ba), None) {
                            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: rr, radiusY: rr }, &hb);
                        }
                    } else if let Ok(hb) = rt.CreateSolidColorBrush(&c(255, 255, 255, (0.18 * h_amt + 0.12 * p_amt).clamp(0.0, 0.32) * ba), None) {
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: rr, radiusY: rr }, &hb);
                    }
                }

                let cx = (br_slot.l + br_slot.r) * 0.5;
                let cy = (br_slot.t + br_slot.b) * 0.5;
                match hit {
                    OscHit::BtnPlayPause => {
                        if data.anim_playing {
                            rt.FillRectangle(&rect(cx - 3.8 * s, cy - 4.8 * s, cx - 1.4 * s, cy + 4.8 * s), &text_br);
                            rt.FillRectangle(&rect(cx + 1.4 * s, cy - 4.8 * s, cx + 3.8 * s, cy + 4.8 * s), &text_br);
                        } else {
                            draw_line_s(rt, pt(cx - 3.4 * s, cy - 4.8 * s), pt(cx + 4.4 * s, cy), t_ref, icon_sh, 1.7 * s, s);
                            draw_line_s(rt, pt(cx + 4.4 * s, cy), pt(cx - 3.4 * s, cy + 4.8 * s), t_ref, icon_sh, 1.7 * s, s);
                            draw_line_s(rt, pt(cx - 3.4 * s, cy + 4.8 * s), pt(cx - 3.4 * s, cy - 4.8 * s), t_ref, icon_sh, 1.7 * s, s);
                        }
                    }
                    OscHit::BtnPrev => {
                        draw_line_s(rt, pt(cx - 4.4 * s, cy - 4.4 * s), pt(cx - 4.4 * s, cy + 4.4 * s), t_ref, icon_sh, 1.5 * s, s);
                        draw_line_s(rt, pt(cx + 3.8 * s, cy - 4.4 * s), pt(cx - 2.4 * s, cy), t_ref, icon_sh, 1.5 * s, s);
                        draw_line_s(rt, pt(cx - 2.4 * s, cy), pt(cx + 3.8 * s, cy + 4.4 * s), t_ref, icon_sh, 1.5 * s, s);
                    }
                    OscHit::BtnNext => {
                        draw_line_s(rt, pt(cx + 4.4 * s, cy - 4.4 * s), pt(cx + 4.4 * s, cy + 4.4 * s), t_ref, icon_sh, 1.5 * s, s);
                        draw_line_s(rt, pt(cx - 3.8 * s, cy - 4.4 * s), pt(cx + 2.4 * s, cy), t_ref, icon_sh, 1.5 * s, s);
                        draw_line_s(rt, pt(cx + 2.4 * s, cy), pt(cx - 3.8 * s, cy + 4.4 * s), t_ref, icon_sh, 1.5 * s, s);
                    }
                    OscHit::BtnOpen => {
                        draw_line_s(rt, pt(cx - 4.2 * s, cy + 0.8 * s), pt(cx, cy - 4.2 * s), t_ref, icon_sh, 1.45 * s, s);
                        draw_line_s(rt, pt(cx, cy - 4.2 * s), pt(cx + 4.2 * s, cy + 0.8 * s), t_ref, icon_sh, 1.45 * s, s);
                        draw_line_s(rt, pt(cx - 4.8 * s, cy + 4.2 * s), pt(cx + 4.8 * s, cy + 4.2 * s), t_ref, icon_sh, 1.55 * s, s);
                    }
                    OscHit::BtnPlaylist => {
                        for dy in [-3.4f32, 0.0, 3.4] {
                            draw_line_s(rt, pt(cx - 4.8 * s, cy + dy * s), pt(cx + 4.8 * s, cy + dy * s), t_ref, icon_sh, 1.35 * s, s);
                        }
                    }
                    OscHit::BtnPreferences => {
                        if let Some(sb) = icon_sh {
                            rt.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx + 0.7 * s, cy + 0.9 * s), radiusX: 4.1 * s, radiusY: 4.1 * s }, sb, 1.45 * s, None);
                        }
                        rt.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 4.1 * s, radiusY: 4.1 * s }, &text_br, 1.45 * s, None);
                        rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 1.5 * s, radiusY: 1.5 * s }, &text_br);
                    }
                    OscHit::BtnOsd => {
                        draw_glass_text(rt, "i", &fonts.ui_12_bold, &br_slot.d2d(), &text_br, sh_a, s);
                    }
                    OscHit::BtnRotateCw => {
                        draw_glass_text(rt, "↻", &fonts.ui_12_bold, &br_slot.d2d(), &text_br, sh_a, s);
                    }
                    OscHit::BtnDelete => {
                        // Crisp vector trash can icon (subtle crimson tint on hover/press)
                        let hot = (h_amt + p_amt).clamp(0.0, 1.0);
                        let del_owned = if hot > 0.05 {
                            let r = (248.0 + (252.0 - 248.0) * hot).round() as u8;
                            let g = (250.0 + (165.0 - 250.0) * hot).round() as u8;
                            let b = (252.0 + (165.0 - 252.0) * hot).round() as u8;
                            rt.CreateSolidColorBrush(&c(r, g, b, 0.98 * ba), None).ok()
                        } else {
                            None
                        };
                        let d_ref: &ID2D1Brush = del_owned.as_ref().map(|b| b as &ID2D1Brush).unwrap_or(t_ref);
                        let sw = 1.32 * s;
                        // Lid handle
                        draw_line_s(rt, pt(cx - 1.7 * s, cy - 5.1 * s), pt(cx + 1.7 * s, cy - 5.1 * s), d_ref, icon_sh, sw, s);
                        draw_line_s(rt, pt(cx - 1.7 * s, cy - 5.1 * s), pt(cx - 1.7 * s, cy - 3.5 * s), d_ref, icon_sh, sw, s);
                        draw_line_s(rt, pt(cx + 1.7 * s, cy - 5.1 * s), pt(cx + 1.7 * s, cy - 3.5 * s), d_ref, icon_sh, sw, s);
                        // Lid crossbar
                        draw_line_s(rt, pt(cx - 4.8 * s, cy - 3.5 * s), pt(cx + 4.8 * s, cy - 3.5 * s), d_ref, icon_sh, sw, s);
                        // Tapered bin body
                        draw_line_s(rt, pt(cx - 3.6 * s, cy - 3.5 * s), pt(cx - 2.9 * s, cy + 4.7 * s), d_ref, icon_sh, sw, s);
                        draw_line_s(rt, pt(cx + 3.6 * s, cy - 3.5 * s), pt(cx + 2.9 * s, cy + 4.7 * s), d_ref, icon_sh, sw, s);
                        draw_line_s(rt, pt(cx - 2.9 * s, cy + 4.7 * s), pt(cx + 2.9 * s, cy + 4.7 * s), d_ref, icon_sh, sw, s);
                        // Two clean vertical ribs
                        draw_line_s(rt, pt(cx - 1.2 * s, cy - 1.4 * s), pt(cx - 1.0 * s, cy + 2.6 * s), d_ref, icon_sh, 1.15 * s, s);
                        draw_line_s(rt, pt(cx + 1.2 * s, cy - 1.4 * s), pt(cx + 1.0 * s, cy + 2.6 * s), d_ref, icon_sh, 1.15 * s, s);
                    }
                    OscHit::BtnActual100 => {
                        draw_glass_text(
                            rt,
                            loc.osc_actual_100,
                            &fonts.ui_11_center,
                            &br_slot.d2d(),
                            if is_100 { &text_br } else { &muted_br },
                            sh_a,
                            s,
                        );
                    }
                    _ => {}
                }
            }

            if let Some(ir) = lay.bot_info_rect {
                if data.img_w > 0 {
                    let info_str = if data.format_badge.is_empty() {
                        format!("{}×{}  ·  {:.0}%", data.img_w, data.img_h, data.zoom * 100.0)
                    } else {
                        format!("{}×{}  ·  {}", data.img_w, data.img_h, data.format_badge)
                    };
                    draw_glass_text(rt, &info_str, &fonts.ui_12_ellipsis, &ir.d2d(), &muted_br, sh_a, s);
                }
            }
        }
    }

    // ========== 4. F6 FLOATING PLAYLIST DRAWER (Single-Line Ellipsis + Scrollbar Thumb + Hover Full-Name Tooltip) ==========
    if let Some(pl) = lay.playlist {
        let pa = data.playlist_anim.clamp(0.0, 1.0);
        if pa > 0.005 {
            let Ok(border_br) = rt.CreateSolidColorBrush(&c(255, 255, 255, 0.14 * pa), None) else { return; };
            let Ok(hover_br) = rt.CreateSolidColorBrush(&c(255, 255, 255, 0.12 * pa), None) else { return; };
            let Ok(active_br) = rt.CreateSolidColorBrush(
                &if is_glass { c(255, 255, 255, 0.22 * pa) } else { cf(ar, ag, ab, 0.48 * pa) },
                None,
            ) else { return; };
            let Ok(text_br) = rt.CreateSolidColorBrush(&c(248, 250, 252, 0.98 * pa), None) else { return; };
            let Ok(muted_br) = rt.CreateSolidColorBrush(&c(241, 245, 249, 0.78 * pa), None) else { return; };
            let Ok(idx_br) = rt.CreateSolidColorBrush(&c(241, 245, 249, 0.50 * pa), None) else { return; };

            let hdr_h = (36.0 * s).round();
            rt.DrawLine(pt(pl.l + 12.0 * s, pl.t + hdr_h), pt(pl.r - 12.0 * s, pl.t + hdr_h), &border_br, 0.9, None);

            let hdr_str = format!("{} · {}", loc.playlist_title, data.playlist_names.len());
            draw_glass_text(
                rt,
                &hdr_str,
                &fonts.ui_12_bold_left,
                &rect(pl.l + 14.0 * s, pl.t, pl.r - 36.0 * s, pl.t + hdr_h),
                &text_br,
                0.44 * pa,
                s,
            );

            // Compact header close (×) button
            let close_r = Rect4 {
                l: pl.r - 30.0 * s,
                t: pl.t + 6.0 * s,
                r: pl.r - 6.0 * s,
                b: pl.t + hdr_h - 6.0 * s,
            };
            if data.hover_hit == OscHit::BtnClosePlaylist {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: close_r.d2d(), radiusX: close_r.h() * 0.5, radiusY: close_r.h() * 0.5 },
                    &hover_br,
                );
            }
            let ccx = (close_r.l + close_r.r) * 0.5;
            let ccy = (close_r.t + close_r.b) * 0.5;
            let cd = 3.8 * s;
            rt.DrawLine(pt(ccx - cd, ccy - cd), pt(ccx + cd, ccy + cd), &muted_br, 1.35 * s, None);
            rt.DrawLine(pt(ccx + cd, ccy - cd), pt(ccx - cd, ccy + cd), &muted_br, 1.35 * s, None);

            let list_top = pl.t + hdr_h + 4.0 * s;
            let list_bot = pl.b - 6.0 * s;
            let list_h = (list_bot - list_top).max(1.0);
            let vis_rows_f = (list_h / lay.m.playlist_row_h).max(1.0);
            let vis_rows_cap = vis_rows_f.floor().max(1.0) as usize;
            let total_rows = data.playlist_names.len();
            let has_scroll = total_rows > vis_rows_cap;
            let row_right_pad = if has_scroll { 16.0 * s } else { 10.0 * s };

            let scroll_pos = data.playlist_scroll_pos.max(0.0);
            let start = scroll_pos.floor() as usize;
            let frac_y = (scroll_pos - start as f32) * lay.m.playlist_row_h;
            let draw_rows = (vis_rows_f.ceil() as usize + 2).max(1);

            rt.PushAxisAlignedClip(
                &rect(pl.l, list_top, pl.r, list_bot),
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
            for row_i in 0..draw_rows {
                let idx = start + row_i;
                if idx >= total_rows {
                    break;
                }
                let rt_y = list_top + row_i as f32 * lay.m.playlist_row_h - frac_y;
                let rb_y = rt_y + lay.m.playlist_row_h - 2.0 * s;
                if rt_y >= list_bot {
                    break;
                }
                if rb_y <= list_top {
                    continue;
                }
                let is_cur = idx == data.item_index && data.item_count > 0;
                let is_hov = data.hover_hit == OscHit::PlaylistItem(idx);
                if is_cur || is_hov {
                    let rr = rect(pl.l + 8.0 * s, rt_y, pl.r - row_right_pad + 2.0 * s, rb_y);
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: rr, radiusX: 8.0 * s, radiusY: 8.0 * s },
                        if is_cur { &active_br } else { &hover_br },
                    );
                }
                let idx_str = format!("{:>2}", idx + 1);
                draw_glass_text(
                    rt,
                    &idx_str,
                    &fonts.ui_11_right,
                    &rect(pl.l + 10.0 * s, rt_y, pl.l + 32.0 * s, rb_y),
                    if is_cur { &text_br } else { &idx_br },
                    0.34 * pa,
                    s,
                );
                draw_glass_text(
                    rt,
                    &data.playlist_names[idx],
                    &fonts.ui_12_ellipsis,
                    &rect(pl.l + 38.0 * s, rt_y, pl.r - row_right_pad - 2.0 * s, rb_y),
                    if is_cur || is_hov { &text_br } else { &muted_br },
                    0.38 * pa,
                    s,
                );
            }
            rt.PopAxisAlignedClip();

            // Interactive right-edge scrollbar track & draggable thumb
            if has_scroll {
                let t_top = list_top + 4.0 * s;
                let t_bot = (list_bot - 4.0 * s).max(t_top + 12.0 * s);
                let track_h = t_bot - t_top;
                let max_scroll = total_rows.saturating_sub(vis_rows_cap).max(1) as f32;
                let ratio = safe_clamp_f32(vis_rows_f / total_rows as f32, 0.08, 1.0);
                let min_thumb = (24.0 * s).min(track_h);
                let thumb_h = safe_clamp_f32(track_h * ratio, min_thumb, track_h);
                let frac = safe_clamp_f32(scroll_pos / max_scroll, 0.0, 1.0);
                let thumb_y = t_top + (track_h - thumb_h) * frac;
                let sb_hot = matches!(data.hover_hit, OscHit::PlaylistScrollbar(_))
                    || matches!(data.pressed_hit, OscHit::PlaylistScrollbar(_));
                let tr_w = if sb_hot { 6.0 * s } else { 4.2 * s };
                let tr_r = pl.r - 5.0 * s;
                let tr_l = tr_r - tr_w;

                if let Ok(trk_br) = rt.CreateSolidColorBrush(&c(255, 255, 255, 0.12 * pa), None) {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: rect(tr_l, t_top, tr_r, t_bot),
                            radiusX: tr_w * 0.5,
                            radiusY: tr_w * 0.5,
                        },
                        &trk_br,
                    );
                }
                if let Ok(th_br) = rt.CreateSolidColorBrush(
                    &c(255, 255, 255, if sb_hot { 0.78 * pa } else { 0.46 * pa }),
                    None,
                ) {
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: rect(tr_l, thumb_y, tr_r, thumb_y + thumb_h),
                            radiusX: tr_w * 0.5,
                            radiusY: tr_w * 0.5,
                        },
                        &th_br,
                    );
                }
            }

            // Full-filename floating hover tooltip pill to the left of the hovered row!
            if let Some((tip_r, tip_text)) = compute_playlist_hover_tip(&lay, data) {
                draw_glass_text(
                    rt,
                    &tip_text,
                    &fonts.ui_11_tip,
                    &rect(tip_r.l + 12.0 * s, tip_r.t + 4.0 * s, tip_r.r - 12.0 * s, tip_r.b - 4.0 * s),
                    &text_br,
                    0.46 * pa,
                    s,
                );
            }
        }
    }

    // ========== 5. TOPMOST Z-LAYER: DELAYED 1.0s THUMBNAIL DOCK FILENAME TOOLTIP ==========
    // Rendered strictly ABOVE every thumbnail & playlist panel so nothing can ever occlude the filename pill!
    if ba > 0.004 {
        if let Some(ref td) = lay.thumb_dock {
            let tip_eased = smoothstep01(data.dock_tip_alpha);
            let tip_a = (ba * tip_eased).clamp(0.0, 1.0);
            if tip_a > 0.004 {
                if let Some(hidx) = data.dock_tip_item {
                    if let Some(it) = td.items.iter().find(|it| it.idx == hidx) {
                        if let Some((tip_r, tip_text)) =
                            compute_thumb_dock_tip(lay, data, td, it, tip_eased)
                        {
                            if let Ok(tip_br) =
                                rt.CreateSolidColorBrush(&c(248, 250, 252, 0.98 * tip_a), None)
                            {
                                draw_glass_text(
                                    rt,
                                    &tip_text,
                                    &fonts.ui_11_center,
                                    &rect(tip_r.l + 8.0 * s, tip_r.t, tip_r.r - 8.0 * s, tip_r.b),
                                    &tip_br,
                                    0.48 * tip_a,
                                    s,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = D2D1_DRAW_TEXT_OPTIONS_CLIP;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects_overlap(a: Rect4, b: Rect4) -> bool {
        let eps = 0.25;
        a.l + eps < b.r && b.l + eps < a.r && a.t + eps < b.b && b.t + eps < a.b
    }

    #[test]
    fn swapped_dock_and_playlist_never_overlap_across_all_window_sizes() {
        let names: Vec<String> = (1..=52)
            .map(|i| format!("{i:02}_sample_long_filename_test_card.jpg"))
            .collect();
        let aspects: Vec<f32> = (0..52)
            .map(|i| match i % 5 {
                0 => 1.6,
                1 => 0.75,
                2 => 1.77,
                3 => 0.1,
                _ => 2.2,
            })
            .collect();

        let sizes = [
            (140.0f32, 100.0f32),
            (240.0, 180.0),
            (320.0, 240.0),
            (420.0, 300.0),
            (640.0, 480.0),
            (800.0, 500.0),
            (960.0, 600.0),
            (1280.0, 720.0),
            (1920.0, 1080.0),
            (3840.0, 2160.0),
        ];

        for (w, h) in sizes {
            let data = OscViewData {
                vis_rect: [0.0, 0.0, w, h],
                dpi_scale: 1.0,
                lang: UiLang::ZhCn,
                ui_theme: UiTheme::LightCard,
                glass_optics: GlassOptics::default(),
                backdrop_is_light: false,
                card_is_dark: true,
                accent_rgb: [0.92, 0.27, 0.49],
                accent_fg_dark: false,
                has_image: true,
                can_delete: true,
                top_alpha: 1.0,
                top_slide: 1.0,
                bot_alpha: 1.0,
                bot_slide: 1.0,
                welcome_enter: 1.0,
                playlist_visible: true,
                playlist_anim: 1.0,
                osd_anim: 1.0,
                is_fullscreen: false,
                always_on_top: false,
                show_osd: true,
                is_animated: false,
                anim_playing: true,
                filename: &names[0],
                format_badge: "JPEG",
                img_w: w as u32,
                img_h: h as u32,
                zoom: 1.0,
                library_id: 1,
                item_index: 25,
                item_count: names.len(),
                frame_index: 0,
                frame_count: 1,
                hover_hit: OscHit::ThumbDockItem(25),
                pressed_hit: OscHit::None,
                hit_springs: &[],
                hover_x: w * 0.35,
                playlist_names: &names,
                thumb_aspects: &aspects,
                playlist_scroll_pos: 0.0,
                dock_scroll_pos: 25.5,
                dock_wrap_shake_px: 0.0,
                dock_tip_item: Some(25),
                dock_tip_alpha: 1.0,
                loop_folder: true,
            };

            let lay = OscLayout::compute(&data);

            // 0. Opening F6 File List MUST NEVER squeeze or shift Bottom Control Bar or Thumbnail Dock!
            let mut closed_data = data.clone();
            closed_data.playlist_visible = false;
            closed_data.playlist_anim = 0.0;
            let lay_closed = OscLayout::compute(&closed_data);
            if let (Some(b_open), Some(b_closed)) = (lay.bot, lay_closed.bot) {
                assert!(
                    (b_open.l - b_closed.l).abs() < 0.5 && (b_open.r - b_closed.r).abs() < 0.5,
                    "size {w}x{h}: F6 File List squeezed Bottom Control Bar! open={b_open:?} closed={b_closed:?}"
                );
            }
            if let (Some(ref td_open), Some(ref td_closed)) = (&lay.thumb_dock, &lay_closed.thumb_dock) {
                assert!(
                    (td_open.cx - td_closed.cx).abs() < 0.5
                        && (td_open.inner_clip.l - td_closed.inner_clip.l).abs() < 0.5
                        && (td_open.inner_clip.r - td_closed.inner_clip.r).abs() < 0.5,
                    "size {w}x{h}: F6 File List squeezed Thumbnail Dock!"
                );
            }
            if let Some(pl) = lay.playlist {
                if let Some(tl) = lay.top_left.or(lay.top_right) {
                    assert!(
                        pl.t >= tl.b - 0.5,
                        "size {w}x{h}: Playlist top {} must stay strictly below Top Bar bottom {}",
                        pl.t,
                        tl.b
                    );
                }
                if let Some(ref td) = lay.thumb_dock {
                    let min_card_t = td.items.iter().map(|it| it.card.t).fold(td.shelf.t, f32::min);
                    assert!(
                        pl.b <= min_card_t + 0.5,
                        "size {w}x{h}: Playlist bottom {} must stay strictly above Dock top {}",
                        pl.b,
                        min_card_t
                    );
                } else if let Some(bot) = lay.bot {
                    assert!(
                        pl.b <= bot.t + 0.5,
                        "size {w}x{h}: Playlist bottom {} must stay strictly above Bottom Bar top {}",
                        pl.b,
                        bot.t
                    );
                }
            }

            // 1. Swapped order: Dock MUST sit strictly above Bottom Control Bar!
            if let (Some(ref td), Some(bot)) = (&lay.thumb_dock, lay.bot) {
                assert!(
                    td.shelf.b <= bot.t + 0.5,
                    "size {w}x{h}: Dock bottom {} must be above Control Bar top {}",
                    td.shelf.b,
                    bot.t
                );
            }
            // 1b. Trash-can delete button appears cleanly in Tier 2/3 when `can_delete = true`
            //     and is omitted when `can_delete = false` (archive items), with ZERO button overlap!
            if w >= 420.0 && h >= 240.0 {
                assert!(
                    lay.bot_btns.iter().any(|(hit, _)| *hit == OscHit::BtnDelete),
                    "size {w}x{h}: BtnDelete should be present in bottom bar when can_delete=true"
                );
                let mut arc_data = data.clone();
                arc_data.can_delete = false;
                let arc_lay = OscLayout::compute(&arc_data);
                assert!(
                    !arc_lay.bot_btns.iter().any(|(hit, _)| *hit == OscHit::BtnDelete),
                    "size {w}x{h}: BtnDelete must be hidden for archive items (can_delete=false)"
                );
            }
            for i in 0..lay.bot_btns.len() {
                for j in (i + 1)..lay.bot_btns.len() {
                    assert!(
                        !rects_overlap(lay.bot_btns[i].1, lay.bot_btns[j].1),
                        "size {w}x{h}: overlapping bottom bar buttons {:?} and {:?}",
                        lay.bot_btns[i].0,
                        lay.bot_btns[j].0
                    );
                }
            }

            // 2. Collect every major UI rect and assert ZERO pairwise intersection & strict containment
            let mut boxes: Vec<(&str, Rect4)> = Vec::new();
            if let Some(r) = lay.top_left { boxes.push(("top_left", r)); }
            if let Some(r) = lay.top_right { boxes.push(("top_right", r)); }
            if let Some(r) = lay.bot { boxes.push(("bot", r)); }
            if let Some(r) = lay.playlist { boxes.push(("playlist", r)); }
            if let Some(ref td) = lay.thumb_dock {
                let mut min_t = td.shelf.t;
                for it in &td.items {
                    min_t = min_t.min(it.card.t);
                }
                boxes.push((
                    "thumb_dock",
                    Rect4 {
                        l: td.inner_clip.l,
                        t: min_t,
                        r: td.inner_clip.r,
                        b: td.shelf.b,
                    },
                ));
            }
            if let Some([hl, ht, hr, hb]) = hud_safe_bounds_with_layout(&lay, &data) {
                boxes.push(("hud_safe", Rect4 { l: hl, t: ht, r: hr, b: hb }));
            }

            for (name, r) in &boxes {
                assert!(
                    r.l >= -0.5 && r.t >= -0.5 && r.r <= w + 0.5 && r.b <= h + 0.5,
                    "size {w}x{h}: {name} out of bounds: {r:?}"
                );
            }
            for i in 0..boxes.len() {
                for j in (i + 1)..boxes.len() {
                    assert!(
                        !rects_overlap(boxes[i].1, boxes[j].1),
                        "size {w}x{h}: {} ({:?}) overlapped {} ({:?})",
                        boxes[i].0,
                        boxes[i].1,
                        boxes[j].0,
                        boxes[j].1
                    );
                }
            }
        }
    }

    #[test]
    fn dock_center_locked_cyclic_and_non_cyclic_ignore_mouse_hover() {
        for &loop_folder in &[true, false] {
            for (folder_n, scrolls) in [
                (5usize, vec![0.5f32, 2.5, 4.5]),
                (52usize, vec![0.5f32, 25.5, 51.5]),
            ] {
                let names: Vec<String> = (1..=folder_n)
                    .map(|i| format!("{i:02}_sample_card.jpg"))
                    .collect();
                let aspects: Vec<f32> = (0..folder_n)
                    .map(|i| match i % 5 {
                        0 => 1.6,
                        1 => 0.75,
                        2 => 1.77,
                        3 => 0.5,
                        _ => 1.33,
                    })
                    .collect();

                for &w in &[640.0f32, 960.0f32, 1280.0f32] {
                    for &scroll in &scrolls {
                        let active_idx = (scroll.floor() as usize).min(folder_n - 1);
                        let make_data = |hx: f32, hit: OscHit| OscViewData {
                            vis_rect: [0.0, 0.0, w, 600.0],
                            dpi_scale: 1.0,
                            lang: UiLang::ZhCn,
                            ui_theme: UiTheme::LightCard,
                            glass_optics: GlassOptics::default(),
                            backdrop_is_light: false,
                            card_is_dark: true,
                            accent_rgb: [0.92, 0.27, 0.49],
                            accent_fg_dark: false,
                            has_image: true,
                can_delete: true,
                            top_alpha: 1.0,
                            top_slide: 1.0,
                            bot_alpha: 1.0,
                            bot_slide: 1.0,
                            welcome_enter: 1.0,
                            playlist_visible: false,
                            playlist_anim: 0.0,
                            osd_anim: 0.0,
                            is_fullscreen: false,
                            always_on_top: false,
                            show_osd: false,
                            is_animated: false,
                            anim_playing: true,
                            filename: &names[active_idx],
                            format_badge: "JPEG",
                            img_w: w as u32,
                            img_h: 600,
                            zoom: 1.0,
                            library_id: 1,
                            item_index: active_idx,
                            item_count: folder_n,
                            frame_index: 0,
                            frame_count: 1,
                            hover_hit: hit,
                            pressed_hit: OscHit::None,
                            hit_springs: &[],
                            hover_x: hx,
                            playlist_names: &names,
                            thumb_aspects: &aspects,
                            playlist_scroll_pos: 0.0,
                            dock_scroll_pos: scroll,
                            dock_wrap_shake_px: 0.0,
                            dock_tip_item: None,
                            dock_tip_alpha: 0.0,
                            loop_folder,
                        };

                        let lay_a = OscLayout::compute(&make_data(w * 0.15, OscHit::ThumbDockItem(0)));
                        let lay_b = OscLayout::compute(&make_data(w * 0.85, OscHit::ThumbDockItem(folder_n - 1)));
                        let td = lay_a.thumb_dock.as_ref().expect("thumb_dock must exist");
                        let td_b = lay_b.thumb_dock.as_ref().expect("thumb_dock must exist");

                        // 1. Hovering anywhere across the Dock MUST NOT alter any card's size or position!
                        assert_eq!(td.items.len(), td_b.items.len());
                        for (a, b) in td.items.iter().zip(td_b.items.iter()) {
                            assert_eq!(a.idx, b.idx);
                            assert!((a.scale - b.scale).abs() < 1e-6);
                            assert!((a.card.l - b.card.l).abs() < 1e-4 && (a.card.r - b.card.r).abs() < 1e-4);
                        }

                        // 2. Zero duplicate indices on screen even in small cyclic folders!
                        let mut seen = std::collections::HashSet::new();
                        for it in &td.items {
                            assert!(seen.insert(it.idx), "duplicate item {} in Dock (n={folder_n}, loop={loop_folder})", it.idx);
                            assert!(
                                it.card.l >= td.inner_clip.l - 0.5 && it.card.r <= td.inner_clip.r + 0.5,
                                "item {} outside clip {:?}", it.idx, td.inner_clip
                            );
                        }

                        // 3. Active item sits dead-center at td.cx and is strictly the largest thumbnail!
                        let active = td.items.iter().find(|it| it.idx == active_idx).expect("active must be visible");
                        let active_cx = (active.card.l + active.card.r) * 0.5;
                        assert!((active_cx - td.cx).abs() < 0.75, "active center {active_cx} != dock_cx {}", td.cx);
                        assert!((active.alpha - 1.0).abs() < 1e-3);
                        for it in &td.items {
                            if it.idx != active_idx {
                                assert!(active.scale > it.scale + 0.05, "active scale {} must exceed neighbor {}", active.scale, it.scale);
                            }
                        }

                        // 4. Loop mode invariants:
                        //    - loop_folder = true: at #0, #N-1 wraps to the LEFT of center!
                        //    - loop_folder = false: at #0, LEFT half is empty (no item left of #0); at #N-1, RIGHT half is empty!
                        if loop_folder && active_idx == 0 {
                            let prev = td.items.iter().find(|it| it.idx == folder_n - 1).expect("cyclic wrap must show #N-1 left of #0");
                            assert!(prev.card.r <= active.card.l + 0.5);
                        }
                        if !loop_folder && active_idx == 0 {
                            assert!(td.items.iter().all(|it| it.idx == 0 || it.card.l >= active.card.r - 0.5));
                        }
                        if !loop_folder && active_idx == folder_n - 1 {
                            assert!(td.items.iter().all(|it| it.idx == folder_n - 1 || it.card.r <= active.card.l + 0.5));
                        }

                        // 5. Compact Natural Rhythm, Smooth Outer Fade-In/Out & Topmost Tooltip Clearance:
                        if folder_n == 52 && (loop_folder || active_idx == 25) {
                            for pair in td.items.windows(2) {
                                let gap_px = pair[1].card.l - pair[0].card.r;
                                assert!(gap_px <= 18.0, "w={w}: bloated gap {gap_px}px between adjacent thumbnails");
                            }
                        }
                        // Verify small cyclic folders smoothly fade outgoing left & incoming right mid-scroll (0 < alpha < 1)!
                        if folder_n == 5 && loop_folder && active_idx == 2 {
                            let mut mid_data = make_data(w * 0.5, OscHit::None);
                            mid_data.dock_scroll_pos = 3.0; // exact midpoint between #2 (2.5) and #3 (3.5)
                            let mid_lay = OscLayout::compute(&mid_data);
                            let mid_td = mid_lay.thumb_dock.as_ref().expect("mid thumb_dock");
                            let has_fading = mid_td.items.iter().any(|it| it.alpha > 0.05 && it.alpha < 0.95);
                            assert!(has_fading, "w={w}: cyclic small folder must smoothly fade edge thumbnails mid-scroll!");
                        }
                        //    - Tooltip for EVERY thumbnail (including shorter side cards!) must sit strictly ABOVE
                        //      the tallest thumbnail in the entire Dock -> ZERO occlusion by center card!
                        let dock_peak_top = td.items.iter().map(|c| c.card.t).fold(td.shelf.t, f32::min);
                        for it in &td.items {
                            if let Some((tip_r, _)) = compute_thumb_dock_tip(&lay_a, &make_data(w * 0.5, OscHit::ThumbDockItem(it.idx)), td, it, 1.0) {
                                assert!(
                                    tip_r.b <= dock_peak_top - 4.0,
                                    "w={w}: tooltip bottom {} collided with dock peak top {}",
                                    tip_r.b,
                                    dock_peak_top
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn osc_layout_and_tips_never_panic_across_extreme_sizes_and_states() {
        let names: Vec<String> = (1..=60)
            .map(|i| format!("{i:02}_super_long_stress_filename_with_unicode_测试图像.png"))
            .collect();
        let aspects: Vec<f32> = (0..60)
            .map(|i| match i % 6 {
                0 => 0.05,
                1 => 0.5,
                2 => 1.0,
                3 => 1.77,
                4 => 6.0,
                _ => f32::NAN,
            })
            .collect();

        for &dpi in &[1.0f32, 1.25, 1.5, 2.0] {
            for w_step in (15..=620).step_by(23) {
                for h_step in (15..=520).step_by(29) {
                    let w = w_step as f32;
                    let h = h_step as f32;
                    for &scroll in &[0.5f32, -12.3, 59.5, 999.0, f32::NAN, f32::INFINITY] {
                        let data = OscViewData {
                            vis_rect: [0.0, 0.0, w, h],
                            dpi_scale: dpi,
                            lang: UiLang::ZhCn,
                            ui_theme: UiTheme::LightCard,
                            glass_optics: GlassOptics::default(),
                            backdrop_is_light: false,
                            card_is_dark: true,
                            accent_rgb: [0.92, 0.27, 0.49],
                            accent_fg_dark: false,
                            has_image: true,
                can_delete: true,
                            top_alpha: 1.0,
                            top_slide: 1.0,
                            bot_alpha: 1.0,
                            bot_slide: 1.0,
                            welcome_enter: 1.0,
                            playlist_visible: true,
                            playlist_anim: 1.0,
                            osd_anim: 1.0,
                            is_fullscreen: false,
                            always_on_top: false,
                            show_osd: true,
                            is_animated: true,
                            anim_playing: true,
                            filename: &names[0],
                            format_badge: "PNG",
                            img_w: w_step as u32,
                            img_h: h_step as u32,
                            zoom: 1.0,
                            library_id: 1,
                            item_index: 0,
                            item_count: names.len(),
                            frame_index: 0,
                            frame_count: 12,
                            hover_hit: OscHit::PlaylistItem(0),
                            pressed_hit: OscHit::None,
                            hit_springs: &[],
                            hover_x: w * 0.5,
                            playlist_names: &names,
                            thumb_aspects: &aspects,
                            playlist_scroll_pos: 0.0,
                            dock_scroll_pos: scroll,
                            dock_wrap_shake_px: if scroll.is_finite() { 11.0 } else { f32::NAN },
                            dock_tip_item: Some(0),
                            dock_tip_alpha: 0.75,
                            loop_folder: true,
                        };
                        let lay = OscLayout::compute(&data);
                        let _ = collect_glass_quads_with_layout(&lay, &data, Some([10.0, 10.0, 120.0, 80.0]));
                        let _ = hit_test(&data, w * 0.5, h * 0.8);
                        let _ = compute_playlist_hover_tip(&lay, &data);
                        let _ = playlist_scrollbar_metrics(&data);
                    }
                }
            }
        }
    }
}
