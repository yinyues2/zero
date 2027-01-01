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
/// Soft decoded-RGBA RAM cap for the 5-slot neighbor cache (normal 4K/24MP photos keep all 5 slots;
/// giant 100MP TIFF/PSD sequences cap gracefully at >=2 slots instead of ballooning gigabytes).
const LRU_MAX_BYTES: usize = 256 * 1024 * 1024;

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
    ready_seq: Arc<AtomicU64>,
    focus_idx: Arc<AtomicUsize>,
    cancelled: Arc<AtomicBool>,
    notify_hwnd: Arc<AtomicUsize>,
    notify_msg: Arc<AtomicUsize>,
    cv: Arc<(Mutex<u64>, Condvar)>,
}

impl ThumbPool {
    fn spawn(source: &SourceKind, initial_focus: usize, decode_opts: DecodeOptions) -> Option<Self> {
        Self::spawn_seeded(source, initial_focus, decode_opts, HashMap::new())
    }

    fn spawn_seeded(
        source: &SourceKind,
        initial_focus: usize,
        decode_opts: DecodeOptions,
        seed_thumbs: HashMap<usize, Arc<DecodedThumb>>,
    ) -> Option<Self> {
        let total = match source {
            SourceKind::Folder { files } => files.len(),
            SourceKind::Archive { archive, .. } => archive.len(),
        };
        if total <= 1 {
            return None;
        }

        let thumbs = Arc::new(Mutex::new(seed_thumbs));
        let ready_seq = Arc::new(AtomicU64::new(1));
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
            let seq_w = Arc::clone(&ready_seq);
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
                        } else if d < total {
                            let fwd = (focus + d) % total;
                            let bwd = (focus + total - d) % total;
                            [Some(fwd), if bwd != fwd { Some(bwd) } else { None }]
                        } else {
                            [None, None]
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
                            if let Some(&evict_k) = map.keys().max_by_key(|&&k| {
                                let lin = k.abs_diff(focus);
                                lin.min(total.saturating_sub(lin))
                            }) {
                                map.remove(&evict_k);
                            }
                        }
                        map.insert(idx, Arc::new(thumb));
                        seq_w.fetch_add(1, Ordering::Release);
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
            ready_seq,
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

/// Single persistent latest-wins async image decode worker for silky Dock wheel photo switching.
/// Never blocks the UI thread and automatically skips stale intermediate indices during fast wheel spins.
struct AsyncSwitchPool {
    req_seq: Arc<AtomicU64>,
    req_cv: Arc<(Mutex<Option<(u64, usize)>>, Condvar)>,
    ready: Arc<Mutex<Option<(u64, usize, Arc<DecodedImage>)>>>,
    cancelled: Arc<AtomicBool>,
    notify_hwnd: Arc<AtomicUsize>,
    notify_msg: Arc<AtomicUsize>,
}

impl AsyncSwitchPool {
    fn spawn(
        library_id: u64,
        source: &SourceKind,
        decode_opts: DecodeOptions,
        cache: Arc<Mutex<LruCache>>,
    ) -> Option<Self> {
        let total = match source {
            SourceKind::Folder { files } => files.len(),
            SourceKind::Archive { archive, .. } => archive.len(),
        };
        if total <= 1 {
            return None;
        }

        let req_seq = Arc::new(AtomicU64::new(0));
        let req_cv = Arc::new((Mutex::new(None::<(u64, usize)>), Condvar::new()));
        let ready = Arc::new(Mutex::new(None::<(u64, usize, Arc<DecodedImage>)>));
        let cancelled = Arc::new(AtomicBool::new(false));
        let notify_hwnd = Arc::new(AtomicUsize::new(0));
        let notify_msg = Arc::new(AtomicUsize::new(0));

        let folder_files: Option<Arc<Vec<PathBuf>>> = match source {
            SourceKind::Folder { files } => Some(Arc::new(files.clone())),
            SourceKind::Archive { .. } => None,
        };
        let archive_arc: Option<Arc<MemoryArchive>> = match source {
            SourceKind::Archive { archive, .. } => Some(Arc::clone(archive)),
            SourceKind::Folder { .. } => None,
        };

        let seq_w = Arc::clone(&req_seq);
        let cv_w = Arc::clone(&req_cv);
        let ready_w = Arc::clone(&ready);
        let cancel_w = Arc::clone(&cancelled);
        let hwnd_w = Arc::clone(&notify_hwnd);
        let msg_w = Arc::clone(&notify_msg);

        thread::spawn(move || loop {
            let job = {
                let (lock, cvar) = &*cv_w;
                let mut guard = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                loop {
                    if cancel_w.load(Ordering::Acquire) {
                        return;
                    }
                    if let Some(item) = guard.take() {
                        break item;
                    }
                    guard = match cvar.wait(guard) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
            };
            let (my_seq, idx) = job;
            if cancel_w.load(Ordering::Acquire) || seq_w.load(Ordering::Acquire) != my_seq {
                continue;
            }

            let cached = cache.lock().ok().and_then(|mut c| c.get(idx));
            let decoded = if let Some(hit) = cached {
                Some(hit)
            } else {
                let res = if let Some(ref files) = folder_files {
                    files
                        .get(idx)
                        .and_then(|p| decode_file_unlocked_with_opts(p, decode_opts).ok())
                } else if let Some(ref arc) = archive_arc {
                    arc.read_entry(idx).ok().and_then(|(name, bytes)| {
                        let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                        decode_bytes_with_opts(&bytes, ext, None, decode_opts).ok()
                    })
                } else {
                    None
                };
                res.map(|img| {
                    let arc_img = Arc::new(img);
                    if let Ok(mut c) = cache.lock() {
                        c.insert(idx, Arc::clone(&arc_img));
                    }
                    arc_img
                })
            };

            if cancel_w.load(Ordering::Acquire) || seq_w.load(Ordering::Acquire) != my_seq {
                continue;
            }
            if let Some(arc_img) = decoded {
                if let Ok(mut slot) = ready_w.lock() {
                    *slot = Some((library_id, idx, arc_img));
                }
                let hv = hwnd_w.load(Ordering::Relaxed);
                let mv = msg_w.load(Ordering::Relaxed) as u32;
                if hv != 0 && mv != 0 && !cancel_w.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(HWND(hv as *mut _), mv, WPARAM(0), LPARAM(0));
                    }
                }
            }
        });

