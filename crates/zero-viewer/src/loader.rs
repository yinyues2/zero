use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use zero_core::fs_unlock::is_archive_path;
use zero_core::{
    decode_bytes_with_opts, decode_file_unlocked_with_opts, decode_preview_bytes,
    decode_preview_file_unlocked, decode_thumbnail_bytes, decode_thumbnail_file_unlocked,
    is_cloud_placeholder_file, list_folder_images_sorted, list_sibling_images_sorted,
    query_shell_preview_cache, query_shell_thumb_cache, DecodeOptions, DecodedFrame, DecodedImage,
    DecodedThumb, ExifSummary, MemoryArchive, SortOrder,
};

static NEXT_LIBRARY_ID: AtomicU64 = AtomicU64::new(1);

/// Tier 1: Dock squircle thumbnail (`112px`, queries Win11 `thumbcache_256/1280.db` in 0.2ms first!).
const THUMB_PIXEL_SIZE: u32 = 112;
const THUMB_RAM_CAPACITY: usize = 384;
const THUMB_WINDOW_RADIUS: usize = 48;

/// Tier 2: Crisp viewport-level preview (`~1280-1440px`, Win11 `thumbcache_1280.db` first -> zero-copy WIC).
/// Strict 96 MB RAM ceiling keeps ~20-32 crisp previews hot while cutting peak working set cleanly.
pub const PREVIEW_MAX_EDGE: u32 = 1440;
const PREVIEW_CAPACITY: usize = 44;
const PREVIEW_MAX_BYTES: usize = 96 * 1024 * 1024;
const PREVIEW_WARM_FWD: usize = 18;
const PREVIEW_WARM_BWD: usize = 5;

/// Tier 3: 100% original full-resolution lossless cache (up to 8 slots, strict 160 MB RAM ceiling).
const FULL_LRU_CAPACITY: usize = 8;
const FULL_LRU_MAX_BYTES: usize = 160 * 1024 * 1024;

#[inline]
fn set_current_thread_below_normal() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

fn format_label_from_path(p: &Path) -> String {
    match p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg" | "jfif" | "jpe" | "jfi") => "JPEG".into(),
        Some("png") => "PNG".into(),
        Some("apng") => "APNG".into(),
        Some("webp") => "WebP".into(),
        Some("gif") => "GIF".into(),
        Some("bmp" | "dib" | "rle") => "BMP".into(),
        Some("tif" | "tiff") => "TIFF".into(),
        Some("svg" | "svgz") => "SVG".into(),
        Some("psd") => "PSD".into(),
        Some("psb") => "PSB".into(),
        Some("jxl") => "JPEG XL".into(),
        Some("heic" | "heif" | "hif") => "HEIF".into(),
        Some("avif" | "avifs") => "AVIF".into(),
        Some(other) => other.to_ascii_uppercase(),
        None => "Image".into(),
    }
}

/// Fast Tier 2 preview loader that complements Windows 11's native `thumbcache_1280.db`:
/// 1. Queries `IShellItemImageFactory(1280, SIIGBF_INCACHEONLY)` first (`< 0.5 ms`, zero file lock!).
/// 2. Falls back to zero-copy WIC DCT/Fant `decode_preview_file_unlocked` when not yet in Windows cache.
pub fn decode_preview_fast_with_win11_cache(
    path: &Path,
    decode_opts: DecodeOptions,
    allow_shell_cache: bool,
) -> Result<DecodedImage, String> {
    if allow_shell_cache {
        if let Some((rgba, w, h, has_alpha)) = query_shell_preview_cache(path, 640) {
            let source_bytes = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
            return Ok(DecodedImage {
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
                format_name: format_label_from_path(path),
                color_info: "sRGB (Win11 Cache)".to_string(),
                exif: ExifSummary::default(),
                source_bytes,
                decode_ms: 0.3,
                vector_svg_data: None,
                is_preview: true,
            });
        }
    }
    decode_preview_file_unlocked(path, PREVIEW_MAX_EDGE, decode_opts)
}

pub enum SourceKind {
    Folder {
        files: Vec<PathBuf>,
    },
    Archive {
        archive_path: PathBuf,
        archive: Arc<MemoryArchive>,
    },
}

fn build_directional_window(focus: usize, total: usize, dir: i8, fwd_r: usize, bwd_r: usize) -> Vec<usize> {
    if total <= 1 {
        return Vec::new();
    }
    let f = focus.min(total - 1);
    let mut out = Vec::with_capacity((fwd_r + bwd_r).min(total));
    let mut seen = HashSet::with_capacity((fwd_r + bwd_r).min(total) + 1);
    seen.insert(f);

    let step_idx = |d: usize, forward: bool| -> usize {
        if forward {
            (f + d) % total
        } else {
            (f + total - (d % total)) % total
        }
    };

    let primary_fwd = dir >= 0;
    let mut p = 1usize;
    let mut b = 1usize;
    while p <= fwd_r || b <= bwd_r {
        for _ in 0..3 {
            if p <= fwd_r {
                let idx = step_idx(p, primary_fwd);
                if seen.insert(idx) {
                    out.push(idx);
                }
                p += 1;
            }
        }
        if b <= bwd_r {
            let idx = step_idx(b, !primary_fwd);
            if seen.insert(idx) {
                out.push(idx);
            }
            b += 1;
        }
        if out.len() + 1 >= total {
            break;
        }
    }
    out
}

#[inline]
fn circular_dist(a: usize, b: usize, total: usize) -> usize {
    if total == 0 {
        return usize::MAX;
    }
    let lin = a.abs_diff(b);
    lin.min(total.saturating_sub(lin))
}

