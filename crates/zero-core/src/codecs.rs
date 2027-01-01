use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageFormat, ImageReader};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatHeif, GUID_WICPixelFormat128bppRGBAFloat,
    GUID_WICPixelFormat32bppRGBA, GUID_WICPixelFormat64bppRGBAHalf, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

use crate::archive::MemoryArchive;
use crate::color_exif::{apply_icc_to_srgb_rgba, apply_orientation, extract_exif, extract_jpeg_icc, ExifSummary};
use crate::fs_unlock::{is_camera_raw_ext, is_supported_archive_ext, read_bytes_unlocked};

#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    /// Straight-alpha RGBA8 pixels (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
    /// Delay in milliseconds for animated formats (0 for static single-frame images).
    pub delay_ms: u32,
    /// Pre-computed transparency flag (computed on background decode thread so UI thread never scans millions of pixels).
    pub has_alpha: bool,
    /// Optional true linear scRGB IEEE-754 `f16` RGBA pixels (`width * height * 4` u16s) for HDR formats
    /// (OpenEXR, Radiance HDR, floating-point WIC HDR). Used automatically on Windows 11 HDR monitors!
    pub hdr_rgba16f: Option<Vec<u16>>,
}

/// Exact IEEE-754 binary32 -> binary16 (half-precision float) bit encoder for `DXGI_FORMAT_R16G16B16A16_FLOAT`.
#[inline]
pub fn f32_to_f16_bits(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let frac = bits & 0x007F_FFFF;

    if exp == 255 {
        if frac != 0 {
            return sign | 0x7E00;
        }
        return sign | 0x7C00;
    }

    let unbiased = exp - 127;
    if unbiased > 15 {
        return sign | 0x7BFF; // Clamp to max finite f16 (65504.0) to avoid Inf blooms on GPU
    }
    if unbiased < -24 {
        return sign;
    }
    if unbiased < -14 {
        let mant = frac | 0x0080_0000;
        let shift = (-14 - unbiased) + 13;
        let half_mant = (mant + (1u32 << (shift - 1))) >> shift;
        return sign | (half_mant as u16);
    }

    let half_exp = ((unbiased + 15) as u16) << 10;
    let half_frac = ((frac + 0x0000_1000) >> 13) as u16;
    if half_frac >= 0x0400 {
        let next_exp = (unbiased + 16) as u16;
        if next_exp >= 31 {
            return sign | 0x7BFF;
        }
        return sign | (next_exp << 10);
    }
    sign | half_exp | half_frac
}

fn apply_orientation_u16_rgba(
    buf: Vec<u16>,
    w: u32,
    h: u32,
    orientation: u32,
) -> (Vec<u16>, u32, u32) {
    if orientation <= 1 || orientation > 8 || w == 0 || h == 0 {
        return (buf, w, h);
    }
    let wu = w as usize;
    let hu = h as usize;
    let (nw, nh) = if (5..=8).contains(&orientation) {
        (hu, wu)
    } else {
        (wu, hu)
    };
    let mut out = vec![0u16; nw * nh * 4];
    for y in 0..hu {
        for x in 0..wu {
            let (dx, dy) = match orientation {
                2 => (wu - 1 - x, y),
                3 => (wu - 1 - x, hu - 1 - y),
                4 => (x, hu - 1 - y),
                5 => (y, x),
                6 => (hu - 1 - y, x),
                7 => (hu - 1 - y, wu - 1 - x),
                8 => (y, wu - 1 - x),
                _ => (x, y),
            };
            let si = (y * wu + x) * 4;
            let di = (dy * nw + dx) * 4;
            out[di..di + 4].copy_from_slice(&buf[si..si + 4]);
        }
    }
    (out, nw as u32, nh as u32)
}

#[derive(Debug, Clone)]
pub struct DecodedImage {
    /// True logical/original oriented width in pixels (even when `frames[0]` is a Tier 2 viewport preview).
    pub width: u32,
    /// True logical/original oriented height in pixels.
    pub height: u32,
    pub frames: Vec<DecodedFrame>,
    pub format_name: String,
    pub color_info: String,
    pub exif: ExifSummary,
    pub source_bytes: usize,
    pub decode_ms: f64,
    /// Original vector source bytes for `.svg` / `.svgz` so zoomed views re-rasterize razor-sharp on demand.
    pub vector_svg_data: Option<Arc<Vec<u8>>>,
    /// `true` when this image is a fast Tier 2 viewport-resolution preview (or first-frame static preview of an animation)
    /// pending silent background upgrade to Tier 3 100% original lossless pixels.
    pub is_preview: bool,
}

#[inline]
pub fn detect_rgba_has_alpha(rgba: &[u8]) -> bool {
    rgba.chunks_exact(4).any(|p| p[3] != 255)
}

/// Pure in-memory premultiplied BGRA8 uncropped aspect-preserving thumbnail ready for zero-copy Direct2D bitmap upload.
#[derive(Debug, Clone)]
pub struct DecodedThumb {
    pub width: u32,
    pub height: u32,
    pub bgra_premul: Vec<u8>,
}

impl DecodedImage {
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeOptions {
    pub enable_icc: bool,
    pub enable_exif_orient: bool,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            enable_icc: true,
            enable_exif_orient: true,
        }
    }
}

/// Read file with zero lock (`FILE_SHARE_READ | WRITE | DELETE`) and decode 100% original pixels.
pub fn decode_file_unlocked(path: &Path) -> Result<DecodedImage, String> {
    decode_file_unlocked_with_opts(path, DecodeOptions::default())
}

/// Read file with zero lock and explicit ICC / EXIF orientation options.
pub fn decode_file_unlocked_with_opts(path: &Path, opts: DecodeOptions) -> Result<DecodedImage, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    if let Some(ref e) = ext {
        if is_supported_archive_ext(e) {
            let arc = MemoryArchive::open_unlocked(path).map_err(|err| format!("读取压缩包失败: {err}"))?;
            if arc.is_empty() {
                return Err("压缩包内未找到支持的图片".to_string());
            }
            let (entry_name, entry_bytes) = arc
                .read_entry(0)
                .map_err(|err| format!("解压封面失败: {err}"))?;
            let entry_ext = Path::new(&entry_name)
                .extension()
                .and_then(|s| s.to_str());
            return decode_bytes_with_opts(&entry_bytes, entry_ext, None, opts);
        }
    }
    let bytes = read_bytes_unlocked(path).map_err(|e| format!("读取文件失败: {e}"))?;
    decode_bytes_with_opts(&bytes, ext.as_deref(), None, opts)
}

/// Unified high-fidelity in-memory image decoder (40+ formats, zero file handle held).
pub fn decode_bytes(
    bytes: &[u8],
    ext_hint: Option<&str>,
    svg_target_max_edge: Option<u32>,
) -> Result<DecodedImage, String> {
    decode_bytes_with_opts(bytes, ext_hint, svg_target_max_edge, DecodeOptions::default())
}

pub fn decode_bytes_with_opts(
    bytes: &[u8],
    ext_hint: Option<&str>,
    svg_target_max_edge: Option<u32>,
    opts: DecodeOptions,
) -> Result<DecodedImage, String> {
    let start = Instant::now();
    let ext = ext_hint.map(|s| s.to_ascii_lowercase());
    let ext_ref = ext.as_deref().unwrap_or("");

    // 0. ZIP / CBZ archive cover (when passed directly as in-memory archive bytes)
    if (ext_ref == "cbz" || ext_ref == "zip")
        || (bytes.len() >= 4 && &bytes[..4] == b"PK\x03\x04")
    {
        if let Ok(arc) = MemoryArchive::from_bytes(bytes.to_vec()) {
            if !arc.is_empty() {
                if let Ok((name, entry_bytes)) = arc.read_entry(0) {
                    let e = Path::new(&name).extension().and_then(|s| s.to_str());
                    return decode_bytes_with_opts(&entry_bytes, e, svg_target_max_edge, opts);
                }
            }
        }
    }

    // 1. SVG / SVGZ vector graphics
    if ext_ref == "svg" || ext_ref == "svgz" || looks_like_svg(bytes) {
        if let Ok(mut img) = decode_svg(bytes, svg_target_max_edge) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 2. JPEG XL (.jxl)
    if ext_ref == "jxl" || looks_like_jxl(bytes) {
        if let Ok(mut img) = decode_jxl(bytes, opts) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 3. Photoshop PSD / PSB merged composite layer
    if ext_ref == "psd" || ext_ref == "psb" || (bytes.len() >= 4 && &bytes[..4] == b"8BPS") {
        if let Ok(mut img) = decode_psd(bytes) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 4. Animated GIF
    if ext_ref == "gif" || (bytes.len() >= 6 && (&bytes[..6] == b"GIF89a" || &bytes[..6] == b"GIF87a")) {
        if let Ok(mut img) = decode_gif(bytes) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 5. PNG / APNG (with exact iCCP ICC profile + APNG frame composition)
    if ext_ref == "png" || ext_ref == "apng" || (bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n") {
        if let Ok(mut img) = decode_png_or_apng(bytes, opts) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 6. WebP (static & animated)
    if ext_ref == "webp" || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP") {
        if let Ok(mut img) = decode_webp(bytes, opts) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 7. Camera RAW fast full-size embedded JPEG preview extractor
    if is_camera_raw_ext(ext_ref) {
        if let Some(mut img) = decode_raw_embedded_preview(bytes, ext_ref, opts) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 8. Standard `image` crate formats (JPEG, BMP, ICO/CUR, TIFF, TGA, DDS DXT1/3/5, EXR, HDR, QOI, PNM, Farbfeld)
    if let Ok(mut img) = decode_via_image_crate(bytes, ext_ref, opts) {
        img.source_bytes = bytes.len();
        img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
        return Ok(img);
    }

    // 8.5 Uncompressed & DX10 DirectDraw Surface (.dds) fallback (RGBA8/BGRA8/BGRX8/RGB24)
    if ext_ref == "dds" || (bytes.len() >= 128 && &bytes[..4] == b"DDS ") {
        if let Ok(mut img) = decode_dds_uncompressed(bytes) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 9. Windows 11 WIC memory-stream fallback (HEIC, HEIF, HIF, AVIF, JXR, WDP, HDP, installed RAW codecs)
    if let Ok(mut img) = decode_via_wic_memstream(bytes, ext_ref, opts) {
        img.source_bytes = bytes.len();
        img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
        return Ok(img);
    }

    // 10. Extensionless stream fallbacks (for Windows Shell IInitializeWithStream without filename hint)
    if ext_ref.is_empty() {
        if let Some(mut img) = decode_raw_embedded_preview(bytes, "raw", opts) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
        if looks_like_tga(bytes) {
            if let Ok(mut img) = decode_via_image_crate(bytes, "tga", opts) {
                img.source_bytes = bytes.len();
                img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
                return Ok(img);
            }
        }
    }

    Err(format!(
        "不支持或无法解码该图片格式 (ext={})",
        if ext_ref.is_empty() { "unknown" } else { ext_ref }
    ))
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    // Gzipped SVGZ stream magic (usvg natively decompresses gzip via flate2; non-SVG gzip cleanly returns Err)
    if bytes.len() >= 3 && bytes[0] == 0x1F && bytes[1] == 0x8B && bytes[2] == 0x08 {
        return true;
    }
    let slice = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    let head_len = slice.len().min(1024);
    if let Ok(s) = std::str::from_utf8(&slice[..head_len]) {
        s.to_ascii_lowercase().contains("<svg")
    } else {
        false
    }
}

fn looks_like_tga(bytes: &[u8]) -> bool {
    if bytes.len() < 18 {
        return false;
    }
    // TGA v2 footer signature
    if bytes.len() >= 26 && bytes[bytes.len() - 26..].windows(17).any(|w| w == b"TRUEVISION-XFILE.") {
        return true;
    }
    let color_map_type = bytes[1];
    let image_type = bytes[2];
    let w = u16::from_le_bytes([bytes[12], bytes[13]]);
    let h = u16::from_le_bytes([bytes[14], bytes[15]]);
    let bpp = bytes[16];
    let desc = bytes[17];
    color_map_type <= 1
        && matches!(image_type, 1 | 2 | 3 | 9 | 10 | 11)
        && (1..=16384).contains(&w)
        && (1..=16384).contains(&h)
        && matches!(bpp, 8 | 15 | 16 | 24 | 32)
        && (desc & 0xC0) == 0
}

fn looks_like_jxl(bytes: &[u8]) -> bool {
    // Codestream signature FF 0A or ISO-BMFF JXL container signature
    (bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0x0A)
        || (bytes.len() >= 12
            && bytes[..12] == [0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A])
}

fn decode_svg(bytes: &[u8], target_max_edge: Option<u32>) -> Result<DecodedImage, String> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &opt).map_err(|e| format!("SVG 解析失败: {e}"))?;
    let size = tree.size();
    let src_w = size.width().max(1.0);
    let src_h = size.height().max(1.0);

    let max_edge = target_max_edge.unwrap_or(2048) as f32;
    let scale = if let Some(t) = target_max_edge {
        (t as f32 / src_w.max(src_h)).min(4.0)
    } else if src_w.max(src_h) < 1024.0 {
        (1024.0 / src_w.max(src_h)).min(4.0)
    } else if src_w.max(src_h) > max_edge {
        max_edge / src_w.max(src_h)
    } else {
        1.0
    };

    let dst_w = (src_w * scale).round().clamp(1.0, 8192.0) as u32;
    let dst_h = (src_h * scale).round().clamp(1.0, 8192.0) as u32;

    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(dst_w, dst_h).ok_or_else(|| "SVG 画布分配失败".to_string())?;
    let sx = dst_w as f32 / src_w;
    let sy = dst_h as f32 / src_h;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );

    // Un-premultiply RGBA from tiny_skia
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }

    let has_alpha = detect_rgba_has_alpha(&rgba);
    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        frames: vec![DecodedFrame {
            width: dst_w,
            height: dst_h,
            rgba,
            delay_ms: 0,
            has_alpha,
            hdr_rgba16f: None,
        }],
        format_name: "SVG".to_string(),
        color_info: "sRGB Vector".to_string(),
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: Some(Arc::new(bytes.to_vec())),
        is_preview: false,
    })
}

/// Dynamically re-rasterize an SVG/SVGZ vector sub-region `[u0, v0, u1, v1]` (normalized `0..1` in
/// unrotated document space) at exact physical pixel size `(out_w, out_h)` for infinite-sharpness zoom.
pub fn rasterize_svg_region(
    svg_bytes: &[u8],
    unrotated_norm_rect: [f64; 4],
    out_w: u32,
    out_h: u32,
) -> Result<DecodedFrame, String> {
    let ow = out_w.clamp(1, 4096);
    let oh = out_h.clamp(1, 4096);
    let u0 = unrotated_norm_rect[0].clamp(0.0, 0.9999);
    let v0 = unrotated_norm_rect[1].clamp(0.0, 0.9999);
    let u1 = unrotated_norm_rect[2].clamp(u0 + 1e-4, 1.0);
    let v1 = unrotated_norm_rect[3].clamp(v0 + 1e-4, 1.0);

    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg_bytes, &opt)
        .map_err(|e| format!("SVG 矢量重采样解析失败: {e}"))?;
    let size = tree.size();
    let tree_w = size.width().max(1.0) as f64;
    let tree_h = size.height().max(1.0) as f64;

    let sx = (ow as f64 / ((u1 - u0) * tree_w)) as f32;
    let sy = (oh as f64 / ((v1 - v0) * tree_h)) as f32;
    let tx = -(u0 * tree_w * sx as f64) as f32;
    let ty = -(v0 * tree_h * sy as f64) as f32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(ow, oh)
        .ok_or_else(|| "SVG 矢量重采样画布分配失败".to_string())?;
    let xf = resvg::tiny_skia::Transform::from_scale(sx, sy).post_translate(tx, ty);
    resvg::render(&tree, xf, &mut pixmap.as_mut());

    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }

    let has_alpha = detect_rgba_has_alpha(&rgba);
    Ok(DecodedFrame {
        width: ow,
        height: oh,
        rgba,
        delay_ms: 0,
        has_alpha,
        hdr_rgba16f: None,
    })
}

