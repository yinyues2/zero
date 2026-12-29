use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use image::imageops::FilterType;
use image::{ImageBuffer, ImageFormat, Rgb, RgbaImage};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1RenderTarget, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_ADD, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_OEM_MINUS, VK_OEM_PLUS, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_SUBTRACT, VK_UP,
};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DWPOS_FILL, DWPOS_FIT};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, IDC_ARROW, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
};

use zero_core::{rasterize_svg_region, strings, DecodedImage, UiLang};

use crate::glass::{draw_glass_text, GlassQuad};
use crate::renderer::transform_rgba;
use crate::typography::create_text_format_for_lang;

pub const WALLPAPER_PANEL_W: f32 = 880.0;
pub const WALLPAPER_PANEL_H: f32 = 620.0;

#[derive(Debug, Clone)]
pub struct DisplayMonitor {
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
    pub desktop_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorSelection {
    All,
    Single(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectPreset {
    Screen,
    R16x9,
    R16x10,
    R21x9,
    R4x3,
    R9x16,
}

impl AspectPreset {
    pub const ALL: [AspectPreset; 6] = [
        AspectPreset::Screen,
        AspectPreset::R16x9,
        AspectPreset::R16x10,
        AspectPreset::R21x9,
        AspectPreset::R4x3,
        AspectPreset::R9x16,
    ];

    pub fn ratio(self, screen_w: u32, screen_h: u32) -> f64 {
        match self {
            AspectPreset::Screen => screen_w.max(1) as f64 / screen_h.max(1) as f64,
            AspectPreset::R16x9 => 16.0 / 9.0,
            AspectPreset::R16x10 => 16.0 / 10.0,
            AspectPreset::R21x9 => 21.0 / 9.0,
            AspectPreset::R4x3 => 4.0 / 3.0,
            AspectPreset::R9x16 => 9.0 / 16.0,
        }
    }

    pub fn label(self, lang: UiLang) -> &'static str {
        match self {
            AspectPreset::Screen => strings(lang).wp_ratio_screen,
            AspectPreset::R16x9 => "16:9",
            AspectPreset::R16x10 => "16:10",
            AspectPreset::R21x9 => "21:9",
            AspectPreset::R4x3 => "4:3",
            AspectPreset::R9x16 => "9:16",
        }
    }
}

/// Human-friendly screen aspect ratio badge (e.g. `2560x1440` -> `"16:9"`, `3440x1440` -> `"21:9"`).
pub fn format_aspect_label(w: u32, h: u32) -> String {
    if w == 0 || h == 0 {
        return "16:9".to_string();
    }
    let r = w as f64 / h as f64;
    let known: &[(f64, &str)] = &[
        (16.0 / 9.0, "16:9"),
        (16.0 / 10.0, "16:10"),
        (21.0 / 9.0, "21:9"),
        (32.0 / 9.0, "32:9"),
        (4.0 / 3.0, "4:3"),
        (3.0 / 2.0, "3:2"),
        (5.0 / 4.0, "5:4"),
        (1.0, "1:1"),
        (9.0 / 16.0, "9:16"),
        (10.0 / 16.0, "10:16"),
        (9.0 / 21.0, "9:21"),
        (3.0 / 4.0, "3:4"),
    ];
    for &(kr, label) in known {
        if (r / kr - 1.0).abs() < 0.025 {
            return label.to_string();
        }
    }
    fn gcd(mut a: u32, mut b: u32) -> u32 {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a.max(1)
    }
    let g = gcd(w, h);
    let rw = w / g;
    let rh = h / g;
    if rw <= 64 && rh <= 64 {
        format!("{rw}:{rh}")
    } else {
        format!("{r:.2}:1")
    }
}

/// Oriented-image pixel-space crop rectangle strictly locked to target aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropHandle {
    Move,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Left,
    Right,
    Top,
    Bottom,
}

impl CropBox {
    /// Maximum centered rectangle inside `(img_w, img_h)` with exact aspect `target_aspect`.
    pub fn centered_cover(img_w: u32, img_h: u32, target_aspect: f64) -> Self {
        let iw = img_w.max(1) as f64;
        let ih = img_h.max(1) as f64;
        let ar = target_aspect.clamp(0.1, 10.0);
        let (w, h) = if iw / ih >= ar {
            ((ih * ar).min(iw), ih)
        } else {
            (iw, (iw / ar).min(ih))
        };
        Self {
            x: (iw - w) * 0.5,
            y: (ih - h) * 0.5,
            w,
            h,
        }
    }

    pub fn min_dims(img_w: u32, img_h: u32, target_aspect: f64) -> (f64, f64) {
        let max_b = Self::centered_cover(img_w, img_h, target_aspect);
        let ar = target_aspect.clamp(0.1, 10.0);
        let min_short = 64.0_f64.min(max_b.w.min(max_b.h));
        let (mw, mh) = if ar >= 1.0 {
            (min_short * ar, min_short)
        } else {
            (min_short, min_short / ar)
        };
        (mw.min(max_b.w), mh.min(max_b.h))
    }

    pub fn clamped_position(self, img_w: u32, img_h: u32) -> Self {
        let iw = img_w.max(1) as f64;
        let ih = img_h.max(1) as f64;
        let w = self.w.clamp(1.0, iw);
        let h = self.h.clamp(1.0, ih);
        Self {
            x: self.x.clamp(0.0, (iw - w).max(0.0)),
            y: self.y.clamp(0.0, (ih - h).max(0.0)),
            w,
            h,
        }
    }

    pub fn pan(self, dx: f64, dy: f64, img_w: u32, img_h: u32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: self.w,
            h: self.h,
        }
        .clamped_position(img_w, img_h)
    }

    pub fn center_keep_size(self, img_w: u32, img_h: u32) -> Self {
        let iw = img_w.max(1) as f64;
        let ih = img_h.max(1) as f64;
        Self {
            x: (iw - self.w) * 0.5,
            y: (ih - self.h) * 0.5,
            w: self.w,
            h: self.h,
        }
        .clamped_position(img_w, img_h)
    }

