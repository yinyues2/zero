use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use zero_core::fs_unlock::is_archive_path;
use zero_core::{
    decode_bytes_with_opts, decode_file_unlocked_with_opts, list_folder_images_sorted,
    list_sibling_images_sorted, DecodeOptions, DecodedImage, MemoryArchive, SortOrder,
};

pub enum SourceKind {
    Folder {
        files: Vec<PathBuf>,
    },
    Archive {
        archive_path: PathBuf,
        archive: Arc<MemoryArchive>,
    },
}

pub struct ImageLibrary {
    source: SourceKind,
    index: usize,
    sort_order: SortOrder,
    prefetch_enabled: bool,
    decode_opts: DecodeOptions,
    cache: Arc<Mutex<LruCache>>,
    generation: Arc<Mutex<u64>>,
}

struct LruCache {
    capacity: usize,
    order: VecDeque<usize>,
    map: HashMap<usize, Arc<DecodedImage>>,
}

impl LruCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            order: VecDeque::new(),
            map: HashMap::new(),
        }
    }

    fn get(&mut self, idx: usize) -> Option<Arc<DecodedImage>> {
        if let Some(v) = self.map.get(&idx).cloned() {
            if let Some(pos) = self.order.iter().position(|&k| k == idx) {
                self.order.remove(pos);
            }
            self.order.push_back(idx);
            Some(v)
        } else {
            None
        }
    }

    fn insert(&mut self, idx: usize, img: Arc<DecodedImage>) {
        if self.map.contains_key(&idx) {
            if let Some(pos) = self.order.iter().position(|&k| k == idx) {
                self.order.remove(pos);
            }
        } else if self.order.len() >= self.capacity {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        self.order.push_back(idx);
        self.map.insert(idx, img);
    }

    fn contains(&self, idx: usize) -> bool {
        self.map.contains_key(&idx)
    }

    fn clear(&mut self) {
        self.order.clear();
        self.map.clear();
    }
}