fn decode_jxl(bytes: &[u8], opts: DecodeOptions) -> Result<DecodedImage, String> {
    let image = jxl_oxide::JxlImage::builder()
        .read(Cursor::new(bytes))
        .map_err(|e| format!("JXL 解析失败: {e}"))?;
    let render = image
        .render_frame(0)
        .map_err(|e| format!("JXL 渲染失败: {e}"))?;
    let fb = render.image_all_channels();
    let w = fb.width() as u32;
    let h = fb.height() as u32;
    let ch = fb.channels();
    let buf = fb.buf();
    let mut rgba = vec![255u8; (w as usize) * (h as usize) * 4];

    for i in 0..(w as usize * h as usize) {
        let base = i * ch;
        let dst = i * 4;
        match ch {
            1 => {
                let v = float_to_u8(buf[base]);
                rgba[dst] = v;
                rgba[dst + 1] = v;
                rgba[dst + 2] = v;
                rgba[dst + 3] = 255;
            }
            2 => {
                let v = float_to_u8(buf[base]);
                rgba[dst] = v;
                rgba[dst + 1] = v;
                rgba[dst + 2] = v;
                rgba[dst + 3] = float_to_u8(buf[base + 1]);
            }
            3 => {
                rgba[dst] = float_to_u8(buf[base]);
                rgba[dst + 1] = float_to_u8(buf[base + 1]);
                rgba[dst + 2] = float_to_u8(buf[base + 2]);
                rgba[dst + 3] = 255;
            }
            _ => {
                rgba[dst] = float_to_u8(buf[base]);
                rgba[dst + 1] = float_to_u8(buf[base + 1]);
                rgba[dst + 2] = float_to_u8(buf[base + 2]);
                rgba[dst + 3] = float_to_u8(buf[base + 3]);
            }
        }
    }

    let mut color_info = "sRGB".to_string();
    let icc = image.rendered_icc();
    if opts.enable_icc && !icc.is_empty() {
        if let Some(lbl) = apply_icc_to_srgb_rgba(&mut rgba, &icc) {
            color_info = lbl;
        }
    }

    let has_alpha = (ch == 2 || ch >= 4) && detect_rgba_has_alpha(&rgba);
    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
            has_alpha,
            hdr_rgba16f: None,
        }],
        format_name: "JPEG XL".to_string(),
        color_info,
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
        is_preview: false,
    })
}

#[inline]
fn float_to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
fn linear_to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn decode_gif(bytes: &[u8]) -> Result<DecodedImage, String> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(|e| format!("GIF 解码失败: {e}"))?;
    let raw_frames = decoder
        .into_frames()
        .collect_frames()
        .map_err(|e| format!("GIF 帧解码失败: {e}"))?;
    if raw_frames.is_empty() {
        return Err("GIF 无有效帧".to_string());
    }
    let mut frames = Vec::with_capacity(raw_frames.len());
    let mut width = 0;
    let mut height = 0;
    for f in raw_frames {
        let (num, den) = f.delay().numer_denom_ms();
        let ms = if den == 0 { 100 } else { num / den };
        let delay_ms = if ms < 10 { 100 } else { ms };
        let img = f.into_buffer();
        width = img.width();
        height = img.height();
        let raw_rgba = img.into_raw();
        let has_alpha = detect_rgba_has_alpha(&raw_rgba);
        frames.push(DecodedFrame {
            width,
            height,
            rgba: raw_rgba,
            delay_ms,
            has_alpha,
            hdr_rgba16f: None,
        });
    }
    if frames.len() == 1 {
        frames[0].delay_ms = 0;
    }
    Ok(DecodedImage {
        width,
        height,
        frames,
        format_name: "GIF".to_string(),
        color_info: "sRGB".to_string(),
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
        is_preview: false,
    })
}

fn decode_png_or_apng(bytes: &[u8], opts: DecodeOptions) -> Result<DecodedImage, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("PNG 解析失败: {e}"))?;
    let info = reader.info();
    let width = info.width;
    let height = info.height;
    let icc_profile = info.icc_profile.as_ref().map(|c| c.to_vec());
    let anim_ctl = info.animation_control;

    let mut color_info = "sRGB".to_string();

    if let Some(actl) = anim_ctl {
        if actl.num_frames > 1 {
            let mut canvas = vec![0u8; (width as usize) * (height as usize) * 4];
            let mut frames = Vec::with_capacity(actl.num_frames as usize);
            let mut buf = vec![0u8; reader.output_buffer_size()];

            for _ in 0..actl.num_frames {
                let out_info = match reader.next_frame(&mut buf) {
                    Ok(i) => i,
                    Err(_) => break,
                };
                // Read frame_control AFTER next_frame so delta-cropped fdAT frames use their own fcTL, not the previous frame's!
                let fctl = reader.info().frame_control;
                let frame_rgba = convert_png_raw_to_rgba(
                    &buf[..out_info.buffer_size()],
                    out_info.width,
                    out_info.height,
                    out_info.color_type,
                );
                let fw = out_info.width;
                let fh = out_info.height;
                let (fx, fy, delay_ms, dispose, blend) = if let Some(fc) = fctl {
                    let den = if fc.delay_den == 0 { 100 } else { fc.delay_den };
                    let ms = if fc.delay_num == 0 {
                        100
                    } else {
                        ((fc.delay_num as u32) * 1000 / (den as u32)).max(16)
                    };
                    (
                        fc.x_offset,
                        fc.y_offset,
                        ms,
                        fc.dispose_op,
                        fc.blend_op,
                    )
                } else {
                    (
                        0,
                        0,
                        100,
                        png::DisposeOp::None,
                        png::BlendOp::Source,
                    )
                };

                let prev_canvas = if dispose == png::DisposeOp::Previous {
                    Some(canvas.clone())
                } else {
                    None
                };

                blit_subframe(
                    &mut canvas,
                    width,
                    height,
                    &frame_rgba,
                    fx,
                    fy,
                    fw,
                    fh,
                    blend == png::BlendOp::Over,
                );

                let mut snap = canvas.clone();
                if opts.enable_icc {
                    if let Some(ref icc) = icc_profile {
                        if let Some(lbl) = apply_icc_to_srgb_rgba(&mut snap, icc) {
                            color_info = lbl;
                        }
                    }
                }
                let has_alpha = detect_rgba_has_alpha(&snap);
                frames.push(DecodedFrame {
                    width,
                    height,
                    rgba: snap,
                    delay_ms,
                    has_alpha,
                    hdr_rgba16f: None,
                });

                match dispose {
                    png::DisposeOp::None => {}
                    png::DisposeOp::Background => clear_rect(&mut canvas, width, height, fx, fy, fw, fh),
                    png::DisposeOp::Previous => {
                        if let Some(prev) = prev_canvas {
                            canvas = prev;
                        }
                    }
                }
            }

            if !frames.is_empty() {
                return Ok(DecodedImage {
                    width,
                    height,
                    frames,
                    format_name: "APNG".to_string(),
                    color_info,
                    exif: ExifSummary::default(),
                    source_bytes: 0,
                    decode_ms: 0.0,
                    vector_svg_data: None,
                    is_preview: false,
                });
            }
        }
    }

    // Static PNG
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let out_info = reader.next_frame(&mut buf).map_err(|e| format!("PNG 帧读取失败: {e}"))?;
    let mut rgba = convert_png_raw_to_rgba(
        &buf[..out_info.buffer_size()],
        out_info.width,
        out_info.height,
        out_info.color_type,
    );
    if opts.enable_icc {
        if let Some(ref icc) = icc_profile {
            if let Some(lbl) = apply_icc_to_srgb_rgba(&mut rgba, icc) {
                color_info = lbl;
            }
        }
    }
    let exif = extract_exif(bytes);
    let (rgba, w, h) = if opts.enable_exif_orient {
        apply_orientation(rgba, out_info.width, out_info.height, exif.orientation)
    } else {
        (rgba, out_info.width, out_info.height)
    };
    let has_alpha = !matches!(out_info.color_type, png::ColorType::Rgb | png::ColorType::Grayscale)
        && detect_rgba_has_alpha(&rgba);
    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
            has_alpha,
            hdr_rgba16f: None,
        }],
        format_name: "PNG".to_string(),
        color_info,
        exif,
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
        is_preview: false,
    })
}

