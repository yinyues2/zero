use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::imageops::FilterType;
use image::{ImageBuffer, ImageFormat, Rgb, RgbaImage};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1RenderTarget, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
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

use crate::glass::draw_glass_text;
use crate::renderer::transform_rgba;
use crate::typography::create_text_format_for_lang;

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
            let (tr, nw, nh) =
                transform_rgba(&frame.rgba, frame.width, frame.height, rot, flip_h, flip_v);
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
                if name.starts_with("zero_wp_") && (name.ends_with(".png") || name.ends_with(".tmp"))
                {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
}

fn set_desktop_wallpaper_windows(png_path: &Path, use_fill: bool) -> Result<(), String> {
    let abs_path = std::fs::canonicalize(png_path).unwrap_or_else(|_| png_path.to_path_buf());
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
            dw.SetWallpaper(PCWSTR::null(), PCWSTR(path_wide.as_ptr()))
                .map_err(|e| format!("IDesktopWallpaper::SetWallpaper: {e}"))?;
            Ok(())
        })();
        if com_inited {
            CoUninitialize();
        }
        if com_ok.is_ok() {
            return Ok(());
        }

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
            let style_val: Vec<u16> =
                (if use_fill { "10\0" } else { "6\0" }).encode_utf16().collect();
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
    set_desktop_wallpaper_windows(&dest, use_fill)?;
    prune_old_wallpapers(&dir, &dest);
    Ok(dest)
}

fn query_active_monitor_size(hwnd: HWND) -> (u32, u32) {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let w = (mi.rcMonitor.right - mi.rcMonitor.left).max(64) as u32;
            let h = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(64) as u32;
            return (w, h);
        }
    }
    (1920, 1080)
}

#[derive(Debug, Clone)]
pub struct WallpaperApplyRequest {
    pub crop: CropBox,
    pub target_w: u32,
    pub target_h: u32,
}

pub enum WallpaperOutcome {
    Stay,
    ApplyAndClose(WallpaperApplyRequest),
    CloseCancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WpHit {
    Aspect(AspectPreset),
    ApplyBtn,
    CloseBtn,
}

#[derive(Clone)]
struct HitZone {
    rect: D2D_RECT_F,
    id: WpHit,
}

struct WpFonts {
    dpi_key: u32,
    lang: UiLang,
    fmt_pill: IDWriteTextFormat,
    fmt_pill_bold: IDWriteTextFormat,
}

impl WpFonts {
    fn dpi_key_for(s: f32) -> u32 {
        (s.clamp(1.0, 2.5) * 100.0).round() as u32
    }