/// Tier 1: Background Dock thumbnail pool (`112px`).
/// Queries Windows 11's native `thumbcache_256/1280.db` first (`0.2 ms`, zero file lock),
/// skips uncached OneDrive/iCloud cloud placeholders, and complements with fast WIC decode on misses!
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

            thread::spawn(move || {
                set_current_thread_below_normal();
                loop {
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
                        files.get(idx).and_then(|p| {
                            // 1. Instant 0.2ms hit from Windows 11 native `thumbcache_256/1280.db` (ZERO file lock!)
                            if let Some(cached) = query_shell_thumb_cache(p, THUMB_PIXEL_SIZE) {
                                return Some(cached);
                            }
                            // 2. Cloud-only OneDrive/iCloud placeholder guard: never force download just for Dock thumbs!
                            if is_cloud_placeholder_file(p) {
                                return None;
                            }
                            // 3. Complement with fast zero-copy WIC / in-memory decoder
                            decode_thumbnail_file_unlocked(p, THUMB_PIXEL_SIZE, decode_opts).ok()
                        })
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
                        // Keep failed/cloud-placeholder index in `in_flight` so we never hot-spin.
                        continue;
                    }

                    if let Ok(mut infl) = in_flight_w.lock() {
                        infl.remove(&idx);
                    }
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

struct PreviewWorkState {
    urgent: Option<(u64, usize)>,
    warm_queue: VecDeque<usize>,
    warm_gen: u64,
}

/// Tier 2: 2-worker display-first crisp viewport preview pool (`~1280-1440px`, 96 MB RAM cap).
/// - Queries Windows 11 `thumbcache_1280.db` (`0.3 ms`) first -> zero-copy WIC DCT/Fant fallback!
/// - Zero-skip flight channel (`latest_flight_ready`): during high-speed flywheel coasting, freshly
///   completed previews are NEVER thrown away just because the wheel advanced 1-3 cards mid-decode!
/// - Cloud placeholder guard: background warm-up skips OneDrive/iCloud cloud-only files!
struct PreviewPool {
    urgent_seq: Arc<AtomicU64>,
    state_cv: Arc<(Mutex<PreviewWorkState>, Condvar)>,
    ready_urgent: Arc<Mutex<Option<(u64, usize, Arc<DecodedImage>)>>>,
    latest_flight_ready: Arc<Mutex<Option<(u64, usize, Arc<DecodedImage>)>>>,
    failed: Arc<Mutex<HashSet<usize>>>,
    focus_idx: Arc<AtomicUsize>,
    scroll_dir: Arc<AtomicI8>,
    total: usize,
    cancelled: Arc<AtomicBool>,
    notify_hwnd: Arc<AtomicUsize>,
    notify_msg: Arc<AtomicUsize>,
}

impl PreviewPool {
    fn spawn(
        library_id: u64,
        source: &SourceKind,
        initial_focus: usize,
        decode_opts: DecodeOptions,
        preview_cache: Arc<Mutex<LruCache>>,
        full_cache: Arc<Mutex<LruCache>>,
        prefetch_enabled: bool,
    ) -> Option<Self> {
        let total = match source {
            SourceKind::Folder { files } => files.len(),
            SourceKind::Archive { archive, .. } => archive.len(),
        };
        if total <= 1 {
            return None;
        }

        let init_focus = initial_focus.min(total - 1);
        let init_queue = if prefetch_enabled {
            VecDeque::from(build_directional_window(
                init_focus,
                total,
                1,
                PREVIEW_WARM_FWD,
                PREVIEW_WARM_BWD,
            ))
        } else {
            VecDeque::new()
        };

        let urgent_seq = Arc::new(AtomicU64::new(0));
        let state_cv = Arc::new((
            Mutex::new(PreviewWorkState {
                urgent: None,
                warm_queue: init_queue,
                warm_gen: 1,
            }),
            Condvar::new(),
        ));
        let ready_urgent = Arc::new(Mutex::new(None::<(u64, usize, Arc<DecodedImage>)>));
        let latest_flight_ready = Arc::new(Mutex::new(None::<(u64, usize, Arc<DecodedImage>)>));
        let in_flight = Arc::new(Mutex::new(HashSet::<usize>::new()));
        let failed = Arc::new(Mutex::new(HashSet::<usize>::new()));
        let focus_idx = Arc::new(AtomicUsize::new(init_focus));
        let scroll_dir = Arc::new(AtomicI8::new(1));
        let cancelled = Arc::new(AtomicBool::new(false));
        let notify_hwnd = Arc::new(AtomicUsize::new(0));
        let notify_msg = Arc::new(AtomicUsize::new(0));

        let workers = if total <= 4 { 1 } else { 2 };
        let folder_files: Option<Arc<Vec<PathBuf>>> = match source {
            SourceKind::Folder { files } => Some(Arc::new(files.clone())),
            SourceKind::Archive { .. } => None,
        };
        let archive_arc: Option<Arc<MemoryArchive>> = match source {
            SourceKind::Archive { archive, .. } => Some(Arc::clone(archive)),
            SourceKind::Folder { .. } => None,
        };

        for worker_id in 0..workers {
            let seq_w = Arc::clone(&urgent_seq);
            let cv_w = Arc::clone(&state_cv);
            let ready_w = Arc::clone(&ready_urgent);
            let flight_w = Arc::clone(&latest_flight_ready);
            let infl_w = Arc::clone(&in_flight);
            let fail_w = Arc::clone(&failed);
            let pcache_w = Arc::clone(&preview_cache);
            let fcache_w = Arc::clone(&full_cache);
            let cancel_w = Arc::clone(&cancelled);
            let hwnd_w = Arc::clone(&notify_hwnd);
            let msg_w = Arc::clone(&notify_msg);
            let files_w = folder_files.as_ref().map(Arc::clone);
            let arc_w = archive_arc.as_ref().map(Arc::clone);

            thread::spawn(move || {
                if worker_id > 0 {
                    set_current_thread_below_normal();
                }
                loop {
                    let job: (Option<u64>, usize) = {
                        let (lock, cvar) = &*cv_w;
                        let mut st = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        loop {
                            if cancel_w.load(Ordering::Acquire) {
                                return;
                            }
                            if let Some((my_seq, idx)) = st.urgent.take() {
                                if seq_w.load(Ordering::Acquire) == my_seq {
                                    let mut infl = infl_w.lock().unwrap();
                                    if !infl.contains(&idx) {
                                        infl.insert(idx);
                                        break (Some(my_seq), idx);
                                    }
                                    st.urgent = Some((my_seq, idx));
                                    drop(infl);
                                    let (g2, _) = match cvar.wait_timeout(st, std::time::Duration::from_millis(8)) {
                                        Ok(res) => res,
                                        Err(_) => return,
                                    };
                                    st = g2;
                                    continue;
                                }
                            }

                            let mut picked_warm = None;
                            while let Some(cand) = st.warm_queue.pop_front() {
                                let over_soft_cap = pcache_w
                                    .lock()
                                    .map(|c| c.total_bytes >= (c.max_bytes * 82) / 100 && c.order.len() >= 10)
                                    .unwrap_or(false);
                                if over_soft_cap {
                                    st.warm_queue.clear();
                                    break;
                                }
                                let already_cached = fcache_w.lock().map(|c| c.contains(cand)).unwrap_or(false)
                                    || pcache_w.lock().map(|c| c.contains(cand)).unwrap_or(false);
                                if already_cached {
                                    continue;
                                }
                                if fail_w.lock().map(|f| f.contains(&cand)).unwrap_or(false) {
                                    continue;
                                }
                                let mut infl = infl_w.lock().unwrap();
                                if infl.insert(cand) {
                                    picked_warm = Some(cand);
                                    break;
                                }
                            }
                            if let Some(cand) = picked_warm {
                                break (None, cand);
                            }

                            st = match cvar.wait(st) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                    };

                    let (urgent_opt, idx) = job;
                    if cancel_w.load(Ordering::Acquire) {
                        if let Ok(mut infl) = infl_w.lock() {
                            infl.remove(&idx);
                        }
                        break;
                    }
                    if let Some(my_seq) = urgent_opt {
                        if seq_w.load(Ordering::Acquire) != my_seq {
                            if let Ok(mut infl) = infl_w.lock() {
                                infl.remove(&idx);
                            }
                            continue;
                        }
                    }

                    let is_bg_warm = urgent_opt.is_none();
                    let cached_img = fcache_w
                        .lock()
                        .ok()
                        .and_then(|mut c| c.get(idx))
                        .or_else(|| pcache_w.lock().ok().and_then(|mut c| c.get(idx)));

                    let decoded_arc = if let Some(hit) = cached_img {
                        Some(hit)
                    } else {
                        let res = if let Some(ref files) = files_w {
                            files.get(idx).and_then(|p| {
                                // Check Win11 `thumbcache_1280.db` first (<0.5ms, zero file lock, safe even for cloud files!)
                                if let Some((rgba, w, h, has_alpha)) = query_shell_preview_cache(p, 640) {
                                    let source_bytes = std::fs::metadata(p).map(|m| m.len() as usize).unwrap_or(0);
                                    return Some(DecodedImage {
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
                                        format_name: format_label_from_path(p),
                                        color_info: "sRGB (Win11 Cache)".to_string(),
                                        exif: ExifSummary::default(),
                                        source_bytes,
                                        decode_ms: 0.3,
                                        vector_svg_data: None,
                                        is_preview: true,
                                    });
                                }
                                // Cloud-only placeholder guard during background warm-up!
                                if is_bg_warm && is_cloud_placeholder_file(p) {
                                    return None;
                                }
                                decode_preview_file_unlocked(p, PREVIEW_MAX_EDGE, decode_opts).ok()
                            })
                        } else if let Some(ref arc) = arc_w {
                            arc.read_entry(idx).ok().and_then(|(name, bytes)| {
                                let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                                decode_preview_bytes(&bytes, ext, PREVIEW_MAX_EDGE, decode_opts).ok()
                            })
                        } else {
                            None
                        };
                        match res {
                            Some(img) => {
                                let is_full_already = !img.is_preview;
                                let arc_img = Arc::new(img);
                                if let Ok(mut pc) = pcache_w.lock() {
                                    pc.insert(idx, Arc::clone(&arc_img));
                                }
                                if is_full_already {
                                    if let Ok(mut fc) = fcache_w.lock() {
                                        fc.insert(idx, Arc::clone(&arc_img));
                                    }
                                }
                                Some(arc_img)
                            }
                            None => {
                                if !is_bg_warm {
                                    if let Ok(mut f) = fail_w.lock() {
                                        f.insert(idx);
                                    }
                                }
                                None
                            }
                        }
                    };

                    if let Ok(mut infl) = infl_w.lock() {
                        infl.remove(&idx);
                    }
                    cv_w.1.notify_all();

                    if let (Some(my_seq), Some(arc_img)) = (urgent_opt, decoded_arc) {
                        if !cancel_w.load(Ordering::Acquire) {
                            let exact_match = seq_w.load(Ordering::Acquire) == my_seq;
                            if exact_match {
                                if let Ok(mut slot) = ready_w.lock() {
                                    *slot = Some((library_id, idx, arc_img));
                                }
                            } else {
                                // Zero-skip flight delivery: wheel moved 1-3 cards ahead while decoding;
                                // keep latest completed frame for fluid high-speed scrubbing instead of discarding!
                                if let Ok(mut slot) = flight_w.lock() {
                                    *slot = Some((library_id, idx, arc_img));
                                }
                            }
                            let hv = hwnd_w.load(Ordering::Relaxed);
                            let mv = msg_w.load(Ordering::Relaxed) as u32;
                            if hv != 0 && mv != 0 {
                                unsafe {
                                    let _ = PostMessageW(HWND(hv as *mut _), mv, WPARAM(0), LPARAM(0));
                                }
                            }
                        }
                    }
                }
            });
        }

        Some(Self {
            urgent_seq,
            state_cv,
            ready_urgent,
            latest_flight_ready,
            failed,
            focus_idx,
            scroll_dir,
            total,
            cancelled,
            notify_hwnd,
            notify_msg,
        })
    }

    fn bind_notify(&self, hwnd_val: usize, msg: u32) {
        self.notify_hwnd.store(hwnd_val, Ordering::Relaxed);
        self.notify_msg.store(msg as usize, Ordering::Relaxed);
    }

    fn set_focus(&self, idx: usize, dir: i8, prefetch_enabled: bool) {
        let clamped = idx.min(self.total.saturating_sub(1));
        let prev_idx = self.focus_idx.swap(clamped, Ordering::Relaxed);
        let eff_dir = if dir == 0 {
            self.scroll_dir.load(Ordering::Relaxed)
        } else {
            self.scroll_dir.swap(dir, Ordering::Relaxed);
            dir
        };
        if !prefetch_enabled {
            return;
        }
        if prev_idx != clamped {
            let queue = VecDeque::from(build_directional_window(
                clamped,
                self.total,
                eff_dir,
                PREVIEW_WARM_FWD,
                PREVIEW_WARM_BWD,
            ));
            let (lock, cvar) = &*self.state_cv;
            if let Ok(mut st) = lock.lock() {
                st.warm_queue = queue;
                st.warm_gen = st.warm_gen.wrapping_add(1);
                cvar.notify_all();
            }
        }
    }

    fn cancel_urgent(&self) {
        self.urgent_seq.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut st) = self.state_cv.0.lock() {
            st.urgent = None;
        }
        if let Ok(mut r) = self.ready_urgent.lock() {
            *r = None;
        }
        if let Ok(mut f) = self.latest_flight_ready.lock() {
            *f = None;
        }
    }

    fn request_urgent(&self, idx: usize) {
        let next = self.urgent_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let (lock, cvar) = &*self.state_cv;
        if let Ok(mut st) = lock.lock() {
            st.urgent = Some((next, idx));
            cvar.notify_all();
        }
    }

    fn take_ready(&self) -> Option<(u64, usize, Arc<DecodedImage>)> {
        self.ready_urgent.lock().ok()?.take()
    }

    fn take_flight_ready(&self) -> Option<(u64, usize, Arc<DecodedImage>)> {
        self.latest_flight_ready.lock().ok()?.take()
    }

    fn is_failed(&self, idx: usize) -> bool {
        self.failed.lock().map(|f| f.contains(&idx)).unwrap_or(false)
    }
}

impl Drop for PreviewPool {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.urgent_seq.fetch_add(1, Ordering::AcqRel);
        let (lock, cvar) = &*self.state_cv;
        if let Ok(mut st) = lock.lock() {
            st.urgent = None;
            st.warm_queue.clear();
            cvar.notify_all();
        }
    }
}

/// Tier 3: 2-worker latest-wins async 100% original full-res decode pool (also works for 1-file folders!).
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
        if total == 0 {
            return None;
        }

        let req_seq = Arc::new(AtomicU64::new(0));
        let req_cv = Arc::new((Mutex::new(None::<(u64, usize)>), Condvar::new()));
        let ready = Arc::new(Mutex::new(None::<(u64, usize, Arc<DecodedImage>)>));
        let in_flight = Arc::new(Mutex::new(HashSet::<usize>::new()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let notify_hwnd = Arc::new(AtomicUsize::new(0));
        let notify_msg = Arc::new(AtomicUsize::new(0));

        let workers = if total <= 4 { 1 } else { 2 };
        let folder_files: Option<Arc<Vec<PathBuf>>> = match source {
            SourceKind::Folder { files } => Some(Arc::new(files.clone())),
            SourceKind::Archive { .. } => None,
        };
        let archive_arc: Option<Arc<MemoryArchive>> = match source {
            SourceKind::Archive { archive, .. } => Some(Arc::clone(archive)),
            SourceKind::Folder { .. } => None,
        };

        for _ in 0..workers {
            let seq_w = Arc::clone(&req_seq);
            let cv_w = Arc::clone(&req_cv);
            let ready_w = Arc::clone(&ready);
            let infl_w = Arc::clone(&in_flight);
            let cache_w = Arc::clone(&cache);
            let cancel_w = Arc::clone(&cancelled);
            let hwnd_w = Arc::clone(&notify_hwnd);
            let msg_w = Arc::clone(&notify_msg);
            let files_w = folder_files.as_ref().map(Arc::clone);
            let arc_w = archive_arc.as_ref().map(Arc::clone);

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
                        if let Some((my_seq, idx)) = guard.take() {
                            if seq_w.load(Ordering::Acquire) != my_seq {
                                continue;
                            }
                            let mut infl = infl_w.lock().unwrap();
                            if infl.insert(idx) {
                                break (my_seq, idx);
                            }
                            *guard = Some((my_seq, idx));
                            drop(infl);
                            let (g2, _) = match cvar.wait_timeout(guard, std::time::Duration::from_millis(10)) {
                                Ok(res) => res,
                                Err(_) => return,
                            };
                            guard = g2;
                            continue;
                        }
                        guard = match cvar.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                };
                let (my_seq, idx) = job;
                if cancel_w.load(Ordering::Acquire) || seq_w.load(Ordering::Acquire) != my_seq {
                    if let Ok(mut infl) = infl_w.lock() {
                        infl.remove(&idx);
                    }
                    continue;
                }

                let cached = cache_w.lock().ok().and_then(|mut c| c.get(idx));
                let decoded = if let Some(hit) = cached {
                    Some(hit)
                } else {
                    let res = if let Some(ref files) = files_w {
                        files
                            .get(idx)
                            .and_then(|p| decode_file_unlocked_with_opts(p, decode_opts).ok())
                    } else if let Some(ref arc) = arc_w {
                        arc.read_entry(idx).ok().and_then(|(name, bytes)| {
                            let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                            decode_bytes_with_opts(&bytes, ext, None, decode_opts).ok()
                        })
                    } else {
                        None
                    };
                    res.map(|img| {
                        let arc_img = Arc::new(img);
                        if let Ok(mut c) = cache_w.lock() {
                            c.insert(idx, Arc::clone(&arc_img));
                        }
                        arc_img
                    })
                };

                if let Ok(mut infl) = infl_w.lock() {
                    infl.remove(&idx);
                }
                cv_w.1.notify_all();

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
        }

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
            cvar.notify_all();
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

/// Single persistent latest-wins directional Tier 3 neighbor prefetcher (`BELOW_NORMAL`, skips cloud placeholders).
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

        thread::spawn(move || {
            set_current_thread_below_normal();
            loop {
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
                        files.get(idx).and_then(|p| {
                            if is_cloud_placeholder_file(p) {
                                return None;
                            }
                            decode_file_unlocked_with_opts(p, decode_opts).ok()
                        })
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

    fn cancel_current(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut g) = self.queue_cv.0.lock() {
            *g = None;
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
    scroll_dir: i8,
    sort_order: SortOrder,
    prefetch_enabled: bool,
    decode_opts: DecodeOptions,
    cache: Arc<Mutex<LruCache>>,
    preview_cache: Arc<Mutex<LruCache>>,
    prefetch_worker: Option<PrefetchWorker>,
    thumb_pool: Option<ThumbPool>,
    preview_pool: Option<PreviewPool>,
    async_switch: Option<AsyncSwitchPool>,
    bg_pools_started: bool,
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
    let frames_bytes: usize = img
        .frames
        .iter()
        .map(|f| f.rgba.len().saturating_add(f.hdr_rgba16f.as_ref().map(|h| h.len() * 2).unwrap_or(0)))
        .sum();
    let vec_bytes = img.vector_svg_data.as_ref().map(|v| v.len()).unwrap_or(0);
    frames_bytes.saturating_add(vec_bytes)
}

impl LruCache {
    fn new_with_limits(capacity: usize, max_bytes: usize) -> Self {
        Self {
            capacity,
            max_bytes,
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
    /// Zero-contention opener: when `start_bg_now == false`, background thumbnail/preview warmers do NOT
    /// compete for disk/CPU until `start_background_pools()` is called after the first frame is visible!
    pub fn open_with_options_ex(
        path: &Path,
        sort_order: SortOrder,
        prefetch_enabled: bool,
        decode_opts: DecodeOptions,
        start_bg_now: bool,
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
        Ok(Self::from_parts(
            source,
            index,
            sort_order,
            prefetch_enabled,
            decode_opts,
            None,
            start_bg_now,
        ))
    }

    /// Ultra-fast cold-start constructor from a pre-decoded first image (decoded in parallel with D3D11 init!)
    /// and a pre-sorted sibling list, keeping background warmers quiet until after `ShowWindow()`.
    pub fn from_predecoded_folder(
        files: Vec<PathBuf>,
        index: usize,
        first_img: Arc<DecodedImage>,
        sort_order: SortOrder,
        prefetch_enabled: bool,
        decode_opts: DecodeOptions,
    ) -> Self {
        Self::from_parts(
            SourceKind::Folder { files },
            index,
            sort_order,
            prefetch_enabled,
            decode_opts,
            Some(first_img),
            false,
        )
    }

    fn from_parts(
        source: SourceKind,
        index: usize,
        sort_order: SortOrder,
        prefetch_enabled: bool,
        decode_opts: DecodeOptions,
        predecoded_first: Option<Arc<DecodedImage>>,
        start_bg_now: bool,
    ) -> Self {
        let library_id = NEXT_LIBRARY_ID.fetch_add(1, Ordering::Relaxed);
        let cache = Arc::new(Mutex::new(LruCache::new_with_limits(
            FULL_LRU_CAPACITY,
            FULL_LRU_MAX_BYTES,
        )));
        let preview_cache = Arc::new(Mutex::new(LruCache::new_with_limits(
            PREVIEW_CAPACITY,
            PREVIEW_MAX_BYTES,
        )));
        if let Some(ref img) = predecoded_first {
            if let Ok(mut pc) = preview_cache.lock() {
                pc.insert(index, Arc::clone(img));
            }
            if !img.is_preview {
                if let Ok(mut fc) = cache.lock() {
                    fc.insert(index, Arc::clone(img));
                }
            }
        }
        let async_switch = AsyncSwitchPool::spawn(library_id, &source, decode_opts, Arc::clone(&cache));
        let (prefetch_worker, thumb_pool, preview_pool) = if start_bg_now {
            (
                PrefetchWorker::spawn(&source, decode_opts, Arc::clone(&cache)),
                ThumbPool::spawn(&source, index, decode_opts),
                PreviewPool::spawn(
                    library_id,
                    &source,
                    index,
                    decode_opts,
                    Arc::clone(&preview_cache),
                    Arc::clone(&cache),
                    prefetch_enabled,
                ),
            )
        } else {
            (None, None, None)
        };
        Self {
            library_id,
            source,
            index,
            scroll_dir: 1,
            sort_order,
            prefetch_enabled,
            decode_opts,
            cache,
            preview_cache,
            prefetch_worker,
            thumb_pool,
            preview_pool,
            async_switch,
            bg_pools_started: start_bg_now,
            notify_hwnd: 0,
            notify_msg: 0,
        }
    }

    /// Starts background `ThumbPool`, `PreviewPool`, and `PrefetchWorker` cleanly AFTER the first frame is on screen!
    pub fn start_background_pools(&mut self) {
        if self.bg_pools_started {
            return;
        }
        self.bg_pools_started = true;
        self.prefetch_worker = PrefetchWorker::spawn(&self.source, self.decode_opts, Arc::clone(&self.cache));
        self.thumb_pool = ThumbPool::spawn(&self.source, self.index, self.decode_opts);
        self.preview_pool = PreviewPool::spawn(
            self.library_id,
            &self.source,
            self.index,
            self.decode_opts,
            Arc::clone(&self.preview_cache),
            Arc::clone(&self.cache),
            self.prefetch_enabled,
        );
        if self.notify_hwnd != 0 && self.notify_msg != 0 {
            if let Some(ref pool) = self.thumb_pool {
                pool.bind_notify(self.notify_hwnd, self.notify_msg);
            }
            if let Some(ref prev) = self.preview_pool {
                prev.bind_notify(self.notify_hwnd, self.notify_msg);
            }
            if let Some(ref sw) = self.async_switch {
                sw.bind_notify(self.notify_hwnd, self.notify_msg);
            }
        }
        self.spawn_prefetch();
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
        if let Some(ref prev) = self.preview_pool {
            prev.bind_notify(hwnd_val, msg);
        }
        if let Some(ref sw) = self.async_switch {
            sw.bind_notify(hwnd_val, msg);
        }
    }

    pub fn has_hot_cache_for(&self, idx: usize) -> bool {
        if self.cache.lock().map(|c| c.contains(idx)).unwrap_or(false) {
            return true;
        }
        self.preview_cache.lock().map(|c| c.contains(idx)).unwrap_or(false)
    }

    pub fn is_preview_failed(&self, idx: usize) -> bool {
        self.preview_pool
            .as_ref()
            .map(|p| p.is_failed(idx))
            .unwrap_or(false)
    }

    /// Apple Photos / Win11 Photos 3-tier progressive switch with Win11 `thumbcache_1280.db` fast path!
    pub fn switch_to_progressive(
        &mut self,
        idx: usize,
        scroll_dir: i8,
        is_fast_scrub: bool,
    ) -> Option<Arc<DecodedImage>> {
        if !self.bg_pools_started {
            self.start_background_pools();
        }
        let len = self.len();
        if len == 0 {
            return None;
        }
        let target = idx.min(len - 1);
        let dir = if scroll_dir != 0 { scroll_dir } else { self.scroll_dir };
        self.index = target;
        self.scroll_dir = dir;
        self.set_thumb_focus(target);
        if let Some(ref prev) = self.preview_pool {
            prev.set_focus(target, dir, self.prefetch_enabled);
        }
        if is_fast_scrub {
            if let Some(ref pf) = self.prefetch_worker {
                pf.cancel_current();
            }
        }

        // Tier 3 hit: 100% original lossless pixels ready in RAM
        if let Some(full) = self.cache.lock().ok().and_then(|mut c| c.get(target)) {
            if let Some(ref prev) = self.preview_pool {
                prev.cancel_urgent();
            }
            if let Some(ref sw) = self.async_switch {
                sw.cancel_pending();
            }
            if !is_fast_scrub {
                self.spawn_prefetch();
            }
            return Some(full);
        }

        // Tier 2 hit: crisp 1280-1440px viewport preview ready in RAM (0ms display!)
        if let Some(prev_img) = self.preview_cache.lock().ok().and_then(|mut c| c.get(target)) {
            if let Some(ref prev) = self.preview_pool {
                prev.cancel_urgent();
            }
            if !is_fast_scrub {
                if prev_img.is_preview {
                    if let Some(ref sw) = self.async_switch {
                        sw.request(target);
                    }
                } else {
                    self.spawn_prefetch();
                }
            } else if let Some(ref sw) = self.async_switch {
                sw.cancel_pending();
            }
            return Some(prev_img);
        }

        // Cold RAM miss: check Windows 11 native `thumbcache_1280.db` synchronously (<0.4ms, zero file lock!)
        if let SourceKind::Folder { ref files } = self.source {
            if let Some(p) = files.get(target) {
                if let Some((rgba, w, h, has_alpha)) = query_shell_preview_cache(p, 640) {
                    let source_bytes = std::fs::metadata(p).map(|m| m.len() as usize).unwrap_or(0);
                    let arc_img = Arc::new(DecodedImage {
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
                        format_name: format_label_from_path(p),
                        color_info: "sRGB (Win11 Cache)".to_string(),
                        exif: ExifSummary::default(),
                        source_bytes,
                        decode_ms: 0.3,
                        vector_svg_data: None,
                        is_preview: true,
                    });
                    if let Ok(mut pc) = self.preview_cache.lock() {
                        pc.insert(target, Arc::clone(&arc_img));
                    }
                    if !is_fast_scrub {
                        if let Some(ref sw) = self.async_switch {
                            sw.request(target);
                        }
                    } else if let Some(ref sw) = self.async_switch {
                        sw.cancel_pending();
                    }
                    return Some(arc_img);
                }
            }
        }

        // Full miss (not in RAM and not in Win11 thumbcache_1280.db): urgent async Tier 2 decode!
        if let Some(ref sw) = self.async_switch {
            sw.cancel_pending();
        }
        if let Some(ref prev) = self.preview_pool {
            prev.request_urgent(target);
            None
        } else {
            self.load_at(target).ok()
        }
    }

    pub fn request_full_upgrade_current(&mut self) -> Option<Arc<DecodedImage>> {
        let cur = self.index;
        if let Some(full) = self.cache.lock().ok().and_then(|mut c| c.get(cur)) {
            if let Some(ref sw) = self.async_switch {
                sw.cancel_pending();
            }
            self.spawn_prefetch();
            return Some(full);
        }
        if let Some(ref sw) = self.async_switch {
            sw.request(cur);
        }
        None
    }

    /// Polls completed async decode results:
    /// 1. Tier 3 full-res exact match (highest priority).
    /// 2. Tier 2 preview exact match.
    /// 3. During high-speed flywheel flight (`is_fast_scrub == true`), accepts nearby freshly completed
    ///    Tier 2 previews (`circular_dist <= 8`) so the canvas NEVER freezes or skips frames!
    pub fn take_ready_async_image(&mut self, is_fast_scrub: bool) -> Option<(usize, Arc<DecodedImage>, bool)> {
        if let Some((lib_id, idx, img)) = self.async_switch.as_ref().and_then(|s| s.take_ready()) {
            if lib_id == self.library_id && idx == self.index {
                self.spawn_prefetch();
                return Some((idx, img, true));
            }
        }
        if let Some((lib_id, idx, img)) = self.preview_pool.as_ref().and_then(|p| p.take_ready()) {
            if lib_id == self.library_id && idx == self.index {
                let is_full = !img.is_preview;
                if is_full {
                    self.spawn_prefetch();
                }
                return Some((idx, img, is_full));
            }
        }
        if is_fast_scrub {
            if let Some((lib_id, idx, img)) = self.preview_pool.as_ref().and_then(|p| p.take_flight_ready()) {
                if lib_id == self.library_id && circular_dist(idx, self.index, self.len()) <= 8 {
                    return Some((idx, img, false));
                }
            }
        }
        None
    }

    pub fn set_thumb_focus(&self, idx: usize) {
        if let Some(ref pool) = self.thumb_pool {
            pool.set_focus(idx);
        }
    }

    pub fn set_preview_focus(&self, idx: usize, dir: i8) {
        if let Some(ref pool) = self.preview_pool {
            pool.set_focus(idx, dir, self.prefetch_enabled);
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
        self.bg_pools_started = true;
        self.prefetch_worker = PrefetchWorker::spawn(&self.source, self.decode_opts, Arc::clone(&self.cache));
        self.thumb_pool = ThumbPool::spawn_seeded(&self.source, self.index, self.decode_opts, seed_thumbs);
        self.preview_pool = PreviewPool::spawn(
            self.library_id,
            &self.source,
            self.index,
            self.decode_opts,
            Arc::clone(&self.preview_cache),
            Arc::clone(&self.cache),
            self.prefetch_enabled,
        );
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
            if let Some(ref prev) = self.preview_pool {
                prev.bind_notify(self.notify_hwnd, self.notify_msg);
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
                if let Ok(mut pc) = self.preview_cache.lock() {
                    pc.clear();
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
        if let Ok(mut pc) = self.preview_cache.lock() {
            pc.clear();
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
                    if let Ok(mut pc) = self.preview_cache.lock() {
                        pc.clear();
                    }
                    self.prefetch_worker = None;
                    self.thumb_pool = None;
                    self.preview_pool = None;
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

        if let Ok(mut c) = self.cache.lock() {
            c.remove_and_shift(deleted_idx);
        }
        if let Ok(mut pc) = self.preview_cache.lock() {
            pc.remove_and_shift(deleted_idx);
        }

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
        self.load_current_progressive().map(Some)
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

    /// Display-first progressive open:
    /// 1. Tier 3 RAM hit -> instant full-res.
    /// 2. Tier 2 RAM hit -> instant crisp preview (+ async Tier 3 upgrade).
    /// 3. Win11 `thumbcache_1280.db` hit (`< 0.5 ms`!) or zero-copy WIC DCT preview (`~5-15 ms`) -> immediate Tier 3 upgrade!
    pub fn load_current_progressive(&mut self) -> Result<Arc<DecodedImage>, String> {
        let cur = self.index;
        if let Ok(mut c) = self.cache.lock() {
            if let Some(hit) = c.get(cur) {
                self.spawn_prefetch();
                return Ok(hit);
            }
        }
        if let Ok(mut pc) = self.preview_cache.lock() {
            if let Some(hit) = pc.get(cur) {
                if hit.is_preview {
                    if let Some(ref sw) = self.async_switch {
                        sw.request(cur);
                    }
                } else {
                    self.spawn_prefetch();
                }
                return Ok(hit);
            }
        }
        let decoded = self.decode_preview_index_direct(cur)?;
        let is_preview = decoded.is_preview;
        let arc_img = Arc::new(decoded);
        if let Ok(mut pc) = self.preview_cache.lock() {
            pc.insert(cur, Arc::clone(&arc_img));
        }
        if !is_preview {
            if let Ok(mut fc) = self.cache.lock() {
                fc.insert(cur, Arc::clone(&arc_img));
            }
            self.spawn_prefetch();
        } else if let Some(ref sw) = self.async_switch {
            sw.request(cur);
        }
        Ok(arc_img)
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
        if let Ok(mut pc) = self.preview_cache.lock() {
            pc.clear();
        }
        self.load_current()
    }

    pub fn step_progressive(&mut self, delta: isize, loop_folder: bool) -> Option<Arc<DecodedImage>> {
        let count = self.len();
        if count == 0 {
            return None;
        }
        let next = if loop_folder {
            ((self.index as isize + delta).rem_euclid(count as isize)) as usize
        } else {
            (self.index as isize + delta).clamp(0, count as isize - 1) as usize
        };
        let dir: i8 = if delta >= 0 { 1 } else { -1 };
        if next == self.index && !loop_folder {
            return self.load_at(self.index).ok();
        }
        self.switch_to_progressive(next, dir, false)
    }

    pub fn jump_to(&mut self, idx: usize) -> Result<Arc<DecodedImage>, String> {
        if self.len() == 0 {
            return Err("当前目录无可查看图片".into());
        }
        let target = idx.min(self.len() - 1);
        let dir: i8 = if target >= self.index { 1 } else { -1 };
        if let Some(ref prev) = self.preview_pool {
            prev.cancel_urgent();
            prev.set_focus(target, dir, self.prefetch_enabled);
        }
        if let Some(ref sw) = self.async_switch {
            sw.cancel_pending();
        }
        self.index = target;
        self.scroll_dir = dir;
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

    fn decode_preview_index_direct(&self, idx: usize) -> Result<DecodedImage, String> {
        match &self.source {
            SourceKind::Folder { files } => {
                let p = files.get(idx).ok_or_else(|| "索引越界".to_string())?;
                decode_preview_fast_with_win11_cache(p, self.decode_opts, true)
            }
            SourceKind::Archive { archive, .. } => {
                let (name, bytes) = archive
                    .read_entry(idx)
                    .map_err(|e| format!("读取压缩包条目失败: {e}"))?;
                let ext = Path::new(&name).extension().and_then(|s| s.to_str());
                decode_preview_bytes(&bytes, ext, PREVIEW_MAX_EDGE, self.decode_opts)
            }
        }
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
        if !self.prefetch_enabled || !self.bg_pools_started {
            return;
        }
        let count = self.len();
        if count <= 1 {
            return;
        }
        let cur = self.index;
        let fwd = self.scroll_dir >= 0;
        let step = |d: usize, forward: bool| -> usize {
            if forward {
                (cur + d) % count
            } else {
                (cur + count - (d % count)) % count
            }
        };
        let candidates = [
            step(1, fwd),
            step(2, fwd),
            step(1, !fwd),
            step(3, fwd),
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
    fn directional_window_biases_scroll_direction_without_duplicates() {
        let fwd = build_directional_window(5, 30, 1, 6, 2);
        assert_eq!(&fwd[..4], &[6, 7, 8, 4]);
        assert!(!fwd.contains(&5));

        let bwd = build_directional_window(5, 30, -1, 6, 2);
        assert_eq!(&bwd[..4], &[4, 3, 2, 6]);
        assert!(!bwd.contains(&5));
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

        let mut lib = ImageLibrary::open_with_options_ex(
            &p1,
            SortOrder::NaturalName,
            false,
            DecodeOptions::default(),
            true,
        )
        .unwrap();
        assert_eq!(lib.len(), 3);
        assert_eq!(lib.current_index(), 1);
        let _ = lib.jump_to(0).unwrap();
        let _ = lib.jump_to(2).unwrap();
        let _ = lib.jump_to(1).unwrap();
        let old_lib_id = lib.library_id();

        std::fs::remove_file(&p1).unwrap();
        let next1 = lib.remove_current_and_advance().unwrap().expect("should have next image");
        assert_eq!(lib.len(), 2);
        assert_eq!(lib.current_index(), 1);
        assert_eq!(next1.width, 24);
        assert_eq!(lib.all_display_names(), vec!["01_red.bmp", "03_blue.bmp"]);
        assert_ne!(lib.library_id(), old_lib_id);

        std::fs::remove_file(&p2).unwrap();
        let next2 = lib.remove_current_and_advance().unwrap().expect("should clamp to previous image");
        assert_eq!(lib.len(), 1);
        assert_eq!(lib.current_index(), 0);
        assert_eq!(next2.width, 16);
        assert_eq!(lib.all_display_names(), vec!["01_red.bmp"]);

        std::fs::remove_file(&p0).unwrap();
        let next3 = lib.remove_current_and_advance().unwrap();
        assert!(next3.is_none());
        assert_eq!(lib.len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn single_large_photo_progressive_open_returns_preview_then_upgrades_to_full() {
        let dir = std::env::temp_dir().join(format!(
            "zero_prog_open_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let big_jpg = dir.join("big_2400x1600.jpg");
        let rgb = image::RgbImage::from_fn(2400, 1600, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 80])
        });
        image::DynamicImage::ImageRgb8(rgb)
            .save(&big_jpg)
            .expect("save 2400x1600 jpeg");

        let mut lib = ImageLibrary::open_with_options_ex(
            &big_jpg,
            SortOrder::NaturalName,
            false,
            DecodeOptions::default(),
            true,
        )
        .unwrap();
        assert_eq!(lib.len(), 1);

        let prev = lib.load_current_progressive().expect("progressive open");
        assert!(prev.is_preview, "large 2400x1600 photo should open via Tier 2 crisp preview first");
        assert_eq!((prev.width, prev.height), (2400, 1600));
        assert_eq!((prev.frames[0].width, prev.frames[0].height), (1440, 960));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut upgraded = None;
        while std::time::Instant::now() < deadline {
            if let Some((idx, full, is_full)) = lib.take_ready_async_image(false) {
                if idx == 0 && is_full {
                    upgraded = Some(full);
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let full = upgraded.expect("Tier 3 full-res upgrade should arrive asynchronously");
        assert!(!full.is_preview);
        assert_eq!((full.width, full.height), (2400, 1600));
        assert_eq!((full.frames[0].width, full.frames[0].height), (2400, 1600));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