fn convert_png_raw_to_rgba(raw: &[u8], w: u32, h: u32, color_type: png::ColorType) -> Vec<u8> {
    let count = (w as usize).saturating_mul(h as usize);
    match color_type {
        png::ColorType::Rgba => {
            let need = count.saturating_mul(4);
            if raw.len() >= need {
                raw[..need].to_vec()
            } else {
                let mut out = vec![0u8; need];
                out[..raw.len()].copy_from_slice(raw);
                out
            }
        }
        png::ColorType::Rgb => {
            let mut out = vec![255u8; count * 4];
            let avail = count.min(raw.len() / 3);
            for i in 0..avail {
                out[i * 4] = raw[i * 3];
                out[i * 4 + 1] = raw[i * 3 + 1];
                out[i * 4 + 2] = raw[i * 3 + 2];
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = vec![255u8; count * 4];
            let avail = count.min(raw.len() / 2);
            for i in 0..avail {
                let g = raw[i * 2];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
                out[i * 4 + 3] = raw[i * 2 + 1];
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = vec![255u8; count * 4];
            let avail = count.min(raw.len());
            for i in 0..avail {
                let g = raw[i];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
            }
            out
        }
        png::ColorType::Indexed => {
            let mut out = vec![0u8; count * 4];
            let n = out.len().min(raw.len());
            out[..n].copy_from_slice(&raw[..n]);
            out
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_subframe(
    canvas: &mut [u8],
    cw: u32,
    ch: u32,
    sub: &[u8],
    fx: u32,
    fy: u32,
    fw: u32,
    fh: u32,
    alpha_over: bool,
) {
    for y in 0..fh {
        let dy = fy + y;
        if dy >= ch {
            break;
        }
        for x in 0..fw {
            let dx = fx + x;
            if dx >= cw {
                break;
            }
            let si = ((y * fw + x) as usize) * 4;
            let di = ((dy * cw + dx) as usize) * 4;
            if si + 4 > sub.len() || di + 4 > canvas.len() {
                break;
            }
            if !alpha_over {
                canvas[di..di + 4].copy_from_slice(&sub[si..si + 4]);
            } else {
                let sa = sub[si + 3] as u32;
                if sa == 255 {
                    canvas[di..di + 4].copy_from_slice(&sub[si..si + 4]);
                } else if sa > 0 {
                    let da = canvas[di + 3] as u32;
                    let inv_sa = 255 - sa;
                    let out_a = sa + (da * inv_sa + 127) / 255;
                    if out_a > 0 {
                        for c in 0..3 {
                            let sc = sub[si + c] as u32;
                            let dc = canvas[di + c] as u32;
                            let num = sc * sa * 255 + dc * da * inv_sa;
                            canvas[di + c] = ((num + out_a * 127) / (out_a * 255)).min(255) as u8;
                        }
                        canvas[di + 3] = out_a.min(255) as u8;
                    }
                }
            }
        }
    }
}

fn clear_rect(canvas: &mut [u8], cw: u32, ch: u32, fx: u32, fy: u32, fw: u32, fh: u32) {
    for y in 0..fh {
        let dy = fy + y;
        if dy >= ch {
            break;
        }
        for x in 0..fw {
            let dx = fx + x;
            if dx >= cw {
                break;
            }
            let di = ((dy * cw + dx) as usize) * 4;
            canvas[di..di + 4].fill(0);
        }
    }
}

fn decode_webp(bytes: &[u8], opts: DecodeOptions) -> Result<DecodedImage, String> {
    let mut decoder =
        image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(|e| format!("WebP 解析失败: {e}"))?;
    let (w, h) = decoder.dimensions();
    let has_alpha = decoder.has_alpha();
    let icc = decoder.icc_profile().ok().flatten();
    let mut color_info = "sRGB".to_string();

    if decoder.is_animated() {
        let num_frames = decoder.num_frames();
        let mut frames = Vec::with_capacity(num_frames as usize);
        let bpp = if has_alpha { 4 } else { 3 };
        let mut raw = vec![0u8; (w as usize) * (h as usize) * bpp];
        for _ in 0..num_frames {
            let delay = match decoder.read_frame(&mut raw) {
                Ok(d) => d,
                Err(_) => break,
            };
            let mut rgba = if has_alpha {
                raw.clone()
            } else {
                rgb_to_rgba(&raw, w, h)
            };
            if opts.enable_icc {
                if let Some(ref icc_bytes) = icc {
                    if let Some(lbl) = apply_icc_to_srgb_rgba(&mut rgba, icc_bytes) {
                        color_info = lbl;
                    }
                }
            }
            let frame_alpha = has_alpha && detect_rgba_has_alpha(&rgba);
            frames.push(DecodedFrame {
                width: w,
                height: h,
                rgba,
                delay_ms: if delay < 10 { 100 } else { delay },
                has_alpha: frame_alpha,
                hdr_rgba16f: None,
            });
        }
        if !frames.is_empty() {
            return Ok(DecodedImage {
                width: w,
                height: h,
                frames,
                format_name: "WebP (Anim)".to_string(),
                color_info,
                exif: ExifSummary::default(),
                source_bytes: 0,
                decode_ms: 0.0,
                vector_svg_data: None,
                is_preview: false,
            });
        }
    }

    let bpp = if has_alpha { 4 } else { 3 };
    let mut raw = vec![0u8; (w as usize) * (h as usize) * bpp];
    decoder
        .read_image(&mut raw)
        .map_err(|e| format!("WebP 像素解码失败: {e}"))?;
    let mut rgba = if has_alpha {
        raw
    } else {
        rgb_to_rgba(&raw, w, h)
    };
    if opts.enable_icc {
        if let Some(ref icc_bytes) = icc {
            if let Some(lbl) = apply_icc_to_srgb_rgba(&mut rgba, icc_bytes) {
                color_info = lbl;
            }
        }
    }
    let exif = extract_exif(bytes);
    let (rgba, w, h) = if opts.enable_exif_orient {
        apply_orientation(rgba, w, h, exif.orientation)
    } else {
        (rgba, w, h)
    };
    let frame_alpha = has_alpha && detect_rgba_has_alpha(&rgba);
    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
            has_alpha: frame_alpha,
            hdr_rgba16f: None,
        }],
        format_name: "WebP".to_string(),
        color_info,
        exif,
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
        is_preview: false,
    })
}

fn rgb_to_rgba(rgb: &[u8], w: u32, h: u32) -> Vec<u8> {
    let count = (w as usize) * (h as usize);
    let mut out = vec![255u8; count * 4];
    for i in 0..count {
        out[i * 4] = rgb[i * 3];
        out[i * 4 + 1] = rgb[i * 3 + 1];
        out[i * 4 + 2] = rgb[i * 3 + 2];
    }
    out
}

/// Fast pure-Rust Photoshop PSD/PSB merged composite-layer decoder (Raw & PackBits RLE, 8/16-bit RGB/Gray/CMYK).
fn decode_psd(bytes: &[u8]) -> Result<DecodedImage, String> {
    if bytes.len() < 26 || &bytes[..4] != b"8BPS" {
        return Err("无效 PSD 文件头".to_string());
    }
    let version = u16::from_be_bytes([bytes[4], bytes[5]]);
    if version != 1 && version != 2 {
        return Err(format!("不支持的 PSD 版本: {version}"));
    }
    let is_psb = version == 2;
    let channels = u16::from_be_bytes([bytes[12], bytes[13]]) as usize;
    let height = u32::from_be_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]) as usize;
    let width = u32::from_be_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]) as usize;
    let depth = u16::from_be_bytes([bytes[22], bytes[23]]);
    let color_mode = u16::from_be_bytes([bytes[24], bytes[25]]);

    if width == 0
        || height == 0
        || width > 32768
        || height > 32768
        || channels == 0
        || channels > 64
        || (depth != 8 && depth != 16)
    {
        return Err("不支持的 PSD 像素参数".to_string());
    }
    let count = width
        .checked_mul(height)
        .filter(|&c| c <= 128_000_000)
        .ok_or("PSD 像素尺寸溢出")?;

    let mut pos = 26usize;
    // Skip Color Mode Data
    if pos + 4 > bytes.len() {
        return Err("PSD ColorMode 截断".into());
    }
    let cm_len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
    pos = pos.checked_add(4 + cm_len).ok_or("PSD 偏移溢出")?;

    // Skip Image Resources
    if pos + 4 > bytes.len() {
        return Err("PSD ImageResources 截断".into());
    }
    let ir_len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
    pos = pos.checked_add(4 + ir_len).ok_or("PSD 偏移溢出")?;

    // Skip Layer and Mask Info
    let lm_len = if is_psb {
        if pos + 8 > bytes.len() {
            return Err("PSB LayerInfo 截断".into());
        }
        let v = u64::from_be_bytes(bytes[pos..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        v
    } else {
        if pos + 4 > bytes.len() {
            return Err("PSD LayerInfo 截断".into());
        }
        let v = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        v
    };
    pos = pos.checked_add(lm_len).ok_or("PSD LayerInfo 溢出")?;

    // Image Data Section
    if pos + 2 > bytes.len() {
        return Err("PSD 缺少合成图像数据".into());
    }
    let compression = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]);
    pos += 2;

    let bytes_per_sample = (depth / 8) as usize;
    let row_bytes = width.checked_mul(bytes_per_sample).ok_or("PSD 行宽溢出")?;
    let plane_bytes = row_bytes.checked_mul(height).ok_or("PSD 平面大小溢出")?;
    let needed_planes = channels.min(4);
    let mut planes = vec![vec![0u8; plane_bytes]; needed_planes];

    match compression {
        0 => {
            // Raw uncompressed planar data
            for plane in planes.iter_mut() {
                if pos + plane_bytes > bytes.len() {
                    return Err("PSD Raw 像素数据截断".into());
                }
                plane.copy_from_slice(&bytes[pos..pos + plane_bytes]);
                pos += plane_bytes;
            }
        }
        1 => {
            // PackBits RLE
            let count_entry_size = if is_psb { 4 } else { 2 };
            let total_rows = channels.checked_mul(height).ok_or("PSD RLE 行数溢出")?;
            let table_bytes = total_rows.checked_mul(count_entry_size).ok_or("PSD RLE 行表溢出")?;
            if pos + table_bytes > bytes.len() {
                return Err("PSD RLE 行表截断".into());
            }
            let mut row_counts = Vec::with_capacity(total_rows);
            for i in 0..total_rows {
                let off = pos + i * count_entry_size;
                let rc = if is_psb {
                    u32::from_be_bytes(bytes[off..off + 4].try_into().unwrap()) as usize
                } else {
                    u16::from_be_bytes(bytes[off..off + 2].try_into().unwrap()) as usize
                };
                row_counts.push(rc);
            }
            pos += table_bytes;

            for ch in 0..channels {
                for row in 0..height {
                    let rc = row_counts[ch * height + row];
                    if pos + rc > bytes.len() {
                        return Err("PSD RLE 数据截断".into());
                    }
                    let src = &bytes[pos..pos + rc];
                    pos += rc;
                    if ch < needed_planes {
                        let dst = &mut planes[ch][row * row_bytes..(row + 1) * row_bytes];
                        decode_packbits(src, dst);
                    }
                }
            }
        }
        _ => return Err(format!("不支持的 PSD 压缩方式: {compression}")),
    }

    let sample_u8 = |ch: usize, idx: usize| -> u8 {
        if depth == 8 {
            planes[ch][idx]
        } else {
            // Big-endian 16-bit: MSB is byte 0
            planes[ch][idx * 2]
        }
    };

    let mut rgba = vec![255u8; count * 4];
    match color_mode {
        1 => {
            // Grayscale
            let has_alpha = needed_planes >= 2;
            for i in 0..count {
                let g = sample_u8(0, i);
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                if has_alpha {
                    rgba[i * 4 + 3] = sample_u8(1, i);
                }
            }
        }
        3 => {
            // RGB
            if needed_planes < 3 {
                return Err("PSD RGB 通道不足".into());
            }
            let has_alpha = needed_planes >= 4;
            for i in 0..count {
                rgba[i * 4] = sample_u8(0, i);
                rgba[i * 4 + 1] = sample_u8(1, i);
                rgba[i * 4 + 2] = sample_u8(2, i);
                if has_alpha {
                    rgba[i * 4 + 3] = sample_u8(3, i);
                }
            }
        }
        4 => {
            // CMYK (inverted in PSD: 255 = 0% ink)
            if needed_planes < 4 {
                return Err("PSD CMYK 通道不足".into());
            }
            for i in 0..count {
                let c = sample_u8(0, i) as u32;
                let m = sample_u8(1, i) as u32;
                let y = sample_u8(2, i) as u32;
                let k = sample_u8(3, i) as u32;
                rgba[i * 4] = ((c * k + 127) / 255) as u8;
                rgba[i * 4 + 1] = ((m * k + 127) / 255) as u8;
                rgba[i * 4 + 2] = ((y * k + 127) / 255) as u8;
                rgba[i * 4 + 3] = 255;
            }
        }
        _ => return Err(format!("暂不支持的 PSD 色彩模式: {color_mode}")),
    }

    let has_alpha = color_mode != 4 && needed_planes >= 4 && detect_rgba_has_alpha(&rgba);
    Ok(DecodedImage {
        width: width as u32,
        height: height as u32,
        frames: vec![DecodedFrame {
            width: width as u32,
            height: height as u32,
            rgba,
            delay_ms: 0,
            has_alpha,
            hdr_rgba16f: None,
        }],
        format_name: if is_psb { "PSB" } else { "PSD" }.to_string(),
        color_info: format!("{depth}-bit Composite"),
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
        is_preview: false,
    })
}

fn decode_packbits(src: &[u8], dst: &mut [u8]) {
    let mut si = 0usize;
    let mut di = 0usize;
    while si < src.len() && di < dst.len() {
        let n = src[si] as i8;
        si += 1;
        if n >= 0 {
            let count = (n as usize + 1).min(src.len() - si).min(dst.len() - di);
            dst[di..di + count].copy_from_slice(&src[si..si + count]);
            si += count;
            di += count;
        } else if n != -128 {
            if si >= src.len() {
                break;
            }
            let val = src[si];
            si += 1;
            let count = ((-n as isize + 1) as usize).min(dst.len() - di);
            dst[di..di + count].fill(val);
            di += count;
        }
    }
}

/// Fast Camera RAW full-size embedded JPEG preview extractor.
fn decode_raw_embedded_preview(bytes: &[u8], ext: &str, opts: DecodeOptions) -> Option<DecodedImage> {
    let mut best_slice: Option<&[u8]> = None;
    let mut i = 0usize;
    while i + 4 < bytes.len() {
        if bytes[i] == 0xFF && bytes[i + 1] == 0xD8 && bytes[i + 2] == 0xFF {
            // Find matching EOI (FF D9) up to reasonable limit
            if let Some(end_rel) = find_jpeg_eoi(&bytes[i..]) {
                if end_rel > 8192 {
                    let cand = &bytes[i..i + end_rel];
                    if best_slice.map(|b| cand.len() > b.len()).unwrap_or(true) {
                        best_slice = Some(cand);
                    }
                    i += end_rel;
                    continue;
                }
            }
        }
        i += 1;
    }

    let jpeg_bytes = best_slice?;
    let mut decoded = decode_via_image_crate(jpeg_bytes, "jpg", opts).ok()?;
    // Skip tiny IFD1 thumbnails (e.g. 160x120 in RAF/ORF) so full-resolution WIC RAW decoder runs instead!
    if decoded.width.max(decoded.height) < 480 {
        return None;
    }
    let raw_exif = extract_exif(bytes);
    if opts.enable_exif_orient && raw_exif.orientation != 1 && decoded.exif.orientation == 1 {
        let f = &mut decoded.frames[0];
        let (rot, nw, nh) = apply_orientation(
            std::mem::take(&mut f.rgba),
            f.width,
            f.height,
            raw_exif.orientation,
        );
        f.rgba = rot;
        f.width = nw;
        f.height = nh;
        decoded.width = nw;
        decoded.height = nh;
    }
    if decoded.exif.camera.is_none() {
        decoded.exif = raw_exif;
    }
    decoded.format_name = format!("RAW ({})", ext.to_ascii_uppercase());
    Some(decoded)
}

