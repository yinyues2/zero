use std::cmp::Ordering;
use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Environment::SetCurrentDirectoryW;
use windows::Win32::UI::Shell::{
    SHFileOperationW, StrCmpLogicalW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    FO_DELETE, SHFILEOPSTRUCTW,
};

use crate::config::SortOrder;

const FILE_SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;

pub const SUPPORTED_IMAGE_EXTS: &[&str] = &[
    // JPEG family
    "jpg", "jpeg", "jfif", "jpe", "jfi",
    // PNG / APNG
    "png", "apng",
    // Modern Web & Next-Gen
    "webp", "gif", "jxl", "avif", "avifs", "heic", "heif", "hif",
    // Vector & Photoshop
    "svg", "svgz", "psd", "psb",
    // Windows Raster, Icon & Cursor
    "bmp", "dib", "rle", "ico", "cur",
    // Print, Game Texture & HDR
    "tif", "tiff", "tga", "dds", "exr", "hdr", "rgbe",
    // Lossless / Netpbm / Academic
    "qoi", "pnm", "pam", "pbm", "pgm", "ppm", "ff",
    // Microsoft JPEG XR / HD Photo
    "jxr", "wdp", "hdp",
    // Camera RAW (24 formats)
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "dng", "raf", "orf", "rw2", "rwl",
    "pef", "srw", "3fr", "fff", "iiq", "mef", "mos", "erf", "kdc", "dcr", "mrw", "x3f",
];

pub const CAMERA_RAW_EXTS: &[&str] = &[
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "dng", "raf", "orf", "rw2", "rwl",
    "pef", "srw", "3fr", "fff", "iiq", "mef", "mos", "erf", "kdc", "dcr", "mrw", "x3f",
];

pub const SUPPORTED_ARCHIVE_EXTS: &[&str] = &["cbz", "zip"];

pub fn is_camera_raw_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    CAMERA_RAW_EXTS.contains(&lower.as_str())
}

pub fn is_supported_image_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_IMAGE_EXTS.contains(&lower.as_str())
}

pub fn is_supported_archive_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_ARCHIVE_EXTS.contains(&lower.as_str())
}

pub fn is_supported_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(is_supported_image_ext)
        .unwrap_or(false)
}

pub fn is_archive_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(is_supported_archive_ext)
        .unwrap_or(false)
}

/// Immediately move process current working directory away from any user folder
/// so Explorer can rename or delete the image's parent directory even while Zero is open.
pub fn detach_working_directory() {
    let target = std::env::temp_dir();
    let wide: Vec<u16> = target
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        if !SetCurrentDirectoryW(PCWSTR(wide.as_ptr())).as_bool() {
            let sys: Vec<u16> = "C:\\Windows\\System32\0".encode_utf16().collect();
            let _ = SetCurrentDirectoryW(PCWSTR(sys.as_ptr()));
        }
    }
}

/// Open file with full sharing (READ | WRITE | DELETE), read all bytes into RAM,
/// and immediately close the OS handle before returning.
pub fn read_bytes_unlocked(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_ALL)
        .open(path)?;
    let cap = file.metadata().map(|m| m.len() as usize).unwrap_or(0);
    let mut buf = Vec::with_capacity(cap.min(256 * 1024 * 1024));
    file.read_to_end(&mut buf)?;
    drop(file);
    Ok(buf)
}

/// Windows Explorer natural sorting (`1.png`, `2.png`, `10.png`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let wa: Vec<u16> = a.encode_utf16().chain(std::iter::once(0)).collect();
    let wb: Vec<u16> = b.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe { StrCmpLogicalW(PCWSTR(wa.as_ptr()), PCWSTR(wb.as_ptr())) };
    res.cmp(&0)
}

