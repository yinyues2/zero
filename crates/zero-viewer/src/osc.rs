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
    BtnMaximize,
    BtnFullscreen,
    BtnClose,
    ScrubBar(f32),
    BtnPlayPause,
    BtnPrev,
    BtnNext,
    BtnOpen,
    BtnActual100,
    BtnRotateCw,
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
    pub top_alpha: f32,
    pub top_slide: f32,
    pub bot_alpha: f32,
    pub bot_slide: f32,
    pub welcome_enter: f32,
    pub playlist_visible: bool,
    pub playlist_anim: f32,
    pub osd_anim: f32,
    pub is_fullscreen: bool,
    pub is_maximized: bool,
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
    pub dock_mag_amt: f32,
    pub dock_hover_u: f32,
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
    dot_cx: f32,
    dot_cy: f32,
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
    first_idx: usize,
    last_idx: usize,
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

fn build_dock_prefix(n: usize, aspects: &[f32], base_h: f32, s: f32, gap: f32) -> Vec<f32> {
    let mut prefix = Vec::with_capacity(n + 1);
    prefix.push(0.0);
    let mut acc = 0.0f32;
    for i in 0..n {
        let a = aspects.get(i).copied().unwrap_or(1.33);
        let (_, _, sw) = dock_item_base_dims(a, base_h, s, gap);
        acc += sw;
        prefix.push(acc);
    }
    prefix
}

fn dock_pos_of_u(prefix: &[f32], u: f32) -> f32 {
    let n = prefix.len().saturating_sub(1);
    if n == 0 {
        return 0.0;
    }
    if u <= 0.0 {
        return 0.0;
    }
    if u >= n as f32 {
        return prefix[n];
    }
    let idx = (u.floor() as usize).min(n - 1);
    let frac = (u - idx as f32).clamp(0.0, 1.0);
    prefix[idx] + frac * (prefix[idx + 1] - prefix[idx])
}