    fn create(dw: &IDWriteFactory, s: f32, lang: UiLang) -> Option<Self> {
        let mk = |sz: f32, weight| unsafe {
            create_text_format_for_lang(
                dw,
                lang,
                sz * s,
                weight,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            )
        };
        Some(Self {
            dpi_key: Self::dpi_key_for(s),
            lang,
            fmt_pill: mk(12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            fmt_pill_bold: mk(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
        })
    }
}

struct PillItem {
    rect: D2D_RECT_F,
    label: String,
    id: WpHit,
    selected: bool,
    primary: bool,
    is_close: bool,
}

struct MinimalLayout {
    bar_rect: D2D_RECT_F,
    divider_x: f32,
    pills: Vec<PillItem>,
    hits: Vec<HitZone>,
}

struct CropDrag {
    handle: CropHandle,
    start_x: f32,
    start_y: f32,
    start_crop: CropBox,
}

/// Ultra-minimal in-place wallpaper crop overlay rendered DIRECTLY over the live GPU photo:
/// - Zero dialog background, zero header, zero extra menus
/// - Only: interactive aspect-locked crop box + ONE sleek floating translucent pill bar
///   (`[ Screen | 16:9 | 16:10 | 21:9 | 4:3 | 9:16  |  Set Wallpaper  × ]`)
pub struct EmbeddedWallpaperCrop {
    lang: UiLang,
    img_w: u32,
    img_h: u32,
    screen_w: u32,
    screen_h: u32,
    aspect_preset: AspectPreset,
    crop: CropBox,

    // Exact live image rect in client coordinates `[left, top, right, bottom]`
    img_rect: D2D_RECT_F,
    viewport_w: f32,
    viewport_h: f32,
    dpi_scale: f32,
    is_stage_mode: bool,

    hover: Option<WpHit>,
    hover_handle: Option<CropHandle>,
    drag: Option<CropDrag>,
    layout: MinimalLayout,
    fonts: Option<WpFonts>,
}

impl EmbeddedWallpaperCrop {
    pub fn new(
        hwnd: HWND,
        lang: UiLang,
        img_w: u32,
        img_h: u32,
        img_rect: [f32; 4],
        dpi_scale: f32,
        viewport_w: f32,
        viewport_h: f32,
        is_stage_mode: bool,
    ) -> Self {
        let (screen_w, screen_h) = query_active_monitor_size(hwnd);
        let preset = AspectPreset::Screen;
        let ar = preset.ratio(screen_w, screen_h);
        let crop = CropBox::centered_cover(img_w, img_h, ar);

        let mut s = Self {
            lang,
            img_w: img_w.max(1),
            img_h: img_h.max(1),
            screen_w,
            screen_h,
            aspect_preset: preset,
            crop,
            img_rect: D2D_RECT_F {
                left: img_rect[0],
                top: img_rect[1],
                right: img_rect[2],
                bottom: img_rect[3],
            },
            viewport_w: viewport_w.max(1.0),
            viewport_h: viewport_h.max(1.0),
            dpi_scale: dpi_scale.clamp(1.0, 2.5),
            is_stage_mode,
            hover: None,
            hover_handle: None,
            drag: None,
            layout: MinimalLayout {
                bar_rect: D2D_RECT_F::default(),
                divider_x: 0.0,
                pills: Vec::new(),
                hits: Vec::new(),
            },
            fonts: None,
        };
        s.rebuild_layout();
        s
    }

    pub fn update_bounds(
        &mut self,
        img_rect: [f32; 4],
        viewport_w: f32,
        viewport_h: f32,
        dpi_scale: f32,
        is_stage_mode: bool,
    ) {
        self.img_rect = D2D_RECT_F {
            left: img_rect[0],
            top: img_rect[1],
            right: img_rect[2],
            bottom: img_rect[3],
        };
        self.viewport_w = viewport_w.max(1.0);
        self.viewport_h = viewport_h.max(1.0);
        self.dpi_scale = dpi_scale.clamp(1.0, 2.5);
        self.is_stage_mode = is_stage_mode;
        self.rebuild_layout();
    }

    pub fn toolbar_rect(&self) -> D2D_RECT_F {
        self.layout.bar_rect
    }

    pub fn is_capturing_pointer(&self) -> bool {
        self.drag.is_some()
    }

    fn current_aspect(&self) -> f64 {
        self.aspect_preset.ratio(self.screen_w, self.screen_h)
    }

    fn make_apply_request(&self) -> WallpaperApplyRequest {
        WallpaperApplyRequest {
            crop: self.crop,
            target_w: self.screen_w,
            target_h: self.screen_h,
        }
    }

    fn set_aspect_preset(&mut self, preset: AspectPreset) {
        self.aspect_preset = preset;
        let ar = self.current_aspect();
        let old_cx = self.crop.x + self.crop.w * 0.5;
        let old_cy = self.crop.y + self.crop.h * 0.5;
        let max_b = CropBox::centered_cover(self.img_w, self.img_h, ar);
        let target_area = (self.crop.w * self.crop.h).max(64.0 * 64.0);
        let mut nw = (target_area * ar).sqrt();
        let mut nh = nw / ar;
        if nw > max_b.w {
            nw = max_b.w;
            nh = nw / ar;
        }
        if nh > max_b.h {
            nh = max_b.h;
            nw = nh * ar;
        }
        let (min_w, min_h) = CropBox::min_dims(self.img_w, self.img_h, ar);
        nw = nw.clamp(min_w.min(max_b.w), max_b.w);
        nh = nh.clamp(min_h.min(max_b.h), max_b.h);
        self.crop = CropBox {
            x: old_cx - nw * 0.5,
            y: old_cy - nh * 0.5,
            w: nw,
            h: nh,
        }
        .clamped_position(self.img_w, self.img_h);
        self.rebuild_layout();
    }

    fn crop_screen_rect(&self) -> D2D_RECT_F {
        let ir = self.img_rect;
        let dw = (ir.right - ir.left).max(1.0);
        let dh = (ir.bottom - ir.top).max(1.0);
        let sx = dw / self.img_w.max(1) as f32;
        let sy = dh / self.img_h.max(1) as f32;
        D2D_RECT_F {
            left: ir.left + self.crop.x as f32 * sx,
            top: ir.top + self.crop.y as f32 * sy,
            right: ir.left + (self.crop.x + self.crop.w) as f32 * sx,
            bottom: ir.top + (self.crop.y + self.crop.h) as f32 * sy,
        }
    }

    fn hit_test_crop_handle(&self, cx: f32, cy: f32) -> Option<CropHandle> {
        let cr = self.crop_screen_rect();
        let s = self.dpi_scale;
        let corner = (14.0 * s).max(12.0);
        let edge = (8.0 * s).max(7.0);

        let near_l = (cx - cr.left).abs() <= corner;
        let near_r = (cx - cr.right).abs() <= corner;
        let near_t = (cy - cr.top).abs() <= corner;
        let near_b = (cy - cr.bottom).abs() <= corner;

        if near_l && near_t {
            return Some(CropHandle::TopLeft);
        }
        if near_r && near_t {
            return Some(CropHandle::TopRight);
        }
        if near_l && near_b {
            return Some(CropHandle::BottomLeft);
        }
        if near_r && near_b {
            return Some(CropHandle::BottomRight);
        }

        let in_x = cx >= cr.left - edge && cx <= cr.right + edge;
        let in_y = cy >= cr.top - edge && cy <= cr.bottom + edge;
        if in_y && (cx - cr.left).abs() <= edge {
            return Some(CropHandle::Left);
        }
        if in_y && (cx - cr.right).abs() <= edge {
            return Some(CropHandle::Right);
        }
        if in_x && (cy - cr.top).abs() <= edge {
            return Some(CropHandle::Top);
        }
        if in_x && (cy - cr.bottom).abs() <= edge {
            return Some(CropHandle::Bottom);
        }
        if cx >= cr.left && cx <= cr.right && cy >= cr.top && cy <= cr.bottom {
            return Some(CropHandle::Move);
        }
        None
    }

    pub fn desired_cursor(&self, cx: f32, cy: f32) -> PCWSTR {
        if hit_find(&self.layout.hits, cx, cy).is_some() {
            return IDC_ARROW;
        }
        let h = self
            .drag
            .as_ref()
            .map(|d| d.handle)
            .or_else(|| self.hit_test_crop_handle(cx, cy));
        match h {
            Some(CropHandle::TopLeft | CropHandle::BottomRight) => IDC_SIZENWSE,
            Some(CropHandle::TopRight | CropHandle::BottomLeft) => IDC_SIZENESW,
            Some(CropHandle::Left | CropHandle::Right) => IDC_SIZEWE,
            Some(CropHandle::Top | CropHandle::Bottom) => IDC_SIZENS,
            Some(CropHandle::Move) => IDC_SIZEALL,
            None => IDC_ARROW,
        }
    }

    fn rebuild_layout(&mut self) {
        let s = self.dpi_scale;
        let loc = strings(self.lang);
        let ir = self.img_rect;

        // Estimate crisp pill widths per locale so every button breathes comfortably
        let screen_lbl = AspectPreset::Screen.label(self.lang);
        let apply_lbl = loc.wp_btn_set;
        let screen_w = est_text_w(screen_lbl, s).max(58.0 * s) + 18.0 * s;
        let fixed_w = 46.0 * s;
        let apply_w = est_text_w(apply_lbl, s).max(70.0 * s) + 24.0 * s;
        let close_w = 28.0 * s;

        let gap = 4.0 * s;
        let pad_x = 8.0 * s;
        let div_gap = 10.0 * s;
        let bar_h = 38.0 * s;
        let pill_h = 26.0 * s;

        let max_bar_w = (self.viewport_w - 16.0 * s).max(220.0 * s);

        // Decide which presets fit comfortably if viewport is extremely narrow
        let full_w = pad_x * 2.0
            + screen_w
            + fixed_w * 5.0
            + gap * 5.0
            + div_gap * 2.0
            + apply_w
            + gap
            + close_w;

        let scale_fit = if full_w > max_bar_w {
            (max_bar_w / full_w).clamp(0.72, 1.0)
        } else {
            1.0
        };
        let eff_screen_w = (screen_w * scale_fit).round();
        let eff_fixed_w = (fixed_w * scale_fit).round();
        let eff_apply_w = (apply_w * scale_fit).round();
        let eff_close_w = (close_w * scale_fit).round();
        let eff_gap = (gap * scale_fit).max(2.0);
        let eff_pad = (pad_x * scale_fit).max(5.0);
        let eff_div_gap = (div_gap * scale_fit).max(6.0);

        let bar_w = eff_pad * 2.0
            + eff_screen_w
            + eff_fixed_w * 5.0
            + eff_gap * 5.0
            + eff_div_gap * 2.0
            + eff_apply_w
            + eff_gap
            + eff_close_w;

        let img_cx = (ir.left + ir.right) * 0.5;
        let bar_l = (img_cx - bar_w * 0.5)
            .clamp(8.0 * s, (self.viewport_w - bar_w - 8.0 * s).max(8.0 * s))
            .round();

        // In Stage Mode: float 10px cleanly BELOW the photo (0% crop occlusion, 0% card background!)
        // When near monitor bottom or Fullscreen: float 14px cleanly ABOVE the photo's bottom edge.
        let below_y = (ir.bottom + 10.0 * s).round();
        let bar_t = if self.is_stage_mode && below_y + bar_h + 6.0 * s <= self.viewport_h {
            below_y
        } else {
            (ir.bottom - 14.0 * s - bar_h)
                .clamp(8.0 * s, (self.viewport_h - bar_h - 8.0 * s).max(8.0 * s))
                .round()
        };

        let bar_rect = D2D_RECT_F {
            left: bar_l,
            top: bar_t,
            right: bar_l + bar_w,
            bottom: bar_t + bar_h,
        };
        let py = (bar_t + (bar_h - pill_h) * 0.5).round();

        let mut pills = Vec::with_capacity(8);
        let mut hits = Vec::with_capacity(8);
        let mut x = bar_l + eff_pad;

        for (idx, preset) in AspectPreset::ALL.iter().copied().enumerate() {
            let pw = if idx == 0 { eff_screen_w } else { eff_fixed_w };
            let r = D2D_RECT_F {
                left: x,
                top: py,
                right: x + pw,
                bottom: py + pill_h,
            };
            let id = WpHit::Aspect(preset);
            pills.push(PillItem {
                rect: r,
                label: preset.label(self.lang).to_string(),
                id,
                selected: self.aspect_preset == preset,
                primary: false,
                is_close: false,
            });
            hits.push(HitZone { rect: r, id });
            x += pw + eff_gap;
        }
        x -= eff_gap;
        let divider_x = (x + eff_div_gap).round();
        x = divider_x + eff_div_gap;

        let apply_r = D2D_RECT_F {
            left: x,
            top: py,
            right: x + eff_apply_w,
            bottom: py + pill_h,
        };
        pills.push(PillItem {
            rect: apply_r,
            label: apply_lbl.to_string(),
            id: WpHit::ApplyBtn,
            selected: false,
            primary: true,
            is_close: false,
        });
        hits.push(HitZone {
            rect: apply_r,
            id: WpHit::ApplyBtn,
        });
        x += eff_apply_w + eff_gap;

        let close_r = D2D_RECT_F {
            left: x,
            top: py,
            right: x + eff_close_w,
            bottom: py + pill_h,
        };
        pills.push(PillItem {
            rect: close_r,
            label: String::new(),
            id: WpHit::CloseBtn,
            selected: false,
            primary: false,
            is_close: true,
        });
        hits.push(HitZone {
            rect: close_r,
            id: WpHit::CloseBtn,
        });

        self.layout = MinimalLayout {
            bar_rect,
            divider_x,
            pills,
            hits,
        };
    }

    pub fn on_mouse_move(&mut self, cx: f32, cy: f32) -> bool {
        if let Some(ref d) = self.drag {
            let ir = self.img_rect;
            let dw = (ir.right - ir.left).max(1.0) as f64;
            let dh = (ir.bottom - ir.top).max(1.0) as f64;
            let dx_img = (cx - d.start_x) as f64 * (self.img_w as f64 / dw);
            let dy_img = (cy - d.start_y) as f64 * (self.img_h as f64 / dh);
            let ar = self.current_aspect();
            self.crop = CropBox::resize_from_handle(
                d.handle,
                d.start_crop,
                dx_img,
                dy_img,
                self.img_w,
                self.img_h,
                ar,
            );
            return true;
        }
        let nh = hit_find(&self.layout.hits, cx, cy);
        let nhandle = if nh.is_none() {
            self.hit_test_crop_handle(cx, cy)
        } else {
            None
        };
        if nh != self.hover || nhandle != self.hover_handle {
            self.hover = nh;
            self.hover_handle = nhandle;
            return true;
        }
        false
    }

    pub fn on_lbutton_down(&mut self, cx: f32, cy: f32) -> WallpaperOutcome {
        if let Some(hit) = hit_find(&self.layout.hits, cx, cy) {
            return match hit {
                WpHit::Aspect(preset) => {
                    self.set_aspect_preset(preset);
                    WallpaperOutcome::Stay
                }
                WpHit::ApplyBtn => WallpaperOutcome::ApplyAndClose(self.make_apply_request()),
                WpHit::CloseBtn => WallpaperOutcome::CloseCancelled,
            };
        }

        // Clicking directly inside floating capsule background swallows the click cleanly
        if pt_in(self.layout.bar_rect, cx, cy) {
            return WallpaperOutcome::Stay;
        }

        if let Some(handle) = self.hit_test_crop_handle(cx, cy) {
            self.drag = Some(CropDrag {
                handle,
                start_x: cx,
                start_y: cy,
                start_crop: self.crop,
            });
            return WallpaperOutcome::Stay;
        }

        // Click on dimmed photo outside crop box -> smoothly re-center crop box there & start dragging
        if pt_in(self.img_rect, cx, cy) {
            let ir = self.img_rect;
            let u = ((cx - ir.left) / (ir.right - ir.left).max(1.0)).clamp(0.0, 1.0) as f64;
            let v = ((cy - ir.top) / (ir.bottom - ir.top).max(1.0)).clamp(0.0, 1.0) as f64;
            let ax = u * self.img_w as f64;
            let ay = v * self.img_h as f64;
            self.crop = CropBox {
                x: ax - self.crop.w * 0.5,
                y: ay - self.crop.h * 0.5,
                w: self.crop.w,
                h: self.crop.h,
            }
            .clamped_position(self.img_w, self.img_h);
            self.drag = Some(CropDrag {
                handle: CropHandle::Move,
                start_x: cx,
                start_y: cy,
                start_crop: self.crop,
            });
            return WallpaperOutcome::Stay;
        }

        WallpaperOutcome::Stay
    }

    pub fn on_lbutton_up(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub fn on_lbutton_dblclk(&mut self, cx: f32, cy: f32) -> bool {
        if pt_in(self.img_rect, cx, cy) && !pt_in(self.layout.bar_rect, cx, cy) {
            self.crop = CropBox::centered_cover(self.img_w, self.img_h, self.current_aspect());
            return true;
        }
        false
    }

    pub fn on_mouse_wheel(&mut self, cx: f32, cy: f32, delta: i16) -> bool {
        if !pt_in(self.img_rect, cx, cy) || pt_in(self.layout.bar_rect, cx, cy) {
            return false;
        }
        let ir = self.img_rect;
        let u = ((cx - ir.left) / (ir.right - ir.left).max(1.0)).clamp(0.0, 1.0) as f64;
        let v = ((cy - ir.top) / (ir.bottom - ir.top).max(1.0)).clamp(0.0, 1.0) as f64;
        let ax = u * self.img_w as f64;
        let ay = v * self.img_h as f64;
        let steps = delta as f64 / 120.0;
        let factor = 0.90_f64.powf(steps);
        let ar = self.current_aspect();
        self.crop = self.crop.zoom_around(factor, ax, ay, self.img_w, self.img_h, ar);
        true
    }

    pub fn on_key_down(&mut self, vk: u16) -> WallpaperOutcome {
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        let step_px = if shift {
            (self.img_w.max(self.img_h) as f64 * 0.04).max(20.0)
        } else {
            (self.img_w.max(self.img_h) as f64 * 0.008).max(4.0)
        };
        match vk {
            x if x == VK_ESCAPE.0 => WallpaperOutcome::CloseCancelled,
            x if x == VK_RETURN.0 => WallpaperOutcome::ApplyAndClose(self.make_apply_request()),
            x if x == VK_LEFT.0 => {
                self.crop = self.crop.pan(-step_px, 0.0, self.img_w, self.img_h);
                WallpaperOutcome::Stay
            }
            x if x == VK_RIGHT.0 => {
                self.crop = self.crop.pan(step_px, 0.0, self.img_w, self.img_h);
                WallpaperOutcome::Stay
            }
            x if x == VK_UP.0 => {
                self.crop = self.crop.pan(0.0, -step_px, self.img_w, self.img_h);
                WallpaperOutcome::Stay
            }
            x if x == VK_DOWN.0 => {
                self.crop = self.crop.pan(0.0, step_px, self.img_w, self.img_h);
                WallpaperOutcome::Stay
            }
            x if x == VK_OEM_PLUS.0 || x == VK_ADD.0 => {
                let cx = self.crop.x + self.crop.w * 0.5;
                let cy = self.crop.y + self.crop.h * 0.5;
                let ar = self.current_aspect();
                self.crop = self.crop.zoom_around(0.90, cx, cy, self.img_w, self.img_h, ar);
                WallpaperOutcome::Stay
            }
            x if x == VK_OEM_MINUS.0 || x == VK_SUBTRACT.0 => {
                let cx = self.crop.x + self.crop.w * 0.5;
                let cy = self.crop.y + self.crop.h * 0.5;
                let ar = self.current_aspect();
                self.crop = self.crop.zoom_around(1.11, cx, cy, self.img_w, self.img_h, ar);
                WallpaperOutcome::Stay
            }
            0x30 | 0x52 => {
                self.crop = CropBox::centered_cover(self.img_w, self.img_h, self.current_aspect());
                WallpaperOutcome::Stay
            }
            _ => WallpaperOutcome::Stay,
        }
    }

    pub fn draw_d2d(
        &mut self,
        rt: &ID2D1RenderTarget,
        dw: &IDWriteFactory,
        accent_rgb: [f32; 3],
        accent_fg_dark: bool,
    ) {
        let s = self.dpi_scale;
        let need_key = WpFonts::dpi_key_for(s);
        let refresh = self
            .fonts
            .as_ref()
            .map(|f| f.dpi_key != need_key || f.lang != self.lang)
            .unwrap_or(true);
        if refresh {
            self.fonts = WpFonts::create(dw, s, self.lang);
        }
        let Some(ref fonts) = self.fonts else {
            return;
        };

        let ir = self.img_rect;
        let cr_raw = self.crop_screen_rect();
        // Inset stroke/handles slightly inside `ir` so 3px L-corners are never half-clipped at photo edges
        let inset = (1.5 * s).max(1.5);
        let cr = D2D_RECT_F {
            left: cr_raw.left.max(ir.left + inset),
            top: cr_raw.top.max(ir.top + inset),
            right: cr_raw.right.min(ir.right - inset),
            bottom: cr_raw.bottom.min(ir.bottom - inset),
        };
        let active_handle = self.drag.as_ref().map(|d| d.handle).or(self.hover_handle);

        unsafe {
            // 1. Darken ONLY the unselected region of the photo itself (zero dialog background!)
            if let Ok(scrim) = rt.CreateSolidColorBrush(&cf([0.0, 0.0, 0.0], 0.56), None) {
                let cl = cr_raw.left.clamp(ir.left, ir.right);
                let ct = cr_raw.top.clamp(ir.top, ir.bottom);
                let cr_r = cr_raw.right.clamp(ir.left, ir.right);
                let cr_b = cr_raw.bottom.clamp(ir.top, ir.bottom);
                let masks = [
                    D2D_RECT_F { left: ir.left, top: ir.top, right: ir.right, bottom: ct },
                    D2D_RECT_F { left: ir.left, top: cr_b, right: ir.right, bottom: ir.bottom },
                    D2D_RECT_F { left: ir.left, top: ct, right: cl, bottom: cr_b },
                    D2D_RECT_F { left: cr_r, top: ct, right: ir.right, bottom: cr_b },
                ];
                for m in &masks {
                    if m.right > m.left && m.bottom > m.top {
                        rt.FillRectangle(m, &scrim);
                    }
                }
            }

            // 2. Subtle rule-of-thirds grid inside the crop box
            let grid_a = if self.drag.is_some() { 0.36 } else { 0.16 };
            if let Ok(grid_br) = rt.CreateSolidColorBrush(&cf([1.0, 1.0, 1.0], grid_a), None) {
                let cw = cr.right - cr.left;
                let ch = cr.bottom - cr.top;
                for k in 1..=2 {
                    let frac = k as f32 / 3.0;
                    let gx = cr.left + cw * frac;
                    let gy = cr.top + ch * frac;
                    rt.DrawLine(
                        D2D_POINT_2F { x: gx, y: cr.top },
                        D2D_POINT_2F { x: gx, y: cr.bottom },
                        &grid_br,
                        1.0,
                        None,
                    );
                    rt.DrawLine(
                        D2D_POINT_2F { x: cr.left, y: gy },
                        D2D_POINT_2F { x: cr.right, y: gy },
                        &grid_br,
                        1.0,
                        None,
                    );
                }
            }

            // 3. Crisp crop frame border (subtle dark outer halo + bright white line)
            if let Ok(halo) = rt.CreateSolidColorBrush(&cf([0.0, 0.0, 0.0], 0.34), None) {
                rt.DrawRectangle(
                    &D2D_RECT_F {
                        left: cr.left - 1.0,
                        top: cr.top - 1.0,
                        right: cr.right + 1.0,
                        bottom: cr.bottom + 1.0,
                    },
                    &halo,
                    1.0,
                    None,
                );
            }
            if let Ok(frame_br) = rt.CreateSolidColorBrush(&cf([1.0, 1.0, 1.0], 0.96), None) {
                rt.DrawRectangle(&cr, &frame_br, (1.5 * s).max(1.25), None);
            }

            // 4. L-shaped corner handles & sleek mid-edge handles
            let Ok(h_white) = rt.CreateSolidColorBrush(&cf([1.0, 1.0, 1.0], 1.0), None) else {
                return;
            };
            let Ok(h_accent) = rt.CreateSolidColorBrush(&cf(accent_rgb, 1.0), None) else {
                return;
            };
            let arm = (16.0 * s).min((cr.right - cr.left) * 0.25).min((cr.bottom - cr.top) * 0.25).max(8.0);
            let thick = (3.0 * s).max(2.5);
            let corners = [
                (CropHandle::TopLeft, cr.left, cr.top, 1.0f32, 1.0f32),
                (CropHandle::TopRight, cr.right, cr.top, -1.0, 1.0),
                (CropHandle::BottomLeft, cr.left, cr.bottom, 1.0, -1.0),
                (CropHandle::BottomRight, cr.right, cr.bottom, -1.0, -1.0),
            ];
            for (hid, x, y, sx_dir, sy_dir) in corners {
                let br = if active_handle == Some(hid) { &h_accent } else { &h_white };
                rt.DrawLine(
                    D2D_POINT_2F { x, y },
                    D2D_POINT_2F { x: x + sx_dir * arm, y },
                    br,
                    thick,
                    None,
                );
                rt.DrawLine(
                    D2D_POINT_2F { x, y },
                    D2D_POINT_2F { x, y: y + sy_dir * arm },
                    br,
                    thick,
                    None,
                );
            }
            let mid_x = (cr.left + cr.right) * 0.5;
            let mid_y = (cr.top + cr.bottom) * 0.5;
            let edge_half = (9.0 * s).min((cr.right - cr.left) * 0.14).max(4.0);
            let edge_half_v = (9.0 * s).min((cr.bottom - cr.top) * 0.14).max(4.0);
            let edges = [
                (CropHandle::Top, mid_x - edge_half, cr.top, mid_x + edge_half, cr.top),
                (CropHandle::Bottom, mid_x - edge_half, cr.bottom, mid_x + edge_half, cr.bottom),
                (CropHandle::Left, cr.left, mid_y - edge_half_v, cr.left, mid_y + edge_half_v),
                (CropHandle::Right, cr.right, mid_y - edge_half_v, cr.right, mid_y + edge_half_v),
            ];
            for (hid, x1, y1, x2, y2) in edges {
                let br = if active_handle == Some(hid) { &h_accent } else { &h_white };
                rt.DrawLine(
                    D2D_POINT_2F { x: x1, y: y1 },
                    D2D_POINT_2F { x: x2, y: y2 },
                    br,
                    thick,
                    None,
                );
            }

            // 5. ONE ultra-minimal floating translucent dark capsule bar (NO panel/menu background!)
            let bar = self.layout.bar_rect;
            let bar_rad = (bar.bottom - bar.top) * 0.5;
            let bar_rr = D2D1_ROUNDED_RECT {
                rect: bar,
                radiusX: bar_rad,
                radiusY: bar_rad,
            };
            if let Ok(bg) = rt.CreateSolidColorBrush(&rgba(18, 20, 26, 0.88), None) {
                rt.FillRoundedRectangle(&bar_rr, &bg);
            }
            if let Ok(bdr) = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.16), None) {
                rt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bar.left + 0.5,
                            top: bar.top + 0.5,
                            right: bar.right - 0.5,
                            bottom: bar.bottom - 0.5,
                        },
                        radiusX: bar_rad,
                        radiusY: bar_rad,
                    },
                    &bdr,
                    1.0,
                    None,
                );
            }

