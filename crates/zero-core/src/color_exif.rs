use std::io::{self, BufRead, Read, Seek, SeekFrom};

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

/// Zero-copy `BufRead + Seek` wrapper that normalizes Olympus ORF (`IIRO`/`IIRS`) and
/// Panasonic RW2 (`IIU\0`) little-endian TIFF magic bytes `[2..4]` to standard `*\0` (`0x2A, 0x00`)
/// so `kamadak-exif` parses full EXIF metadata + Orientation without copying multi-MB RAW files.
struct TiffMagicNormalizer<'a> {
    data: &'a [u8],
    pos: usize,
    patch_le_tiff: bool,
    head4: [u8; 4],
}

impl<'a> TiffMagicNormalizer<'a> {
    fn new(data: &'a [u8]) -> Self {
        let patch_le_tiff = data.len() >= 8
            && matches!(&data[..4], b"IIRO" | b"IIRS" | b"IIU\x00");
        Self {
            data,
            pos: 0,
            patch_le_tiff,
            head4: [b'I', b'I', 0x2A, 0x00],
        }
    }
}

impl Read for TiffMagicNormalizer<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let avail = self.fill_buf()?;
        let n = avail.len().min(buf.len());
        buf[..n].copy_from_slice(&avail[..n]);
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for TiffMagicNormalizer<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.pos >= self.data.len() {
            return Ok(&[]);
        }
        if self.patch_le_tiff && self.pos < 4 {
            Ok(&self.head4[self.pos..4])
        } else {
            Ok(&self.data[self.pos..])
        }
    }

    fn consume(&mut self, amt: usize) {
        self.pos = self.pos.saturating_add(amt).min(self.data.len());
    }
}

impl Seek for TiffMagicNormalizer<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let len = self.data.len() as i64;
        let next = match pos {
            SeekFrom::Start(o) => o as i64,
            SeekFrom::End(d) => len.saturating_add(d),
            SeekFrom::Current(d) => (self.pos as i64).saturating_add(d),
        };
        if next < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "negative seek position",
            ));
        }
        self.pos = (next as usize).min(self.data.len());
        Ok(self.pos as u64)
    }
}

/// Direct zero-copy TIFF IFD0 `Tag 0x0112 (Orientation)` fallback for standard TIFF,
/// Olympus ORF (`IIRO`/`IIRS`), and Panasonic RW2 (`IIU\0`) containers.
fn extract_tiff_ifd0_orientation(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 8 {
        return None;
    }
    let le = match &bytes[..4] {
        b"II*\x00" | b"IIRO" | b"IIRS" | b"IIU\x00" => true,
        b"MM\x00*" => false,
        _ => return None,
    };
    let rd_u16 = |off: usize| -> Option<u16> {
        let s = bytes.get(off..off + 2)?;
        Some(if le {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    };
    let rd_u32 = |off: usize| -> Option<u32> {
        let s = bytes.get(off..off + 4)?;
        Some(if le {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    };

    let ifd0 = rd_u32(4)? as usize;
    let count = rd_u16(ifd0)? as usize;
    let mut pos = ifd0.checked_add(2)?;
    for _ in 0..count.min(256) {
        if pos + 12 > bytes.len() {
            break;
        }
        let tag = rd_u16(pos)?;
        if tag == 0x0112 {
            let val = rd_u16(pos + 8)? as u32;
            if (1..=8).contains(&val) {
                return Some(val);
            }
        }
        pos += 12;
    }
    None
}

pub fn extract_exif(bytes: &[u8]) -> ExifSummary {
    let mut summary = ExifSummary {
        orientation: 1,
        ..Default::default()
    };
    let mut reader = TiffMagicNormalizer::new(bytes);
    let Ok(exif_data) = Reader::new().read_from_container(&mut reader) else {
        if let Some(o) = extract_tiff_ifd0_orientation(bytes) {
            summary.orientation = o;
        }
        return summary;
    };

    if let Some(field) = exif_data.get_field(Tag::Orientation, In::PRIMARY) {
        if let Some(v) = field.value.get_uint(0) {
            summary.orientation = v.clamp(1, 8);
        }
    } else if let Some(o) = extract_tiff_ifd0_orientation(bytes) {
        summary.orientation = o;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_orientation_from_olympus_iirs_orf_header() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"IIRS");
        buf.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset = 8
        buf.extend_from_slice(&1u16.to_le_bytes()); // 1 IFD entry
        buf.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
        buf.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        buf.extend_from_slice(&1u32.to_le_bytes()); // count = 1
        buf.extend_from_slice(&8u16.to_le_bytes()); // value = 8 (Rotate 270 CW / 90 CCW)
        buf.extend_from_slice(&0u16.to_le_bytes()); // padding
        buf.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0

        let exif = extract_exif(&buf);
        assert_eq!(exif.orientation, 8);
    }
}