impl ImageLibrary {
    pub fn open_with_options(
        path: &Path,
        sort_order: SortOrder,
        prefetch_enabled: bool,
        decode_opts: DecodeOptions,
    ) -> Result<Self, String> {
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if abs.is_dir() {
            let files = list_folder_images_sorted(&abs, sort_order);
            if files.is_empty() {
                return Err("该文件夹下无支持的图片文件".to_string());
            }
            return Ok(Self {
                source: SourceKind::Folder { files },
                index: 0,
                sort_order,
                prefetch_enabled,
                decode_opts,
                cache: Arc::new(Mutex::new(LruCache::new(5))),
                generation: Arc::new(Mutex::new(1)),
            });
        }
        if is_archive_path(&abs) {
            let arc = MemoryArchive::open_unlocked(&abs).map_err(|e| format!("打开压缩包失败: {e}"))?;
            if arc.is_empty() {
                return Err("压缩包内无支持的图片文件".to_string());
            }
            Ok(Self {
                source: SourceKind::Archive {
                    archive_path: abs,
                    archive: Arc::new(arc),
                },
                index: 0,
                sort_order,
                prefetch_enabled,
                decode_opts,
                cache: Arc::new(Mutex::new(LruCache::new(5))),
                generation: Arc::new(Mutex::new(1)),
            })
        } else {
            let (files, idx) = list_sibling_images_sorted(&abs, sort_order);
            Ok(Self {
                source: SourceKind::Folder { files },
                index: idx,
                sort_order,
                prefetch_enabled,
                decode_opts,
                cache: Arc::new(Mutex::new(LruCache::new(5))),
                generation: Arc::new(Mutex::new(1)),
            })
        }
    }

    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        if self.sort_order == sort_order {
            return;
        }
        self.sort_order = sort_order;
        if let SourceKind::Folder { ref files } = self.source {
            if let Some(cur_path) = files.get(self.index).cloned() {
                let (new_files, new_idx) = list_sibling_images_sorted(&cur_path, sort_order);
                self.source = SourceKind::Folder { files: new_files };
                self.index = new_idx;
                if let Ok(mut c) = self.cache.lock() {
                    c.clear();
                }
            }
        }
    }

    pub fn set_prefetch(&mut self, enabled: bool) {
        self.prefetch_enabled = enabled;
    }

    pub fn set_decode_options(&mut self, opts: DecodeOptions) -> bool {
        if self.decode_opts == opts {
            return false;
        }
        self.decode_opts = opts;
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
        true
    }

    pub fn len(&self) -> usize {
        match &self.source {
            SourceKind::Folder { files } => files.len(),
            SourceKind::Archive { archive, .. } => archive.len(),
        }
    }

    pub fn current_index(&self) -> usize {
        self.index
    }

    pub fn display_name_at(&self, idx: usize) -> String {
        match &self.source {
            SourceKind::Folder { files } => files
                .get(idx)
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("Zero")
                .to_string(),
            SourceKind::Archive { archive, .. } => archive
                .entry_names()
                .get(idx)
                .cloned()
                .unwrap_or_else(|| "Archive".to_string()),
        }
    }

    pub fn current_display_name(&self) -> String {
        self.display_name_at(self.index)
    }

    pub fn all_display_names(&self) -> Vec<String> {
        (0..self.len()).map(|i| self.display_name_at(i)).collect()
    }

    pub fn current_fs_path(&self) -> PathBuf {
        match &self.source {
            SourceKind::Folder { files } => files
                .get(self.index)
                .cloned()
                .unwrap_or_else(|| PathBuf::from(".")),
            SourceKind::Archive { archive_path, .. } => archive_path.clone(),
        }
    }

    pub fn load_current(&mut self) -> Result<Arc<DecodedImage>, String> {
        let img = self.load_at(self.index)?;
        self.spawn_prefetch();
        Ok(img)
    }

    pub fn reload_current_uncached(&mut self) -> Result<Arc<DecodedImage>, String> {
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
        self.load_current()
    }

    pub fn step(&mut self, delta: isize, loop_folder: bool) -> Result<Arc<DecodedImage>, String> {
        let count = self.len();
        if count == 0 {
            return Err("当前目录无可查看图片".into());
        }
        let next = if loop_folder {
            ((self.index as isize + delta).rem_euclid(count as isize)) as usize
        } else {
            (self.index as isize + delta).clamp(0, count as isize - 1) as usize
        };
        if next == self.index && !loop_folder {
            return self.load_at(self.index);
        }
        self.index = next;
        let img = self.load_at(next)?;
        self.spawn_prefetch();
        Ok(img)
    }

    pub fn jump_to(&mut self, idx: usize) -> Result<Arc<DecodedImage>, String> {
        if self.len() == 0 {
            return Err("当前目录无可查看图片".into());
        }
        self.index = idx.min(self.len() - 1);
        let img = self.load_at(self.index)?;
        self.spawn_prefetch();
        Ok(img)
    }

    fn load_at(&self, idx: usize) -> Result<Arc<DecodedImage>, String> {
        if let Ok(mut c) = self.cache.lock() {
            if let Some(hit) = c.get(idx) {
                return Ok(hit);
            }
        }
        let decoded = self.decode_index_direct(idx)?;
        let arc_img = Arc::new(decoded);
        if let Ok(mut c) = self.cache.lock() {
            c.insert(idx, Arc::clone(&arc_img));
        }
        Ok(arc_img)
    }

    fn decode_index_direct(&self, idx: usize) -> Result<DecodedImage, String> {
        match &self.source {
            SourceKind::Folder { files } => {
                let p = files.get(idx).ok_or_else(|| "索引越界".to_string())?;
                decode_file_unlocked_with_opts(p, self.decode_opts)
            }
            SourceKind::Archive { archive, .. } => {
                let (name, bytes) = archive
                    .read_entry(idx)
                    .map_err(|e| format!("读取压缩包条目失败: {e}"))?;
                let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                decode_bytes_with_opts(&bytes, ext, None, self.decode_opts)
            }
        }
    }

    fn spawn_prefetch(&self) {
        if !self.prefetch_enabled {
            return;
        }
        let count = self.len();
        if count <= 1 {
            return;
        }
        let cur = self.index;
        let candidates = [
            (cur + 1) % count,
            (cur + count - 1) % count,
            (cur + 2) % count,
        ];

        let mut targets = Vec::new();
        if let Ok(c) = self.cache.lock() {
            for &idx in &candidates {
                if idx != cur && !c.contains(idx) && !targets.contains(&idx) {
                    targets.push(idx);
                }
            }
        }
        if targets.is_empty() {
            return;
        }

        let gen = {
            let mut g = self.generation.lock().unwrap();
            *g += 1;
            *g
        };
        let gen_ref = Arc::clone(&self.generation);
        let cache_ref = Arc::clone(&self.cache);
        let opts = self.decode_opts;

        match &self.source {
            SourceKind::Folder { files } => {
                let jobs: Vec<(usize, PathBuf)> = targets
                    .into_iter()
                    .filter_map(|i| files.get(i).cloned().map(|p| (i, p)))
                    .collect();
                thread::spawn(move || {
                    for (idx, path) in jobs {
                        if *gen_ref.lock().unwrap() != gen {
                            break;
                        }
                        if let Ok(img) = decode_file_unlocked_with_opts(&path, opts) {
                            if let Ok(mut c) = cache_ref.lock() {
                                c.insert(idx, Arc::new(img));
                            }
                        }
                    }
                });
            }
            SourceKind::Archive { archive, .. } => {
                let arc = Arc::clone(archive);
                thread::spawn(move || {
                    for idx in targets {
                        if *gen_ref.lock().unwrap() != gen {
                            break;
                        }
                        if let Ok((name, bytes)) = arc.read_entry(idx) {
                            let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                            if let Ok(img) = decode_bytes_with_opts(&bytes, ext, None, opts) {
                                if let Ok(mut c) = cache_ref.lock() {
                                    c.insert(idx, Arc::new(img));
                                }
                            }
                        }
                    }
                });
            }
        }
    }
}