            // Subtle vertical divider between ratio pills and Set Wallpaper button
            if let Ok(div_br) = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.16), None) {
                let dx = self.layout.divider_x;
                rt.DrawLine(
                    D2D_POINT_2F { x: dx, y: bar.top + 9.0 * s },
                    D2D_POINT_2F { x: dx, y: bar.bottom - 9.0 * s },
                    &div_br,
                    1.0,
                    None,
                );
            }

            let Ok(txt_bright) = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.96), None) else {
                return;
            };
            let Ok(txt_soft) = rt.CreateSolidColorBrush(&rgba(235, 240, 248, 0.78), None) else {
                return;
            };
            let Ok(txt_primary_fg) = rt.CreateSolidColorBrush(
                &if accent_fg_dark {
                    rgba(15, 23, 42, 0.98)
                } else {
                    rgba(255, 255, 255, 0.99)
                },
                None,
            ) else {
                return;
            };
            let Ok(sel_bg) = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.22), None) else {
                return;
            };
            let Ok(hov_bg) = rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.11), None) else {
                return;
            };
            let Ok(pri_bg) = rt.CreateSolidColorBrush(&cf(accent_rgb, 0.96), None) else {
                return;
            };
            let Ok(pri_hov_bg) = rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: (accent_rgb[0] * 1.08).min(1.0),
                    g: (accent_rgb[1] * 1.08).min(1.0),
                    b: (accent_rgb[2] * 1.08).min(1.0),
                    a: 1.0,
                },
                None,
            ) else {
                return;
            };

            for pill in &self.layout.pills {
                let hovered = self.hover == Some(pill.id);
                let pr = (pill.rect.bottom - pill.rect.top) * 0.5;
                let rr = D2D1_ROUNDED_RECT {
                    rect: pill.rect,
                    radiusX: pr,
                    radiusY: pr,
                };
                if pill.primary {
                    rt.FillRoundedRectangle(&rr, if hovered { &pri_hov_bg } else { &pri_bg });
                    draw_glass_text(
                        rt,
                        &pill.label,
                        &fonts.fmt_pill_bold,
                        &pill.rect,
                        &txt_primary_fg,
                        0.0,
                        s,
                    );
                } else if pill.is_close {
                    if hovered {
                        rt.FillRoundedRectangle(&rr, &hov_bg);
                    }
                    let cx = (pill.rect.left + pill.rect.right) * 0.5;
                    let cy = (pill.rect.top + pill.rect.bottom) * 0.5;
                    let d = 4.2 * s;
                    let stroke = if hovered { &txt_bright } else { &txt_soft };
                    rt.DrawLine(
                        D2D_POINT_2F { x: cx - d, y: cy - d },
                        D2D_POINT_2F { x: cx + d, y: cy + d },
                        stroke,
                        1.5 * s,
                        None,
                    );
                    rt.DrawLine(
                        D2D_POINT_2F { x: cx + d, y: cy - d },
                        D2D_POINT_2F { x: cx - d, y: cy + d },
                        stroke,
                        1.5 * s,
                        None,
                    );
                } else {
                    if pill.selected {
                        rt.FillRoundedRectangle(&rr, &sel_bg);
                    } else if hovered {
                        rt.FillRoundedRectangle(&rr, &hov_bg);
                    }
                    let fmt = if pill.selected { &fonts.fmt_pill_bold } else { &fonts.fmt_pill };
                    let fg = if pill.selected || hovered { &txt_bright } else { &txt_soft };
                    draw_glass_text(rt, &pill.label, fmt, &pill.rect, fg, 0.0, s);
                }
            }
        }
    }
}

