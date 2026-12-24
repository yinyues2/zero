use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageFormat, ImageReader};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::SHCreateMemStream;

use crate::archive::MemoryArchive;
use crate::color_exif::{apply_icc_to_srgb_rgba, apply_orientation, extract_exif, extract_jpeg_icc, ExifSummary};
use crate::fs_unlock::{is_supported_archive_ext, read_bytes_unlocked};

#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    /// Straight-alpha RGBA8 pixels (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
    /// Delay in milliseconds for animated formats (0 for static single-frame images).
    pub delay_ms: u32,
}

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<DecodedFrame>,
    pub format_name: String,
    pub color_info: String,
    pub exif: ExifSummary,
    pub source_bytes: usize,
    pub decode_ms: f64,
    /// Original vector source bytes for `.svg` / `.svgz` so zoomed views re-rasterize razor-sharp on demand.
    pub vector_svg_data: Option<Arc<Vec<u8>>>,
}

/// Pure in-memory premultiplied BGRA8 squircle thumbnail ready for zero-copy Direct2D bitmap upload.
#[derive(Debug, Clone)]
pub struct DecodedThumb {
    pub size: u32,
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
    if matches!(
        ext_ref,
        "cr2" | "cr3" | "nef" | "arw" | "dng" | "raf" | "orf" | "rw2" | "pef" | "srw"
    ) {
        if let Some(mut img) = decode_raw_embedded_preview(bytes, ext_ref, opts) {
            img.source_bytes = bytes.len();
            img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(img);
        }
    }

    // 8. Standard `image` crate formats (JPEG, BMP, ICO, TIFF, TGA, DDS DXT1/3/5, EXR, HDR, QOI, PNM, Farbfeld)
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

    // 9. Windows 11 WIC memory-stream fallback (HEIC, HEIF, AVIF, JXR, WDP, installed RAW codecs)
    if let Ok(mut img) = decode_via_wic_memstream(bytes, ext_ref, opts) {
        img.source_bytes = bytes.len();
        img.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
        return Ok(img);
    }

    Err(format!(
        "不支持或无法解码该图片格式 (ext={})",
        if ext_ref.is_empty() { "unknown" } else { ext_ref }
    ))
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head_len = bytes.len().min(512);
    if let Ok(s) = std::str::from_utf8(&bytes[..head_len]) {
        let lower = s.to_ascii_lowercase();
        lower.contains("<svg")
    } else {
        false
    }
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