/// Standards-compliant JPEG EOI locator that walks marker segments (skipping nested EXIF APP1
/// thumbnail `FF D8 ... FF D9` payloads!) until `SOS (FF DA)` and ignores `FF 00` byte stuffing.
fn find_jpeg_eoi(slice: &[u8]) -> Option<usize> {
    if slice.len() < 4 || slice[0] != 0xFF || slice[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    let mut in_entropy = false;
    while i + 1 < slice.len() {
        if !in_entropy {
            if slice[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < slice.len() && slice[i] == 0xFF {
                i += 1;
            }
            if i >= slice.len() {
                break;
            }
            let marker = slice[i];
            i += 1;
            if marker == 0xD9 {
                return Some(i);
            }
            if marker == 0x00 || marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
                continue;
            }
            if i + 2 > slice.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([slice[i], slice[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > slice.len() {
                break;
            }
            i += seg_len;
            if marker == 0xDA {
                in_entropy = true;
            }
        } else {
            if slice[i] == 0xFF {
                let mut next = i + 1;
                while next < slice.len() && slice[next] == 0xFF {
                    next += 1;
                }
                if next >= slice.len() {
                    break;
                }
                let m = slice[next];
                if m == 0x00 || (0xD0..=0xD7).contains(&m) {
                    i = next + 1;
                    continue;
                }
                if m == 0xD9 {
                    return Some(next + 1);
                }
                // Progressive/multi-scan JPEG can start another marker segment after entropy scan
                i = next - 1;
                in_entropy = false;
                continue;
            }
            i += 1;
        }
    }
    None
}

fn decode_via_image_crate(bytes: &[u8], ext: &str, opts: DecodeOptions) -> Result<DecodedImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("读取格式头失败: {e}"))?;
    if reader.format().is_none() {
        let by_ext = match ext {
            "cur" | "ico" => Some(ImageFormat::Ico),
            "jfi" | "jfif" | "jpe" | "jpeg" | "jpg" => Some(ImageFormat::Jpeg),
            "dib" | "rle" | "bmp" => Some(ImageFormat::Bmp),
            "rgbe" | "hdr" => Some(ImageFormat::Hdr),
            "pnm" | "pam" | "pbm" | "pgm" | "ppm" => Some(ImageFormat::Pnm),
            "ff" => Some(ImageFormat::Farbfeld),
            "tga" => Some(ImageFormat::Tga),
            _ => ImageFormat::from_extension(ext),
        };
        if let Some(fmt) = by_ext {
            reader.set_format(fmt);
        } else if ext.is_empty() {
            // Pure stream magic-header detection when Windows Shell provides IStream without filename
            let by_magic = if bytes.len() >= 6 && bytes[..4] == [0x00, 0x00, 0x02, 0x00] {
                Some(ImageFormat::Ico)
            } else if bytes.starts_with(b"#?RADIANCE") || bytes.starts_with(b"#?RGBE") {
                Some(ImageFormat::Hdr)
            } else if bytes.starts_with(&[0x76, 0x2F, 0x31, 0x01]) {
                Some(ImageFormat::OpenExr)
            } else if bytes.starts_with(b"qoif") {
                Some(ImageFormat::Qoi)
            } else if bytes.starts_with(b"farbfeld") {
                Some(ImageFormat::Farbfeld)
            } else if bytes.len() >= 3
                && bytes[0] == b'P'
                && matches!(bytes[1], b'1'..=b'7')
                && bytes[2].is_ascii_whitespace()
            {
                Some(ImageFormat::Pnm)
            } else {
                None
            };
            if let Some(fmt) = by_magic {
                reader.set_format(fmt);
            }
        }
    }
    let format = reader.format();
    let format_name = match format {
        Some(ImageFormat::Jpeg) => "JPEG",
        Some(ImageFormat::Png) => "PNG",
        Some(ImageFormat::Gif) => "GIF",
        Some(ImageFormat::WebP) => "WebP",
        Some(ImageFormat::Bmp) => "BMP",
        Some(ImageFormat::Ico) => "ICO",
        Some(ImageFormat::Tiff) => "TIFF",
        Some(ImageFormat::Tga) => "TGA",
        Some(ImageFormat::Dds) => "DDS",
        Some(ImageFormat::Hdr) => "Radiance HDR",
        Some(ImageFormat::OpenExr) => "OpenEXR",
        Some(ImageFormat::Qoi) => "QOI",
        Some(ImageFormat::Pnm) => "PNM",
        Some(ImageFormat::Farbfeld) => "Farbfeld",
        _ => if !ext.is_empty() { ext } else { "Image" },
    }
    .to_string();

    let dyn_img = reader.decode().map_err(|e| format!("解码失败: {e}"))?;

    let (w, h, mut rgba, mut hdr_rgba16f, mut color_info) = if matches!(format, Some(ImageFormat::OpenExr | ImageFormat::Hdr)) {
        let f32_img = dyn_img.to_rgba32f();
        let (w, h) = f32_img.dimensions();
        let px_count = (w as usize) * (h as usize);
        let mut out = vec![255u8; px_count * 4];
        let mut hdr16 = vec![0u16; px_count * 4];
        for (i, px) in f32_img.pixels().enumerate() {
            out[i * 4] = linear_to_srgb_u8(px[0]);
            out[i * 4 + 1] = linear_to_srgb_u8(px[1]);
            out[i * 4 + 2] = linear_to_srgb_u8(px[2]);
            out[i * 4 + 3] = float_to_u8(px[3]);
            hdr16[i * 4] = f32_to_f16_bits(px[0]);
            hdr16[i * 4 + 1] = f32_to_f16_bits(px[1]);
            hdr16[i * 4 + 2] = f32_to_f16_bits(px[2]);
            hdr16[i * 4 + 3] = f32_to_f16_bits(px[3].clamp(0.0, 1.0));
        }
        (w, h, out, Some(hdr16), "Linear Float HDR (scRGB)".to_string())
    } else {
        let rgba8 = dyn_img.to_rgba8();
        let (w, h) = rgba8.dimensions();
        (w, h, rgba8.into_raw(), None, "sRGB".to_string())
    };

    if opts.enable_icc && format == Some(ImageFormat::Jpeg) {
        if let Some(icc) = extract_jpeg_icc(bytes) {
            if let Some(lbl) = apply_icc_to_srgb_rgba(&mut rgba, &icc) {
                color_info = lbl;
            }
        }
    }

    let exif = extract_exif(bytes);
    let (rgba, w, h) = if opts.enable_exif_orient {
        if let Some(h16) = hdr_rgba16f.take() {
            let (rh16, _, _) = apply_orientation_u16_rgba(h16, w, h, exif.orientation);
            hdr_rgba16f = Some(rh16);
        }
        apply_orientation(rgba, w, h, exif.orientation)
    } else {
        (rgba, w, h)
    };

    let may_have_alpha = dyn_img.color().has_alpha();
    let has_alpha = may_have_alpha && detect_rgba_has_alpha(&rgba);

    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
            has_alpha,
            hdr_rgba16f,
        }],
        format_name,
        color_info,
        exif,
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
        is_preview: false,
    })
}

/// Uncompressed & DX10 DirectDraw Surface (.dds) decoder (complements `image` crate's DXT1/3/5 decoder).
fn decode_dds_uncompressed(bytes: &[u8]) -> Result<DecodedImage, String> {
    if bytes.len() < 128 || &bytes[..4] != b"DDS " {
        return Err("无效 DDS 文件头".into());
    }
    let hdr_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if hdr_size != 124 {
        return Err(format!("不支持的 DDS 头长度: {hdr_size}"));
    }
    let h = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    let w = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
    if w == 0 || h == 0 || w > 32768 || h > 32768 {
        return Err(format!("DDS 尺寸异常: {w}x{h}"));
    }
    let count = (w as usize)
        .checked_mul(h as usize)
        .filter(|&c| c <= 128_000_000)
        .ok_or("DDS 像素数量溢出")?;

    let pf_flags = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    let fourcc = &bytes[84..88];
    let rgb_bits = u32::from_le_bytes(bytes[88..92].try_into().unwrap());
    let r_mask = u32::from_le_bytes(bytes[92..96].try_into().unwrap());
    let g_mask = u32::from_le_bytes(bytes[96..100].try_into().unwrap());
    let b_mask = u32::from_le_bytes(bytes[100..104].try_into().unwrap());
    let a_mask = u32::from_le_bytes(bytes[104..108].try_into().unwrap());

    let mut rgba = vec![255u8; count * 4];
    let color_info: String;

    if (pf_flags & 0x4) != 0 && fourcc == b"DX10" {
        if bytes.len() < 148 {
            return Err("DDS DX10 扩展头截断".into());
        }
        let dxgi = u32::from_le_bytes(bytes[128..132].try_into().unwrap());
        let src = &bytes[148..];
        let need = count * 4;
        if src.len() < need {
            return Err("DDS DX10 像素数据不足".into());
        }
        match dxgi {
            28 | 29 => {
                // DXGI_FORMAT_R8G8B8A8_UNORM / SRGB
                rgba.copy_from_slice(&src[..need]);
                color_info = "DX10 RGBA8".into();
            }
            87 | 91 => {
                // DXGI_FORMAT_B8G8R8A8_UNORM / SRGB
                for i in 0..count {
                    rgba[i * 4] = src[i * 4 + 2];
                    rgba[i * 4 + 1] = src[i * 4 + 1];
                    rgba[i * 4 + 2] = src[i * 4];
                    rgba[i * 4 + 3] = src[i * 4 + 3];
                }
                color_info = "DX10 BGRA8".into();
            }
            88 | 93 => {
                // DXGI_FORMAT_B8G8R8X8_UNORM / SRGB
                for i in 0..count {
                    rgba[i * 4] = src[i * 4 + 2];
                    rgba[i * 4 + 1] = src[i * 4 + 1];
                    rgba[i * 4 + 2] = src[i * 4];
                    rgba[i * 4 + 3] = 255;
                }
                color_info = "DX10 BGRX8".into();
            }
            _ => return Err(format!("暂不支持的 DDS DXGI 格式: {dxgi}")),
        }
    } else if (pf_flags & 0x40) != 0 {
        let src = &bytes[128..];
        match rgb_bits {
            32 => {
                let need = count * 4;
                if src.len() < need {
                    return Err("DDS 32-bit 像素数据不足".into());
                }
                let has_alpha = (pf_flags & 0x1) != 0 && a_mask != 0;
                for i in 0..count {
                    let px = u32::from_le_bytes(src[i * 4..i * 4 + 4].try_into().unwrap());
                    rgba[i * 4] = extract_mask_u8(px, r_mask, 0);
                    rgba[i * 4 + 1] = extract_mask_u8(px, g_mask, 0);
                    rgba[i * 4 + 2] = extract_mask_u8(px, b_mask, 0);
                    rgba[i * 4 + 3] = if has_alpha {
                        extract_mask_u8(px, a_mask, 255)
                    } else {
                        255
                    };
                }
                color_info = "Uncompressed 32-bit".into();
            }
            24 => {
                let need = count * 3;
                if src.len() < need {
                    return Err("DDS 24-bit 像素数据不足".into());
                }
                let is_bgr = r_mask == 0x00FF_0000;
                for i in 0..count {
                    if is_bgr {
                        rgba[i * 4] = src[i * 3 + 2];
                        rgba[i * 4 + 1] = src[i * 3 + 1];
                        rgba[i * 4 + 2] = src[i * 3];
                    } else {
                        rgba[i * 4] = src[i * 3];
                        rgba[i * 4 + 1] = src[i * 3 + 1];
                        rgba[i * 4 + 2] = src[i * 3 + 2];
                    }
                    rgba[i * 4 + 3] = 255;
                }
                color_info = "Uncompressed 24-bit".into();
            }
            _ => return Err(format!("暂不支持的 DDS 位深: {rgb_bits}")),
        }
    } else {
        return Err("不支持的 DDS 像素格式".into());
    }

    let has_alpha = detect_rgba_has_alpha(&rgba);
    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
            has_alpha,
            hdr_rgba16f: None,
        }],
        format_name: "DDS".to_string(),
        color_info,
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
        is_preview: false,
    })
}

#[inline]
fn extract_mask_u8(px: u32, mask: u32, default_val: u8) -> u8 {
    if mask == 0 {
        return default_val;
    }
    let shift = mask.trailing_zeros();
    let max_v = mask >> shift;
    let v = (px & mask) >> shift;
    if max_v == 255 {
        v as u8
    } else if max_v == 0 {
        default_val
    } else {
        ((v as u64 * 255 + (max_v as u64) / 2) / (max_v as u64)).min(255) as u8
    }
}

thread_local! {
    static TLS_WIC_FACTORY: std::cell::RefCell<Option<IWICImagingFactory>> = const { std::cell::RefCell::new(None) };
}

fn get_thread_wic_factory() -> Result<IWICImagingFactory, String> {
    TLS_WIC_FACTORY.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(ref fac) = *slot {
            return Ok(fac.clone());
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WIC Factory 创建失败: {e}"))?;
            *slot = Some(factory.clone());
            Ok(factory)
        }
    })
}

/// Returns `true` when `bytes` begins with an ISO BMFF `ftyp` box declaring a HEIF / HEIC / AVIF
/// image brand (ISO/IEC 23008-12 / MIAF §7.3.6.7).
///
/// Per MIAF §7.3.6.7 and Windows 11 WIC's HEIF/AV1 codecs, display orientation is controlled by the
/// container's transformative item properties (`irot` / `imir`) which WIC already applies during
/// `GetFrame(0)`. Embedded EXIF `Orientation` tags (e.g. iPhone writing both `irot=270°` and EXIF
/// `Orientation=6`) MUST NOT be applied a second time on top of WIC's decoded pixels.
fn is_heif_or_avif_container(bytes: &[u8]) -> bool {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let raw_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let (brand_start, ftyp_end) = match raw_size {
        0 => (8usize, bytes.len()),
        1 => {
            if bytes.len() < 24 {
                return false;
            }
            let ext_size = u64::from_be_bytes([
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14],
                bytes[15],
            ]);
            if ext_size < 24 {
                return false;
            }
            let end = usize::try_from(ext_size).unwrap_or(bytes.len()).min(bytes.len());
            (16usize, end)
        }
        n if n >= 16 => (8usize, n.min(bytes.len())),
        _ => return false,
    };
    if brand_start + 8 > ftyp_end {
        return false;
    }
    let is_heif_brand = |b: &[u8]| -> bool {
        matches!(
            b,
            b"heic"
                | b"heix"
                | b"hevc"
                | b"hevx"
                | b"heim"
                | b"heis"
                | b"hevm"
                | b"hevs"
                | b"mif1"
                | b"msf1"
                | b"miaf"
                | b"avif"
                | b"avis"
        )
    };
    // Major brand at `brand_start..brand_start+4`, minor version at `+4..+8`, compatible brands follow
    if is_heif_brand(&bytes[brand_start..brand_start + 4]) {
        return true;
    }
    let mut pos = brand_start + 8;
    while pos + 4 <= ftyp_end {
        if is_heif_brand(&bytes[pos..pos + 4]) {
            return true;
        }
        pos += 4;
    }
    false
}

