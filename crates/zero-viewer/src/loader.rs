use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use zero_core::fs_unlock::is_archive_path;
use zero_core::{
    decode_bytes_with_opts, decode_file_unlocked_with_opts, decode_thumbnail_bytes,
    decode_thumbnail_file_unlocked, list_folder_images_sorted, list_sibling_images_sorted,
    DecodeOptions, DecodedImage, DecodedThumb, MemoryArchive, SortOrder,
};

static NEXT_LIBRARY_ID: AtomicU64 = AtomicU64::new(1);
const THUMB_PIXEL_SIZE: u32 = 112;
const THUMB_RAM_CAPACITY: usize = 384;
const THUMB_WINDOW_RADIUS: usize = 48;

pub enum SourceKind {
    Folder {
        files: Vec<PathBuf>,
    },
    Archive {
        archive_path: PathBuf,
        archive: Arc<MemoryArchive>,
    },
}

struct ThumbPool {
    thumbs: Arc<Mutex<HashMap<usize, Arc<DecodedThumb>>>>,
    focus_idx: Arc<AtomicUsize>,
    cancelled: Arc<AtomicBool>,
    notify_hwnd: Arc<AtomicUsize>,
    notify_msg: Arc<AtomicUsize>,
    cv: Arc<(Mutex<u64>, Condvar)>,
}

impl ThumbPool {
    fn spawn(source: &SourceKind, initial_focus: usize, decode_opts: DecodeOptions) -> Option<Self> {
        let total = match source {
            SourceKind::Folder { files } => files.len(),
            SourceKind::Archive { archive, .. } => archive.len(),
        };
        if total <= 1 {
            return None;
        }

        let thumbs = Arc::new(Mutex::new(HashMap::<usize, Arc<DecodedThumb>>::new()));
        let in_flight = Arc::new(Mutex::new(HashSet::new()));
        let focus_idx = Arc::new(AtomicUsize::new(initial_focus.min(total - 1)));
        let cancelled = Arc::new(AtomicBool::new(false));
        let notify_hwnd = Arc::new(AtomicUsize::new(0));
        let notify_msg = Arc::new(AtomicUsize::new(0));
        let cv = Arc::new((Mutex::new(1u64), Condvar::new()));

        let workers = if total <= 8 { 1 } else { 2 };
        let folder_files: Option<Arc<Vec<PathBuf>>> = match source {
            SourceKind::Folder { files } => Some(Arc::new(files.clone())),
            SourceKind::Archive { .. } => None,
        };
        let archive_arc: Option<Arc<MemoryArchive>> = match source {
            SourceKind::Archive { archive, .. } => Some(Arc::clone(archive)),
            SourceKind::Folder { .. } => None,
        };

        for _ in 0..workers {
            let thumbs_w = Arc::clone(&thumbs);
            let in_flight_w = Arc::clone(&in_flight);
            let focus_w = Arc::clone(&focus_idx);
            let cancel_w = Arc::clone(&cancelled);
            let hwnd_w = Arc::clone(&notify_hwnd);
            let msg_w = Arc::clone(&notify_msg);
            let cv_w = Arc::clone(&cv);
            let files_w = folder_files.as_ref().map(Arc::clone);
            let arc_w = archive_arc.as_ref().map(Arc::clone);

            thread::spawn(move || loop {
                if cancel_w.load(Ordering::Relaxed) {
                    break;
                }
                let next_idx = {
                    let focus = focus_w.load(Ordering::Relaxed).min(total - 1);
                    let map = thumbs_w.lock().unwrap();
                    let mut infl = in_flight_w.lock().unwrap();
                    let radius = if total <= 96 { total } else { THUMB_WINDOW_RADIUS };
                    let mut picked = None;
                    for d in 0..=radius {
                        let cands = if d == 0 {
                            [Some(focus), None]
                        } else {
                            [
                                focus.checked_add(d).filter(|&i| i < total),
                                focus.checked_sub(d),
                            ]
                        };
                        for cand in cands.into_iter().flatten() {
                            if !map.contains_key(&cand) && !infl.contains(&cand) {
                                infl.insert(cand);
                                picked = Some(cand);
                                break;
                            }
                        }
                        if picked.is_some() {
                            break;
                        }
                    }
                    picked
                };

                let Some(idx) = next_idx else {
                    let (lock, cvar) = &*cv_w;
                    let guard = lock.lock().unwrap();
                    if cancel_w.load(Ordering::Relaxed) {
                        break;
                    }
                    drop(cvar.wait(guard).unwrap());
                    continue;
                };

                if cancel_w.load(Ordering::Relaxed) {
                    break;
                }

                let decoded = if let Some(ref files) = files_w {
                    files
                        .get(idx)
                        .and_then(|p| decode_thumbnail_file_unlocked(p, THUMB_PIXEL_SIZE, decode_opts).ok())
                } else if let Some(ref arc) = arc_w {
                    arc.read_entry(idx).ok().and_then(|(name, bytes)| {
                        let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                        decode_thumbnail_bytes(&bytes, ext, THUMB_PIXEL_SIZE, decode_opts).ok()
                    })
                } else {
                    None
                };

                if let Some(thumb) = decoded {
                    let focus = focus_w.load(Ordering::Relaxed);
                    if let Ok(mut map) = thumbs_w.lock() {
                        if map.len() >= THUMB_RAM_CAPACITY && !map.contains_key(&idx) {
                            if let Some(&evict_k) = map
                                .keys()
                                .max_by_key(|&&k| k.abs_diff(focus))
                            {
                                map.remove(&evict_k);
                            }
                        }
                        map.insert(idx, Arc::new(thumb));
                    }
                    let hv = hwnd_w.load(Ordering::Relaxed);
                    let mv = msg_w.load(Ordering::Relaxed) as u32;
                    if hv != 0 && mv != 0 && !cancel_w.load(Ordering::Relaxed) {
                        unsafe {
                            let _ = PostMessageW(HWND(hv as *mut _), mv, WPARAM(0), LPARAM(0));
                        }
                    }
                } else {
                    // Prevent hot spin on corrupt/unreadable files by storing a transparent sentinel?
                    // Leave out of `thumbs` while keeping `in_flight` cleared? No, keep in `in_flight` so we don't retry forever!
                    continue;
                }

                if let Ok(mut infl) = in_flight_w.lock() {
                    infl.remove(&idx);
                }
            });
        }

        Some(Self {
            thumbs,
            focus_idx,
            cancelled,
            notify_hwnd,
            notify_msg,
            cv,
        })
    }

