use std::io::{self, Cursor, Read};
use std::path::Path;

use zip::ZipArchive;

use crate::fs_unlock::{is_supported_image_ext, natural_cmp, read_bytes_unlocked};

/// In-memory zero-lock archive (.zip / .cbz).
/// Reads the archive into RAM and closes the OS file handle immediately.
pub struct MemoryArchive {
    raw_bytes: Vec<u8>,
    entries: Vec<String>,
}

impl MemoryArchive {
    pub fn open_unlocked(path: &Path) -> io::Result<Self> {
        let raw_bytes = read_bytes_unlocked(path)?;
        Self::from_bytes(raw_bytes)
    }

    pub fn from_bytes(raw_bytes: Vec<u8>) -> io::Result<Self> {
        let mut archive = ZipArchive::new(Cursor::new(&raw_bytes))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut entries = Vec::new();
        for i in 0..archive.len() {
            if let Ok(file) = archive.by_index(i) {
                if file.is_dir() {
                    continue;
                }
                let name = file.name().to_string();
                let ext = Path::new(&name)
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if is_supported_image_ext(ext) {
                    entries.push(name);
                }
            }
        }
        entries.sort_by(|a, b| natural_cmp(a, b));
        Ok(Self { raw_bytes, entries })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry_names(&self) -> &[String] {
        &self.entries
    }

    pub fn read_entry(&self, index: usize) -> io::Result<(String, Vec<u8>)> {
        let name = self
            .entries
            .get(index)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "archive index out of bounds"))?
            .clone();
        let mut archive = ZipArchive::new(Cursor::new(&self.raw_bytes))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut entry = archive
            .by_name(&name)
            .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e))?;
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut buf)?;
        Ok((name, buf))
    }
}