/// Zero-lock, zero-copy Windows 11 WIC decoder using `IWICStream::InitializeFromMemory`
/// (eliminates `SHCreateMemStream` full-file heap duplication; preserves 16-bit float HDR when present).
fn decode_via_wic_memstream(bytes: &[u8], ext: &str, opts: DecodeOptions) -> Result<DecodedImage, String> {
    if bytes.is_empty() || bytes.len() > u32::MAX as usize {
        return Err("WIC 输入大小越界".into());
    }
    let factory = get_thread_wic_factory()?;
    unsafe {
        let wic_stream = factory
            .CreateStream()
            .map_err(|e| format!("WIC Stream 创建失败: {e}"))?;
        wic_stream
            .InitializeFromMemory(bytes)
            .map_err(|e| format!("WIC 零拷贝流初始化失败: {e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&wic_stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("WIC 解码器打开失败: {e}"))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("WIC 获取帧失败: {e}"))?;

        let mut w = 0u32;
        let mut h = 0u32;
        frame
            .GetSize(&mut w, &mut h)
            .map_err(|e| format!("WIC 获取尺寸失败: {e}"))?;
        if w == 0 || h == 0 {
            return Err("WIC 返回空尺寸".into());
        }

        // Preserve true linear floating-point HDR pixels for HDR JXR / floating-point WIC images!
        let native_fmt = frame.GetPixelFormat().ok();
        let is_float_hdr = matches!(
            native_fmt,
            Some(fmt) if fmt == GUID_WICPixelFormat64bppRGBAHalf || fmt == GUID_WICPixelFormat128bppRGBAFloat
        );
        let mut hdr_rgba16f: Option<Vec<u16>> = None;
        if is_float_hdr {
            if let Ok(hdr_conv) = factory.CreateFormatConverter() {
                if hdr_conv
                    .Initialize(
                        &frame,
                        &GUID_WICPixelFormat64bppRGBAHalf,
                        WICBitmapDitherTypeNone,
                        None,
                        0.0,
                        WICBitmapPaletteTypeCustom,
                    )
                    .is_ok()
                {
                    if let Some(stride16) = w.checked_mul(8) {
                        if let Some(total_bytes16) = (stride16 as usize).checked_mul(h as usize) {
                            let mut raw16 = vec![0u8; total_bytes16];
                            if hdr_conv.CopyPixels(std::ptr::null(), stride16, &mut raw16).is_ok() {
                                let u16_buf: Vec<u16> = raw16
                                    .chunks_exact(2)
                                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                                    .collect();
                                hdr_rgba16f = Some(u16_buf);
                            }
                        }
                    }
                }
            }
        }

        let converter = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC FormatConverter 创建失败: {e}"))?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("WIC 像素转换初始化失败: {e}"))?;

        let stride = w.checked_mul(4).ok_or("WIC stride 溢出")?;
        let total = (stride as usize)
            .checked_mul(h as usize)
            .ok_or("WIC 缓冲区溢出")?;
        let mut rgba = vec![0u8; total];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut rgba)
            .map_err(|e| format!("WIC 拷贝像素失败: {e}"))?;

        // Windows 11 WIC's HEIF / AVIF decoders already apply container `irot` / `imir` transforms
        // during `GetFrame(0)`. Per ISO/IEC 23008-12 & MIAF §7.3.6.7, ignore embedded EXIF
        // Orientation for HEIF/AVIF so portrait HEIC/HIF/AVIF photos are never double-rotated.
        let wic_auto_oriented = decoder
            .GetContainerFormat()
            .map(|fmt| fmt == GUID_ContainerFormatHeif)
            .unwrap_or(false)
            || is_heif_or_avif_container(bytes);

        let exif = extract_exif(bytes);
        let (rgba, w, h) = if opts.enable_exif_orient && !wic_auto_oriented {
            if let Some(h16) = hdr_rgba16f.take() {
                let (rh16, _, _) = apply_orientation_u16_rgba(h16, w, h, exif.orientation);
                hdr_rgba16f = Some(rh16);
            }
            apply_orientation(rgba, w, h, exif.orientation)
        } else {
            (rgba, w, h)
        };
        let label = if ext.is_empty() {
            "WIC".to_string()
        } else {
            format!("{} (WIC)", ext.to_ascii_uppercase())
        };
        let color_info = if hdr_rgba16f.is_some() {
            "HDR scRGB (WIC)".to_string()
        } else {
            "sRGB (WIC)".to_string()
        };

        let has_alpha = !matches!(ext, "jpg" | "jpeg" | "jfif" | "jpe" | "jfi" | "bmp" | "dib")
            && detect_rgba_has_alpha(&rgba);
        Ok(DecodedImage {
            width: w,
            height: h,
            frames: vec![DecodedFrame {
                width: w,
                height: h,
                rgba,
                delay_ms: 0,
                has_alpha,
                hdr_rgba16f,
            }],
            format_name: label,
            color_info,
            exif,
            source_bytes: 0,
            decode_ms: 0.0,
            vector_svg_data: None,
            is_preview: false,
        })
    }
}

/// Computes crisp Tier 2 viewport-level preview dimensions `(dst_w, dst_h)` for large images.
/// Returns `None` when the image is already compact (`<= max_edge`) or a readable long strip
/// (`<= 12 MP` with narrow cross-axis) so zero unnecessary downscaling ever occurs.
pub fn compute_preview_dims(orig_w: u32, orig_h: u32, max_edge: u32) -> Option<(u32, u32)> {
    if orig_w == 0 || orig_h == 0 {
        return None;
    }
    let edge_cap = max_edge.clamp(96, 4096);
    let max_d = orig_w.max(orig_h);
    let min_d = orig_w.min(orig_h);
    if max_d <= edge_cap {
        return None;
    }
    // Protect ultra-long strips / webtoons (e.g. 960x9600) from being crushed horizontally!
    if edge_cap >= 512 && max_d > min_d.saturating_mul(3) && min_d <= edge_cap {
        if (orig_w as u64).saturating_mul(orig_h as u64) <= 12_000_000 {
            return None;
        }
        let strip_cap = 4096u32.max(edge_cap);
        if max_d <= strip_cap {
            return None;
        }
        let s = strip_cap as f64 / max_d as f64;
        let dw = ((orig_w as f64 * s).round() as u32).clamp(1, orig_w);
        let dh = ((orig_h as f64 * s).round() as u32).clamp(1, orig_h);
        return if dw >= orig_w && dh >= orig_h {
            None
        } else {
            Some((dw, dh))
        };
    }

    let edge_scale = edge_cap as f64 / max_d as f64;
    let max_pixels = (edge_cap as f64 * edge_cap as f64 * 0.95).max(262_144.0).min(2_400_000.0);
    let area_scale = (max_pixels / ((orig_w as f64) * (orig_h as f64))).sqrt().min(1.0);
    let s = edge_scale.min(area_scale);
    let dw = ((orig_w as f64 * s).round() as u32).clamp(1, orig_w);
    let dh = ((orig_h as f64 * s).round() as u32).clamp(1, orig_h);
    if dw >= orig_w && dh >= orig_h {
        None
    } else {
        Some((dw, dh))
    }
}

/// Inspect PNG chunks ahead of `IDAT` to detect APNG animation (`acTL` > 1 frame) and `iCCP` ICC profiles.
fn png_has_animation_or_icc(bytes: &[u8]) -> (bool, bool) {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return (false, false);
    }
    let mut pos = 8usize;
    let mut is_anim = false;
    let mut has_icc = false;
    let limit = bytes.len().min(262_144);
    while pos + 12 <= limit {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        if ctype == b"IDAT" || ctype == b"IEND" {
            break;
        }
        if ctype == b"acTL" && len >= 4 && pos + 12 <= bytes.len() {
            let nf = u32::from_be_bytes([bytes[pos + 8], bytes[pos + 9], bytes[pos + 10], bytes[pos + 11]]);
            if nf > 1 {
                is_anim = true;
            }
        } else if ctype == b"iCCP" {
            has_icc = true;
        }
        let Some(next) = pos.checked_add(12).and_then(|v| v.checked_add(len)) else {
            break;
        };
        pos = next;
    }
    (is_anim, has_icc)
}

/// Inspect WebP RIFF header for animation (`VP8X` anim flag or `ANIM` chunk).
fn webp_is_animated_container(bytes: &[u8]) -> bool {
    if bytes.len() < 30 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    if &bytes[12..16] == b"VP8X" && bytes.len() >= 21 && (bytes[20] & 0x02) != 0 {
        return true;
    }
    bytes[12..bytes.len().min(4096)].windows(4).any(|w| w == b"ANIM")
}

/// Fast area-averaging straight-RGBA downscaler for non-WIC Tier 2 previews.
fn downscale_rgba_area(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    let sx_step = sw as f32 / dw as f32;
    let sy_step = sh as f32 / dh as f32;
    for y in 0..dh {
        let y0 = ((y as f32) * sy_step).floor() as u32;
        let y1 = (((y + 1) as f32) * sy_step).ceil().min(sh as f32) as u32;
        let y1 = y1.max(y0 + 1).min(sh);
        for x in 0..dw {
            let x0 = ((x as f32) * sx_step).floor() as u32;
            let x1 = (((x + 1) as f32) * sx_step).ceil().min(sw as f32) as u32;
            let x1 = x1.max(x0 + 1).min(sw);
            let mut sr = 0u64;
            let mut sg = 0u64;
            let mut sb = 0u64;
            let mut sa = 0u64;
            let mut cnt = 0u64;
            for sy in y0..y1 {
                let row = (sy as usize) * (sw as usize) * 4;
                for sx in x0..x1 {
                    let i = row + (sx as usize) * 4;
                    sr += src[i] as u64;
                    sg += src[i + 1] as u64;
                    sb += src[i + 2] as u64;
                    sa += src[i + 3] as u64;
                    cnt += 1;
                }
            }
            let di = ((y * dw + x) as usize) * 4;
            let c = cnt.max(1);
            out[di] = ((sr + c / 2) / c) as u8;
            out[di + 1] = ((sg + c / 2) / c) as u8;
            out[di + 2] = ((sb + c / 2) / c) as u8;
            out[di + 3] = ((sa + c / 2) / c) as u8;
        }
    }
    out
}

/// Windows 11 WIC hardware/DCT-scaled fast decoder (`IWICBitmapScaler` + `Fant` area filter).
/// Preserves exact logical `(orig_w, orig_h)` and EXIF/ICC fidelity so upgrading from Tier 2 preview
/// to Tier 3 full-res produces ZERO layout jump and ZERO color shift.
fn decode_via_wic_scaled(
    bytes: &[u8],
    ext: &str,
    max_edge: u32,
    opts: DecodeOptions,
    force_preview: bool,
) -> Result<DecodedImage, String> {
    if bytes.is_empty() || bytes.len() > u32::MAX as usize {
        return Err("WIC 输入大小越界".into());
    }
    let factory = get_thread_wic_factory()?;
    unsafe {
        let wic_stream = factory
            .CreateStream()
            .map_err(|e| format!("WIC Stream 创建失败: {e}"))?;
        wic_stream
            .InitializeFromMemory(bytes)
            .map_err(|e| format!("WIC 零拷贝流初始化失败: {e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&wic_stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("WIC 解码器打开失败: {e}"))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("WIC 获取帧失败: {e}"))?;

        let mut raw_w = 0u32;
        let mut raw_h = 0u32;
        frame
            .GetSize(&mut raw_w, &mut raw_h)
            .map_err(|e| format!("WIC 获取尺寸失败: {e}"))?;
        if raw_w == 0 || raw_h == 0 {
            return Err("WIC 返回空尺寸".into());
        }

        let converter = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC FormatConverter 创建失败: {e}"))?;

        let (dst_w, dst_h, scaled_down) = if let Some((dw, dh)) = compute_preview_dims(raw_w, raw_h, max_edge) {
            let scaler = factory
                .CreateBitmapScaler()
                .map_err(|e| format!("WIC BitmapScaler 创建失败: {e}"))?;
            scaler
                .Initialize(&frame, dw, dh, WICBitmapInterpolationModeFant)
                .map_err(|e| format!("WIC BitmapScaler 初始化失败: {e}"))?;
            converter
                .Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .map_err(|e| format!("WIC 缩放格式转换失败: {e}"))?;
            (dw, dh, true)
        } else {
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .map_err(|e| format!("WIC 像素转换初始化失败: {e}"))?;
            (raw_w, raw_h, false)
        };

        let stride = dst_w.checked_mul(4).ok_or("WIC stride 溢出")?;
        let total = (stride as usize)
            .checked_mul(dst_h as usize)
            .ok_or("WIC 缓冲区溢出")?;
        let mut rgba = vec![0u8; total];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut rgba)
            .map_err(|e| format!("WIC 拷贝像素失败: {e}"))?;

        let wic_auto_oriented = decoder
            .GetContainerFormat()
            .map(|fmt| fmt == GUID_ContainerFormatHeif)
            .unwrap_or(false)
            || is_heif_or_avif_container(bytes);

        let is_jpeg = matches!(ext, "jpg" | "jpeg" | "jfif" | "jpe" | "jfi")
            || (bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF);
        let mut color_info = if is_jpeg || matches!(ext, "png" | "bmp" | "dib" | "tif" | "tiff" | "webp") {
            "sRGB".to_string()
        } else {
            "sRGB (WIC)".to_string()
        };
        if opts.enable_icc && is_jpeg {
            if let Some(icc) = extract_jpeg_icc(bytes) {
                if let Some(lbl) = apply_icc_to_srgb_rgba(&mut rgba, &icc) {
                    color_info = lbl;
                }
            }
        }

        let exif = extract_exif(bytes);
        let (rgba, fw, fh, orig_w, orig_h) = if opts.enable_exif_orient && !wic_auto_oriented {
            let (rot_rgba, rw, rh) = apply_orientation(rgba, dst_w, dst_h, exif.orientation);
            let (ow, oh) = if (5..=8).contains(&exif.orientation) {
                (raw_h, raw_w)
            } else {
                (raw_w, raw_h)
            };
            (rot_rgba, rw, rh, ow, oh)
        } else {
            (rgba, dst_w, dst_h, raw_w, raw_h)
        };

        let format_name = match ext {
            "jpg" | "jpeg" | "jfif" | "jpe" | "jfi" => "JPEG".to_string(),
            "png" => "PNG".to_string(),
            "apng" => "APNG".to_string(),
            "bmp" | "dib" | "rle" => "BMP".to_string(),
            "tif" | "tiff" => "TIFF".to_string(),
            "webp" => "WebP".to_string(),
            "" => if is_jpeg { "JPEG".to_string() } else { "WIC".to_string() },
            other => format!("{} (WIC)", other.to_ascii_uppercase()),
        };
        let has_alpha = !is_jpeg
            && !matches!(ext, "bmp" | "dib" | "rle")
            && detect_rgba_has_alpha(&rgba);

        Ok(DecodedImage {
            width: orig_w,
            height: orig_h,
            frames: vec![DecodedFrame {
                width: fw,
                height: fh,
                rgba,
                delay_ms: 0,
                has_alpha,
                hdr_rgba16f: None,
            }],
            format_name,
            color_info,
            exif,
            source_bytes: bytes.len(),
            decode_ms: 0.0,
            vector_svg_data: None,
            is_preview: force_preview || scaled_down,
        })
    }
}

/// Fast Tier 2 viewport-level preview decoder (`~1440px` crisp display-first image, zero file locks).
/// Images already compact (`<= max_edge`, static) return `is_preview = false` directly (100% full-res in 1 pass!).
pub fn decode_preview_file_unlocked(
    path: &Path,
    max_edge: u32,
    opts: DecodeOptions,
) -> Result<DecodedImage, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    if let Some(ref e) = ext {
        if is_supported_archive_ext(e) {
            let arc = MemoryArchive::open_unlocked(path)
                .map_err(|err| format!("读取压缩包预览失败: {err}"))?;
            if arc.is_empty() {
                return Err("压缩包内未找到支持的图片".into());
            }
            let (entry_name, entry_bytes) = arc
                .read_entry(0)
                .map_err(|err| format!("解压封面预览失败: {err}"))?;
            let entry_ext = Path::new(&entry_name).extension().and_then(|s| s.to_str());
            return decode_preview_bytes(&entry_bytes, entry_ext, max_edge, opts);
        }
    }
    let bytes = read_bytes_unlocked(path).map_err(|e| format!("读取文件失败: {e}"))?;
    decode_preview_bytes(&bytes, ext.as_deref(), max_edge, opts)
}