    fn bind_notify(&self, hwnd_val: usize, msg: u32) {
        self.notify_hwnd.store(hwnd_val, Ordering::Relaxed);
        self.notify_msg.store(msg as usize, Ordering::Relaxed);
    }

    fn set_focus(&self, idx: usize) {
        let prev = self.focus_idx.swap(idx, Ordering::Relaxed);
        if prev != idx {
            let (lock, cvar) = &*self.cv;
            if let Ok(mut g) = lock.lock() {
                *g = g.wrapping_add(1);
                cvar.notify_all();
            }
        }
    }

    fn get(&self, idx: usize) -> Option<Arc<DecodedThumb>> {
        self.thumbs.lock().ok()?.get(&idx).cloned()
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        let (lock, cvar) = &*self.cv;
        if let Ok(mut g) = lock.lock() {
            *g = g.wrapping_add(1);
            cvar.notify_all();
        }
    }
}

impl Drop for ThumbPool {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub struct ImageLibrary {
    library_id: u64,
    source: SourceKind,
    index: usize,
    sort_order: SortOrder,
    prefetch_enabled: bool,
    decode_opts: DecodeOptions,
    cache: Arc<Mutex<LruCache>>,
    generation: Arc<Mutex<u64>>,
    thumb_pool: Option<ThumbPool>,
    notify_hwnd: usize,
    notify_msg: u32,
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
        let (source, index) = if abs.is_dir() {
            let files = list_folder_images_sorted(&abs, sort_order);
            if files.is_empty() {
                return Err("该文件夹下无支持的图片文件".to_string());
            }
            (SourceKind::Folder { files }, 0)
        } else if is_archive_path(&abs) {
            let arc =
                MemoryArchive::open_unlocked(&abs).map_err(|e| format!("打开压缩包失败: {e}"))?;
            if arc.is_empty() {
                return Err("压缩包内无支持的图片文件".to_string());
            }
            (
                SourceKind::Archive {
                    archive_path: abs,
                    archive: Arc::new(arc),
                },
                0,
            )
        } else {
            let (files, idx) = list_sibling_images_sorted(&abs, sort_order);
            (SourceKind::Folder { files }, idx)
        };
        let thumb_pool = ThumbPool::spawn(&source, index, decode_opts);
        Ok(Self {
            library_id: NEXT_LIBRARY_ID.fetch_add(1, Ordering::Relaxed),
            source,
            index,
            sort_order,
            prefetch_enabled,
            decode_opts,
            cache: Arc::new(Mutex::new(LruCache::new(5))),
            generation: Arc::new(Mutex::new(1)),
            thumb_pool,
            notify_hwnd: 0,
            notify_msg: 0,
        })
    }

    pub fn library_id(&self) -> u64 {
        self.library_id
    }

    pub fn bind_thumb_notify(&mut self, hwnd_val: usize, msg: u32) {
        self.notify_hwnd = hwnd_val;
        self.notify_msg = msg;
        if let Some(ref pool) = self.thumb_pool {
            pool.bind_notify(hwnd_val, msg);
        }
    }

    pub fn set_thumb_focus(&self, idx: usize) {
        if let Some(ref pool) = self.thumb_pool {
            pool.set_focus(idx);
        }
    }

    pub fn get_thumb(&self, idx: usize) -> Option<Arc<DecodedThumb>> {
        self.thumb_pool.as_ref()?.get(idx)
    }

    pub fn sync_all_ready_thumb_aspects(&self, out: &mut [f32]) {
        let Some(ref pool) = self.thumb_pool else {
            return;
        };
        if let Ok(map) = pool.thumbs.lock() {
            for (&idx, thumb) in map.iter() {
                if let Some(slot) = out.get_mut(idx) {
                    if thumb.width > 0 && thumb.height > 0 {
                        *slot = thumb.width as f32 / thumb.height as f32;
                    }
                }
            }
        }
    }

    fn respawn_thumb_pool(&mut self) {
        self.library_id = NEXT_LIBRARY_ID.fetch_add(1, Ordering::Relaxed);
        self.thumb_pool = ThumbPool::spawn(&self.source, self.index, self.decode_opts);
        if let Some(ref pool) = self.thumb_pool {
            if self.notify_hwnd != 0 && self.notify_msg != 0 {
                pool.bind_notify(self.notify_hwnd, self.notify_msg);
            }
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
                self.respawn_thumb_pool();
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
        self.respawn_thumb_pool();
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