fn sort_paths(files: &mut Vec<PathBuf>, sort_order: SortOrder) {
    match sort_order {
        SortOrder::NaturalName => {
            files.sort_by(|a, b| {
                let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
                natural_cmp(na, nb)
            });
        }
        SortOrder::ModifiedTime => {
            let mut keyed: Vec<(PathBuf, SystemTime)> = files
                .drain(..)
                .map(|p| {
                    let t = std::fs::metadata(&p)
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    (p, t)
                })
                .collect();
            keyed.sort_by(|(pa, ta), (pb, tb)| {
                tb.cmp(ta).then_with(|| {
                    let na = pa.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    let nb = pb.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    natural_cmp(na, nb)
                })
            });
            *files = keyed.into_iter().map(|(p, _)| p).collect();
        }
        SortOrder::FileSize => {
            let mut keyed: Vec<(PathBuf, u64)> = files
                .drain(..)
                .map(|p| {
                    let sz = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                    (p, sz)
                })
                .collect();
            keyed.sort_by(|(pa, sa), (pb, sb)| {
                sb.cmp(sa).then_with(|| {
                    let na = pa.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    let nb = pb.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    natural_cmp(na, nb)
                })
            });
            *files = keyed.into_iter().map(|(p, _)| p).collect();
        }
    }
}

pub fn list_folder_images_sorted(folder: &Path, sort_order: SortOrder) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(folder) {
        for entry in read_dir.flatten() {
            let p = entry.path();
            if p.is_file() && is_supported_path(&p) {
                files.push(p);
            }
        }
    }
    sort_paths(&mut files, sort_order);
    files
}

pub fn list_sibling_images_sorted(target_file: &Path, sort_order: SortOrder) -> (Vec<PathBuf>, usize) {
    let abs_target = std::fs::canonicalize(target_file).unwrap_or_else(|_| target_file.to_path_buf());
    let Some(parent) = abs_target.parent() else {
        return (vec![abs_target], 0);
    };

    let mut files = list_folder_images_sorted(parent, sort_order);
    if files.is_empty() {
        return (vec![abs_target], 0);
    }

    let target_name = abs_target
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    let idx = files
        .iter()
        .position(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                == target_name
        })
        .unwrap_or_else(|| {
            files.insert(0, abs_target);
            0
        });

    (files, idx)
}

pub fn list_sibling_images(target_file: &Path) -> (Vec<PathBuf>, usize) {
    list_sibling_images_sorted(target_file, SortOrder::NaturalName)
}

/// Strip extended `\\?\` / `\\?\UNC\` verbatim prefixes because Win32 `SHFileOperationW`
/// rejects verbatim `\\?\` paths with error `0x7C` / `ERROR_INVALID_NAME`.
pub fn normalize_shell_path(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// Safely move a file to the Windows Recycle Bin (`FO_DELETE | FOF_ALLOWUNDO`) without
/// confirmation dialogs or stealing window focus. Users can restore deleted photos anytime
/// from the Windows Recycle Bin or Explorer `Ctrl+Z`.
pub fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    let clean = normalize_shell_path(path);
    if !clean.exists() {
        return Err("file does not exist".to_string());
    }
    let wide: Vec<u16> = clean
        .as_os_str()
        .encode_wide()
        .chain([0u16, 0u16])
        .collect();
    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0) as u16,
        ..Default::default()
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 {
        return Err(format!("SHFileOperationW failed (0x{rc:X})"));
    }
    if op.fAnyOperationsAborted.as_bool() {
        return Err("aborted".to_string());
    }
    if clean.exists() {
        return Err("file still exists after recycle".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_shell_path_strips_verbatim_and_unc_prefixes() {
        assert_eq!(
            normalize_shell_path(Path::new(r"\\?\C:\Photos\img.jpg")),
            PathBuf::from(r"C:\Photos\img.jpg")
        );
        assert_eq!(
            normalize_shell_path(Path::new(r"\\?\UNC\nas\share\a.png")),
            PathBuf::from(r"\\nas\share\a.png")
        );
        assert_eq!(
            normalize_shell_path(Path::new(r"D:\Work\pic.webp")),
            PathBuf::from(r"D:\Work\pic.webp")
        );
    }
}