fn dock_u_of_pos(prefix: &[f32], p: f32) -> f32 {
    let n = prefix.len().saturating_sub(1);
    if n == 0 || p <= 0.0 {
        return 0.0;
    }
    if p >= prefix[n] {
        return n as f32;
    }
    let idx = prefix.partition_point(|&v| v <= p).saturating_sub(1).min(n - 1);
    let span = (prefix[idx + 1] - prefix[idx]).max(1e-4);
    idx as f32 + ((p - prefix[idx]) / span).clamp(0.0, 1.0)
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
                // Tier 2 (Medium: 330..520dp -> 3 buttons) & Tier 3 (Full: >=520dp or Welcome -> 5 buttons)
                let tier3 = !data.has_image || (dw >= 520.0 && dh >= 195.0);
                let inset = if tier3 { (14.0 * s).round() } else { (11.0 * s).round() };
                let top_h = if tier3 { (36.0 * s).round() } else { (34.0 * s).round() };
                let btn_w = (31.0 * s).round();
                let pad_x = (5.0 * s).round();
                let btn_list: &[OscHit] = if tier3 {
                    &[
                        OscHit::BtnClose,
                        OscHit::BtnFullscreen,
                        OscHit::BtnMaximize,
                        OscHit::BtnMinimize,
                        OscHit::BtnPin,
                    ]
                } else {
                    &[OscHit::BtnClose, OscHit::BtnFullscreen, OscHit::BtnMaximize]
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

        // ========== 1. F6 FLOATING PLAYLIST DRAWER & HORIZONTAL PARTITIONING (Computed BEFORE Bottom Bar & Dock!) ==========
        let inset = if dw >= 520.0 { (14.0 * s).round() } else { (10.0 * s).round() };
        let top_bar_bottom = top_left
            .or(top_right)
            .map(|r| r.b - top_dy)
            .unwrap_or(vt + inset + m.top_h);
        let pl_top = top_bar_bottom + (10.0 * s).round();

        let split_playlist = data.has_image && dw >= 540.0 && dh >= 230.0;
        let mut playlist: Option<Rect4> = None;
        let avail_l = vl + inset;
        let mut avail_r = (vr - inset).max(avail_l + 1.0);

        if split_playlist && data.playlist_anim > 0.005 {
            let pa = data.playlist_anim.clamp(0.0, 1.0);
            let pl_w = ((dw * 0.265).clamp(210.0, 252.0) * s).round();
            let pl_b = vb - inset;
            if pl_b > pl_top + 68.0 * s {
                let pl_dx = (1.0 - pa) * (pl_w + inset + 8.0 * s);
                playlist = Some(Rect4 {
                    l: vr - inset - pl_w + pl_dx,
                    t: pl_top,
                    r: vr - inset + pl_dx,
                    b: pl_b,
                });
                avail_r = ((vr - inset) - (pl_w + (12.0 * s).round()) * pa).max(avail_l + 1.0);
            }
        }

        let avail_w = (avail_r - avail_l).max(1.0);
        let avail_dw = avail_w / s;
        let bot_cx = (avail_l + avail_r) * 0.5;

        // ========== 2. BOTTOM CONTROL MENU BAR (Now at the VERY BOTTOM inside [avail_l, avail_r]!) ==========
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
                let dock_w = avail_w.min(580.0 * s);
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

                    let right_hits: &[(OscHit, f32)] = if tier3 {
                        &[
                            (OscHit::BtnPlaylist, rbtn_w),
                            (OscHit::BtnPreferences, rbtn_w),
                            (OscHit::BtnOsd, rbtn_w),
                            (OscHit::BtnRotateCw, rbtn_w),
                            (OscHit::BtnActual100, (68.0 * s).round()),
                        ]
                    } else {
                        &[
                            (OscHit::BtnPlaylist, rbtn_w),
                            (OscHit::BtnPreferences, rbtn_w),
                            (OscHit::BtnRotateCw, rbtn_w),
                            (OscHit::BtnActual100, (64.0 * s).round()),
                        ]
                    };
                    for &(hit, rw_i) in right_hits {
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

        // Compact / Narrow window Playlist placement (clamped strictly above Bottom Control Bar!)
        if !split_playlist && data.has_image && data.playlist_anim > 0.005 && dw >= 180.0 && dh >= 150.0 {
            let pa = data.playlist_anim.clamp(0.0, 1.0);
            let max_pl_w = (vw - inset * 2.0).max(140.0 * s);
            let pl_w = if dw >= 330.0 {
                ((vw - inset * 2.0) * 0.64).round().clamp(184.0 * s, (236.0 * s).min(max_pl_w))
            } else {
                max_pl_w
            };
            let bot_static_top = bot
                .map(|b| (b.t - bot_dy) - (10.0 * s).round())
                .unwrap_or(vb - inset);
            if bot_static_top > pl_top + 64.0 * s {
                let pl_dx = (1.0 - pa) * (pl_w + inset + 8.0 * s);
                playlist = Some(Rect4 {
                    l: (vr - inset - pl_w + pl_dx).max(vl + inset),
                    t: pl_top,
                    r: (vr - inset + pl_dx).min(vr - inset + pl_dx),
                    b: bot_static_top,
                });
            }
        }

        // ========== 3. BORDERLESS UNCROPPED macOS DOCK THUMBNAIL BAR (Directly ABOVE Bottom Control Bar!) ==========
        let mut thumb_dock: Option<ThumbDockLayout> = None;
        let hide_dock_for_narrow_pl = !split_playlist && data.playlist_anim > 0.05;
        if data.has_image
            && data.item_count > 1
            && avail_dw >= 240.0
            && dh >= 235.0
            && !hide_dock_for_narrow_pl
        {
            let full_dock = dh >= 320.0 && avail_dw >= 400.0;
            let base_h = if full_dock { (42.0 * s).round() } else { (32.0 * s).round() };
            let gap = if full_dock { (7.0 * s).round() } else { (5.0 * s).round() };
            let dock_bottom = bot
                .map(|b| b.t - (6.0 * s).round())
                .unwrap_or(vb - inset + bot_dy);
            let baseline_y = dock_bottom - (7.0 * s).round();
            let dot_cy = dock_bottom - 2.5 * s;
            let safe_top = top_bar_bottom + (8.0 * s).round();
            let headroom_for_cards = (baseline_y - safe_top).max(0.0);

            if headroom_for_cards >= base_h + 6.0 * s {
                let raw_peak = if full_dock { 0.65f32 } else { 0.44f32 };
                // Dynamically cap magnification peak on short windows so magnified thumbnails never collide with Top Bar
                let max_allowed_mag_h = (headroom_for_cards - 4.0 * s).max(base_h);
                let peak_mag = ((max_allowed_mag_h / base_h) - 1.0).clamp(0.0, raw_peak);

                let dock_pad = (4.0 * s).round();
                let max_dock_w = (avail_w - dock_pad * 2.0)
                    .min(760.0 * s)
                    .max(base_h + 24.0 * s);
                let dock_l = (bot_cx - max_dock_w * 0.5).max(avail_l + dock_pad);
                let dock_r = (bot_cx + max_dock_w * 0.5).min(avail_r - dock_pad);
                let dock_cx = (dock_l + dock_r) * 0.5;
                let eff_dock_w = (dock_r - dock_l).max(base_h + 16.0 * s);
                let edge_pad = (6.0 * s).round();

                let n = data.item_count;
                let prefix = build_dock_prefix(n, data.thumb_aspects, base_h, s, gap);
                let total_w = prefix[n].max(1.0);
                let avg_slot = (total_w / n as f32).max(20.0 * s);
                let all_fit_in_dock = total_w + edge_pad * 2.0 <= eff_dock_w;

                let (min_scroll, max_scroll) = if all_fit_in_dock {
                    let mid = dock_u_of_pos(&prefix, total_w * 0.5);
                    (mid, mid)
                } else {
                    let lo_px = (eff_dock_w * 0.5 - edge_pad).clamp(0.0, total_w);
                    let hi_px = (total_w - eff_dock_w * 0.5 + edge_pad).clamp(lo_px, total_w);
                    let lo = dock_u_of_pos(&prefix, lo_px);
                    let hi = dock_u_of_pos(&prefix, hi_px);
                    (lo, hi.max(lo))
                };
                let scroll = data.dock_scroll_pos.clamp(min_scroll, max_scroll);
                let scroll_px = dock_pos_of_u(&prefix, scroll);
                let mag = data.dock_mag_amt.clamp(0.0, 1.0);
                let hover_u = data.dock_hover_u.clamp(0.0, n as f32);

                let vis_lo_px = (scroll_px - eff_dock_w * 0.5 - base_h * 4.5).max(0.0);
                let vis_hi_px = (scroll_px + eff_dock_w * 0.5 + base_h * 4.5).min(total_w);
                let first_idx = (dock_u_of_pos(&prefix, vis_lo_px).floor() as usize).min(n - 1);
                let last_idx = (dock_u_of_pos(&prefix, vis_hi_px).ceil() as usize).min(n - 1);
                let count = last_idx.saturating_sub(first_idx) + 1;

                let mut scales = Vec::with_capacity(count);
                let mut draw_dims = Vec::with_capacity(count);
                let mut mag_slot_ws = Vec::with_capacity(count);
                let radius_u = 2.65f32;
                for i in first_idx..=last_idx {
                    let a = data.thumb_aspects.get(i).copied().unwrap_or(1.33);
                    let (dw_i, dh_i, sw_i) = dock_item_base_dims(a, base_h, s, gap);
                    let d = ((i as f32 + 0.5) - hover_u).abs();
                    let sc = if mag > 0.002 && peak_mag > 0.001 && d < radius_u {
                        let c = (std::f32::consts::FRAC_PI_2 * d / radius_u).cos();
                        1.0 + peak_mag * mag * c * c
                    } else {
                        1.0
                    };
                    scales.push(sc);
                    draw_dims.push((dw_i, dh_i));
                    mag_slot_ws.push(sw_i * sc);
                }

                let mut slot_l = vec![0.0f32; count];
                let mut slot_r = vec![0.0f32; count];
                if mag <= 0.002 || peak_mag <= 0.001 {
                    for (k, i) in (first_idx..=last_idx).enumerate() {
                        slot_l[k] = dock_cx + (prefix[i] - scroll_px);
                        slot_r[k] = dock_cx + (prefix[i + 1] - scroll_px);
                    }
                } else {
                    let anchor_u = hover_u.clamp(first_idx as f32, (last_idx + 1) as f32 - 1e-4);
                    let anchor_idx = (anchor_u.floor() as usize).clamp(first_idx, last_idx);
                    let ak = anchor_idx - first_idx;
                    let frac = (anchor_u - anchor_idx as f32).clamp(0.0, 1.0);
                    let anchor_x = dock_cx + (dock_pos_of_u(&prefix, anchor_u) - scroll_px);
                    slot_l[ak] = anchor_x - frac * mag_slot_ws[ak];
                    slot_r[ak] = anchor_x + (1.0 - frac) * mag_slot_ws[ak];
                    for k in (ak + 1)..count {
                        slot_l[k] = slot_r[k - 1];
                        slot_r[k] = slot_l[k] + mag_slot_ws[k];
                    }
                    for k in (0..ak).rev() {
                        slot_r[k] = slot_l[k + 1];
                        slot_l[k] = slot_r[k] - mag_slot_ws[k];
                    }

                    // Boundary-clamp magnified strip so #1 and #N never get pushed outside [dock_l..dock_r]!
                    let bound_l = dock_l + 2.0 * s;
                    let bound_r = dock_r - 2.0 * s;
                    let bound_w = (bound_r - bound_l).max(16.0 * s);
                    if all_fit_in_dock && count > 0 {
                        let mag_span = (slot_r[count - 1] - slot_l[0]).max(1.0);
                        if mag_span > bound_w {
                            let ratio = bound_w / mag_span;
                            let strip_cx = (slot_l[0] + slot_r[count - 1]) * 0.5;
                            for k in 0..count {
                                slot_l[k] = strip_cx + (slot_l[k] - strip_cx) * ratio;
                                slot_r[k] = strip_cx + (slot_r[k] - strip_cx) * ratio;
                                scales[k] *= ratio;
                            }
                        }
                        if slot_l[0] < bound_l {
                            let shift = bound_l - slot_l[0];
                            for k in 0..count {
                                slot_l[k] += shift;
                                slot_r[k] += shift;
                            }
                        }
                        if slot_r[count - 1] > bound_r {
                            let shift = slot_r[count - 1] - bound_r;
                            for k in 0..count {
                                slot_l[k] -= shift;
                                slot_r[k] -= shift;
                            }
                        }
                    } else if count > 0 {
                        let unmag_first_l = dock_cx + (prefix[0] - scroll_px);
                        let unmag_last_r = dock_cx + (prefix[n] - scroll_px);
                        if first_idx == 0 && unmag_first_l >= dock_l - 1.0 && slot_l[0] < bound_l {
                            let shift = bound_l - slot_l[0];
                            for k in 0..count {
                                slot_l[k] += shift;
                                slot_r[k] += shift;
                            }
                        } else if last_idx == n - 1
                            && unmag_last_r <= dock_r + 1.0
                            && slot_r[count - 1] > bound_r
                        {
                            let shift = slot_r[count - 1] - bound_r;
                            for k in 0..count {
                                slot_l[k] -= shift;
                                slot_r[k] -= shift;
                            }
                        }
                    }
                }

                let content_l = slot_l.first().copied().unwrap_or(dock_cx - avg_slot * 0.5);
                let content_r = slot_r.last().copied().unwrap_or(dock_cx + avg_slot * 0.5);
                let shelf_l = content_l.clamp(dock_l, dock_cx.min(dock_r));
                let shelf_r = content_r.clamp(dock_cx.max(dock_l), dock_r);
                let shelf_t = (baseline_y - base_h).max(safe_top);
                let shelf = Rect4 {
                    l: shelf_l,
                    t: shelf_t,
                    r: shelf_r,
                    b: dock_bottom,
                };
                let inner_clip = Rect4 {
                    l: dock_l,
                    t: safe_top,
                    r: dock_r,
                    b: dock_bottom + 4.0 * s,
                };

                // Whole-Card Uncropped Genie Edge Fit: cards straddling dock_l / dock_r scale proportionally
                // into the remaining space with gentle alpha fade -> ZERO half-sliced thumbnails at either end!
                let safe_l = dock_l + 1.0 * s;
                let safe_r = dock_r - 1.0 * s;
                let mut items = Vec::with_capacity(count);
                for (k, i) in (first_idx..=last_idx).enumerate() {
                    let sc = scales[k];
                    let (dw_i, dh_i) = draw_dims[k];
                    let cw = (dw_i * sc).max(2.0 * s);
                    let ch = (dh_i * sc).max(2.0 * s);
                    let scx = (slot_l[k] + slot_r[k]) * 0.5;
                    let raw_l = scx - cw * 0.5;
                    let raw_r = scx + cw * 0.5;
                    if raw_r <= safe_l || raw_l >= safe_r {
                        continue;
                    }

                    let (card_l, card_r, eff_h, edge_alpha) = if raw_l < safe_l && raw_r > safe_r {
                        let avail_card_w = (safe_r - safe_l).max(2.0 * s);
                        let fit_frac = (avail_card_w / cw).clamp(0.0, 1.0);
                        (safe_l, safe_r, ch * fit_frac, 1.0f32)
                    } else if raw_l < safe_l {
                        let avail_card_w = raw_r - safe_l;
                        let fit_frac = (avail_card_w / cw).clamp(0.0, 1.0);
                        if fit_frac < 0.14 {
                            continue;
                        }
                        let alpha = ((fit_frac - 0.14) / 0.34).clamp(0.18, 1.0);
                        (safe_l, safe_l + avail_card_w, ch * fit_frac, alpha)
                    } else if raw_r > safe_r {
                        let avail_card_w = safe_r - raw_l;
                        let fit_frac = (avail_card_w / cw).clamp(0.0, 1.0);
                        if fit_frac < 0.14 {
                            continue;
                        }
                        let alpha = ((fit_frac - 0.14) / 0.34).clamp(0.18, 1.0);
                        (safe_r - avail_card_w, safe_r, ch * fit_frac, alpha)
                    } else {
                        (raw_l, raw_r, ch, 1.0f32)
                    };

                    let lift = (3.0 * s * (sc - 1.0).max(0.0) * edge_alpha)
                        .min((baseline_y - eff_h - safe_top).max(0.0));
                    let cb = baseline_y - lift;
                    let ct = (cb - eff_h).max(safe_top);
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
                        alpha: edge_alpha,
                        dot_cx: (card_l + card_r) * 0.5,
                        dot_cy,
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
                    first_idx,
                    last_idx,
                    items,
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

/// Returns `(shelf_l, shelf_t, shelf_r, shelf_b, base_slot, min_scroll, max_scroll)` when macOS Thumbnail Dock is active.
pub fn dock_metrics(data: &OscViewData<'_>) -> Option<(f32, f32, f32, f32, f32, f32, f32)> {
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
    ))
}

/// Compute continuous item coordinate `u` under client X for smooth variable-width macOS Dock magnification.
pub fn dock_u_at_x(data: &OscViewData<'_>, x: f32) -> f32 {
    let lay = OscLayout::compute(data);
    let Some(td) = lay.thumb_dock else {
        return data.item_index as f32 + 0.5;
    };
    let n = data.item_count;
    if n == 0 {
        return 0.0;
    }
    let s = lay.s;
    let dw = (lay.avail_r - lay.avail_l) / s;
    let dh = (lay.vb - lay.vt) / s;
    let full_dock = dh >= 320.0 && dw >= 400.0;
    let base_h = if full_dock { (42.0 * s).round() } else { (32.0 * s).round() };
    let gap = if full_dock { (7.0 * s).round() } else { (5.0 * s).round() };
    let prefix = build_dock_prefix(n, data.thumb_aspects, base_h, s, gap);
    let scroll = data.dock_scroll_pos.clamp(td.min_scroll, td.max_scroll);
    let scroll_px = dock_pos_of_u(&prefix, scroll);
    dock_u_of_pos(&prefix, scroll_px + (x - td.cx)).clamp(0.0, n as f32)
}

/// Visible index span `[first, last]` (with small lookahead) for GPU thumbnail bitmap upload.
pub fn dock_visible_index_range(data: &OscViewData<'_>) -> Option<(usize, usize)> {
    let lay = OscLayout::compute(data);
    let td = lay.thumb_dock?;
    Some((td.first_idx, td.last_idx))
}

/// Returns `true` when `(x, y)` lies inside the borderless macOS Thumbnail Dock interactive magnification band.
pub fn is_in_thumb_dock_hover_band(data: &OscViewData<'_>, x: f32, y: f32) -> bool {
    if data.bot_alpha < 0.05 {
        return false;
    }
    let lay = OscLayout::compute(data);
    let Some(td) = lay.thumb_dock else {
        return false;
    };
    let top_guard = (td.shelf.t - 32.0 * lay.s * data.dock_mag_amt.clamp(0.0, 1.0) - 6.0 * lay.s)
        .max(td.inner_clip.t);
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
    let tip_w = est_w.clamp(112.0 * s, max_w);
    let wrapped_lines = ((est_w - 20.0 * s) / (tip_w - 20.0 * s).max(40.0)).ceil().clamp(1.0, 3.0);
    let tip_h = (wrapped_lines * 18.0 * s + 14.0 * s).round();
    let tr = pl.l - 10.0 * s;
    let tl = (tr - tip_w).max(lay.vl + 12.0 * s);
    let cy = row_y + lay.m.playlist_row_h * 0.5;
    let tt = (cy - tip_h * 0.5).clamp(lay.vt + 12.0 * s, (lay.vb - tip_h - 12.0 * s).max(lay.vt + 12.0 * s));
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

    let ba = data.bot_alpha.clamp(0.0, 1.0);
    if ba > 0.004 {
        // Borderless macOS Dock: NO outer frosted shelf box! Only the hovered filename tooltip pill gets a glass quad.
        if let Some(ref td) = lay.thumb_dock {
            if let OscHit::ThumbDockItem(hidx) = data.hover_hit {
                if let Some(it) = td.items.iter().find(|it| it.idx == hidx) {
                    if let Some((tip_r, _)) = compute_thumb_dock_tip(&lay, data, td, it) {
                        quads.push(mk_sheet(
                            tip_r.l,
                            tip_r.t,
                            tip_r.w(),
                            tip_r.h(),
                            tip_r.h() * 0.5,
                            ba,
                        ));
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
) -> Option<(Rect4, String)> {
    let s = lay.s;
    let name = data.playlist_names.get(it.idx).map(|n| n.as_str()).unwrap_or("");
    let tip_text = format!("{} / {}  {}", it.idx + 1, data.item_count.max(1), name);
    let min_l = td.avail_l + 4.0 * s;
    let max_r = (td.avail_r - 4.0 * s).max(min_l + 60.0 * s);
    let max_w = (max_r - min_l).min(380.0 * s).max(72.0 * s);
    let tip_w = ((tip_text.chars().count() as f32) * 7.3 * s + 24.0 * s).clamp(72.0 * s, max_w);
    let tip_h = (26.0 * s).round();
    let cx = (it.card.l + it.card.r) * 0.5;
    let tx = (cx - tip_w * 0.5).clamp(min_l, (max_r - tip_w).max(min_l));
    let ty = it.card.t - tip_h - 8.0 * s;
    if ty <= td.inner_clip.t - 2.0 * s {
        return None;
    }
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
                OscHit::BtnMaximize => data.is_maximized,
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
                OscHit::BtnMaximize => {
                    let mbr = if data.is_maximized { a_ref } else { t_ref };
                    if data.is_maximized {
                        let q = 3.6 * s;
                        let off = 2.0 * s;
                        draw_rect_s(
                            rt,
                            &rect(cx - q - off * 0.5, cy - q + off * 0.5, cx + q - off * 0.5, cy + q + off * 0.5),
                            mbr,
                            icon_sh,
                            1.3 * s,
                            s,
                        );
                        draw_line_s(rt, pt(cx - q + off * 0.5, cy - q - off * 0.5), pt(cx + q + off * 0.5, cy - q - off * 0.5), mbr, icon_sh, 1.3 * s, s);
                        draw_line_s(rt, pt(cx + q + off * 0.5, cy - q - off * 0.5), pt(cx + q + off * 0.5, cy + q - off * 0.5), mbr, icon_sh, 1.3 * s, s);
                    } else {
                        let q = 4.2 * s;
                        draw_rect_s(rt, &rect(cx - q, cy - q, cx + q, cy + q), mbr, icon_sh, 1.3 * s, s);
                    }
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
                    let is_active = it.idx == data.item_index;
                    let is_pressed = data.pressed_hit == OscHit::ThumbDockItem(it.idx);
                    let card = if is_pressed {
                        it.card.scale_centered(0.93, 0.93)
                    } else {
                        it.card
                    };
                    let min_side = card.w().min(card.h());
                    let rad = (min_side * 0.11).clamp(2.5 * s, 11.0 * s).min(min_side * 0.45);

                    // Soft elevated contact shadow beneath floating borderless thumbnails (readable on both white & black photos)
                    let lift_t = ((it.scale - 1.0) / 0.65).clamp(0.0, 1.0);
                    let sh_alpha = (0.24 + 0.24 * lift_t) * item_a;
                    if let Ok(sh_br) = rt.CreateSolidColorBrush(&c(0, 0, 0, sh_alpha), None) {
                        let sh_r = rect(
                            card.l + 0.5 * s,
                            card.t + (2.2 + 3.0 * lift_t) * s,
                            card.r + 0.5 * s,
                            card.b + (2.8 + 3.6 * lift_t) * s,
                        );
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: sh_r, radiusX: rad, radiusY: rad },
                            &sh_br,
                        );
                    }

                    // Draw uncropped aspect-preserving ID2D1Bitmap with ZERO border strokes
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

                    // Classic macOS Dock active indicator dot (subtle dark halo + crisp white dot for 100% contrast on any photo)
                    if is_active {
                        if it.alpha >= 0.99 {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(it.dot_cx, it.dot_cy + 0.5 * s),
                                    radiusX: 3.2 * s,
                                    radiusY: 3.2 * s,
                                },
                                &dot_halo,
                            );
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(it.dot_cx, it.dot_cy),
                                    radiusX: 2.3 * s,
                                    radiusY: 2.3 * s,
                                },
                                &dot_br,
                            );
                        } else if let (Ok(dh_br), Ok(db_br)) = (
                            rt.CreateSolidColorBrush(&c(0, 0, 0, 0.42 * item_a), None),
                            rt.CreateSolidColorBrush(&c(255, 255, 255, 0.98 * item_a), None),
                        ) {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(it.dot_cx, it.dot_cy + 0.5 * s),
                                    radiusX: 3.2 * s,
                                    radiusY: 3.2 * s,
                                },
                                &dh_br,
                            );
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(it.dot_cx, it.dot_cy),
                                    radiusX: 2.3 * s,
                                    radiusY: 2.3 * s,
                                },
                                &db_br,
                            );
                        }
                    }
                }

                rt.PopAxisAlignedClip();

                // Floating macOS Dock filename tooltip pill above the hovered magnified thumbnail
                if let OscHit::ThumbDockItem(hidx) = data.hover_hit {
                    if let Some(it) = td.items.iter().find(|it| it.idx == hidx) {
                        if let Some((tip_r, tip_text)) = compute_thumb_dock_tip(&lay, data, td, it) {
                            draw_glass_text(
                                rt,
                                &tip_text,
                                &fonts.ui_11_center,
                                &rect(tip_r.l + 8.0 * s, tip_r.t, tip_r.r - 8.0 * s, tip_r.b),
                                &text_br,
                                0.48 * ba,
                                s,
                            );
                        }
                    }
                }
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
                let ratio = (vis_rows_f / total_rows as f32).clamp(0.08, 1.0);
                let thumb_h = (track_h * ratio).clamp(24.0 * s, track_h);
                let frac = (scroll_pos / max_scroll).clamp(0.0, 1.0);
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
                top_alpha: 1.0,
                top_slide: 1.0,
                bot_alpha: 1.0,
                bot_slide: 1.0,
                welcome_enter: 1.0,
                playlist_visible: true,
                playlist_anim: 1.0,
                osd_anim: 1.0,
                is_fullscreen: false,
                is_maximized: false,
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
                dock_mag_amt: 1.0,
                dock_hover_u: 25.5,
            };

            let lay = OscLayout::compute(&data);

            // 1. Swapped order: Dock MUST sit strictly above Bottom Control Bar!
            if let (Some(ref td), Some(bot)) = (&lay.thumb_dock, lay.bot) {
                assert!(
                    td.shelf.b <= bot.t + 0.5,
                    "size {w}x{h}: Dock bottom {} must be above Control Bar top {}",
                    td.shelf.b,
                    bot.t
                );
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
    fn dock_first_and_last_items_are_never_clipped_at_rest_or_under_magnification() {
        for (folder_n, scrolls) in [
            (6usize, vec![0.0f32, 0.5, 3.0, 5.5, 6.0]),
            (52usize, vec![0.0f32, 0.5, 5.5, 25.5, 46.5, 51.5, 52.0]),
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
                for &pl_open in &[false, true] {
                    for &scroll in &scrolls {
                        for &mag in &[0.0f32, 1.0f32] {
                            let hover_u = scroll.clamp(0.5, folder_n as f32 - 0.5);
                            let data = OscViewData {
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
                                top_alpha: 1.0,
                                top_slide: 1.0,
                                bot_alpha: 1.0,
                                bot_slide: 1.0,
                                welcome_enter: 1.0,
                                playlist_visible: pl_open,
                                playlist_anim: if pl_open { 1.0 } else { 0.0 },
                                osd_anim: 0.0,
                                is_fullscreen: false,
                                is_maximized: false,
                                always_on_top: false,
                                show_osd: false,
                                is_animated: false,
                                anim_playing: true,
                                filename: &names[0],
                                format_badge: "JPEG",
                                img_w: w as u32,
                                img_h: 600,
                                zoom: 1.0,
                                library_id: 1,
                                item_index: (hover_u.floor() as usize).min(folder_n - 1),
                                item_count: folder_n,
                                frame_index: 0,
                                frame_count: 1,
                                hover_hit: OscHit::ThumbDockItem(0),
                                pressed_hit: OscHit::None,
                                hit_springs: &[],
                                hover_x: w * 0.5,
                                playlist_names: &names,
                                thumb_aspects: &aspects,
                                playlist_scroll_pos: 0.0,
                                dock_scroll_pos: scroll,
                                dock_mag_amt: mag,
                                dock_hover_u: hover_u,
                            };

                            let lay = OscLayout::compute(&data);
                            let td = lay.thumb_dock.as_ref().expect("thumb_dock must exist");
                            assert!(!td.items.is_empty());

                            // 1. EVERY visible card sits strictly inside inner_clip with exact uncropped aspect ratio!
                            for it in &td.items {
                                assert!(
                                    it.card.l >= td.inner_clip.l - 0.5
                                        && it.card.r <= td.inner_clip.r + 0.5,
                                    "n={folder_n} w={w} pl={pl_open} scroll={scroll} mag={mag}: item {} card {:?} outside clip {:?}",
                                    it.idx,
                                    it.card,
                                    td.inner_clip
                                );
                                let expected_ar = {
                                    let (dw_i, dh_i, _) = dock_item_base_dims(aspects[it.idx], 42.0, 1.0, 7.0);
                                    dw_i / dh_i
                                };
                                let actual_ar = it.card.w() / it.card.h().max(1e-4);
                                assert!(
                                    (actual_ar - expected_ar).abs() / expected_ar < 0.04,
                                    "n={folder_n} w={w} scroll={scroll} mag={mag}: item {} aspect warped {actual_ar} vs {expected_ar}",
                                    it.idx
                                );
                            }

                            // 2. First item at start scroll must be 100% present & full alpha (unclipped)
                            if scroll <= 0.5 {
                                let first = td
                                    .items
                                    .iter()
                                    .find(|it| it.idx == 0)
                                    .expect("first item #0 must be visible at start");
                                assert!(
                                    (first.alpha - 1.0).abs() < 1e-3,
                                    "n={folder_n} w={w} pl={pl_open} mag={mag}: first item alpha {} != 1.0 (card {:?}, clip {:?})",
                                    first.alpha,
                                    first.card,
                                    td.inner_clip
                                );
                            }

                            // 3. Last item at end scroll must be 100% present & full alpha (unclipped)
                            if scroll >= folder_n as f32 - 0.5 {
                                let last = td
                                    .items
                                    .iter()
                                    .find(|it| it.idx == folder_n - 1)
                                    .expect("last item must be visible at end");
                                assert!(
                                    (last.alpha - 1.0).abs() < 1e-3,
                                    "n={folder_n} w={w} pl={pl_open} mag={mag}: last item alpha {} != 1.0 (card {:?}, clip {:?})",
                                    last.alpha,
                                    last.card,
                                    td.inner_clip
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