    /// Resize strictly locked to `target_aspect` while keeping the opposite corner/edge fixed.
    pub fn resize_from_handle(
        handle: CropHandle,
        start: Self,
        dx: f64,
        dy: f64,
        img_w: u32,
        img_h: u32,
        target_aspect: f64,
    ) -> Self {
        if handle == CropHandle::Move {
            return start.pan(dx, dy, img_w, img_h);
        }
        let iw = img_w.max(1) as f64;
        let ih = img_h.max(1) as f64;
        let ar = target_aspect.clamp(0.1, 10.0);
        let (min_w, _min_h) = Self::min_dims(img_w, img_h, ar);

        let sr = start.x + start.w;
        let sb = start.y + start.h;
        let scx = start.x + start.w * 0.5;
        let scy = start.y + start.h * 0.5;

        match handle {
            CropHandle::TopLeft => {
                let max_w = sr.min(sb * ar).max(min_w);
                let cand_w1 = start.w - dx;
                let cand_w2 = (start.h - dy) * ar;
                let desired_w = if dx.abs() >= (dy * ar).abs() { cand_w1 } else { cand_w2 };
                let nw = desired_w.clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: sr - nw, y: sb - nh, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::TopRight => {
                let max_w = (iw - start.x).min(sb * ar).max(min_w);
                let cand_w1 = start.w + dx;
                let cand_w2 = (start.h - dy) * ar;
                let desired_w = if dx.abs() >= (dy * ar).abs() { cand_w1 } else { cand_w2 };
                let nw = desired_w.clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: start.x, y: sb - nh, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::BottomLeft => {
                let max_w = sr.min((ih - start.y) * ar).max(min_w);
                let cand_w1 = start.w - dx;
                let cand_w2 = (start.h + dy) * ar;
                let desired_w = if dx.abs() >= (dy * ar).abs() { cand_w1 } else { cand_w2 };
                let nw = desired_w.clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: sr - nw, y: start.y, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::BottomRight => {
                let max_w = (iw - start.x).min((ih - start.y) * ar).max(min_w);
                let cand_w1 = start.w + dx;
                let cand_w2 = (start.h + dy) * ar;
                let desired_w = if dx.abs() >= (dy * ar).abs() { cand_w1 } else { cand_w2 };
                let nw = desired_w.clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: start.x, y: start.y, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::Left => {
                let max_w = sr.min(ih * ar).max(min_w);
                let nw = (start.w - dx).clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: sr - nw, y: scy - nh * 0.5, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::Right => {
                let max_w = (iw - start.x).min(ih * ar).max(min_w);
                let nw = (start.w + dx).clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: start.x, y: scy - nh * 0.5, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::Top => {
                let max_w = iw.min(sb * ar).max(min_w);
                let nw = ((start.h - dy) * ar).clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: scx - nw * 0.5, y: sb - nh, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::Bottom => {
                let max_w = iw.min((ih - start.y) * ar).max(min_w);
                let nw = ((start.h + dy) * ar).clamp(min_w, max_w);
                let nh = nw / ar;
                Self { x: scx - nw * 0.5, y: start.y, w: nw, h: nh }.clamped_position(img_w, img_h)
            }
            CropHandle::Move => start,
        }
    }

    /// Scale crop box by `factor` (>1 expands, <1 shrinks) anchored at image point `(ax, ay)`.
    pub fn zoom_around(
        self,
        factor: f64,
        ax: f64,
        ay: f64,
        img_w: u32,
        img_h: u32,
        target_aspect: f64,
    ) -> Self {
        let ar = target_aspect.clamp(0.1, 10.0);
        let max_b = Self::centered_cover(img_w, img_h, ar);
        let (min_w, _) = Self::min_dims(img_w, img_h, ar);
        let nw = (self.w * factor).clamp(min_w, max_b.w);
        let nh = nw / ar;
        let u = if self.w > 1e-6 { ((ax - self.x) / self.w).clamp(0.0, 1.0) } else { 0.5 };
        let v = if self.h > 1e-6 { ((ay - self.y) / self.h).clamp(0.0, 1.0) } else { 0.5 };
        Self {
            x: ax - u * nw,
            y: ay - v * nh,
            w: nw,
            h: nh,
        }
        .clamped_position(img_w, img_h)
    }
}

/// Compute exact output pixel size `(out_w, out_h)` and whether `DWPOS_FILL` (true) or `DWPOS_FIT` (false) should be used.
pub fn compute_wallpaper_output_dims(
    crop: CropBox,
    mon_w: u32,
    mon_h: u32,
) -> (u32, u32, bool) {
    let mw = mon_w.max(64);
    let mh = mon_h.max(64);
    let crop_ar = (crop.w / crop.h.max(1e-6)).clamp(0.1, 10.0);
    let mon_ar = mw as f64 / mh as f64;
    if (crop_ar / mon_ar - 1.0).abs() < 0.025 {
        (mw, mh, true)
    } else if crop_ar >= mon_ar {
        let oh = ((mw as f64 / crop_ar).round() as u32).clamp(64, mh);
        (mw, oh, false)
    } else {
        let ow = ((mh as f64 * crop_ar).round() as u32).clamp(64, mw);
        (ow, mh, false)
    }
}

fn oriented_rect_to_unrotated_norm(
    r: [f64; 4],
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
) -> [f64; 4] {
    let mut u0 = r[0].clamp(0.0, 1.0);
    let mut v0 = r[1].clamp(0.0, 1.0);
    let mut u1 = r[2].clamp(0.0, 1.0);
    let mut v1 = r[3].clamp(0.0, 1.0);
    if flip_h {
        (u0, u1) = (1.0 - u1, 1.0 - u0);
    }
    if flip_v {
        (v0, v1) = (1.0 - v1, 1.0 - v0);
    }
    match rotation_quarters % 4 {
        1 => [v0, 1.0 - u1, v1, 1.0 - u0],
        2 => [1.0 - u1, 1.0 - v1, 1.0 - u0, 1.0 - v0],
        3 => [1.0 - v1, u0, 1.0 - v0, u1],
        _ => [u0, v0, u1, v1],
    }
}

/// Crop + composite + Lanczos3-resample (or direct high-DPI SVG rasterize) into an opaque PNG file.
pub fn render_cropped_wallpaper_png(
    img: &DecodedImage,
    frame_idx: usize,
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
    backdrop_rgb: [u8; 3],
    crop: CropBox,
    out_w: u32,
    out_h: u32,
    dest_path: &Path,
) -> Result<(), String> {
    let rot = rotation_quarters % 4;
    let (ori_w, ori_h) = if rot % 2 == 1 {
        (img.height.max(1), img.width.max(1))
    } else {
        (img.width.max(1), img.height.max(1))
    };

    // Vector SVG superpower: rasterize the exact cropped viewport directly at native monitor resolution!
    let final_rgba: Vec<u8> = if let Some(ref svg_bytes) = img.vector_svg_data {
        let ori_norm = [
            (crop.x / ori_w as f64).clamp(0.0, 1.0),
            (crop.y / ori_h as f64).clamp(0.0, 1.0),
            ((crop.x + crop.w) / ori_w as f64).clamp(0.0, 1.0),
            ((crop.y + crop.h) / ori_h as f64).clamp(0.0, 1.0),
        ];
        let unrot_norm = oriented_rect_to_unrotated_norm(ori_norm, rot, flip_h, flip_v);
        let (rw, rh) = if rot % 2 == 1 { (out_h, out_w) } else { (out_w, out_h) };
        let f = rasterize_svg_region(svg_bytes, unrot_norm, rw, rh)?;
        if rot == 0 && !flip_h && !flip_v {
            f.rgba
        } else {
            let (tr, _, _) = transform_rgba(&f.rgba, f.width, f.height, rot, flip_h, flip_v);
            tr
        }
    } else {
        let frame = img
            .frames
            .get(frame_idx)
            .or_else(|| img.frames.first())
            .ok_or_else(|| "图片无有效帧".to_string())?;
        let (owned_ori, fw, fh) = if rot == 0 && !flip_h && !flip_v {
            (None, frame.width, frame.height)
        } else {
            let (tr, nw, nh) = transform_rgba(&frame.rgba, frame.width, frame.height, rot, flip_h, flip_v);
            (Some(tr), nw, nh)
        };
        let src = owned_ori.as_deref().unwrap_or(&frame.rgba);

        let x0 = (crop.x.round() as i64).clamp(0, fw.saturating_sub(1) as i64) as u32;
        let y0 = (crop.y.round() as i64).clamp(0, fh.saturating_sub(1) as i64) as u32;
        let cw = (crop.w.round() as u32).clamp(1, fw.saturating_sub(x0).max(1));
        let ch = (crop.h.round() as u32).clamp(1, fh.saturating_sub(y0).max(1));

        let mut cropped = vec![0u8; (cw as usize) * (ch as usize) * 4];
        for row in 0..ch {
            let src_off = (((y0 + row) as usize) * (fw as usize) + (x0 as usize)) * 4;
            let dst_off = (row as usize) * (cw as usize) * 4;
            let len = (cw as usize) * 4;
            cropped[dst_off..dst_off + len].copy_from_slice(&src[src_off..src_off + len]);
        }

        if cw == out_w && ch == out_h {
            cropped
        } else {
            let rgba_img = RgbaImage::from_raw(cw, ch, cropped)
                .ok_or_else(|| "创建裁剪图像缓冲失败".to_string())?;
            image::imageops::resize(&rgba_img, out_w, out_h, FilterType::Lanczos3).into_raw()
        }
    };

    // Composite straight alpha cleanly over backdrop_rgb so PNG wallpaper is 100% opaque
    let px_count = (out_w as usize).saturating_mul(out_h as usize);
    let mut rgb_buf = vec![0u8; px_count * 3];
    let (br, bg, bb) = (backdrop_rgb[0] as u32, backdrop_rgb[1] as u32, backdrop_rgb[2] as u32);
    for i in 0..px_count {
        let si = i * 4;
        let di = i * 3;
        let a = final_rgba[si + 3] as u32;
        if a == 255 {
            rgb_buf[di] = final_rgba[si];
            rgb_buf[di + 1] = final_rgba[si + 1];
            rgb_buf[di + 2] = final_rgba[si + 2];
        } else if a == 0 {
            rgb_buf[di] = backdrop_rgb[0];
            rgb_buf[di + 1] = backdrop_rgb[1];
            rgb_buf[di + 2] = backdrop_rgb[2];
        } else {
            let inv = 255 - a;
            rgb_buf[di] = ((final_rgba[si] as u32 * a + br * inv + 127) / 255) as u8;
            rgb_buf[di + 1] = ((final_rgba[si + 1] as u32 * a + bg * inv + 127) / 255) as u8;
            rgb_buf[di + 2] = ((final_rgba[si + 2] as u32 * a + bb * inv + 127) / 255) as u8;
        }
    }

    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建壁纸目录失败: {e}"))?;
    }
    let tmp_path = dest_path.with_extension("png.tmp");
    let rgb_img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_raw(out_w, out_h, rgb_buf)
        .ok_or_else(|| "构造输出 RGB 图像失败".to_string())?;
    rgb_img
        .save_with_format(&tmp_path, ImageFormat::Png)
        .map_err(|e| format!("写入 PNG 壁纸失败: {e}"))?;
    std::fs::rename(&tmp_path, dest_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        format!("原子落盘 PNG 壁纸失败: {e}")
    })?;
    Ok(())
}

fn wallpaper_storage_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("Zero").join("wallpapers");
        }
    }
    std::env::temp_dir().join("ZeroWallpapers")
}

fn prune_old_wallpapers(dir: &Path, keep: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p == keep {
                continue;
            }
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if name.starts_with("zero_wp_") && (name.ends_with(".png") || name.ends_with(".tmp")) {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
}

fn set_desktop_wallpaper_windows(
    png_path: &Path,
    use_fill: bool,
    monitor_device_id: Option<&str>,
) -> Result<(), String> {
    let abs_path = std::fs::canonicalize(png_path).unwrap_or_else(|_| png_path.to_path_buf());
    // Strip extended `\\?\` prefix because IDesktopWallpaper / Explorer prefer standard Win32 paths
    let clean_str = abs_path
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .map(|s| s.to_string())
        .unwrap_or_else(|| abs_path.to_string_lossy().to_string());
    let path_wide: Vec<u16> = clean_str.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        let com_inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let com_ok = (|| -> Result<(), String> {
            let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)
                .map_err(|e| format!("CoCreateInstance(DesktopWallpaper): {e}"))?;
            let pos = if use_fill { DWPOS_FILL } else { DWPOS_FIT };
            let _ = dw.SetPosition(pos);
            if let Some(id_str) = monitor_device_id {
                let id_wide: Vec<u16> = id_str.encode_utf16().chain(std::iter::once(0)).collect();
                dw.SetWallpaper(PCWSTR(id_wide.as_ptr()), PCWSTR(path_wide.as_ptr()))
                    .map_err(|e| format!("IDesktopWallpaper::SetWallpaper(monitor): {e}"))?;
            } else {
                dw.SetWallpaper(PCWSTR::null(), PCWSTR(path_wide.as_ptr()))
                    .map_err(|e| format!("IDesktopWallpaper::SetWallpaper(all): {e}"))?;
            }
            Ok(())
        })();
        if com_inited {
            CoUninitialize();
        }
        if com_ok.is_ok() {
            return Ok(());
        }

        // Fallback: Registry Desktop style + SystemParametersInfoW(SPI_SETDESKWALLPAPER)
        let subkey: Vec<u16> = "Control Panel\\Desktop\0".encode_utf16().collect();
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            let style_name: Vec<u16> = "WallpaperStyle\0".encode_utf16().collect();
            let style_val: Vec<u16> = (if use_fill { "10\0" } else { "6\0" }).encode_utf16().collect();
            let tile_name: Vec<u16> = "TileWallpaper\0".encode_utf16().collect();
            let tile_val: Vec<u16> = "0\0".encode_utf16().collect();
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(style_name.as_ptr()),
                0,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    style_val.as_ptr() as *const u8,
                    style_val.len() * 2,
                )),
            );
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(tile_name.as_ptr()),
                0,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    tile_val.as_ptr() as *const u8,
                    tile_val.len() * 2,
                )),
            );
            let _ = RegCloseKey(hkey);
        }

        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(path_wide.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("SystemParametersInfoW(SPI_SETDESKWALLPAPER): {e}"))?;
        Ok(())
    }
}