fn est_text_w(text: &str, s: f32) -> f32 {
    let mut units = 0.0f32;
    for ch in text.chars() {
        if ch.is_ascii() {
            units += 6.8;
        } else {
            units += 12.2;
        }
    }
    units * s
}

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn hit_find(zones: &[HitZone], x: f32, y: f32) -> Option<WpHit> {
    for z in zones.iter().rev() {
        if pt_in(z.rect, x, y) {
            return Some(z.id);
        }
    }
    None
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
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

#[cfg(test)]
mod tests {
    use super::*;
    use zero_core::{DecodedFrame, ExifSummary};

    #[test]
    fn crop_box_cover_pan_resize_and_zoom_strictly_preserve_aspect_and_bounds() {
        let iw = 2400u32;
        let ih = 1600u32;
        let ar = 16.0 / 9.0;

        let b0 = CropBox::centered_cover(iw, ih, ar);
        assert!((b0.w - 2400.0).abs() < 1e-6);
        assert!((b0.h - 1350.0).abs() < 1e-6);
        assert!((b0.x - 0.0).abs() < 1e-6);
        assert!((b0.y - 125.0).abs() < 1e-6);

        let b1 = b0.zoom_around(0.5, 1200.0, 800.0, iw, ih, ar);
        assert!((b1.w / b1.h - ar).abs() < 1e-4);
        assert!(b1.w < b0.w && b1.x >= 0.0 && b1.x + b1.w <= iw as f64 + 1e-6);

        let b2 = b1.pan(9999.0, -9999.0, iw, ih);
        assert!((b2.x + b2.w - iw as f64).abs() < 1e-6);
        assert!(b2.y.abs() < 1e-6);

        let b3 = CropBox::resize_from_handle(
            CropHandle::TopLeft,
            b2,
            240.0,
            100.0,
            iw,
            ih,
            ar,
        );
        assert!((b3.w / b3.h - ar).abs() < 1e-4);
        assert!(b3.x >= 0.0 && b3.y >= 0.0 && b3.x + b3.w <= iw as f64 + 1e-6);
    }

    #[test]
    fn compute_output_dims_matches_screen_and_custom_ratios() {
        let c169 = CropBox { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 };
        assert_eq!(compute_wallpaper_output_dims(c169, 2560, 1440), (2560, 1440, true));

        let c219 = CropBox { x: 0.0, y: 0.0, w: 2100.0, h: 900.0 };
        let (w, h, fill) = compute_wallpaper_output_dims(c219, 2560, 1440);
        assert!(!fill && w == 2560 && h < 1440);

        let c916 = CropBox { x: 0.0, y: 0.0, w: 900.0, h: 1600.0 };
        let (w2, h2, fill2) = compute_wallpaper_output_dims(c916, 2560, 1440);
        assert!(!fill2 && h2 == 1440 && w2 < 2560);
    }

    #[test]
    fn render_cropped_wallpaper_png_produces_exact_resolution_and_composites_alpha() {
        let w = 400u32;
        let h = 300u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                if x < w / 2 {
                    rgba[idx] = 220;
                    rgba[idx + 1] = 40;
                    rgba[idx + 2] = 60;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 40;
                    rgba[idx + 1] = 200;
                    rgba[idx + 2] = 100;
                    rgba[idx + 3] = 128;
                }
            }
        }
        let img = DecodedImage {
            width: w,
            height: h,
            frames: vec![DecodedFrame {
                width: w,
                height: h,
                rgba,
                delay_ms: 0,
                has_alpha: true,
                hdr_rgba16f: None,
            }],
            format_name: "PNG".into(),
            color_info: "sRGB".into(),
            exif: ExifSummary::default(),
            source_bytes: w as usize * h as usize * 4,
            decode_ms: 0.0,
            vector_svg_data: None,
            is_preview: false,
        };
        let crop = CropBox { x: 100.0, y: 50.0, w: 200.0, h: 112.5 };
        let tmp = std::env::temp_dir().join("zero_wp_unit_test_v121.png");
        let _ = std::fs::remove_file(&tmp);
        render_cropped_wallpaper_png(&img, 0, 0, false, false, [16, 16, 20], crop, 640, 360, &tmp)
            .expect("render wallpaper png");
        let decoded = image::open(&tmp).expect("read rendered png").to_rgb8();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(decoded.dimensions(), (640, 360));
        let left_px = decoded.get_pixel(80, 180);
        let right_px = decoded.get_pixel(560, 180);
        assert!(left_px[0] > 180 && left_px[1] < 80);
        assert!(right_px[1] > 80 && right_px[1] < 150);
    }
}