/// Fast Tier 2 viewport-level preview decoder from raw in-memory bytes (Apple Photos / Win11 Photos pyramid).
pub fn decode_preview_bytes(
    bytes: &[u8],
    ext_hint: Option<&str>,
    max_edge: u32,
    opts: DecodeOptions,
) -> Result<DecodedImage, String> {
    let start = Instant::now();
    let edge = max_edge.clamp(256, 4096);
    let ext = ext_hint.map(|s| s.to_ascii_lowercase());
    let ext_ref = ext.as_deref().unwrap_or("");

    // 1. SVG / SVGZ: direct vector rasterization at viewport size (already 100% razor-sharp full quality!)
    if ext_ref == "svg" || ext_ref == "svgz" || looks_like_svg(bytes) {
        if let Ok(mut img) = decode_svg(bytes, Some(edge)) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 2. GIF: decode ONLY frame 0 for instant scrubbing; mark `is_preview = true` if animated so full playback starts on settle!
    if ext_ref == "gif" || (bytes.len() >= 6 && (&bytes[..6] == b"GIF89a" || &bytes[..6] == b"GIF87a")) {
        if let Ok(dec) = GifDecoder::new(Cursor::new(bytes)) {
            let mut it = dec.into_frames();
            if let Some(Ok(first)) = it.next() {
                let is_anim = it.next().is_some();
                let buf = first.into_buffer();
                let (w, h) = buf.dimensions();
                let raw = buf.into_raw();
                let has_alpha = detect_rgba_has_alpha(&raw);
                let (rgba, fw, fh, scaled) = if let Some((dw, dh)) = compute_preview_dims(w, h, edge) {
                    (downscale_rgba_area(&raw, w, h, dw, dh), dw, dh, true)
                } else {
                    (raw, w, h, false)
                };
                return Ok(DecodedImage {
                    width: w,
                    height: h,
                    frames: vec![DecodedFrame {
                        width: fw,
                        height: fh,
                        rgba,
                        delay_ms: 0,
                        has_alpha,
                        hdr_rgba16f: None,
                    }],
                    format_name: "GIF".to_string(),
                    color_info: "sRGB".to_string(),
                    exif: ExifSummary::default(),
                    source_bytes: bytes.len(),
                    decode_ms: start.elapsed().as_secs_f64() * 1000.0,
                    vector_svg_data: None,
                    is_preview: is_anim || scaled,
                });
            }
        }
    }

    // 3. Camera RAW: extract largest embedded JPEG preview and WIC DCT-scale it in ~4-8ms!
    if is_camera_raw_ext(ext_ref) {
        let mut best_slice: Option<&[u8]> = None;
        let mut i = 0usize;
        while i + 4 < bytes.len() {
            if bytes[i] == 0xFF && bytes[i + 1] == 0xD8 && bytes[i + 2] == 0xFF {
                if let Some(end_rel) = find_jpeg_eoi(&bytes[i..]) {
                    if end_rel > 8192 {
                        let cand = &bytes[i..i + end_rel];
                        if best_slice.map(|b| cand.len() > b.len()).unwrap_or(true) {
                            best_slice = Some(cand);
                        }
                        i += end_rel;
                        continue;
                    }
                }
            }
            i += 1;
        }
        if let Some(jpg_slice) = best_slice {
            if let Ok(mut img) = decode_via_wic_scaled(jpg_slice, "jpg", edge, opts, false) {
                if img.width.max(img.height) >= 480 {
                    let raw_exif = extract_exif(bytes);
                    if opts.enable_exif_orient && raw_exif.orientation != 1 && img.exif.orientation == 1 {
                        let f = &mut img.frames[0];
                        let (rot, nw, nh) = apply_orientation(
                            std::mem::take(&mut f.rgba),
                            f.width,
                            f.height,
                            raw_exif.orientation,
                        );
                        f.rgba = rot;
                        f.width = nw;
                        f.height = nh;
                        if (5..=8).contains(&raw_exif.orientation) {
                            std::mem::swap(&mut img.width, &mut img.height);
                        }
                    }
                    if img.exif.camera.is_none() {
                        img.exif = raw_exif;
                    }
                    img.format_name = format!("RAW ({})", ext_ref.to_ascii_uppercase());
                    img.source_bytes = bytes.len();
                    img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
                    return Ok(img);
                }
            }
        }
        if let Ok(mut img) = decode_via_wic_scaled(bytes, ext_ref, edge, opts, false) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 4. Windows 11 WIC DCT/Fant hardware-scaled fast path (JPEG, HEIC/HEIF/HIF, AVIF, JXR/WDP/HDP, BMP, TIFF, PNG, WebP)
    let is_png = ext_ref == "png" || ext_ref == "apng" || (bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n");
    let is_webp = ext_ref == "webp" || (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP");
    let is_wic_fast = matches!(
        ext_ref,
        "jpg" | "jpeg" | "jfif" | "jpe" | "jfi" | "heic" | "heif" | "hif" | "avif" | "jxr" | "wdp" | "hdp" | "bmp" | "dib" | "tif" | "tiff"
    ) || is_png
        || is_webp
        || (bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF)
        || is_heif_or_avif_container(bytes);

    if is_wic_fast {
        let (png_anim, png_has_icc) = if is_png {
            png_has_animation_or_icc(bytes)
        } else {
            (false, false)
        };
        let webp_anim = if is_webp {
            webp_is_animated_container(bytes)
        } else {
            false
        };
        // For PNGs with embedded ICC profiles and small byte size, let `decode_png_or_apng` preserve exact ICC directly;
        // for huge ICC PNGs or normal PNG/JPEG/HEIC/AVIF/TIFF/WebP, WIC scales straight to viewport size in milliseconds!
        let skip_wic = is_png && png_has_icc && opts.enable_icc && bytes.len() < 1_500_000;
        if !skip_wic {
            if let Ok(mut img) = decode_via_wic_scaled(bytes, ext_ref, edge, opts, png_anim || webp_anim) {
                img.source_bytes = bytes.len();
                img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
                return Ok(img);
            }
        }
    }

    // 5. Fallback for niche formats (PSD, PSB, JXL, EXR, HDR, DDS, TGA, QOI, PNM, ICO/CUR, FF)
    let mut img = decode_bytes_with_opts(bytes, ext_hint, Some(edge), opts)?;
    if img.frames.len() == 1 {
        if let Some((dw, dh)) = compute_preview_dims(img.width, img.height, edge) {
            let f = &mut img.frames[0];
            f.rgba = downscale_rgba_area(&f.rgba, f.width, f.height, dw, dh);
            f.width = dw;
            f.height = dh;
            img.is_preview = true;
        }
    }
    img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
    Ok(img)
}

/// Fast pure-in-memory squircle thumbnail decoder (zero file locks, zero disk cache).
pub fn decode_thumbnail_file_unlocked(
    path: &Path,
    thumb_size: u32,
    opts: DecodeOptions,
) -> Result<DecodedThumb, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    if let Some(ref e) = ext {
        if is_supported_archive_ext(e) {
            let arc = MemoryArchive::open_unlocked(path)
                .map_err(|err| format!("读取压缩包缩略图失败: {err}"))?;
            if arc.is_empty() {
                return Err("压缩包无图片".into());
            }
            let (entry_name, entry_bytes) = arc
                .read_entry(0)
                .map_err(|err| format!("解压缩略图封面失败: {err}"))?;
            let entry_ext = Path::new(&entry_name).extension().and_then(|s| s.to_str());
            return decode_thumbnail_bytes(&entry_bytes, entry_ext, thumb_size, opts);
        }
    }
    let bytes = read_bytes_unlocked(path).map_err(|e| format!("读取缩略图文件失败: {e}"))?;
    decode_thumbnail_bytes(&bytes, ext.as_deref(), thumb_size, opts)
}

/// Fast pure-in-memory squircle thumbnail builder from raw image bytes.
pub fn decode_thumbnail_bytes(
    bytes: &[u8],
    ext_hint: Option<&str>,
    thumb_size: u32,
    opts: DecodeOptions,
) -> Result<DecodedThumb, String> {
    let sz = thumb_size.clamp(48, 256);
    let ext = ext_hint.map(|s| s.to_ascii_lowercase());
    let ext_ref = ext.as_deref().unwrap_or("");

    // Fast path 1: SVG / SVGZ directly at thumbnail size (~0.4ms)
    if ext_ref == "svg" || ext_ref == "svgz" || looks_like_svg(bytes) {
        if let Ok(img) = decode_svg(bytes, Some(sz * 3)) {
            if let Some(f) = img.frames.first() {
                return Ok(build_uncropped_thumb(&f.rgba, f.width, f.height, sz));
            }
        }
    }

    // Fast path 2: GIF first frame only (avoids decoding 100+ frames!)
    if ext_ref == "gif" || (bytes.len() >= 6 && (&bytes[..6] == b"GIF89a" || &bytes[..6] == b"GIF87a")) {
        if let Ok(dec) = GifDecoder::new(Cursor::new(bytes)) {
            if let Some(Ok(first)) = dec.into_frames().next() {
                let buf = first.into_buffer();
                let (w, h) = buf.dimensions();
                return Ok(build_uncropped_thumb(&buf.into_raw(), w, h, sz));
            }
        }
    }

    // Fast path 3: Camera RAW fast embedded JPEG thumbnail (even 160x120 IFD1 preview -> < 0.3ms!)
    if is_camera_raw_ext(ext_ref) {
        if let Some(img) = decode_raw_fast_thumb_preview(bytes, opts) {
            if let Some(f) = img.frames.first() {
                return Ok(build_uncropped_thumb(&f.rgba, f.width, f.height, sz));
            }
        }
    }

    // Fast path 4: Windows 11 WIC direct DCT/Fant scaled decode for JPEG/HEIC/AVIF/PNG/TIFF/BMP/JXR (4-6x faster!)
    let is_wic_thumb = matches!(
        ext_ref,
        "jpg" | "jpeg" | "jfif" | "jpe" | "jfi" | "heic" | "heif" | "hif" | "avif" | "jxr" | "wdp" | "hdp" | "png" | "apng" | "bmp" | "dib" | "tif" | "tiff" | "webp"
    ) || (bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF)
        || is_heif_or_avif_container(bytes);
    if is_wic_thumb {
        if let Ok(img) = decode_via_wic_scaled(bytes, ext_ref, (sz * 2).max(160), opts, true) {
            if let Some(f) = img.frames.first() {
                return Ok(build_uncropped_thumb(&f.rgba, f.width, f.height, sz));
            }
        }
    }

    let img = decode_bytes_with_opts(bytes, ext_hint, Some(sz * 3), opts)?;
    let f = img.frames.first().ok_or_else(|| "无有效帧".to_string())?;
    Ok(build_uncropped_thumb(&f.rgba, f.width, f.height, sz))
}

/// Crisp, uncropped, sharp-cornered premultiplied BGRA8 thumbnail for Windows Explorer (`IThumbnailProvider`).
/// Fits proportionally inside `cx x cx` (`16..=1024`) with true alpha transparency and ZERO artificial corner rounding.
pub fn decode_shell_thumbnail_bytes(
    bytes: &[u8],
    ext_hint: Option<&str>,
    cx: u32,
) -> Result<DecodedThumb, String> {
    let box_edge = cx.clamp(16, 1024);
    let opts = DecodeOptions::default();
    let ext = ext_hint.map(|s| s.to_ascii_lowercase());
    let ext_ref = ext.as_deref().unwrap_or("");

    // Fast path 1: SVG / SVGZ rasterized directly at Explorer requested cx for razor-sharp vectors
    if ext_ref == "svg" || ext_ref == "svgz" || looks_like_svg(bytes) {
        if let Ok(img) = decode_svg(bytes, Some(box_edge)) {
            if let Some(f) = img.frames.first() {
                return Ok(build_shell_thumb(&f.rgba, f.width, f.height, box_edge));
            }
        }
    }

    // Fast path 2: GIF first frame only
    if ext_ref == "gif" || (bytes.len() >= 6 && (&bytes[..6] == b"GIF89a" || &bytes[..6] == b"GIF87a")) {
        if let Ok(dec) = GifDecoder::new(Cursor::new(bytes)) {
            if let Some(Ok(first)) = dec.into_frames().next() {
                let buf = first.into_buffer();
                let (w, h) = buf.dimensions();
                return Ok(build_shell_thumb(&buf.into_raw(), w, h, box_edge));
            }
        }
    }

    // Fast path 3: Camera RAW fast embedded preview
    if is_camera_raw_ext(ext_ref) {
        if let Some(img) = decode_raw_fast_thumb_preview(bytes, opts) {
            if let Some(f) = img.frames.first() {
                return Ok(build_shell_thumb(&f.rgba, f.width, f.height, box_edge));
            }
        }
    }

    match decode_bytes_with_opts(bytes, ext_hint, Some(box_edge), opts) {
        Ok(img) => {
            let f = img.frames.first().ok_or_else(|| "无有效帧".to_string())?;
            Ok(build_shell_thumb(&f.rgba, f.width, f.height, box_edge))
        }
        Err(err) => {
            if ext_ref.is_empty() {
                if let Some(img) = decode_raw_fast_thumb_preview(bytes, opts) {
                    if let Some(f) = img.frames.first() {
                        return Ok(build_shell_thumb(&f.rgba, f.width, f.height, box_edge));
                    }
                }
            }
            Err(err)
        }
    }
}

fn build_shell_thumb(rgba: &[u8], src_w: u32, src_h: u32, box_edge: u32) -> DecodedThumb {
    let sw = src_w.max(1);
    let sh = src_h.max(1);
    let max_dim = sw.max(sh);

    if max_dim > box_edge {
        // High-quality area-averaged downsample preserving exact aspect ratio and true alpha (sharp rectangular corners)
        let scale = box_edge as f32 / max_dim as f32;
        let dst_w = (sw as f32 * scale).round().clamp(1.0, box_edge as f32) as u32;
        let dst_h = (sh as f32 * scale).round().clamp(1.0, box_edge as f32) as u32;
        let sw_f = sw as f32;
        let sh_f = sh as f32;
        let dw_f = dst_w as f32;
        let dh_f = dst_h as f32;
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

        for dy in 0..dst_h {
            let v0 = (dy as f32 / dh_f).clamp(0.0, 1.0);
            let v1 = ((dy + 1) as f32 / dh_f).clamp(0.0, 1.0);
            let sy0 = (v0 * sh_f).floor().clamp(0.0, (sh_f - 1.0).max(0.0)) as u32;
            let sy1 = (v1 * sh_f).ceil().clamp((sy0 as f32 + 1.0).min(sh_f), sh_f) as u32;
            let step_y = ((sy1 - sy0) / 4).max(1);

            for dx in 0..dst_w {
                let u0 = (dx as f32 / dw_f).clamp(0.0, 1.0);
                let u1 = ((dx + 1) as f32 / dw_f).clamp(0.0, 1.0);
                let sx0 = (u0 * sw_f).floor().clamp(0.0, (sw_f - 1.0).max(0.0)) as u32;
                let sx1 = (u1 * sw_f).ceil().clamp((sx0 as f32 + 1.0).min(sw_f), sw_f) as u32;
                let step_x = ((sx1 - sx0) / 4).max(1);

                let mut sr = 0.0f32;
                let mut sg = 0.0f32;
                let mut sb = 0.0f32;
                let mut sa = 0.0f32;
                let mut cnt = 0.0f32;
                let mut sy = sy0;
                while sy < sy1 {
                    let mut sx = sx0;
                    while sx < sx1 {
                        let si = ((sy * sw + sx) as usize) * 4;
                        if si + 4 <= rgba.len() {
                            let pa = rgba[si + 3] as f32 / 255.0;
                            sr += rgba[si] as f32 * pa;
                            sg += rgba[si + 1] as f32 * pa;
                            sb += rgba[si + 2] as f32 * pa;
                            sa += pa;
                            cnt += 1.0;
                        }
                        sx += step_x;
                    }
                    sy += step_y;
                }
                if cnt > 0.0 {
                    let final_a = (sa / cnt).clamp(0.0, 1.0);
                    let (img_r, img_g, img_b) = if sa > 1e-4 {
                        (sr / sa, sg / sa, sb / sa)
                    } else {
                        (0.0, 0.0, 0.0)
                    };
                    let di = ((dy * dst_w + dx) as usize) * 4;
                    out[di] = (img_b * final_a + 0.5).clamp(0.0, 255.0) as u8;
                    out[di + 1] = (img_g * final_a + 0.5).clamp(0.0, 255.0) as u8;
                    out[di + 2] = (img_r * final_a + 0.5).clamp(0.0, 255.0) as u8;
                    out[di + 3] = (final_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        }
        DecodedThumb {
            width: dst_w,
            height: dst_h,
            bgra_premul: out,
        }
    } else if max_dim <= 64 && box_edge > max_dim {
        // Crisp nearest-neighbor upscale (up to 4x) for small cursors/icons (e.g. 32x32 .cur)
        let scale = (box_edge as f32 / max_dim as f32).min(4.0).max(1.0);
        let dst_w = (sw as f32 * scale).round().clamp(1.0, box_edge as f32) as u32;
        let dst_h = (sh as f32 * scale).round().clamp(1.0, box_edge as f32) as u32;
        let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
        for dy in 0..dst_h {
            let sy = (((dy as u64) * (sh as u64)) / (dst_h as u64)).min((sh - 1) as u64) as u32;
            for dx in 0..dst_w {
                let sx = (((dx as u64) * (sw as u64)) / (dst_w as u64)).min((sw - 1) as u64) as u32;
                let si = ((sy * sw + sx) as usize) * 4;
                if si + 4 <= rgba.len() {
                    let a = rgba[si + 3] as u32;
                    let di = ((dy * dst_w + dx) as usize) * 4;
                    out[di] = ((rgba[si + 2] as u32 * a + 127) / 255) as u8;
                    out[di + 1] = ((rgba[si + 1] as u32 * a + 127) / 255) as u8;
                    out[di + 2] = ((rgba[si] as u32 * a + 127) / 255) as u8;
                    out[di + 3] = a as u8;
                }
            }
        }
        DecodedThumb {
            width: dst_w,
            height: dst_h,
            bgra_premul: out,
        }
    } else {
        // 1:1 native copy with RGBA -> premultiplied BGRA
        let mut out = vec![0u8; (sw as usize) * (sh as usize) * 4];
        let px_count = (sw as usize) * (sh as usize);
        for i in 0..px_count {
            let si = i * 4;
            if si + 4 <= rgba.len() {
                let a = rgba[si + 3] as u32;
                out[si] = ((rgba[si + 2] as u32 * a + 127) / 255) as u8;
                out[si + 1] = ((rgba[si + 1] as u32 * a + 127) / 255) as u8;
                out[si + 2] = ((rgba[si] as u32 * a + 127) / 255) as u8;
                out[si + 3] = a as u8;
            }
        }
        DecodedThumb {
            width: sw,
            height: sh,
            bgra_premul: out,
        }
    }
}

/// Fast RAW embedded JPEG scanner accepting small >= 2KB previews (like 160x120) for instant thumbnails.
fn decode_raw_fast_thumb_preview(bytes: &[u8], opts: DecodeOptions) -> Option<DecodedImage> {
    let mut best_small: Option<&[u8]> = None;
    let mut i = 0usize;
    while i + 4 < bytes.len() {
        if bytes[i] == 0xFF && bytes[i + 1] == 0xD8 && bytes[i + 2] == 0xFF {
            if let Some(end_rel) = find_jpeg_eoi(&bytes[i..]) {
                if end_rel >= 2048 {
                    let cand = &bytes[i..i + end_rel];
                    // Prefer compact preview between 2KB..220KB for ultra-fast decode; fallback to smallest >= 2KB
                    let take = match best_small {
                        None => true,
                        Some(prev) => {
                            let prev_ideal = prev.len() >= 12_000 && prev.len() <= 220_000;
                            let cand_ideal = cand.len() >= 12_000 && cand.len() <= 220_000;
                            (cand_ideal && !prev_ideal)
                                || (cand_ideal == prev_ideal && cand.len() < prev.len())
                        }
                    };
                    if take {
                        best_small = Some(cand);
                    }
                    i += end_rel;
                    continue;
                }
            }
        }
        i += 1;
    }

    let jpeg_bytes = best_small?;
    let mut decoded = decode_via_image_crate(jpeg_bytes, "jpg", opts).ok()?;
    let raw_exif = extract_exif(bytes);
    if opts.enable_exif_orient && raw_exif.orientation != 1 && decoded.exif.orientation == 1 {
        let f = &mut decoded.frames[0];
        let (rot, nw, nh) = apply_orientation(
            std::mem::take(&mut f.rgba),
            f.width,
            f.height,
            raw_exif.orientation,
        );
        f.rgba = rot;
        f.width = nw;
        f.height = nh;
        decoded.width = nw;
        decoded.height = nh;
    }
    Some(decoded)
}

/// High-quality area-sampled uncropped premultiplied BGRA8 thumbnail preserving the exact
/// original aspect ratio and true alpha transparency, with gentle SDF anti-aliased corner rounding.
fn build_uncropped_thumb(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    target_h: u32,
) -> DecodedThumb {
    let sw = src_w.max(1) as f32;
    let sh = src_h.max(1) as f32;
    let box_h = target_h.clamp(48, 256) as f32;
    let box_w = (box_h * 2.35).round();
    let scale = (box_w / sw).min(box_h / sh);
    let dst_w = (sw * scale).round().clamp(8.0, box_w) as u32;
    let dst_h = (sh * scale).round().clamp(8.0, box_h) as u32;

    let dw_f = dst_w as f32;
    let dh_f = dst_h as f32;
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    let min_side = dw_f.min(dh_f);
    let rad = (min_side * 0.11).clamp(2.5, 11.0).min(min_side * 0.45);
    let half_w = dw_f * 0.5;
    let half_h = dh_f * 0.5;
    let inner_hw = (half_w - rad).max(0.0);
    let inner_hh = (half_h - rad).max(0.0);

    for dy in 0..dst_h {
        let py = dy as f32 + 0.5;
        let ry = (py - half_h).abs() - inner_hh;
        let v0 = (dy as f32 / dh_f).clamp(0.0, 1.0);
        let v1 = ((dy + 1) as f32 / dh_f).clamp(0.0, 1.0);
        let sy0 = (v0 * sh).floor().clamp(0.0, (sh - 1.0).max(0.0)) as u32;
        let sy1 = (v1 * sh).ceil().clamp((sy0 as f32 + 1.0).min(sh), sh) as u32;
        let step_y = ((sy1 - sy0) / 4).max(1);

        for dx in 0..dst_w {
            let px = dx as f32 + 0.5;
            let rx = (px - half_w).abs() - inner_hw;
            let qx = rx.max(0.0);
            let qy = ry.max(0.0);
            let sdf = (qx * qx + qy * qy).sqrt() + rx.max(ry).min(0.0) - rad;
            let corner_cov = (0.5 - sdf).clamp(0.0, 1.0);
            if corner_cov <= 0.001 {
                continue;
            }

            let u0 = (dx as f32 / dw_f).clamp(0.0, 1.0);
            let u1 = ((dx + 1) as f32 / dw_f).clamp(0.0, 1.0);
            let sx0 = (u0 * sw).floor().clamp(0.0, (sw - 1.0).max(0.0)) as u32;
            let sx1 = (u1 * sw).ceil().clamp((sx0 as f32 + 1.0).min(sw), sw) as u32;
            let step_x = ((sx1 - sx0) / 4).max(1);

            // Area-average up to 4x4 grid inside source footprint for crisp anti-aliased thumbnails
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            let mut sa = 0.0f32;
            let mut cnt = 0.0f32;
            let mut sy = sy0;
            while sy < sy1 {
                let mut sx = sx0;
                while sx < sx1 {
                    let si = ((sy * src_w + sx) as usize) * 4;
                    if si + 4 <= rgba.len() {
                        let pa = rgba[si + 3] as f32 / 255.0;
                        sr += rgba[si] as f32 * pa;
                        sg += rgba[si + 1] as f32 * pa;
                        sb += rgba[si + 2] as f32 * pa;
                        sa += pa;
                        cnt += 1.0;
                    }
                    sx += step_x;
                }
                sy += step_y;
            }
            if cnt > 0.0 {
                let img_a = (sa / cnt).clamp(0.0, 1.0);
                let (img_r, img_g, img_b) = if sa > 1e-4 {
                    (sr / sa, sg / sa, sb / sa)
                } else {
                    (0.0, 0.0, 0.0)
                };
                let final_a = (img_a * corner_cov).clamp(0.0, 1.0);
                let di = ((dy * dst_w + dx) as usize) * 4;
                out[di] = (img_b * final_a + 0.5).clamp(0.0, 255.0) as u8;
                out[di + 1] = (img_g * final_a + 0.5).clamp(0.0, 255.0) as u8;
                out[di + 2] = (img_r * final_a + 0.5).clamp(0.0, 255.0) as u8;
                out[di + 3] = (final_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }

    DecodedThumb {
        width: dst_w,
        height: dst_h,
        bgra_premul: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_region_rasterizer_stays_razor_sharp_at_8x_zoom() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
            <rect width="100" height="100" fill="#000000"/>
            <line x1="0" y1="0" x2="100" y2="100" stroke="#ffffff" stroke-width="2"/>
        </svg>"##;
        let base = decode_bytes(svg, Some("svg"), None).expect("decode svg");
        assert!(base.vector_svg_data.is_some());

        // Render central 12.5% x 12.5% crop (equivalent to 8x magnification of 1024px) at 256x256
        let patch = rasterize_svg_region(svg, [0.4375, 0.4375, 0.5625, 0.5625], 256, 256)
            .expect("rasterize 8x patch");
        assert_eq!(patch.width, 256);
        assert_eq!(patch.height, 256);
        // Diagonal center pixel (128,128) must be pure white, while off-diagonal (128,60) must be pure black
        let diag = ((128 * 256 + 128) * 4) as usize;
        let bg = ((60 * 256 + 128) * 4) as usize;
        assert!(patch.rgba[diag] >= 245, "diagonal should be sharp white");
        assert!(patch.rgba[bg] <= 10, "background should be pure black");
    }

    #[test]
    fn uncropped_thumbnail_preserves_landscape_and_portrait_aspect_and_edges() {
        // 16:10 landscape (960x600) with distinct left red strip and right blue strip
        let svg_land = br##"<svg xmlns="http://www.w3.org/2000/svg" width="960" height="600" viewBox="0 0 960 600">
            <rect x="0" y="0" width="120" height="600" fill="#ff0000"/>
            <rect x="120" y="0" width="720" height="600" fill="#22cc55"/>
            <rect x="840" y="0" width="120" height="600" fill="#0044ff"/>
        </svg>"##;
        let thumb_l = decode_thumbnail_bytes(svg_land, Some("svg"), 112, DecodeOptions::default())
            .expect("decode landscape thumb");
        assert_eq!(thumb_l.height, 112);
        assert!(thumb_l.width > 170 && thumb_l.width < 185, "expected ~179px width, got {}", thumb_l.width);
        let aspect_l = thumb_l.width as f32 / thumb_l.height as f32;
        assert!((aspect_l - 1.6).abs() < 0.03, "aspect {aspect_l} drifted from 1.6");
        assert_eq!(thumb_l.bgra_premul.len(), (thumb_l.width * thumb_l.height * 4) as usize);
        assert_eq!(thumb_l.bgra_premul[3], 0, "top-left corner outside rounded mask must be transparent");
        // Verify uncropped left red edge and right blue edge are BOTH preserved in thumbnail!
        let mid_y = thumb_l.height / 2;
        let left_px = ((mid_y * thumb_l.width + 6) * 4) as usize;
        let right_px = ((mid_y * thumb_l.width + (thumb_l.width - 7)) * 4) as usize;
        assert!(thumb_l.bgra_premul[left_px + 2] > 200 && thumb_l.bgra_premul[left_px] < 40, "left red edge must not be cropped");
        assert!(thumb_l.bgra_premul[right_px] > 200 && thumb_l.bgra_premul[right_px + 2] < 40, "right blue edge must not be cropped");

        // 10:16 portrait (600x960)
        let svg_port = br##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="960" viewBox="0 0 600 960">
            <rect width="600" height="960" fill="#ff3366"/>
        </svg>"##;
        let thumb_p = decode_thumbnail_bytes(svg_port, Some("svg"), 112, DecodeOptions::default())
            .expect("decode portrait thumb");
        assert_eq!(thumb_p.height, 112);
        assert!(thumb_p.width < thumb_p.height && thumb_p.width >= 66 && thumb_p.width <= 74, "expected ~70px width, got {}", thumb_p.width);
    }

    #[test]
    fn shell_thumbnail_decodes_stream_without_extension_and_keeps_sharp_corners() {
        // 1. Opaque SVG decoded with ext_hint = None -> sharp rectangular corners (top-left alpha == 255)
        let svg_opaque = br##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200" viewBox="0 0 320 200">
            <rect width="320" height="200" fill="#22aa66"/>
        </svg>"##;
        let t_svg = decode_shell_thumbnail_bytes(svg_opaque, None, 256).expect("shell svg no-ext");
        assert_eq!(t_svg.width, 256);
        assert_eq!(t_svg.height, 160);
        assert_eq!(t_svg.bgra_premul[3], 255, "opaque shell thumb must keep sharp top-left corner");

        // 2. Transparent SVG decoded with ext_hint = None -> preserves true alpha transparency
        let svg_alpha = br##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">
            <circle cx="64" cy="64" r="40" fill="#ff3366"/>
        </svg>"##;
        let t_alpha = decode_shell_thumbnail_bytes(svg_alpha, None, 256).expect("shell alpha svg");
        assert_eq!(t_alpha.bgra_premul[3], 0, "transparent SVG corner must remain transparent");
        let center_i = ((t_alpha.height / 2 * t_alpha.width + t_alpha.width / 2) * 4) as usize;
        assert_eq!(t_alpha.bgra_premul[center_i + 3], 255, "SVG circle center must be opaque");

        // 3. Uncompressed 32-bit TGA (no magic header!) decoded with ext_hint = None
        let mut tga = vec![0u8; 18 + 16 * 12 * 4];
        tga[2] = 2; // uncompressed true-color
        tga[12..14].copy_from_slice(&16u16.to_le_bytes());
        tga[14..16].copy_from_slice(&12u16.to_le_bytes());
        tga[16] = 32; // 32 bpp BGRA
        tga[17] = 0x28; // top-left origin + 8-bit alpha
        for px in tga[18..].chunks_exact_mut(4) {
            px[0] = 0xEE;
            px[1] = 0x77;
            px[2] = 0x22;
            px[3] = 0xFF;
        }
        let t_tga = decode_shell_thumbnail_bytes(&tga, None, 128).expect("shell tga no-ext");
        assert_eq!(t_tga.width, 64); // 16 * 4 crisp small-image scale
        assert_eq!(t_tga.height, 48);
        assert_eq!(t_tga.bgra_premul[3], 255);

        // 4. QOI & PPM & Farbfeld decoded with ext_hint = None
        let ppm = b"P6\n100 80\n255\n"
            .iter()
            .copied()
            .chain(std::iter::repeat([10u8, 120, 240]).take(100 * 80).flatten())
            .collect::<Vec<u8>>();
        let t_ppm = decode_shell_thumbnail_bytes(&ppm, None, 256).expect("shell ppm no-ext");
        assert_eq!((t_ppm.width, t_ppm.height), (100, 80));
        assert_eq!(t_ppm.bgra_premul[3], 255);

        let mut ff = b"farbfeld".to_vec();
        ff.extend_from_slice(&80u32.to_be_bytes());
        ff.extend_from_slice(&60u32.to_be_bytes());
        for _ in 0..(80 * 60) {
            ff.extend_from_slice(&[0xFF, 0xFF, 0x40, 0x00, 0x20, 0x00, 0xFF, 0xFF]);
        }
        let t_ff = decode_shell_thumbnail_bytes(&ff, None, 256).expect("shell ff no-ext");
        assert_eq!((t_ff.width, t_ff.height), (80, 60));
        assert_eq!(t_ff.bgra_premul[3], 255);
    }

    #[test]
    fn jpeg_eoi_skips_nested_exif_app1_thumbnail_and_byte_stuffing() {
        // Synthetic JPEG with APP1 containing an embedded FF D8 ... FF D9 thumbnail,
        // followed by SOS + entropy data containing FF 00 stuffing + true final FF D9.
        let mut jpg = vec![0xFF, 0xD8];
        // APP1 segment: length = 2 + 12 = 14 bytes containing nested FF D8 .. FF D9!
        let app1_payload = [b'E', b'x', b'i', b'f', 0, 0, 0xFF, 0xD8, 0x11, 0x22, 0xFF, 0xD9];
        jpg.extend_from_slice(&[0xFF, 0xE1]);
        jpg.extend_from_slice(&((app1_payload.len() + 2) as u16).to_be_bytes());
        jpg.extend_from_slice(&app1_payload);
        // SOS segment: length = 4 bytes (2 bytes payload)
        jpg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x04, 0x01, 0x02]);
        // Entropy-coded data with FF 00 byte-stuffing and RST0 marker FF D0
        jpg.extend_from_slice(&[0xAA, 0xFF, 0x00, 0xBB, 0xFF, 0xD0, 0xCC]);
        // True EOI
        jpg.extend_from_slice(&[0xFF, 0xD9]);
        let expected_len = jpg.len();
        jpg.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);

        assert_eq!(find_jpeg_eoi(&jpg), Some(expected_len));
    }

    #[test]
    fn malformed_psd_dimension_overflow_returns_err_cleanly() {
        let mut bad = vec![0u8; 64];
        bad[..4].copy_from_slice(b"8BPS");
        bad[4..6].copy_from_slice(&1u16.to_be_bytes());
        bad[12..14].copy_from_slice(&4u16.to_be_bytes());
        bad[14..18].copy_from_slice(&65000u32.to_be_bytes());
        bad[18..22].copy_from_slice(&65000u32.to_be_bytes());
        bad[22..24].copy_from_slice(&8u16.to_be_bytes());
        bad[24..26].copy_from_slice(&3u16.to_be_bytes());
        assert!(decode_psd(&bad).is_err());
    }

    #[test]
    fn heif_and_avif_isobmff_container_detection() {
        // iPhone HEIC header (`heic` major + `mif1`, `miaf` compatible brands)
        let heic = b"\x00\x00\x00\x20ftypheic\x00\x00\x00\x00mif1MiHEMiPrmiaf";
        assert!(is_heif_or_avif_container(heic));

        // Canon/Sony 10-bit HIF (`mif1` major + `heix` compatible)
        let hif = b"\x00\x00\x00\x18ftypmif1\x00\x00\x00\x00heixmiaf";
        assert!(is_heif_or_avif_container(hif));

        // AVIF & animated AVIFS
        let avif = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1miaf";
        assert!(is_heif_or_avif_container(avif));
        let avif_compat_only = b"\x00\x00\x00\x18ftypisom\x00\x00\x00\x00iso2avis";
        assert!(is_heif_or_avif_container(avif_compat_only));

        // 64-bit extended box size (`size == 1`)
        let mut ext64 = Vec::new();
        ext64.extend_from_slice(&1u32.to_be_bytes());
        ext64.extend_from_slice(b"ftyp");
        ext64.extend_from_slice(&28u64.to_be_bytes());
        ext64.extend_from_slice(b"heic");
        ext64.extend_from_slice(&0u32.to_be_bytes());
        ext64.extend_from_slice(b"mif1");
        assert!(is_heif_or_avif_container(&ext64));

        // Canon CR3 RAW & MP4 video MUST NOT match (so CR3 EXIF orientation is never skipped)
        let cr3 = b"\x00\x00\x00\x18ftypcrx \x00\x00\x00\x01crx isom";
        assert!(!is_heif_or_avif_container(cr3));
        let mp4 = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isommp41";
        assert!(!is_heif_or_avif_container(mp4));

        // Non-ISOBMFF & truncated inputs
        assert!(!is_heif_or_avif_container(b"\xFF\xD8\xFF\xE1\x00\x10Exif\x00\x00"));
        assert!(!is_heif_or_avif_container(b"\x00\x00\x00\x08ftyp"));
        assert!(!is_heif_or_avif_container(&[]));
    }

    #[test]
    fn wic_non_heif_jpeg_still_applies_exif_orientation() {
        // Build a minimal 8x4 JPEG with EXIF Orientation=6 (Rotate 90 CW -> 4x8) and decode
        // directly through `decode_via_wic_memstream` to verify non-HEIF WIC codecs still rotate.
        let img = image::RgbImage::from_fn(8, 4, |x, _y| {
            if x < 4 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let mut raw_jpg = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut raw_jpg, ImageFormat::Jpeg)
            .expect("encode jpeg");
        let base = raw_jpg.into_inner();
        assert_eq!(&base[..2], &[0xFF, 0xD8]);

        // Inject APP1 Exif segment with Big-Endian TIFF IFD0 Orientation=6 right after SOI
        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(b"MM\x00*");
        app1.extend_from_slice(&8u32.to_be_bytes()); // IFD0 offset
        app1.extend_from_slice(&1u16.to_be_bytes()); // 1 entry
        app1.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation
        app1.extend_from_slice(&3u16.to_be_bytes()); // SHORT
        app1.extend_from_slice(&1u32.to_be_bytes()); // count
        app1.extend_from_slice(&6u16.to_be_bytes()); // Rotate 90 CW
        app1.extend_from_slice(&0u16.to_be_bytes());
        app1.extend_from_slice(&0u32.to_be_bytes()); // next IFD

        let mut jpg_with_exif = Vec::with_capacity(base.len() + app1.len() + 4);
        jpg_with_exif.extend_from_slice(&base[..2]);
        jpg_with_exif.extend_from_slice(&[0xFF, 0xE1]);
        jpg_with_exif.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        jpg_with_exif.extend_from_slice(&app1);
        jpg_with_exif.extend_from_slice(&base[2..]);

        let decoded = decode_via_wic_memstream(&jpg_with_exif, "jpg", DecodeOptions::default())
            .expect("WIC decode jpeg");
        assert_eq!(decoded.exif.orientation, 6);
        assert_eq!((decoded.width, decoded.height), (4, 8));
    }

    #[test]
    fn preview_dims_preserves_small_and_long_strips_while_scaling_large_photos() {
        // Small images never downscale (single pass -> 100% full-res!)
        assert_eq!(compute_preview_dims(1280, 854, 1440), None);
        assert_eq!(compute_preview_dims(1440, 960, 1440), None);
        // Ultra-long webtoon strip (960x9600 <= 12MP) stays full-res so text never blurs
        assert_eq!(compute_preview_dims(960, 9600, 1440), None);
        // Standard 24MP 3:2 photo scales cleanly to crisp 1440x960 viewport preview
        assert_eq!(compute_preview_dims(6000, 4000, 1440), Some((1440, 960)));
        // Portrait 12MP phone photo scales to 1080x1440
        assert_eq!(compute_preview_dims(3024, 4032, 1440), Some((1080, 1440)));
    }

    #[test]
    fn wic_scaled_preview_preserves_orig_dims_orientation_and_upgrades_cleanly() {
        let img = image::RgbImage::from_fn(2400, 1600, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 120])
        });
        let mut raw_jpg = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut raw_jpg, ImageFormat::Jpeg)
            .expect("encode 2400x1600 jpeg");
        let base = raw_jpg.into_inner();

        // Inject EXIF Orientation=6 (Rotate 90 CW -> oriented logical 1600x2400)
        let mut app1 = Vec::new();
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(b"MM\x00*");
        app1.extend_from_slice(&8u32.to_be_bytes());
        app1.extend_from_slice(&1u16.to_be_bytes());
        app1.extend_from_slice(&0x0112u16.to_be_bytes());
        app1.extend_from_slice(&3u16.to_be_bytes());
        app1.extend_from_slice(&1u32.to_be_bytes());
        app1.extend_from_slice(&6u16.to_be_bytes());
        app1.extend_from_slice(&0u16.to_be_bytes());
        app1.extend_from_slice(&0u32.to_be_bytes());

        let mut jpg = Vec::with_capacity(base.len() + app1.len() + 4);
        jpg.extend_from_slice(&base[..2]);
        jpg.extend_from_slice(&[0xFF, 0xE1]);
        jpg.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        jpg.extend_from_slice(&app1);
        jpg.extend_from_slice(&base[2..]);

        let preview = decode_preview_bytes(&jpg, Some("jpg"), 1440, DecodeOptions::default())
            .expect("preview decode");
        assert!(preview.is_preview, "2400px photo should decode as Tier 2 preview");
        assert_eq!((preview.width, preview.height), (1600, 2400), "logical dims must match oriented original");
        assert_eq!((preview.frames[0].width, preview.frames[0].height), (960, 1440));
        assert!(!preview.frames[0].has_alpha, "JPEG preview must report has_alpha=false with zero UI scan");
        assert_eq!(preview.format_name, "JPEG");

        let full = decode_bytes_with_opts(&jpg, Some("jpg"), None, DecodeOptions::default())
            .expect("full decode");
        assert!(!full.is_preview);
        assert_eq!((full.width, full.height), (preview.width, preview.height));
    }

    #[test]
    fn f32_to_f16_bits_matches_ieee754_half_float() {
        assert_eq!(f32_to_f16_bits(0.0), 0x0000);
        assert_eq!(f32_to_f16_bits(1.0), 0x3C00);
        assert_eq!(f32_to_f16_bits(-2.0), 0xC000);
        assert_eq!(f32_to_f16_bits(0.5), 0x3800);
        assert_eq!(f32_to_f16_bits(4.0), 0x4400);
        assert_eq!(f32_to_f16_bits(100_000.0), 0x7BFF);
    }
}