pub fn apply_cropped_wallpaper(
    img: &DecodedImage,
    frame_idx: usize,
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
    backdrop_rgb: [u8; 3],
    req: &WallpaperApplyRequest,
) -> Result<PathBuf, String> {
    let dir = wallpaper_storage_dir();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dest = dir.join(format!("zero_wp_{ts}.png"));
    let (out_w, out_h, use_fill) = compute_wallpaper_output_dims(req.crop, req.target_w, req.target_h);
    render_cropped_wallpaper_png(
        img,
        frame_idx,
        rotation_quarters,
        flip_h,
        flip_v,
        backdrop_rgb,
        req.crop,
        out_w,
        out_h,
        &dest,
    )?;
    set_desktop_wallpaper_windows(&dest, use_fill, req.monitor_device_id.as_deref())?;
    prune_old_wallpapers(&dir, &dest);
    Ok(dest)
}

unsafe extern "system" fn enum_mon_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _lprc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let out = &mut *(lparam.0 as *mut Vec<(HMONITOR, RECT, bool)>);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        const MONITORINFOF_PRIMARY_FLAG: u32 = 1;
        let primary = (mi.dwFlags & MONITORINFOF_PRIMARY_FLAG) != 0;
        out.push((hmon, mi.rcMonitor, primary));
    }
    BOOL(1)
}

fn query_desktop_wallpaper_monitor_ids() -> Vec<(RECT, String)> {
    let mut res = Vec::new();
    unsafe {
        let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL) {
            if let Ok(count) = dw.GetMonitorDevicePathCount() {
                for i in 0..count {
                    if let Ok(pwstr) = dw.GetMonitorDevicePathAt(i) {
                        if !pwstr.is_null() {
                            let id = pwstr_to_string(pwstr);
                            if let Ok(rc) = dw.GetMonitorRECT(PCWSTR(pwstr.0)) {
                                res.push((rc, id));
                            }
                            CoTaskMemFree(Some(pwstr.0 as *const _));
                        }
                    }
                }
            }
        }
        if inited {
            CoUninitialize();
        }
    }
    res
}

unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(p.0, len);
    OsString::from_wide(slice).to_string_lossy().to_string()
}

pub fn enumerate_monitors(active_hwnd: HWND) -> (Vec<DisplayMonitor>, usize) {
    let mut raw: Vec<(HMONITOR, RECT, bool)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_mon_proc),
            LPARAM(&mut raw as *mut _ as isize),
        );
    }
    let active_hmon = unsafe { MonitorFromWindow(active_hwnd, MONITOR_DEFAULTTONEAREST) };
    let id_pairs = query_desktop_wallpaper_monitor_ids();

    // Primary monitor first, then left-to-right
    raw.sort_by_key(|&(_, r, prim)| (!prim, r.left, r.top));

    let mut monitors = Vec::with_capacity(raw.len());
    let mut active_idx = 0usize;
    for (idx, (hmon, rect, is_primary)) in raw.into_iter().enumerate() {
        if hmon == active_hmon {
            active_idx = idx;
        }
        let desktop_id = id_pairs
            .iter()
            .find(|(rc, _)| {
                rc.left == rect.left
                    && rc.top == rect.top
                    && rc.right == rect.right
                    && rc.bottom == rect.bottom
            })
            .map(|(_, s)| s.clone());
        monitors.push(DisplayMonitor {
            width: (rect.right - rect.left).max(1) as u32,
            height: (rect.bottom - rect.top).max(1) as u32,
            is_primary,
            desktop_id,
        });
    }
    if monitors.is_empty() {
        monitors.push(DisplayMonitor {
            width: 1920,
            height: 1080,
            is_primary: true,
            desktop_id: None,
        });
    }
    let max_idx = monitors.len() - 1;
    (monitors, active_idx.min(max_idx))
}