    Ok(DecodedImage {
        width: dst_w,
        height: dst_h,
        frames: vec![DecodedFrame {
            width: dst_w,
            height: dst_h,
            rgba,
            delay_ms: 0,
        }],
        format_name: "SVG".to_string(),
        color_info: "sRGB Vector".to_string(),
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: Some(Arc::new(bytes.to_vec())),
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

    Ok(DecodedFrame {
        width: ow,
        height: oh,
        rgba,
        delay_ms: 0,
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

    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
        }],
        format_name: "JPEG XL".to_string(),
        color_info,
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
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
        frames.push(DecodedFrame {
            width,
            height,
            rgba: img.into_raw(),
            delay_ms,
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
                    let ms = ((fc.delay_num as u32) * 1000 / (den as u32)).max(16);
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
                frames.push(DecodedFrame {
                    width,
                    height,
                    rgba: snap,
                    delay_ms,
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
    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
        }],
        format_name: "PNG".to_string(),
        color_info,
        exif,
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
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
            frames.push(DecodedFrame {
                width: w,
                height: h,
                rgba,
                delay_ms: if delay < 10 { 100 } else { delay },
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
    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
        }],
        format_name: "WebP".to_string(),
        color_info,
        exif,
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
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

    if width == 0 || height == 0 || channels == 0 || (depth != 8 && depth != 16) {
        return Err("不支持的 PSD 像素参数".to_string());
    }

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
    let row_bytes = width * bytes_per_sample;
    let plane_bytes = row_bytes * height;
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
            let total_rows = channels * height;
            let table_bytes = total_rows * count_entry_size;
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

    let count = width * height;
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

    Ok(DecodedImage {
        width: width as u32,
        height: height as u32,
        frames: vec![DecodedFrame {
            width: width as u32,
            height: height as u32,
            rgba,
            delay_ms: 0,
        }],
        format_name: if is_psb { "PSB" } else { "PSD" }.to_string(),
        color_info: format!("{depth}-bit Composite"),
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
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

fn find_jpeg_eoi(slice: &[u8]) -> Option<usize> {
    let mut i = 2usize;
    while i + 1 < slice.len() {
        if slice[i] == 0xFF && slice[i + 1] == 0xD9 {
            return Some(i + 2);
        }
        i += 1;
    }
    None
}

fn decode_via_image_crate(bytes: &[u8], ext: &str, opts: DecodeOptions) -> Result<DecodedImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("读取格式头失败: {e}"))?;
    if reader.format().is_none() {
        if let Some(fmt) = ImageFormat::from_extension(ext) {
            reader.set_format(fmt);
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

    let (w, h, mut rgba, mut color_info) = if matches!(format, Some(ImageFormat::OpenExr | ImageFormat::Hdr)) {
        let f32_img = dyn_img.to_rgba32f();
        let (w, h) = f32_img.dimensions();
        let mut out = vec![255u8; (w as usize) * (h as usize) * 4];
        for (i, px) in f32_img.pixels().enumerate() {
            out[i * 4] = linear_to_srgb_u8(px[0]);
            out[i * 4 + 1] = linear_to_srgb_u8(px[1]);
            out[i * 4 + 2] = linear_to_srgb_u8(px[2]);
            out[i * 4 + 3] = float_to_u8(px[3]);
        }
        (w, h, out, "Linear Float → sRGB".to_string())
    } else {
        let rgba8 = dyn_img.to_rgba8();
        let (w, h) = rgba8.dimensions();
        (w, h, rgba8.into_raw(), "sRGB".to_string())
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
        apply_orientation(rgba, w, h, exif.orientation)
    } else {
        (rgba, w, h)
    };

    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
        }],
        format_name,
        color_info,
        exif,
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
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

    Ok(DecodedImage {
        width: w,
        height: h,
        frames: vec![DecodedFrame {
            width: w,
            height: h,
            rgba,
            delay_ms: 0,
        }],
        format_name: "DDS".to_string(),
        color_info,
        exif: ExifSummary::default(),
        source_bytes: 0,
        decode_ms: 0.0,
        vector_svg_data: None,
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

/// Zero-lock Windows 11 WIC decoder using `SHCreateMemStream` (unlocks HEIC, HEIF, AVIF, JXR, WDP, installed RAW codecs).
fn decode_via_wic_memstream(bytes: &[u8], ext: &str, opts: DecodeOptions) -> Result<DecodedImage, String> {
    if bytes.is_empty() || bytes.len() > u32::MAX as usize {
        return Err("WIC 输入大小越界".into());
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let stream = SHCreateMemStream(Some(bytes))
            .ok_or_else(|| "SHCreateMemStream 失败".to_string())?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC Factory 创建失败: {e}"))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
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

        let exif = extract_exif(bytes);
        let (rgba, w, h) = if opts.enable_exif_orient {
            apply_orientation(rgba, w, h, exif.orientation)
        } else {
            (rgba, w, h)
        };
        let label = if ext.is_empty() {
            "WIC".to_string()
        } else {
            format!("{} (WIC)", ext.to_ascii_uppercase())
        };

        Ok(DecodedImage {
            width: w,
            height: h,
            frames: vec![DecodedFrame {
                width: w,
                height: h,
                rgba,
                delay_ms: 0,
            }],
            format_name: label,
            color_info: "sRGB (WIC)".to_string(),
            exif,
            source_bytes: 0,
            decode_ms: 0.0,
            vector_svg_data: None,
        })
    }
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
        if let Ok(img) = decode_svg(bytes, Some(sz * 2)) {
            if let Some(f) = img.frames.first() {
                return Ok(build_squircle_thumb(&f.rgba, f.width, f.height, sz, true));
            }
        }
    }

    // Fast path 2: GIF first frame only (avoids decoding 100+ frames!)
    if ext_ref == "gif" || (bytes.len() >= 6 && (&bytes[..6] == b"GIF89a" || &bytes[..6] == b"GIF87a")) {
        if let Ok(dec) = GifDecoder::new(Cursor::new(bytes)) {
            if let Some(Ok(first)) = dec.into_frames().next() {
                let buf = first.into_buffer();
                let (w, h) = buf.dimensions();
                return Ok(build_squircle_thumb(&buf.into_raw(), w, h, sz, false));
            }
        }
    }

    // Fast path 3: Camera RAW fast embedded JPEG thumbnail (even 160x120 IFD1 preview -> < 0.3ms!)
    if matches!(
        ext_ref,
        "cr2" | "cr3" | "nef" | "arw" | "dng" | "raf" | "orf" | "rw2" | "pef" | "srw"
    ) {
        if let Some(img) = decode_raw_fast_thumb_preview(bytes, opts) {
            if let Some(f) = img.frames.first() {
                return Ok(build_squircle_thumb(&f.rgba, f.width, f.height, sz, false));
            }
        }
    }

    let img = decode_bytes_with_opts(bytes, ext_hint, Some(sz * 2), opts)?;
    let f = img.frames.first().ok_or_else(|| "无有效帧".to_string())?;
    Ok(build_squircle_thumb(&f.rgba, f.width, f.height, sz, false))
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

/// High-quality area-sampled `size × size` premultiplied BGRA8 squircle thumbnail with SDF anti-aliased corners.
fn build_squircle_thumb(
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
    size: u32,
    force_fit: bool,
) -> DecodedThumb {
    let sw = src_w.max(1) as f32;
    let sh = src_h.max(1) as f32;
    let s = size.max(16);
    let sf = s as f32;

    // Detect transparency (sample sparse grid) or extreme aspect ratio (ultra-long strips / banners)
    let mut has_alpha = force_fit;
    if !has_alpha && rgba.len() >= (src_w as usize * src_h as usize * 4) {
        let step_y = (src_h / 16).max(1);
        let step_x = (src_w / 16).max(1);
        'alpha_scan: for y in (0..src_h).step_by(step_y as usize) {
            for x in (0..src_w).step_by(step_x as usize) {
                let idx = ((y * src_w + x) as usize) * 4;
                if rgba[idx + 3] < 245 {
                    has_alpha = true;
                    break 'alpha_scan;
                }
            }
        }
    }
    let aspect = sw / sh;
    let use_fit = has_alpha || !(0.42..=2.35).contains(&aspect);

    let mut out = vec![0u8; (s as usize) * (s as usize) * 4];
    let rad = (sf * 0.175).clamp(6.0, 26.0);
    let half = sf * 0.5;
    let inner_half = half - rad;

    // Destination image rect inside `[0..s, 0..s]`
    let (dst_x0, dst_y0, dst_w, dst_h, crop_x0, crop_y0, crop_w, crop_h) = if use_fit {
        let pad = sf * 0.08;
        let avail = (sf - pad * 2.0).max(4.0);
        let scale = (avail / sw).min(avail / sh);
        let dw = (sw * scale).max(2.0);
        let dh = (sh * scale).max(2.0);
        let dx0 = (sf - dw) * 0.5;
        let dy0 = (sf - dh) * 0.5;
        (dx0, dy0, dw, dh, 0.0f32, 0.0f32, sw, sh)
    } else if aspect > 1.0 {
        let cw = sh;
        let cx0 = (sw - cw) * 0.5;
        (0.0f32, 0.0f32, sf, sf, cx0, 0.0f32, cw, sh)
    } else {
        let ch = sw;
        let cy0 = (sh - ch) * 0.5;
        (0.0f32, 0.0f32, sf, sf, 0.0f32, cy0, sw, ch)
    };

    let tile_bg_r = 24.0f32;
    let tile_bg_g = 28.0f32;
    let tile_bg_b = 38.0f32;
    let tile_bg_a = 0.88f32;

    for dy in 0..s {
        let py = dy as f32 + 0.5;
        let ry = (py - half).abs() - inner_half;
        for dx in 0..s {
            let px = dx as f32 + 0.5;
            let rx = (px - half).abs() - inner_half;
            let qx = rx.max(0.0);
            let qy = ry.max(0.0);
            let sdf = (qx * qx + qy * qy).sqrt() + rx.max(ry).min(0.0) - rad;
            let corner_cov = (0.5 - sdf).clamp(0.0, 1.0);
            if corner_cov <= 0.001 {
                continue;
            }

            let (mut r, mut g, mut b, mut a) = if use_fit {
                (tile_bg_r, tile_bg_g, tile_bg_b, tile_bg_a)
            } else {
                (0.0f32, 0.0f32, 0.0f32, 1.0f32)
            };

            if px >= dst_x0 && px <= dst_x0 + dst_w && py >= dst_y0 && py <= dst_y0 + dst_h {
                let u0 = ((px - 0.5 - dst_x0) / dst_w).clamp(0.0, 1.0);
                let u1 = ((px + 0.5 - dst_x0) / dst_w).clamp(0.0, 1.0);
                let v0 = ((py - 0.5 - dst_y0) / dst_h).clamp(0.0, 1.0);
                let v1 = ((py + 0.5 - dst_y0) / dst_h).clamp(0.0, 1.0);

                let sx0 = (crop_x0 + u0 * crop_w).floor().clamp(0.0, sw - 1.0) as u32;
                let sx1 = (crop_x0 + u1 * crop_w).ceil().clamp(sx0 as f32 + 1.0, sw) as u32;
                let sy0 = (crop_y0 + v0 * crop_h).floor().clamp(0.0, sh - 1.0) as u32;
                let sy1 = (crop_y0 + v1 * crop_h).ceil().clamp(sy0 as f32 + 1.0, sh) as u32;

                // Area-average up to 4x4 grid inside source footprint for crisp anti-aliased thumbnails
                let step_x = ((sx1 - sx0) / 4).max(1);
                let step_y = ((sy1 - sy0) / 4).max(1);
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
                    if use_fit {
                        let out_a = img_a + tile_bg_a * (1.0 - img_a);
                        if out_a > 1e-4 {
                            r = (img_r * img_a + tile_bg_r * tile_bg_a * (1.0 - img_a)) / out_a;
                            g = (img_g * img_a + tile_bg_g * tile_bg_a * (1.0 - img_a)) / out_a;
                            b = (img_b * img_a + tile_bg_b * tile_bg_a * (1.0 - img_a)) / out_a;
                            a = out_a;
                        }
                    } else {
                        r = img_r * img_a + tile_bg_r * (1.0 - img_a);
                        g = img_g * img_a + tile_bg_g * (1.0 - img_a);
                        b = img_b * img_a + tile_bg_b * (1.0 - img_a);
                        a = 1.0;
                    }
                }
            }

            let final_a = (a * corner_cov).clamp(0.0, 1.0);
            let di = ((dy * s + dx) as usize) * 4;
            out[di] = (b * final_a + 0.5).clamp(0.0, 255.0) as u8;
            out[di + 1] = (g * final_a + 0.5).clamp(0.0, 255.0) as u8;
            out[di + 2] = (r * final_a + 0.5).clamp(0.0, 255.0) as u8;
            out[di + 3] = (final_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }

    DecodedThumb {
        size: s,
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
    fn squircle_thumbnail_has_transparent_outer_corners_and_opaque_center() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="#ff3366"/></svg>"##;
        let thumb = decode_thumbnail_bytes(svg, Some("svg"), 112, DecodeOptions::default())
            .expect("decode thumb");
        assert_eq!(thumb.size, 112);
        assert_eq!(thumb.bgra_premul.len(), 112 * 112 * 4);
        assert_eq!(thumb.bgra_premul[3], 0, "top-left pixel outside rounded corner must be transparent");
        let mid = ((56 * 112 + 56) * 4) as usize;
        assert!(thumb.bgra_premul[mid + 3] >= 220, "center must be visible");
    }
}