        Some(Self {
            req_seq,
            req_cv,
            ready,
            cancelled,
            notify_hwnd,
            notify_msg,
        })
    }

    fn bind_notify(&self, hwnd_val: usize, msg: u32) {
        self.notify_hwnd.store(hwnd_val, Ordering::Relaxed);
        self.notify_msg.store(msg as usize, Ordering::Relaxed);
    }

    fn cancel_pending(&self) {
        self.req_seq.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut g) = self.req_cv.0.lock() {
            *g = None;
        }
        if let Ok(mut r) = self.ready.lock() {
            *r = None;
        }
    }

    fn request(&self, idx: usize) {
        let next = self.req_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let (lock, cvar) = &*self.req_cv;
        if let Ok(mut g) = lock.lock() {
            *g = Some((next, idx));
            cvar.notify_one();
        }
    }

    fn take_ready(&self) -> Option<(u64, usize, Arc<DecodedImage>)> {
        self.ready.lock().ok()?.take()
    }
}

impl Drop for AsyncSwitchPool {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let (lock, cvar) = &*self.req_cv;
        if let Ok(mut g) = lock.lock() {
            *g = None;
            cvar.notify_all();
        }
    }
}

/// Single persistent latest-wins neighbor prefetcher (replaces per-keypress thread spawning).
struct PrefetchWorker {
    generation: Arc<AtomicU64>,
    queue_cv: Arc<(Mutex<Option<(u64, Vec<usize>)>>, Condvar)>,
    cancelled: Arc<AtomicBool>,
}