#[derive(Debug, Clone)]
pub struct WallpaperApplyRequest {
    pub crop: CropBox,
    pub target_w: u32,
    pub target_h: u32,
    pub monitor_device_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum WallpaperOutcome {
    Stay,
    StartWindowDrag,
    ApplyOnly(WallpaperApplyRequest),
    ApplyAndClose(WallpaperApplyRequest),
    CloseCancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WpHit {
    None,
    HeaderDrag,
    BtnClose,
    MonitorPill(usize), // index into monitor_pills (0..N, last may be All)
    AspectPill(usize),
    CanvasCrop(CropHandle),
    CanvasOutside,
    BtnReset,
    BtnCenter,
    BtnCancel,
    BtnApply,
    BtnConfirm,
}

struct WpFonts {
    dpi_key: u32,
    lang: UiLang,
    title: IDWriteTextFormat,
    subtitle: IDWriteTextFormat,
    ui_12_bold: IDWriteTextFormat,
    ui_11_center: IDWriteTextFormat,
    ui_12_center: IDWriteTextFormat,
    ui_12_bold_center: IDWriteTextFormat,
}

impl WpFonts {
    fn dpi_key_for(s: f32) -> u32 {
        (s.clamp(1.0, 2.5) * 100.0).round() as u32
    }

    fn create(dw: &IDWriteFactory, s: f32, lang: UiLang) -> Option<Self> {
        let mk = |sz: f32, bold: bool, center: bool| -> Option<IDWriteTextFormat> {
            let w = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let ta = if center { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING };
            unsafe {
                create_text_format_for_lang(
                    dw,
                    lang,
                    sz * s,
                    w,
                    ta,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    true,
                )
            }
        };
        Some(Self {
            dpi_key: Self::dpi_key_for(s),
            lang,
            title: mk(15.5, true, false)?,
            subtitle: mk(11.5, false, false)?,
            ui_12_bold: mk(12.0, true, false)?,
            ui_11_center: mk(11.0, false, true)?,
            ui_12_center: mk(12.0, false, true)?,
            ui_12_bold_center: mk(12.0, true, true)?,
        })
    }
}

struct PreviewBitmapData {
    w: u32,
    h: u32,
    bgra_premul: Vec<u8>,
}

fn build_preview_bitmap_data(
    img: &DecodedImage,
    frame_idx: usize,
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
) -> Option<PreviewBitmapData> {
    let frame = img.frames.get(frame_idx).or_else(|| img.frames.first())?;
    let rot = rotation_quarters % 4;
    let (owned, fw, fh) = if rot == 0 && !flip_h && !flip_v {
        (None, frame.width, frame.height)
    } else {
        let (tr, nw, nh) = transform_rgba(&frame.rgba, frame.width, frame.height, rot, flip_h, flip_v);
        (Some(tr), nw, nh)
    };
    let src = owned.as_deref().unwrap_or(&frame.rgba);
    const MAX_PREV: u32 = 1600;
    let (pw, ph, rgba) = if fw <= MAX_PREV && fh <= MAX_PREV {
        (fw, fh, src.to_vec())
    } else {
        let scale = (MAX_PREV as f64 / fw.max(1) as f64).min(MAX_PREV as f64 / fh.max(1) as f64);
        let nw = ((fw as f64 * scale).round() as u32).max(1);
        let nh = ((fh as f64 * scale).round() as u32).max(1);
        let ri = RgbaImage::from_raw(fw, fh, src.to_vec())?;
        (nw, nh, image::imageops::resize(&ri, nw, nh, FilterType::Triangle).into_raw())
    };
    let mut bgra = vec![0u8; (pw as usize) * (ph as usize) * 4];
    for i in 0..((pw as usize) * (ph as usize)) {
        let o = i * 4;
        let a = rgba[o + 3] as u32;
        bgra[o] = ((rgba[o + 2] as u32 * a + 127) / 255) as u8;
        bgra[o + 1] = ((rgba[o + 1] as u32 * a + 127) / 255) as u8;
        bgra[o + 2] = ((rgba[o] as u32 * a + 127) / 255) as u8;
        bgra[o + 3] = a as u8;
    }
    Some(PreviewBitmapData {
        w: pw,
        h: ph,
        bgra_premul: bgra,
    })
}

pub struct EmbeddedWallpaperCrop {
    lang: UiLang,
    img_w: u32,
    img_h: u32,
    monitors: Vec<DisplayMonitor>,
    monitor_sel: MonitorSelection,
    aspect_preset: AspectPreset,
    crop: CropBox,

    preview_data: Option<PreviewBitmapData>,
    preview_bmp: Option<ID2D1Bitmap>,

    dpi_scale: f32,
    vp_w: f32,
    vp_h: f32,
    panel: D2D_RECT_F,
    anchor_rect: Option<[f32; 4]>,
    canvas_rect: D2D_RECT_F,
    img_rect: D2D_RECT_F,
    header_rect: D2D_RECT_F,
    close_rect: D2D_RECT_F,
    monitor_pills: Vec<(MonitorSelection, String, D2D_RECT_F)>,
    aspect_pills: Vec<(AspectPreset, D2D_RECT_F)>,
    btn_reset: D2D_RECT_F,
    btn_center: D2D_RECT_F,
    btn_cancel: D2D_RECT_F,
    btn_apply: D2D_RECT_F,
    btn_confirm: D2D_RECT_F,

    hover: WpHit,
    dragging: Option<(CropHandle, f32, f32, CropBox)>,
    status_msg: Option<(String, bool)>, // (msg, is_ok)
    fonts: Option<WpFonts>,
}

impl EmbeddedWallpaperCrop {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        hwnd: HWND,
        lang: UiLang,
        img: &Arc<DecodedImage>,
        frame_idx: usize,
        rotation_quarters: u8,
        flip_h: bool,
        flip_v: bool,
        dpi_scale: f32,
        vp_w: f32,
        vp_h: f32,
    ) -> Self {
        let rot = rotation_quarters % 4;
        let (img_w, img_h) = if rot % 2 == 1 {
            (img.height.max(1), img.width.max(1))
        } else {
            (img.width.max(1), img.height.max(1))
        };
        let (monitors, active_idx) = enumerate_monitors(hwnd);
        let monitor_sel = MonitorSelection::Single(active_idx);
        let mon = &monitors[active_idx];
        let ar = AspectPreset::Screen.ratio(mon.width, mon.height);
        let crop = CropBox::centered_cover(img_w, img_h, ar);
        let preview_data = build_preview_bitmap_data(img, frame_idx, rot, flip_h, flip_v);

        let mut this = Self {
            lang,
            img_w,
            img_h,
            monitors,
            monitor_sel,
            aspect_preset: AspectPreset::Screen,
            crop,
            preview_data,
            preview_bmp: None,
            dpi_scale: dpi_scale.clamp(1.0, 2.5),
            vp_w: vp_w.max(1.0),
            vp_h: vp_h.max(1.0),
            panel: D2D_RECT_F::default(),
            anchor_rect: None,
            canvas_rect: D2D_RECT_F::default(),
            img_rect: D2D_RECT_F::default(),
            header_rect: D2D_RECT_F::default(),
            close_rect: D2D_RECT_F::default(),
            monitor_pills: Vec::new(),
            aspect_pills: Vec::new(),
            btn_reset: D2D_RECT_F::default(),
            btn_center: D2D_RECT_F::default(),
            btn_cancel: D2D_RECT_F::default(),
            btn_apply: D2D_RECT_F::default(),
            btn_confirm: D2D_RECT_F::default(),
            hover: WpHit::None,
            dragging: None,
            status_msg: None,
            fonts: None,
        };
        this.recompute_layout();
        this
    }

    pub fn set_anchor_rect(&mut self, anchor: Option<[f32; 4]>) {
        self.anchor_rect = anchor;
        self.recompute_layout();
    }

    pub fn set_status(&mut self, msg: String, is_ok: bool) {
        self.status_msg = Some((msg, is_ok));
    }

    pub fn panel_rect(&self) -> D2D_RECT_F {
        self.panel
    }

    pub fn is_capturing_pointer(&self) -> bool {
        self.dragging.is_some()
    }

    fn active_monitor(&self) -> &DisplayMonitor {
        match self.monitor_sel {
            MonitorSelection::Single(i) => self.monitors.get(i).unwrap_or(&self.monitors[0]),
            MonitorSelection::All => &self.monitors[0],
        }
    }

    fn target_aspect(&self) -> f64 {
        let m = self.active_monitor();
        self.aspect_preset.ratio(m.width, m.height)
    }

    fn build_request(&self) -> WallpaperApplyRequest {
        let m = self.active_monitor();
        let monitor_device_id = match self.monitor_sel {
            MonitorSelection::All => None,
            MonitorSelection::Single(i) => {
                if self.monitors.len() <= 1 {
                    None
                } else {
                    self.monitors.get(i).and_then(|mon| mon.desktop_id.clone())
                }
            }
        };
        WallpaperApplyRequest {
            crop: self.crop,
            target_w: m.width,
            target_h: m.height,
            monitor_device_id,
        }
    }

    fn recompute_layout(&mut self) {
        let s = self.dpi_scale;
        let vw = self.vp_w.max(1.0);
        let vh = self.vp_h.max(1.0);
        let pw = (WALLPAPER_PANEL_W * s).min((vw - 24.0 * s).max(460.0 * s)).min(vw);
        let ph = (WALLPAPER_PANEL_H * s).min((vh - 24.0 * s).max(400.0 * s)).min(vh);

        let (pl, pt) = if let Some([al, at, ar, ab]) = self.anchor_rect {
            let acx = (al + ar) * 0.5;
            let acy = (at + ab) * 0.5;
            let l = (acx - pw * 0.5).clamp(0.0, (vw - pw).max(0.0));
            let t = (acy - ph * 0.5).clamp(0.0, (vh - ph).max(0.0));
            (l.round(), t.round())
        } else {
            (((vw - pw) * 0.5).max(0.0).round(), ((vh - ph) * 0.5).max(0.0).round())
        };
        self.panel = D2D_RECT_F {
            left: pl,
            top: pt,
            right: pl + pw,
            bottom: pt + ph,
        };

        let pad = (18.0 * s).round();
        let hdr_h = (44.0 * s).round();
        self.header_rect = D2D_RECT_F {
            left: pl,
            top: pt,
            right: pl + pw,
            bottom: pt + hdr_h,
        };
        let close_sz = (28.0 * s).round();
        self.close_rect = D2D_RECT_F {
            left: pl + pw - pad - close_sz,
            top: pt + (hdr_h - close_sz) * 0.5,
            right: pl + pw - pad,
            bottom: pt + (hdr_h + close_sz) * 0.5,
        };

        // Toolbar row (screen selector + aspect ratio pills)
        let tb_top = pt + hdr_h + (4.0 * s).round();
        let tb_h = (30.0 * s).round();
        let loc = strings(self.lang);
        self.monitor_pills.clear();
        let mut lx = pl + pad;
        if self.monitors.len() > 1 {
            for (idx, m) in self.monitors.iter().enumerate() {
                let lbl = if m.is_primary {
                    format!("{} {}×{}", loc.wp_primary, m.width, m.height)
                } else {
                    format!("#{} {}×{}", idx + 1, m.width, m.height)
                };
                let w = ((lbl.chars().count() as f32) * 7.2 * s + 20.0 * s).clamp(74.0 * s, 148.0 * s);
                self.monitor_pills.push((
                    MonitorSelection::Single(idx),
                    lbl,
                    D2D_RECT_F { left: lx, top: tb_top, right: lx + w, bottom: tb_top + tb_h },
                ));
                lx += w + 6.0 * s;
            }
            let all_w = ((loc.wp_all_screens.chars().count() as f32) * 8.0 * s + 22.0 * s).clamp(64.0 * s, 118.0 * s);
            self.monitor_pills.push((
                MonitorSelection::All,
                loc.wp_all_screens.to_string(),
                D2D_RECT_F { left: lx, top: tb_top, right: lx + all_w, bottom: tb_top + tb_h },
            ));
        } else {
            let m = &self.monitors[0];
            let lbl = format!(
                "{} · {}×{} ({})",
                loc.wp_primary,
                m.width,
                m.height,
                format_aspect_label(m.width, m.height)
            );
            let w = ((lbl.chars().count() as f32) * 7.0 * s + 24.0 * s).clamp(140.0 * s, 230.0 * s);
            self.monitor_pills.push((
                MonitorSelection::Single(0),
                lbl,
                D2D_RECT_F { left: lx, top: tb_top, right: lx + w, bottom: tb_top + tb_h },
            ));
        }

        // Aspect ratio pills right-aligned in toolbar
        self.aspect_pills.clear();
        let mut rx = pl + pw - pad;
        for &ap in AspectPreset::ALL.iter().rev() {
            let lbl = ap.label(self.lang);
            let w = if ap == AspectPreset::Screen {
                ((lbl.chars().count() as f32) * 8.4 * s + 22.0 * s).clamp(62.0 * s, 108.0 * s)
            } else {
                (48.0 * s).round()
            };
            let r = D2D_RECT_F {
                left: rx - w,
                top: tb_top,
                right: rx,
                bottom: tb_top + tb_h,
            };
            self.aspect_pills.push((ap, r));
            rx -= w + 5.0 * s;
        }
        self.aspect_pills.reverse();

        // Footer bar
        let foot_h = (52.0 * s).round();
        let foot_top = pt + ph - foot_h;
        let btn_h = (32.0 * s).round();
        let btn_y = foot_top + (foot_h - btn_h) * 0.5;
        let hint_h = (22.0 * s).round();

        // Canvas stage sits cleanly between toolbar and hint+footer
        let cv_top = tb_top + tb_h + (10.0 * s).round();
        let cv_bot = (foot_top - hint_h - (6.0 * s).round()).max(cv_top + 140.0 * s);
        self.canvas_rect = D2D_RECT_F {
            left: pl + pad,
            top: cv_top,
            right: pl + pw - pad,
            bottom: cv_bot,
        };

        // Fit image inside canvas with comfortable padding
        let cv_pad = (14.0 * s).round();
        let avail_w = (self.canvas_rect.right - self.canvas_rect.left - cv_pad * 2.0).max(16.0);
        let avail_h = (self.canvas_rect.bottom - self.canvas_rect.top - cv_pad * 2.0).max(16.0);
        let iw = self.img_w.max(1) as f32;
        let ih = self.img_h.max(1) as f32;
        let sc = (avail_w / iw).min(avail_h / ih);
        let dw = (iw * sc).max(1.0);
        let dh = (ih * sc).max(1.0);
        let ix = self.canvas_rect.left + cv_pad + (avail_w - dw) * 0.5;
        let iy = self.canvas_rect.top + cv_pad + (avail_h - dh) * 0.5;
        self.img_rect = D2D_RECT_F {
            left: ix,
            top: iy,
            right: ix + dw,
            bottom: iy + dh,
        };

        // Footer buttons
        let reset_w = ((loc.wp_btn_reset.chars().count() as f32) * 8.2 * s + 26.0 * s).clamp(76.0 * s, 128.0 * s);
        let center_w = ((loc.wp_btn_center.chars().count() as f32) * 8.2 * s + 24.0 * s).clamp(62.0 * s, 108.0 * s);
        self.btn_reset = D2D_RECT_F {
            left: pl + pad,
            top: btn_y,
            right: pl + pad + reset_w,
            bottom: btn_y + btn_h,
        };
        self.btn_center = D2D_RECT_F {
            left: self.btn_reset.right + 8.0 * s,
            top: btn_y,
            right: self.btn_reset.right + 8.0 * s + center_w,
            bottom: btn_y + btn_h,
        };

        let confirm_w = ((loc.wp_btn_set.chars().count() as f32) * 8.8 * s + 34.0 * s).clamp(96.0 * s, 152.0 * s);
        let apply_w = ((loc.btn_apply.chars().count() as f32) * 8.2 * s + 26.0 * s).clamp(68.0 * s, 110.0 * s);
        let cancel_w = ((loc.btn_cancel.chars().count() as f32) * 8.2 * s + 26.0 * s).clamp(68.0 * s, 110.0 * s);

        let mut fx = pl + pw - pad;
        self.btn_confirm = D2D_RECT_F { left: fx - confirm_w, top: btn_y, right: fx, bottom: btn_y + btn_h };
        fx -= confirm_w + 8.0 * s;
        self.btn_apply = D2D_RECT_F { left: fx - apply_w, top: btn_y, right: fx, bottom: btn_y + btn_h };
        fx -= apply_w + 8.0 * s;
        self.btn_cancel = D2D_RECT_F { left: fx - cancel_w, top: btn_y, right: fx, bottom: btn_y + btn_h };
    }

    fn crop_screen_rect(&self) -> D2D_RECT_F {
        let dw = (self.img_rect.right - self.img_rect.left).max(1.0);
        let dh = (self.img_rect.bottom - self.img_rect.top).max(1.0);
        let sx = dw / self.img_w.max(1) as f32;
        let sy = dh / self.img_h.max(1) as f32;
        D2D_RECT_F {
            left: self.img_rect.left + self.crop.x as f32 * sx,
            top: self.img_rect.top + self.crop.y as f32 * sy,
            right: self.img_rect.left + (self.crop.x + self.crop.w) as f32 * sx,
            bottom: self.img_rect.top + (self.crop.y + self.crop.h) as f32 * sy,
        }
    }

    fn hit_test_crop_handle(&self, cx: f32, cy: f32) -> Option<CropHandle> {
        let r = self.crop_screen_rect();
        let s = self.dpi_scale;
        let corner_r = 12.0 * s;
        let edge_r = 8.0 * s;

        let near = |px: f32, py: f32| (cx - px).abs() <= corner_r && (cy - py).abs() <= corner_r;
        if near(r.left, r.top) { return Some(CropHandle::TopLeft); }
        if near(r.right, r.top) { return Some(CropHandle::TopRight); }
        if near(r.left, r.bottom) { return Some(CropHandle::BottomLeft); }
        if near(r.right, r.bottom) { return Some(CropHandle::BottomRight); }

        if cy >= r.top && cy <= r.bottom {
            if (cx - r.left).abs() <= edge_r { return Some(CropHandle::Left); }
            if (cx - r.right).abs() <= edge_r { return Some(CropHandle::Right); }
        }
        if cx >= r.left && cx <= r.right {
            if (cy - r.top).abs() <= edge_r { return Some(CropHandle::Top); }
            if (cy - r.bottom).abs() <= edge_r { return Some(CropHandle::Bottom); }
        }
        if cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom {
            return Some(CropHandle::Move);
        }
        None
    }

    fn hit_test(&self, cx: f32, cy: f32) -> WpHit {
        if rect_contains(self.close_rect, cx, cy) { return WpHit::BtnClose; }
        if rect_contains(self.header_rect, cx, cy) { return WpHit::HeaderDrag; }
        for (i, (_, _, r)) in self.monitor_pills.iter().enumerate() {
            if rect_contains(*r, cx, cy) { return WpHit::MonitorPill(i); }
        }
        for (i, (_, r)) in self.aspect_pills.iter().enumerate() {
            if rect_contains(*r, cx, cy) { return WpHit::AspectPill(i); }
        }
        if rect_contains(self.btn_reset, cx, cy) { return WpHit::BtnReset; }
        if rect_contains(self.btn_center, cx, cy) { return WpHit::BtnCenter; }
        if rect_contains(self.btn_cancel, cx, cy) { return WpHit::BtnCancel; }
        if rect_contains(self.btn_apply, cx, cy) { return WpHit::BtnApply; }
        if rect_contains(self.btn_confirm, cx, cy) { return WpHit::BtnConfirm; }
        if let Some(h) = self.hit_test_crop_handle(cx, cy) {
            return WpHit::CanvasCrop(h);
        }
        if rect_contains(self.canvas_rect, cx, cy) {
            return WpHit::CanvasOutside;
        }
        WpHit::None
    }

    pub fn desired_cursor(&self, cx: f32, cy: f32) -> PCWSTR {
        let handle = self
            .dragging
            .map(|(h, _, _, _)| h)
            .or_else(|| self.hit_test_crop_handle(cx, cy));
        match handle {
            Some(CropHandle::TopLeft | CropHandle::BottomRight) => IDC_SIZENWSE,
            Some(CropHandle::TopRight | CropHandle::BottomLeft) => IDC_SIZENESW,
            Some(CropHandle::Left | CropHandle::Right) => IDC_SIZEWE,
            Some(CropHandle::Top | CropHandle::Bottom) => IDC_SIZENS,
            Some(CropHandle::Move) => IDC_SIZEALL,
            None => IDC_ARROW,
        }
    }

    pub fn prepare_layout(
        &mut self,
        vp_w: f32,
        vp_h: f32,
        dpi_scale: f32,
        is_glass: bool,
        backdrop_is_light: bool,
    ) -> Vec<GlassQuad> {
        let changed = (vp_w - self.vp_w).abs() > 0.5
            || (vp_h - self.vp_h).abs() > 0.5
            || (dpi_scale - self.dpi_scale).abs() > 0.005;
        self.vp_w = vp_w.max(1.0);
        self.vp_h = vp_h.max(1.0);
        self.dpi_scale = dpi_scale.clamp(1.0, 2.5);
        if changed {
            self.recompute_layout();
        }
        if !is_glass {
            return Vec::new();
        }
        let s = self.dpi_scale;
        let mut q = GlassQuad::v2_frosted_sheet(
            self.panel.left,
            self.panel.top,
            self.panel.right - self.panel.left,
            self.panel.bottom - self.panel.top,
            (10.0 * s).round(),
            14.0 * s,
            if backdrop_is_light { 0.14 } else { 0.36 },
            0.0,
        );
        q.tint_light = if backdrop_is_light { 1.0 } else { 0.0 };
        vec![q]
    }

    pub fn on_lbutton_down(&mut self, cx: f32, cy: f32) -> WallpaperOutcome {
        if !rect_contains(self.panel, cx, cy) {
            return WallpaperOutcome::CloseCancelled;
        }
        let hit = self.hit_test(cx, cy);
        self.hover = hit;
        match hit {
            WpHit::BtnClose | WpHit::BtnCancel => WallpaperOutcome::CloseCancelled,
            WpHit::HeaderDrag => WallpaperOutcome::StartWindowDrag,
            WpHit::MonitorPill(idx) => {
                if let Some(sel) = self.monitor_pills.get(idx).map(|(sel, _, _)| *sel) {
                    if self.monitors.len() > 1 {
                        self.monitor_sel = sel;
                        let ar = self.target_aspect();
                        self.crop = CropBox::centered_cover(self.img_w, self.img_h, ar);
                        self.status_msg = None;
                    }
                }
                WallpaperOutcome::Stay
            }
            WpHit::AspectPill(idx) => {
                if let Some((ap, _)) = self.aspect_pills.get(idx).copied() {
                    self.aspect_preset = ap;
                    let ar = self.target_aspect();
                    self.crop = CropBox::centered_cover(self.img_w, self.img_h, ar);
                    self.status_msg = None;
                }
                WallpaperOutcome::Stay
            }
            WpHit::CanvasCrop(handle) => {
                self.dragging = Some((handle, cx, cy, self.crop));
                self.status_msg = None;
                WallpaperOutcome::Stay
            }
            WpHit::CanvasOutside => {
                // Click outside crop box inside image -> smoothly re-center crop around clicked point!
                if rect_contains(self.img_rect, cx, cy) {
                    let iw = self.img_w.max(1) as f64;
                    let ih = self.img_h.max(1) as f64;
                    let ix = ((cx - self.img_rect.left) / (self.img_rect.right - self.img_rect.left).max(1.0)) as f64 * iw;
                    let iy = ((cy - self.img_rect.top) / (self.img_rect.bottom - self.img_rect.top).max(1.0)) as f64 * ih;
                    self.crop = CropBox {
                        x: ix - self.crop.w * 0.5,
                        y: iy - self.crop.h * 0.5,
                        w: self.crop.w,
                        h: self.crop.h,
                    }
                    .clamped_position(self.img_w, self.img_h);
                    self.dragging = Some((CropHandle::Move, cx, cy, self.crop));
                    self.status_msg = None;
                }
                WallpaperOutcome::Stay
            }
            WpHit::BtnReset => {
                let ar = self.target_aspect();
                self.crop = CropBox::centered_cover(self.img_w, self.img_h, ar);
                self.status_msg = None;
                WallpaperOutcome::Stay
            }
            WpHit::BtnCenter => {
                self.crop = self.crop.center_keep_size(self.img_w, self.img_h);
                self.status_msg = None;
                WallpaperOutcome::Stay
            }
            WpHit::BtnApply => WallpaperOutcome::ApplyOnly(self.build_request()),
            WpHit::BtnConfirm => WallpaperOutcome::ApplyAndClose(self.build_request()),
            WpHit::None => WallpaperOutcome::Stay,
        }
    }

    pub fn on_lbutton_dblclk(&mut self, cx: f32, cy: f32) -> bool {
        if rect_contains(self.canvas_rect, cx, cy) {
            let ar = self.target_aspect();
            self.crop = CropBox::centered_cover(self.img_w, self.img_h, ar);
            self.status_msg = None;
            return true;
        }
        false
    }

    pub fn on_mouse_move(&mut self, cx: f32, cy: f32) -> bool {
        if let Some((handle, sx, sy, start_crop)) = self.dragging {
            let dw = (self.img_rect.right - self.img_rect.left).max(1.0) as f64;
            let dh = (self.img_rect.bottom - self.img_rect.top).max(1.0) as f64;
            let dx_img = (cx - sx) as f64 * (self.img_w.max(1) as f64 / dw);
            let dy_img = (cy - sy) as f64 * (self.img_h.max(1) as f64 / dh);
            let ar = self.target_aspect();
            self.crop = CropBox::resize_from_handle(
                handle,
                start_crop,
                dx_img,
                dy_img,
                self.img_w,
                self.img_h,
                ar,
            );
            return true;
        }
        let new_h = self.hit_test(cx, cy);
        if new_h != self.hover {
            self.hover = new_h;
            return true;
        }
        false
    }

    pub fn on_lbutton_up(&mut self) -> bool {
        if self.dragging.take().is_some() {
            return true;
        }
        false
    }

    pub fn on_mouse_wheel(&mut self, cx: f32, cy: f32, delta: i16) -> bool {
        if !rect_contains(self.canvas_rect, cx, cy) || delta == 0 {
            return false;
        }
        let dw = (self.img_rect.right - self.img_rect.left).max(1.0) as f64;
        let dh = (self.img_rect.bottom - self.img_rect.top).max(1.0) as f64;
        let ax = ((cx - self.img_rect.left) as f64 / dw).clamp(0.0, 1.0) * self.img_w.max(1) as f64;
        let ay = ((cy - self.img_rect.top) as f64 / dh).clamp(0.0, 1.0) * self.img_h.max(1) as f64;
        let notches = (delta as f64 / 120.0).clamp(-4.0, 4.0);
        // Wheel up -> expand selection box; wheel down -> tighten selection box
        let factor = 1.08_f64.powf(notches);
        let ar = self.target_aspect();
        self.crop = self.crop.zoom_around(factor, ax, ay, self.img_w, self.img_h, ar);
        self.status_msg = None;
        true
    }

    pub fn on_key_down(&mut self, vk: u16) -> WallpaperOutcome {
        if vk == VK_ESCAPE.0 {
            return WallpaperOutcome::CloseCancelled;
        }
        if vk == VK_RETURN.0 {
            return WallpaperOutcome::ApplyAndClose(self.build_request());
        }
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        let step = if shift { 0.05 } else { 0.01 };
        let dx = self.img_w.max(1) as f64 * step;
        let dy = self.img_h.max(1) as f64 * step;
        let ar = self.target_aspect();
        match vk {
            x if x == VK_LEFT.0 => self.crop = self.crop.pan(-dx, 0.0, self.img_w, self.img_h),
            x if x == VK_RIGHT.0 => self.crop = self.crop.pan(dx, 0.0, self.img_w, self.img_h),
            x if x == VK_UP.0 => self.crop = self.crop.pan(0.0, -dy, self.img_w, self.img_h),
            x if x == VK_DOWN.0 => self.crop = self.crop.pan(0.0, dy, self.img_w, self.img_h),
            x if x == VK_OEM_PLUS.0 || x == VK_ADD.0 => {
                let cx = self.crop.x + self.crop.w * 0.5;
                let cy = self.crop.y + self.crop.h * 0.5;
                self.crop = self.crop.zoom_around(1.06, cx, cy, self.img_w, self.img_h, ar);
            }
            x if x == VK_OEM_MINUS.0 || x == VK_SUBTRACT.0 => {
                let cx = self.crop.x + self.crop.w * 0.5;
                let cy = self.crop.y + self.crop.h * 0.5;
                self.crop = self.crop.zoom_around(1.0 / 1.06, cx, cy, self.img_w, self.img_h, ar);
            }
            0x30 | 0x52 => {
                // '0' or 'R' resets to centered cover
                self.crop = CropBox::centered_cover(self.img_w, self.img_h, ar);
            }
            _ => {}
        }
        WallpaperOutcome::Stay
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
        can_cache_bmp: bool,
    ) {
        let s = self.dpi_scale;
        let need_key = WpFonts::dpi_key_for(s);
        if self.fonts.as_ref().map(|f| f.dpi_key != need_key || f.lang != self.lang).unwrap_or(true) {
            self.fonts = WpFonts::create(dw, s, self.lang);
        }
        let Some(ref fonts) = self.fonts else {
            return;
        };

        // Upload cached preview D2D bitmap on first draw (or ephemeral bitmap in fallback non-D2DCtx mode)
        let mut temp_bmp: Option<ID2D1Bitmap> = None;
        if (!can_cache_bmp || self.preview_bmp.is_none()) && self.preview_data.is_some() {
            if let Some(ref pd) = self.preview_data {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                unsafe {
                    if let Ok(bmp) = rt.CreateBitmap(
                        D2D_SIZE_U { width: pd.w, height: pd.h },
                        Some(pd.bgra_premul.as_ptr() as *const _),
                        pd.w * 4,
                        &props,
                    ) {
                        if can_cache_bmp {
                            self.preview_bmp = Some(bmp);
                        } else {
                            temp_bmp = Some(bmp);
                        }
                    }
                }
            }
        }
        let active_bmp = if can_cache_bmp {
            self.preview_bmp.as_ref()
        } else {
            temp_bmp.as_ref()
        };

        let dark_surface = if is_glass { !backdrop_is_light } else { card_is_dark };
        let sh_a = if is_glass && dark_surface { 0.32 } else { 0.0 };
        let [ar, ag, ab] = accent_rgb;
        let loc = strings(self.lang);

        unsafe {
            let fg_col = if dark_surface {
                D2D1_COLOR_F { r: 0.96, g: 0.97, b: 0.99, a: 0.98 }
            } else {
                D2D1_COLOR_F { r: 0.10, g: 0.13, b: 0.19, a: 0.96 }
            };
            let muted_col = if dark_surface {
                D2D1_COLOR_F { r: 0.80, g: 0.84, b: 0.90, a: 0.72 }
            } else {
                D2D1_COLOR_F { r: 0.35, g: 0.40, b: 0.48, a: 0.86 }
            };
            let pill_col = if dark_surface {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.11 }
            } else {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.76 }
            };
            let pill_hov_col = if dark_surface {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.19 }
            } else {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.94 }
            };
            let bdr_col = if dark_surface {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.16 }
            } else {
                D2D1_COLOR_F { r: 0.06, g: 0.09, b: 0.16, a: 0.12 }
            };
            let acc_col = D2D1_COLOR_F { r: ar, g: ag, b: ab, a: 0.98 };
            let acc_fg_col = if accent_fg_dark {
                D2D1_COLOR_F { r: 0.08, g: 0.10, b: 0.14, a: 0.98 }
            } else {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.98 }
            };

            let (Ok(fg_br), Ok(muted_br), Ok(pill_br), Ok(pill_hov_br), Ok(bdr_br), Ok(acc_br), Ok(acc_fg_br)) = (
                rt.CreateSolidColorBrush(&fg_col, None),
                rt.CreateSolidColorBrush(&muted_col, None),
                rt.CreateSolidColorBrush(&pill_col, None),
                rt.CreateSolidColorBrush(&pill_hov_col, None),
                rt.CreateSolidColorBrush(&bdr_col, None),
                rt.CreateSolidColorBrush(&acc_col, None),
                rt.CreateSolidColorBrush(&acc_fg_col, None),
            ) else {
                return;
            };

            // 1. Header title, live pixel readout badge (unobstructed outside canvas!), and close button
            let pad = (18.0 * s).round();
            let mon = self.active_monitor();
            let (out_w, out_h, _) = compute_wallpaper_output_dims(self.crop, mon.width, mon.height);
            let readout = format!(
                "{} {}×{} px  →  {} {}×{} px ({})",
                loc.wp_crop_prefix,
                self.crop.w.round() as u32,
                self.crop.h.round() as u32,
                loc.wp_output_prefix,
                out_w,
                out_h,
                format_aspect_label(out_w, out_h)
            );
            let badge_w = ((readout.chars().count() as f32) * 6.8 * s + 22.0 * s)
                .clamp(190.0 * s, ((self.panel.right - self.panel.left) * 0.48).max(200.0 * s));
            let badge_h = 24.0 * s;
            let badge_r = D2D_RECT_F {
                left: (self.close_rect.left - 12.0 * s - badge_w).max(self.panel.left + 210.0 * s),
                top: self.header_rect.top + ((self.header_rect.bottom - self.header_rect.top) - badge_h) * 0.5,
                right: self.close_rect.left - 12.0 * s,
                bottom: self.header_rect.top + ((self.header_rect.bottom - self.header_rect.top) + badge_h) * 0.5,
            };
            let title_r = D2D_RECT_F {
                left: self.panel.left + pad,
                top: self.header_rect.top,
                right: (badge_r.left - 10.0 * s).max(self.panel.left + pad + 120.0 * s),
                bottom: self.header_rect.bottom,
            };
            draw_glass_text(rt, loc.wp_title, &fonts.title, &title_r, &fg_br, sh_a, s);
            if badge_r.right - badge_r.left >= 120.0 * s {
                let brr = D2D1_ROUNDED_RECT { rect: badge_r, radiusX: badge_h * 0.5, radiusY: badge_h * 0.5 };
                rt.FillRoundedRectangle(&brr, &pill_br);
                rt.DrawRoundedRectangle(&brr, &bdr_br, 0.85, None);
                draw_glass_text(rt, &readout, &fonts.ui_11_center, &badge_r, &fg_br, sh_a * 0.5, s);
            }

            // Close pill
            let cr = self.close_rect;
            let cr_rad = (cr.bottom - cr.top) * 0.5;
            if self.hover == WpHit::BtnClose {
                if let Ok(db) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.94, g: 0.27, b: 0.27, a: 0.90 }, None) {
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr, radiusX: cr_rad, radiusY: cr_rad }, &db);
                }
            } else {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr, radiusX: cr_rad, radiusY: cr_rad }, &pill_br);
            }
            let ccx = (cr.left + cr.right) * 0.5;
            let ccy = (cr.top + cr.bottom) * 0.5;
            let cd = 4.2 * s;
            let x_br = if self.hover == WpHit::BtnClose { &acc_fg_br } else { &fg_br };
            rt.DrawLine(D2D_POINT_2F { x: ccx - cd, y: ccy - cd }, D2D_POINT_2F { x: ccx + cd, y: ccy + cd }, x_br, 1.5 * s, None);
            rt.DrawLine(D2D_POINT_2F { x: ccx + cd, y: ccy - cd }, D2D_POINT_2F { x: ccx - cd, y: ccy + cd }, x_br, 1.5 * s, None);

            // 2. Monitor selector pills (left) & Aspect ratio pills (right)
            for (i, (sel, lbl, r)) in self.monitor_pills.iter().enumerate() {
                let active = self.monitor_sel == *sel;
                let hov = self.hover == WpHit::MonitorPill(i);
                let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: 8.0 * s, radiusY: 8.0 * s };
                if active && self.monitors.len() > 1 {
                    rt.FillRoundedRectangle(&rr, &acc_br);
                    draw_glass_text(rt, lbl, &fonts.ui_11_center, r, &acc_fg_br, 0.0, s);
                } else {
                    rt.FillRoundedRectangle(&rr, if hov && self.monitors.len() > 1 { &pill_hov_br } else { &pill_br });
                    rt.DrawRoundedRectangle(&rr, &bdr_br, 0.9, None);
                    draw_glass_text(rt, lbl, &fonts.ui_11_center, r, &fg_br, sh_a * 0.6, s);
                }
            }

            for (i, (ap, r)) in self.aspect_pills.iter().enumerate() {
                let active = self.aspect_preset == *ap;
                let hov = self.hover == WpHit::AspectPill(i);
                let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: 8.0 * s, radiusY: 8.0 * s };
                let lbl = ap.label(self.lang);
                if active {
                    rt.FillRoundedRectangle(&rr, &acc_br);
                    draw_glass_text(rt, lbl, &fonts.ui_11_center, r, &acc_fg_br, 0.0, s);
                } else {
                    rt.FillRoundedRectangle(&rr, if hov { &pill_hov_br } else { &pill_br });
                    rt.DrawRoundedRectangle(&rr, &bdr_br, 0.9, None);
                    draw_glass_text(rt, lbl, &fonts.ui_11_center, r, &fg_br, sh_a * 0.6, s);
                }
            }

            // 3. Dark framed canvas stage + fitted image preview
            let cv = self.canvas_rect;
            let cv_rr = D2D1_ROUNDED_RECT { rect: cv, radiusX: 10.0 * s, radiusY: 10.0 * s };
            if let Ok(stage_bg) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.06, g: 0.07, b: 0.10, a: 0.92 }, None) {
                rt.FillRoundedRectangle(&cv_rr, &stage_bg);
            }
            if let Some(bmp) = active_bmp {
                rt.DrawBitmap(
                    bmp,
                    Some(&self.img_rect),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }

            // 4. Dimmed 4-strip scrim outside active crop box (strictly over image rect!)
            let crop_r = self.crop_screen_rect();
            let ir = self.img_rect;
            if let Ok(scrim) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.02, g: 0.03, b: 0.05, a: 0.62 }, None) {
                let strips = [
                    D2D_RECT_F { left: ir.left, top: ir.top, right: ir.right, bottom: crop_r.top },
                    D2D_RECT_F { left: ir.left, top: crop_r.bottom, right: ir.right, bottom: ir.bottom },
                    D2D_RECT_F { left: ir.left, top: crop_r.top, right: crop_r.left, bottom: crop_r.bottom },
                    D2D_RECT_F { left: crop_r.right, top: crop_r.top, right: ir.right, bottom: crop_r.bottom },
                ];
                for st in &strips {
                    if st.right > st.left && st.bottom > st.top {
                        rt.FillRectangle(st, &scrim);
                    }
                }
            }

            // 5. Rule-of-thirds composition grid (subtle at rest, crisper while dragging)
            let grid_a = if self.dragging.is_some() { 0.42 } else { 0.16 };
            if let Ok(grid_br) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: grid_a }, None) {
                let cw = crop_r.right - crop_r.left;
                let ch = crop_r.bottom - crop_r.top;
                for k in 1..=2 {
                    let t = k as f32 / 3.0;
                    rt.DrawLine(
                        D2D_POINT_2F { x: crop_r.left + cw * t, y: crop_r.top },
                        D2D_POINT_2F { x: crop_r.left + cw * t, y: crop_r.bottom },
                        &grid_br,
                        0.9,
                        None,
                    );
                    rt.DrawLine(
                        D2D_POINT_2F { x: crop_r.left, y: crop_r.top + ch * t },
                        D2D_POINT_2F { x: crop_r.right, y: crop_r.top + ch * t },
                        &grid_br,
                        0.9,
                        None,
                    );
                }
            }

            // 6. Luminous crop frame + accent glow + 4 bold L-corner handles + 4 edge pills
            if let Ok(white_br) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.96 }, None) {
                let outer = D2D_RECT_F {
                    left: crop_r.left - 1.0,
                    top: crop_r.top - 1.0,
                    right: crop_r.right + 1.0,
                    bottom: crop_r.bottom + 1.0,
                };
                rt.DrawRectangle(&outer, &acc_br, 1.4, None);
                rt.DrawRectangle(&crop_r, &white_br, 1.4, None);

                let arm = (14.0 * s).min((crop_r.right - crop_r.left) * 0.25).min((crop_r.bottom - crop_r.top) * 0.25).max(5.0 * s);
                let lw = 3.0 * s;
                let corners = [
                    (crop_r.left, crop_r.top, 1.0f32, 1.0f32),
                    (crop_r.right, crop_r.top, -1.0, 1.0),
                    (crop_r.left, crop_r.bottom, 1.0, -1.0),
                    (crop_r.right, crop_r.bottom, -1.0, -1.0),
                ];
                for &(cx0, cy0, sx, sy) in &corners {
                    rt.DrawLine(D2D_POINT_2F { x: cx0, y: cy0 }, D2D_POINT_2F { x: cx0 + sx * arm, y: cy0 }, &white_br, lw, None);
                    rt.DrawLine(D2D_POINT_2F { x: cx0, y: cy0 }, D2D_POINT_2F { x: cx0, y: cy0 + sy * arm }, &white_br, lw, None);
                }

                // 4 mid-edge grip ticks
                let mx = (crop_r.left + crop_r.right) * 0.5;
                let my = (crop_r.top + crop_r.bottom) * 0.5;
                let tick = (9.0 * s).min((crop_r.right - crop_r.left) * 0.14).min((crop_r.bottom - crop_r.top) * 0.14).max(4.0 * s);
                rt.DrawLine(D2D_POINT_2F { x: mx - tick, y: crop_r.top }, D2D_POINT_2F { x: mx + tick, y: crop_r.top }, &white_br, 2.4 * s, None);
                rt.DrawLine(D2D_POINT_2F { x: mx - tick, y: crop_r.bottom }, D2D_POINT_2F { x: mx + tick, y: crop_r.bottom }, &white_br, 2.4 * s, None);
                rt.DrawLine(D2D_POINT_2F { x: crop_r.left, y: my - tick }, D2D_POINT_2F { x: crop_r.left, y: my + tick }, &white_br, 2.4 * s, None);
                rt.DrawLine(D2D_POINT_2F { x: crop_r.right, y: my - tick }, D2D_POINT_2F { x: crop_r.right, y: my + tick }, &white_br, 2.4 * s, None);
            }

            // Canvas outer hairline border
            rt.DrawRoundedRectangle(&cv_rr, &bdr_br, 1.0, None);

            // 8. Subtle interaction hint line directly beneath canvas
            let hint_r = D2D_RECT_F {
                left: cv.left,
                top: cv.bottom + 4.0 * s,
                right: cv.right,
                bottom: cv.bottom + 24.0 * s,
            };
            draw_glass_text(rt, loc.wp_hint, &fonts.subtitle, &hint_r, &muted_br, sh_a * 0.4, s);

            // 9. Footer buttons & status feedback
            let draw_btn = |r: D2D_RECT_F, label: &str, primary: bool, hovered: bool| {
                let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: (r.bottom - r.top) * 0.5, radiusY: (r.bottom - r.top) * 0.5 };
                if primary {
                    rt.FillRoundedRectangle(&rr, &acc_br);
                    draw_glass_text(rt, label, &fonts.ui_12_bold_center, &r, &acc_fg_br, 0.0, s);
                } else {
                    rt.FillRoundedRectangle(&rr, if hovered { &pill_hov_br } else { &pill_br });
                    rt.DrawRoundedRectangle(&rr, &bdr_br, 1.0, None);
                    draw_glass_text(rt, label, &fonts.ui_12_center, &r, &fg_br, sh_a * 0.5, s);
                }
            };
            draw_btn(self.btn_reset, loc.wp_btn_reset, false, self.hover == WpHit::BtnReset);
            draw_btn(self.btn_center, loc.wp_btn_center, false, self.hover == WpHit::BtnCenter);
            draw_btn(self.btn_cancel, loc.btn_cancel, false, self.hover == WpHit::BtnCancel);
            draw_btn(self.btn_apply, loc.btn_apply, false, self.hover == WpHit::BtnApply);
            draw_btn(self.btn_confirm, loc.wp_btn_set, true, self.hover == WpHit::BtnConfirm);

            if let Some((ref msg, is_ok)) = self.status_msg {
                let st_col = if is_ok {
                    D2D1_COLOR_F { r: 0.13, g: 0.77, b: 0.37, a: 0.98 }
                } else {
                    D2D1_COLOR_F { r: 0.94, g: 0.27, b: 0.27, a: 0.98 }
                };
                if let Ok(st_br) = rt.CreateSolidColorBrush(&st_col, None) {
                    let st_r = D2D_RECT_F {
                        left: self.btn_center.right + 12.0 * s,
                        top: self.btn_center.top,
                        right: (self.btn_cancel.left - 10.0 * s).max(self.btn_center.right + 40.0 * s),
                        bottom: self.btn_center.bottom,
                    };
                    draw_glass_text(rt, msg, &fonts.ui_12_bold, &st_r, &st_br, sh_a * 0.5, s);
                }
            }
        }
    }
}

fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

#[cfg(test)]
mod tests {
    use super::*;
    use zero_core::{DecodedFrame, ExifSummary};

    #[test]
    fn crop_box_cover_pan_resize_and_zoom_strictly_preserve_aspect_and_bounds() {
        let cases = [
            (4000u32, 3000u32, 16.0 / 9.0),
            (1080, 1920, 16.0 / 9.0),
            (3840, 1080, 16.0 / 9.0),
            (2560, 1440, 9.0 / 16.0),
            (1000, 1000, 21.0 / 9.0),
        ];
        for (iw, ih, ar) in cases {
            let b = CropBox::centered_cover(iw, ih, ar);
            assert!(b.x >= -1e-6 && b.y >= -1e-6);
            assert!(b.x + b.w <= iw as f64 + 1e-6 && b.y + b.h <= ih as f64 + 1e-6);
            assert!(((b.w / b.h) / ar - 1.0).abs() < 1e-5, "cover aspect mismatch for {iw}x{ih}");

            // Zoom smaller -> pan to all 4 extremes -> test all 8 resize handles
            let shrunk = b.zoom_around(0.55, iw as f64 * 0.5, ih as f64 * 0.5, iw, ih, ar);
            assert!(((shrunk.w / shrunk.h) / ar - 1.0).abs() < 1e-5);
            let panned = shrunk.pan(99999.0, -99999.0, iw, ih);
            assert!((panned.x + panned.w - iw as f64).abs() < 1e-5);
            assert!(panned.y.abs() < 1e-5);

            for handle in [
                CropHandle::TopLeft,
                CropHandle::TopRight,
                CropHandle::BottomLeft,
                CropHandle::BottomRight,
                CropHandle::Left,
                CropHandle::Right,
                CropHandle::Top,
                CropHandle::Bottom,
            ] {
                for (dx, dy) in [(-120.0, -80.0), (140.0, 95.0), (-2000.0, 2000.0)] {
                    let r = CropBox::resize_from_handle(handle, shrunk, dx, dy, iw, ih, ar);
                    assert!(
                        r.x >= -1e-5 && r.y >= -1e-5 && r.x + r.w <= iw as f64 + 1e-5 && r.y + r.h <= ih as f64 + 1e-5,
                        "out of bounds for {handle:?} ({dx},{dy}): {r:?}"
                    );
                    assert!(
                        ((r.w / r.h) / ar - 1.0).abs() < 1e-4,
                        "aspect drifted for {handle:?} ({dx},{dy}): {r:?} vs ar={ar}"
                    );
                }
            }
        }
    }

