use std::io::Cursor;

use exif::{In, Reader, Tag};

#[derive(Debug, Clone, Default)]
pub struct ExifSummary {
    pub orientation: u32,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub exposure: Option<String>,
    pub aperture: Option<String>,
    pub iso: Option<String>,
    pub focal_length: Option<String>,
    pub date_time: Option<String>,
}

impl ExifSummary {
    pub fn format_one_line(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(ref c) = self.camera {
            parts.push(c.clone());
        }
        if let Some(ref fl) = self.focal_length {
            parts.push(fl.clone());
        }
        if let Some(ref ap) = self.aperture {
            parts.push(ap.clone());
        }
        if let Some(ref exp) = self.exposure {
            parts.push(exp.clone());
        }
        if let Some(ref iso) = self.iso {
            parts.push(format!("ISO {iso}"));
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        }
    }
}

pub fn extract_exif(bytes: &[u8]) -> ExifSummary {
    let mut summary = ExifSummary {
        orientation: 1,
        ..Default::default()
    };
    let mut cursor = Cursor::new(bytes);
    let Ok(exif_data) = Reader::new().read_from_container(&mut cursor) else {
        return summary;
    };

    if let Some(field) = exif_data.get_field(Tag::Orientation, In::PRIMARY) {
        if let Some(v) = field.value.get_uint(0) {
            summary.orientation = v.clamp(1, 8);
        }
    }

    let make = exif_data
        .get_field(Tag::Make, In::PRIMARY)
        .map(|f| f.display_value().to_string().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty());
    let model = exif_data
        .get_field(Tag::Model, In::PRIMARY)
        .map(|f| f.display_value().to_string().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty());

    summary.camera = match (make, model) {
        (Some(mk), Some(md)) => {
            if md.to_ascii_lowercase().starts_with(&mk.to_ascii_lowercase()) {
                Some(md)
            } else {
                Some(format!("{mk} {md}"))
            }
        }
        (None, Some(md)) => Some(md),
        (Some(mk), None) => Some(mk),
        (None, None) => None,
    };

    summary.lens = exif_data
        .get_field(Tag::LensModel, In::PRIMARY)
        .map(|f| f.display_value().to_string().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty());

    summary.exposure = exif_data
        .get_field(Tag::ExposureTime, In::PRIMARY)
        .map(|f| format!("{}s", f.display_value()));

    summary.aperture = exif_data
        .get_field(Tag::FNumber, In::PRIMARY)
        .map(|f| format!("f/{}", f.display_value()));

    summary.iso = exif_data
        .get_field(Tag::PhotographicSensitivity, In::PRIMARY)
        .map(|f| f.display_value().to_string());

    summary.focal_length = exif_data
        .get_field(Tag::FocalLength, In::PRIMARY)
        .map(|f| format!("{}mm", f.display_value()));

    summary.date_time = exif_data
        .get_field(Tag::DateTimeOriginal, In::PRIMARY)
        .map(|f| f.display_value().to_string());

    summary
}

/// Apply EXIF Orientation (1..=8) losslessly to an RGBA8 pixel buffer.
pub fn apply_orientation(rgba: Vec<u8>, w: u32, h: u32, orientation: u32) -> (Vec<u8>, u32, u32) {
    if orientation <= 1 || orientation > 8 || w == 0 || h == 0 {
        return (rgba, w, h);
    }
    let wu = w as usize;
    let hu = h as usize;
    let (nw, nh) = if (5..=8).contains(&orientation) {
        (hu, wu)
    } else {
        (wu, hu)
    };
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..hu {
        for x in 0..wu {
            let (dx, dy) = match orientation {
                2 => (wu - 1 - x, y),             // Flip H
                3 => (wu - 1 - x, hu - 1 - y),    // Rotate 180
                4 => (x, hu - 1 - y),             // Flip V
                5 => (y, x),                      // Transpose
                6 => (hu - 1 - y, x),             // Rotate 90 CW
                7 => (hu - 1 - y, wu - 1 - x),    // Transverse
                8 => (y, wu - 1 - x),             // Rotate 270 CW (90 CCW)
                _ => (x, y),
            };
            let src_idx = (y * wu + x) * 4;
            let dst_idx = (dy * nw + dx) * 4;
            out[dst_idx..dst_idx + 4].copy_from_slice(&rgba[src_idx..src_idx + 4]);
        }
    }
    (out, nw as u32, nh as u32)
}

/// Extract reassembled ICC profile bytes from JPEG APP2 (`ICC_PROFILE\0`) markers.
pub fn extract_jpeg_icc(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut chunks: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut total_chunks: u8 = 0;
    let mut i = 2usize;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        let payload = &bytes[i + 2..i + seg_len];
        if marker == 0xE2 && payload.len() > 14 && &payload[..12] == b"ICC_PROFILE\0" {
            let seq = payload[12];
            let cnt = payload[13];
            if seq >= 1 && cnt >= 1 {
                total_chunks = cnt;
                chunks.push((seq, payload[14..].to_vec()));
            }
        }
        i += seg_len;
    }
    if chunks.is_empty() || total_chunks == 0 {
        return None;
    }
    chunks.sort_by_key(|(seq, _)| *seq);
    let mut merged = Vec::new();
    for (_, data) in chunks {
        merged.extend_from_slice(&data);
    }
    if merged.is_empty() {
        None
    } else {
        Some(merged)
    }
}

/// Apply an embedded ICC profile to RGBA8 pixels in-place, transforming accurately to sRGB.
/// Returns a short description label if a non-trivial ICC transform was applied.
pub fn apply_icc_to_srgb_rgba(rgba: &mut [u8], icc_bytes: &[u8]) -> Option<String> {
    let src = qcms::Profile::new_from_slice(icc_bytes, false)?;
    let dst = qcms::Profile::new_sRGB();
    let transform = qcms::Transform::new(
        &src,
        &dst,
        qcms::DataType::RGBA8,
        qcms::Intent::Perceptual,
    )?;
    transform.apply(rgba);
    Some("ICC → sRGB".to_string())
}