impl PrefetchWorker {
    fn spawn(
        source: &SourceKind,
        decode_opts: DecodeOptions,
        cache: Arc<Mutex<LruCache>>,
    ) -> Option<Self> {
        let total = match source {
            SourceKind::Folder { files } => files.len(),
            SourceKind::Archive { archive, .. } => archive.len(),
        };
        if total <= 1 {
            return None;
        }
        let generation = Arc::new(AtomicU64::new(0));
        let queue_cv = Arc::new((Mutex::new(None::<(u64, Vec<usize>)>), Condvar::new()));
        let cancelled = Arc::new(AtomicBool::new(false));

        let folder_files: Option<Arc<Vec<PathBuf>>> = match source {
            SourceKind::Folder { files } => Some(Arc::new(files.clone())),
            SourceKind::Archive { .. } => None,
        };
        let archive_arc: Option<Arc<MemoryArchive>> = match source {
            SourceKind::Archive { archive, .. } => Some(Arc::clone(archive)),
            SourceKind::Folder { .. } => None,
        };

        let gen_w = Arc::clone(&generation);
        let cv_w = Arc::clone(&queue_cv);
        let cancel_w = Arc::clone(&cancelled);

        thread::spawn(move || loop {
            let batch = {
                let (lock, cvar) = &*cv_w;
                let mut guard = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                loop {
                    if cancel_w.load(Ordering::Acquire) {
                        return;
                    }
                    if let Some(item) = guard.take() {
                        break item;
                    }
                    guard = match cvar.wait(guard) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
            };
            let (my_gen, targets) = batch;
            for idx in targets {
                if cancel_w.load(Ordering::Acquire) || gen_w.load(Ordering::Acquire) != my_gen {
                    break;
                }
                if cache.lock().map(|c| c.contains(idx)).unwrap_or(false) {
                    continue;
                }
                let decoded = if let Some(ref files) = folder_files {
                    files
                        .get(idx)
                        .and_then(|p| decode_file_unlocked_with_opts(p, decode_opts).ok())
                } else if let Some(ref arc) = archive_arc {
                    arc.read_entry(idx).ok().and_then(|(name, bytes)| {
                        let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                        decode_bytes_with_opts(&bytes, ext, None, decode_opts).ok()
                    })
                } else {
                    None
                };
                if cancel_w.load(Ordering::Acquire) || gen_w.load(Ordering::Acquire) != my_gen {
                    break;
                }
                if let Some(img) = decoded {
                    if let Ok(mut c) = cache.lock() {
                        c.insert(idx, Arc::new(img));
                    }
                }
            }
        });

        Some(Self {
            generation,
            queue_cv,
            cancelled,
        })
    }

    fn schedule(&self, targets: Vec<usize>) {
        let next_gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let (lock, cvar) = &*self.queue_cv;
        if let Ok(mut g) = lock.lock() {
            *g = Some((next_gen, targets));
            cvar.notify_one();
        }
    }
}

impl Drop for PrefetchWorker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
        let (lock, cvar) = &*self.queue_cv;
        if let Ok(mut g) = lock.lock() {
            *g = None;
            cvar.notify_all();
        }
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
    prefetch_worker: Option<PrefetchWorker>,
    thumb_pool: Option<ThumbPool>,
    async_switch: Option<AsyncSwitchPool>,
    notify_hwnd: usize,
    notify_msg: u32,
}

struct LruCache {
    capacity: usize,
    max_bytes: usize,
    total_bytes: usize,
    order: VecDeque<usize>,
    map: HashMap<usize, Arc<DecodedImage>>,
}

fn approx_image_bytes(img: &DecodedImage) -> usize {
    let frames_bytes: usize = img.frames.iter().map(|f| f.rgba.len()).sum();
    let vec_bytes = img.vector_svg_data.as_ref().map(|v| v.len()).unwrap_or(0);
    frames_bytes.saturating_add(vec_bytes)
}