    #[test]
    fn format_aspect_label_recognizes_common_monitor_ratios() {
        assert_eq!(format_aspect_label(2560, 1440), "16:9");
        assert_eq!(format_aspect_label(3840, 2160), "16:9");
        assert_eq!(format_aspect_label(2560, 1600), "16:10");
        assert_eq!(format_aspect_label(3440, 1440), "21:9");
        assert_eq!(format_aspect_label(1600, 1200), "4:3");
        assert_eq!(format_aspect_label(1080, 1920), "9:16");
    }

    #[test]
    fn render_cropped_wallpaper_png_produces_exact_resolution_and_composites_alpha() {
        let mut rgba = vec![0u8; 400 * 300 * 4];
        for y in 0..300u32 {
            for x in 0..400u32 {
                let i = ((y * 400 + x) * 4) as usize;
                rgba[i] = 200;
                rgba[i + 1] = 100;
                rgba[i + 2] = 50;
                rgba[i + 3] = if x < 200 { 255 } else { 0 };
            }
        }
        let img = DecodedImage {
            width: 400,
            height: 300,
            format_name: "PNG".into(),
            color_info: "RGBA8".into(),
            source_bytes: rgba.len(),
            decode_ms: 0.1,
            frames: vec![DecodedFrame {
                width: 400,
                height: 300,
                rgba,
                delay_ms: 0,
            }],
            exif: ExifSummary::default(),
            vector_svg_data: None,
        };
        let crop = CropBox::centered_cover(400, 300, 16.0 / 9.0);
        let out_path = std::env::temp_dir().join("zero_wp_unit_test_out.png");
        let _ = std::fs::remove_file(&out_path);
        render_cropped_wallpaper_png(&img, 0, 0, false, false, [16, 16, 18], crop, 320, 180, &out_path)
            .expect("render png");
        let loaded = image::open(&out_path).expect("reopen png").to_rgb8();
        assert_eq!(loaded.dimensions(), (320, 180));
        // Left half opaque red-ish, right half composited onto dark backdrop [16,16,18]
        assert!(loaded.get_pixel(40, 90)[0] > 180);
        assert!(loaded.get_pixel(280, 90)[0] < 30);
        let _ = std::fs::remove_file(&out_path);
    }
}