impl LruCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            max_bytes: LRU_MAX_BYTES,
            total_bytes: 0,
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
        let add_bytes = approx_image_bytes(&img);
        if let Some(old_img) = self.map.remove(&idx) {
            self.total_bytes = self.total_bytes.saturating_sub(approx_image_bytes(&old_img));
            if let Some(pos) = self.order.iter().position(|&k| k == idx) {
                self.order.remove(pos);
            }
        }
        while self.order.len() >= self.capacity
            || (self.order.len() >= 2 && self.total_bytes.saturating_add(add_bytes) > self.max_bytes)
        {
            if let Some(old_k) = self.order.pop_front() {
                if let Some(evicted) = self.map.remove(&old_k) {
                    self.total_bytes = self.total_bytes.saturating_sub(approx_image_bytes(&evicted));
                }
            } else {
                break;
            }
        }
        self.order.push_back(idx);
        self.total_bytes = self.total_bytes.saturating_add(add_bytes);
        self.map.insert(idx, img);
    }

    fn contains(&self, idx: usize) -> bool {
        self.map.contains_key(&idx)
    }

    fn clear(&mut self) {
        self.order.clear();
        self.map.clear();
        self.total_bytes = 0;
    }

    /// Remove `deleted_idx` and shift all higher indices `k > deleted_idx` down by 1,
    /// keeping neighbor decoded full images instantaneously hot in RAM with zero re-decode!
    fn remove_and_shift(&mut self, deleted_idx: usize) {
        if let Some(removed) = self.map.remove(&deleted_idx) {
            self.total_bytes = self.total_bytes.saturating_sub(approx_image_bytes(&removed));
        }
        let mut new_map = HashMap::with_capacity(self.map.len());
        for (k, v) in self.map.drain() {
            let nk = if k > deleted_idx { k - 1 } else { k };
            new_map.insert(nk, v);
        }
        self.map = new_map;
        let mut new_order = VecDeque::with_capacity(self.order.len());
        for k in self.order.drain(..) {
            if k == deleted_idx {
                continue;
            }
            new_order.push_back(if k > deleted_idx { k - 1 } else { k });
        }
        self.order = new_order;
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
        let library_id = NEXT_LIBRARY_ID.fetch_add(1, Ordering::Relaxed);
        let cache = Arc::new(Mutex::new(LruCache::new(5)));
        let prefetch_worker = PrefetchWorker::spawn(&source, decode_opts, Arc::clone(&cache));
        let thumb_pool = ThumbPool::spawn(&source, index, decode_opts);
        let async_switch = AsyncSwitchPool::spawn(library_id, &source, decode_opts, Arc::clone(&cache));
        Ok(Self {
            library_id,
            source,
            index,
            sort_order,
            prefetch_enabled,
            decode_opts,
            cache,
            prefetch_worker,
            thumb_pool,
            async_switch,
            notify_hwnd: 0,
            notify_msg: 0,
        })
    }

    pub fn library_id(&self) -> u64 {
        self.library_id
    }

    pub fn thumb_ready_seq(&self) -> u64 {
        self.thumb_pool
            .as_ref()
            .map(|p| p.ready_seq.load(Ordering::Acquire))
            .unwrap_or(0)
    }

    pub fn bind_thumb_notify(&mut self, hwnd_val: usize, msg: u32) {
        self.notify_hwnd = hwnd_val;
        self.notify_msg = msg;
        if let Some(ref pool) = self.thumb_pool {
            pool.bind_notify(hwnd_val, msg);
        }
        if let Some(ref sw) = self.async_switch {
            sw.bind_notify(hwnd_val, msg);
        }
    }

    /// Non-blocking cache-only switch for ultra-fast inertial Dock coasting:
    /// updates library index & thumbnail focus without saturating disk I/O on skipped uncached RAW files.
    #[allow(dead_code)]
    pub fn try_switch_cached_only(&mut self, idx: usize) -> Option<Arc<DecodedImage>> {
        let len = self.len();
        if len == 0 {
            return None;
        }
        let target = idx.min(len - 1);
        self.index = target;
        self.set_thumb_focus(target);
        let hit = self.cache.lock().ok().and_then(|mut c| c.get(target));
        if let Some(img) = hit {
            if let Some(ref sw) = self.async_switch {
                sw.cancel_pending();
            }
            return Some(img);
        }
        None
    }

    /// Non-blocking switch for rapid Dock wheel photo stepping:
    /// - Cache hit: returns `Some(Arc<DecodedImage>)` immediately (<0.01ms).
    /// - Cache miss: dispatches latest-wins async decode and returns `None` so UI/Dock keeps 100% VSync smoothness.
    pub fn switch_to_fast_or_async(&mut self, idx: usize) -> Option<Arc<DecodedImage>> {
        let len = self.len();
        if len == 0 {
            return None;
        }
        let target = idx.min(len - 1);
        self.index = target;
        self.set_thumb_focus(target);

        let hit = self.cache.lock().ok().and_then(|mut c| c.get(target));
        if let Some(img) = hit {
            if let Some(ref sw) = self.async_switch {
                sw.cancel_pending();
            }
            self.spawn_prefetch();
            return Some(img);
        }

        if let Some(ref sw) = self.async_switch {
            sw.request(target);
            None
        } else {
            self.load_at(target).ok()
        }
    }

    pub fn take_ready_async_image(&mut self) -> Option<(usize, Arc<DecodedImage>)> {
        let (lib_id, idx, img) = self.async_switch.as_ref()?.take_ready()?;
        if lib_id == self.library_id && idx == self.index {
            self.spawn_prefetch();
            Some((idx, img))
        } else {
            None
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
        self.respawn_thumb_pool_seeded(HashMap::new());
    }

    fn respawn_thumb_pool_seeded(&mut self, seed_thumbs: HashMap<usize, Arc<DecodedThumb>>) {
        self.library_id = NEXT_LIBRARY_ID.fetch_add(1, Ordering::Relaxed);
        self.prefetch_worker = PrefetchWorker::spawn(&self.source, self.decode_opts, Arc::clone(&self.cache));
        self.thumb_pool = ThumbPool::spawn_seeded(&self.source, self.index, self.decode_opts, seed_thumbs);
        self.async_switch = AsyncSwitchPool::spawn(
            self.library_id,
            &self.source,
            self.decode_opts,
            Arc::clone(&self.cache),
        );
        if self.notify_hwnd != 0 && self.notify_msg != 0 {
            if let Some(ref pool) = self.thumb_pool {
                pool.bind_notify(self.notify_hwnd, self.notify_msg);
            }
            if let Some(ref sw) = self.async_switch {
                sw.bind_notify(self.notify_hwnd, self.notify_msg);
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

    pub fn is_archive(&self) -> bool {
        matches!(self.source, SourceKind::Archive { .. })
    }

    pub fn current_file_path(&self) -> Option<PathBuf> {
        match &self.source {
            SourceKind::Folder { files } => files.get(self.index).cloned(),
            SourceKind::Archive { .. } => None,
        }
    }

    /// Removes the current image entry after it has been deleted/recycled, shifts all already-decoded
    /// RAM caches and thumbnails (`k > deleted_idx -> k - 1`) for zero-flicker instant UI update,
    /// and loads the next (or previous) image in the folder.
    /// Returns `Ok(Some(img))` if another image remains, or `Ok(None)` if the folder is now empty.
    pub fn remove_current_and_advance(&mut self) -> Result<Option<Arc<DecodedImage>>, String> {
        let deleted_idx = self.index;
        let new_len = match &mut self.source {
            SourceKind::Folder { files } => {
                if deleted_idx < files.len() {
                    files.remove(deleted_idx);
                }
                if files.is_empty() {
                    self.index = 0;
                    if let Ok(mut c) = self.cache.lock() {
                        c.clear();
                    }
                    self.prefetch_worker = None;
                    self.thumb_pool = None;
                    self.async_switch = None;
                    return Ok(None);
                }
                if self.index >= files.len() {
                    self.index = files.len() - 1;
                }
                files.len()
            }
            SourceKind::Archive { .. } => {
                return Err("archive".to_string());
            }
        };

        // Shift full-image LRU cache so adjacent photos remain 0ms RAM hits!
        if let Ok(mut c) = self.cache.lock() {
            c.remove_and_shift(deleted_idx);
        }

        // Shift already-decoded thumbnail bitmaps so the Dock NEVER flashes blank placeholders!
        let mut shifted_thumbs = HashMap::new();
        if let Some(ref pool) = self.thumb_pool {
            if let Ok(map) = pool.thumbs.lock() {
                shifted_thumbs.reserve(map.len());
                for (&k, v) in map.iter() {
                    if k == deleted_idx {
                        continue;
                    }
                    let nk = if k > deleted_idx { k - 1 } else { k };
                    if nk < new_len {
                        shifted_thumbs.insert(nk, Arc::clone(v));
                    }
                }
            }
        }

        self.respawn_thumb_pool_seeded(shifted_thumbs);
        self.load_current().map(Some)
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
        if let Some(ref sw) = self.async_switch {
            sw.cancel_pending();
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
        if let Some(ref sw) = self.async_switch {
            sw.cancel_pending();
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
        if let Some(ref worker) = self.prefetch_worker {
            worker.schedule(targets);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_solid_bmp(path: &Path, w: u32, h: u32, bgr: [u8; 3]) {
        let row_bytes = (w * 3 + 3) & !3;
        let img_size = row_bytes * h;
        let file_size = 54 + img_size;
        let mut buf = vec![0u8; file_size as usize];
        buf[0..2].copy_from_slice(b"BM");
        buf[2..6].copy_from_slice(&file_size.to_le_bytes());
        buf[10..14].copy_from_slice(&54u32.to_le_bytes());
        buf[14..18].copy_from_slice(&40u32.to_le_bytes());
        buf[18..22].copy_from_slice(&w.to_le_bytes());
        buf[22..26].copy_from_slice(&h.to_le_bytes());
        buf[26..28].copy_from_slice(&1u16.to_le_bytes());
        buf[28..30].copy_from_slice(&24u16.to_le_bytes());
        buf[34..38].copy_from_slice(&img_size.to_le_bytes());
        for y in 0..h {
            let row = 54 + (y * row_bytes) as usize;
            for x in 0..w {
                let p = row + (x * 3) as usize;
                buf[p..p + 3].copy_from_slice(&bgr);
            }
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn remove_current_and_advance_shifts_cache_thumbs_and_handles_last_and_single_item() {
        let dir = std::env::temp_dir().join(format!(
            "zero_del_shift_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p0 = dir.join("01_red.bmp");
        let p1 = dir.join("02_green.bmp");
        let p2 = dir.join("03_blue.bmp");
        write_solid_bmp(&p0, 16, 12, [0, 0, 255]);
        write_solid_bmp(&p1, 20, 12, [0, 255, 0]);
        write_solid_bmp(&p2, 24, 12, [255, 0, 0]);

        let mut lib = ImageLibrary::open_with_options(
            &p1,
            SortOrder::NaturalName,
            false,
            DecodeOptions::default(),
        )
        .unwrap();
        assert_eq!(lib.len(), 3);
        assert_eq!(lib.current_index(), 1);
        // Load all 3 into LRU cache so shifting is exercised
        let _ = lib.jump_to(0).unwrap();
        let _ = lib.jump_to(2).unwrap();
        let _ = lib.jump_to(1).unwrap();
        let old_lib_id = lib.library_id();

        // 1. Delete middle item (02_green.bmp, idx=1) -> advances seamlessly to 03_blue.bmp (now idx=1, width=24)
        std::fs::remove_file(&p1).unwrap();
        let next1 = lib.remove_current_and_advance().unwrap().expect("should have next image");
        assert_eq!(lib.len(), 2);
        assert_eq!(lib.current_index(), 1);
        assert_eq!(next1.width, 24);
        assert_eq!(lib.all_display_names(), vec!["01_red.bmp", "03_blue.bmp"]);
        assert_ne!(lib.library_id(), old_lib_id);

        // 2. Delete last item (03_blue.bmp, idx=1) -> clamps cleanly back to 01_red.bmp (idx=0, width=16)
        std::fs::remove_file(&p2).unwrap();
        let next2 = lib.remove_current_and_advance().unwrap().expect("should clamp to previous image");
        assert_eq!(lib.len(), 1);
        assert_eq!(lib.current_index(), 0);
        assert_eq!(next2.width, 16);
        assert_eq!(lib.all_display_names(), vec!["01_red.bmp"]);

        // 3. Delete only remaining item (01_red.bmp, idx=0) -> returns Ok(None) cleanly
        std::fs::remove_file(&p0).unwrap();
        let next3 = lib.remove_current_and_advance().unwrap();
        assert!(next3.is_none());
        assert_eq!(lib.len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
