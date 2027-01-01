use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, EnumDisplaySettingsW, GetMonitorInfoW,
    MonitorFromPoint, MonitorFromWindow, SetWindowRgn, BITMAPINFOHEADER, BI_RGB, DEVMODEW,
    ENUM_CURRENT_SETTINGS, HRGN, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, RGN_OR,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, WaitForSingleObject,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_SHIFT,
};
use windows::Win32::UI::Input::Pointer::{GetPointerInfo, POINTER_INFO};
use windows::Win32::UI::WindowsAndMessaging::PT_TOUCH;
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClassNameW, GetCursorPos,
    GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsIconic,
    KillTimer, LoadCursorW, LoadIconW, PeekMessageW, PostMessageW, PostQuitMessage,
    RegisterClassExW, RemovePropW, SetCursor, SetLayeredWindowAttributes, SetPropW, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, CS_DBLCLKS,
    GWL_EXSTYLE, GWLP_USERDATA, GW_HWNDPREV, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT,
    HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
    IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, LWA_ALPHA, MINMAXINFO, MSG, PM_NOREMOVE,
    PM_REMOVE, SC_MAXIMIZE, SC_RESTORE, SIZE_MINIMIZED, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER,
    SW_MINIMIZE, SW_SHOW, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WMSZ_BOTTOM, WMSZ_BOTTOMLEFT,
    WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WM_ACTIVATE,
    WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ENTERSIZEMOVE,
    WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVING,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE, WM_SIZING, WM_SYSCOMMAND,
    WM_TIMER, WM_WINDOWPOSCHANGED, WM_XBUTTONUP, WNDCLASSEXW, WS_EX_ACCEPTFILES, WS_EX_LAYERED,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
};

use zero_core::{
    compute_autofit_window_size, compute_cursor_anchored_zoom_f64, compute_restored_window_pos,
    compute_snapped_resize_rect, compute_window_zoom_rect, decompose_oversized_axis,
    detect_system_language, dynamic_wallpaper_index, is_supported_archive_ext,
    launch_win11_print_pictures, list_sibling_images_sorted, move_to_recycle_bin,
    normalize_window_rect_for_memory, rasterize_svg_region, resolve_accent_rgb_f32,
    snap_window_rect, strings, Action, AutoHideMode, BackdropStyle, DecodeOptions, DecodedFrame,
    DecodedImage, LanguagePref, ResizeSnapEdge, SortOrder, UiLang, UiTheme, WinRect, ZeroConfig,
    CARD_BG_PRESETS, DYNAMIC_WALLPAPERS, MAX_WINDOW_ZOOM_DIM, SUPPORTED_ARCHIVE_EXTS,
    SUPPORTED_IMAGE_EXTS,
};

use crate::glass::{Spring1D, TactileSpring};
use crate::input::{resolve_keyboard_action, DragMode, MouseDragState, ResizeEdge};
use crate::integration::{get_current_exe_dir, pick_folder_dialog};
use crate::loader::{decode_preview_fast_with_win11_cache, ImageLibrary};
use crate::menu::{
    show_context_menu, MenuKind, MenuState, CMD_ALWAYS_ON_TOP, CMD_BG_BLACK, CMD_BG_CHECKER,
    CMD_BG_TRANSPARENT, CMD_BG_WHITE, CMD_CARD_BG_BASE, CMD_CENTER_WIN, CMD_CLEAR_WALLPAPER,
    CMD_CLOSE_MEDIA, CMD_COPY_IMAGE, CMD_DELETE_FILE, CMD_DYN_WALLPAPER_BASE, CMD_EXIT,
    CMD_FIRST_IMAGE, CMD_FLIP_H, CMD_FLIP_V, CMD_FULLSCREEN, CMD_LAST_IMAGE, CMD_MINIMIZE,
    CMD_NEXT_FRAME, CMD_NEXT_IMAGE, CMD_NEXT_WALLPAPER, CMD_OPEN_ABOUT, CMD_OPEN_FILE,
    CMD_OPEN_FOLDER, CMD_OPEN_PREFS, CMD_OPEN_PROPERTIES, CMD_PICK_WALLPAPER, CMD_PLAY_PAUSE,
    CMD_PREV_FRAME, CMD_PREV_IMAGE, CMD_PRINT_IMAGE, CMD_REOPEN_CURRENT, CMD_REVEAL_EXPLORER,
    CMD_ROTATE_0, CMD_ROTATE_CCW, CMD_ROTATE_CW, CMD_SCALE_100, CMD_SCALE_200, CMD_SCALE_50,
    CMD_SET_WALLPAPER, CMD_SORT_NAME, CMD_SORT_SIZE, CMD_SORT_TIME, CMD_THEME_LIGHT_CARD,
    CMD_THEME_LIQUID_GLASS, CMD_TOGGLE_LOOP, CMD_TOGGLE_OSD, CMD_TOGGLE_PLAYLIST, CMD_ZOOM_FIT,
};
use crate::osc::{
    dock_metrics, dock_visible_indices, hit_test as osc_hit_test, is_in_thumb_dock_hover_band,
    playlist_scrollbar_metrics, scrub_track_bounds, ImageHudData, OscHit, OscViewData,
};
use crate::prefs_window::{
    EmbeddedPrefs, PrefsOutcome, PrefsTab, PropGroup, StructuredProps, PREFS_PANEL_H,
    PREFS_PANEL_W,
};
use crate::renderer::{FrameStyle, GpuTexKey, Renderer};
use crate::wallpaper::{
    apply_cropped_wallpaper, EmbeddedWallpaperCrop, WallpaperApplyRequest, WallpaperOutcome,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_MOUSEHWHEEL: u32 = 0x020E;
const WM_POINTERUPDATE: u32 = 0x0245;
const WM_POINTERDOWN: u32 = 0x0246;
const WM_POINTERUP: u32 = 0x0247;
const WM_POINTERCAPTURECHANGED: u32 = 0x024C;
pub(crate) const WM_APP_ASYNC_READY: u32 = 0x8001;
const MK_LBUTTON_MASK: usize = 0x0001;
const MK_CONTROL_MASK: usize = 0x0008;
const TIMER_ANIM_ID: usize = 1;
const TIMER_OSC_HIDE_ID: usize = 2;
const TIMER_MODAL_ANIM_ID: usize = 3;
const TIMER_ZOOM_SETTLE_ID: usize = 4;
const TIMER_SELFTEST_CLOSE_ID: usize = 5;
const TIMER_TOPMOST_HEAL_ID: usize = 6;
const TIMER_DOCK_TIP_ID: usize = 7;
const DOCK_TIP_DELAY_MS: u32 = 1000;
const OSC_HIDE_DELAY_MS: u32 = 1500;
const ZOOM_ENVELOPE_SETTLE_IDLE_MS: u32 = 480;
const ZOOM_TOAST_DURATION_MS: u64 = 750;
const ZOOM_TOAST_FADE_MS: f32 = 220.0;
const XBUTTON1_ID: u16 = 0x0001;
const XBUTTON2_ID: u16 = 0x0002;

/// Atomic re-entrancy guard for synchronous `SetWindowPos` -> `WM_SIZE` callbacks.
/// MUST be an atomic static (never a `&mut self` field) so LLVM `noalias` optimization
/// cannot dead-store-eliminate `true` across `SetWindowPos`, and so `WM_SIZE` never
/// constructs a second `&mut ViewerApp` alias during programmatic resize.
static IN_PROGRAMMATIC_RESIZE: AtomicBool = AtomicBool::new(false);
/// True while a Win32 modal dialog owned by Zero has temporarily suspended `WS_EX_TOPMOST`
/// so `WM_ACTIVATE` / `WM_WINDOWPOSCHANGED` never re-assert `HWND_TOPMOST` over the dialog.
static TOPMOST_SUSPENDED: AtomicBool = AtomicBool::new(false);

fn clean_display_path(p: impl AsRef<Path>) -> PathBuf {
    let p = p.as_ref();
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

/// Compute a 1D envelope span `(origin, len)` <= `max_dim` that strictly contains `[req_lo, req_hi]`
/// while expanding up to `[opt_lo, opt_hi]` when budget permits.
fn compute_envelope_span(req_lo: i32, req_hi: i32, opt_lo: i32, opt_hi: i32, max_dim: i32) -> (i32, i32) {
    let max_dim = max_dim.max(1);
    let (rlo, rhi) = if req_hi - req_lo <= max_dim {
        (req_lo, req_hi)
    } else {
        let mid = (req_lo as i64 + req_hi as i64) / 2;
        let lo = (mid - (max_dim as i64) / 2) as i32;
        (lo, lo + max_dim)
    };
    let dlo = rlo.min(opt_lo);
    let dhi = rhi.max(opt_hi);
    if dhi - dlo <= max_dim {
        return (dlo, (dhi - dlo).max(1));
    }
    let req_mid = (rlo as i64 + rhi as i64) / 2;
    let mut lo = ((req_mid - (max_dim as i64) / 2) as i32).min(rlo);
    let hi = (lo + max_dim).max(rhi);
    lo = (hi - max_dim).min(rlo);
    (lo, (hi - lo).clamp(1, max_dim))
}

/// Exact linear-in-zoom progression fraction `f = (next_z - prev_z) / (target_z - prev_z)`.
/// Because cursor-pinned center `cx(z) = ax + (cx0 - ax) * (z / z0)` is strictly linear in `z` (NOT `ln z`),
/// stepping center/pan by `f` while advancing `z` in perceptual log-space keeps the pixel under the mouse
/// cursor mathematically pinned to 0.000000 px on EVERY intermediate animation frame (ZERO parabolic wobble!).
fn zoom_anchor_progress(prev_z: f64, next_z: f64, target_z: f64, fallback_a: f64) -> f64 {
    let dz_total = target_z - prev_z;
    if dz_total.abs() > 1e-7 {
        ((next_z - prev_z) / dz_total).clamp(0.0, 1.0)
    } else {
        fallback_a
    }
}

fn default_welcome_window_size(dpi_scale: f32, work_w: i32, work_h: i32) -> (i32, i32) {
    let s = dpi_scale.clamp(1.0, 2.5);
    let w = ((PREFS_PANEL_W * s).round() as i32).min(work_w).max(320.min(work_w));
    let h = ((PREFS_PANEL_H * s).round() as i32).min(work_h).max(240.min(work_h));
    (w, h)
}

#[derive(Debug, Clone, Copy)]
struct ScrubAnchor {
    locked_x: i32,
    locked_w: i32,
    locked_bottom: i32,
    track_screen_l: f32,
    track_screen_r: f32,
}

/// Width-locked & bottom-anchored window geometry during scrub-bar dragging.
/// Keeps `left`, `width`, and `bottom` 100% stationary so the bottom scrub track
/// never shifts horizontally or vertically under the cursor across mixed-size images.
fn compute_width_locked_scrub_rect(
    iw: u32,
    ih: u32,
    locked_x: i32,
    locked_w: i32,
    locked_bottom: i32,
    work: WinRect,
    dpi_scale: f32,
) -> (i32, i32, i32, i32, f64) {
    let work_h = (work.bottom - work.top).max(240);
    let min_h = ((232.0 * dpi_scale.clamp(1.0, 2.5)).ceil() as i32)
        .min(work_h)
        .max(1);
    let eff_bottom = locked_bottom.max(work.top + min_h);
    let max_h = (eff_bottom - work.top).max(min_h).min(MAX_WINDOW_ZOOM_DIM);
    let win_w = locked_w.clamp(1, MAX_WINDOW_ZOOM_DIM);
    let ideal_h = ((win_w as f64 * ih.max(1) as f64) / iw.max(1) as f64).round() as i32;
    let win_h = ideal_h.clamp(min_h, max_h);
    let new_x = locked_x;
    let new_y = eff_bottom - win_h;
    let fit_zoom = (win_w as f64 / iw.max(1) as f64).min(win_h as f64 / ih.max(1) as f64);
    (new_x, new_y, win_w, win_h, fit_zoom)
}

/// Auto-fill (Cover) zoom factor for Fullscreen wallpaper presentation:
/// fills BOTH screen width and height cleanly with zero black bars while strictly preserving aspect ratio.
fn compute_fullscreen_cover_zoom(img_w: u32, img_h: u32, screen_w: i32, screen_h: i32) -> f64 {
    let sw = screen_w.max(1) as f64;
    let sh = screen_h.max(1) as f64;
    let iw = img_w.max(1) as f64;
    let ih = img_h.max(1) as f64;
    (sw / iw).max(sh / ih)
}

/// Clamped visible image rectangle inside a fullscreen viewport so OSC menus, Dock, playlist,
/// and hover zones follow the actual image position/bounds rather than outer fullscreen window corners.
fn compute_fullscreen_image_vis_rect(
    img_w: u32,
    img_h: u32,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    screen_w: f32,
    screen_h: f32,
) -> [f32; 4] {
    let cw = screen_w.max(1.0);
    let ch = screen_h.max(1.0);
    let sw = (img_w.max(1) as f64 * zoom).max(1.0) as f32;
    let sh = (img_h.max(1) as f64 * zoom).max(1.0) as f32;
    let cx = cw * 0.5 + pan_x as f32;
    let cy = ch * 0.5 + pan_y as f32;
    let l = (cx - sw * 0.5).clamp(0.0, cw);
    let t = (cy - sh * 0.5).clamp(0.0, ch);
    let r = (cx + sw * 0.5).clamp((l + 1.0).min(cw), cw);
    let b = (cy + sh * 0.5).clamp((t + 1.0).min(ch), ch);
    [l, t, r, b]
}

/// Return true if `hwnd` currently sits below the Windows taskbar (`Shell_TrayWnd`) in Z-order.
/// Used strictly during manual user drags onto the taskbar while pinned so we raise above the
/// taskbar ONCE without ever calling `SetWindowPos(HWND_TOPMOST)` during Show Desktop.
unsafe fn is_window_below_shell_tray(hwnd: HWND) -> bool {
    let mut cur = GetWindow(hwnd, GW_HWNDPREV);
    let mut steps = 0;
    while let Ok(prev) = cur {
        if prev.0.is_null() || steps >= 64 {
            break;
        }
        let mut cls = [0u16; 32];
        let len = GetClassNameW(prev, &mut cls) as usize;
        if len > 0 {
            let name = String::from_utf16_lossy(&cls[..len]);
            if name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd" {
                return true;
            }
        }
        cur = GetWindow(prev, GW_HWNDPREV);
        steps += 1;
    }
    false
}

/// Mark/unmark the Windows Shell `NonRudeHWND` property so Explorer's RudeAppbar fullscreen
/// detector NEVER flashes or hides the bottom taskbar when a windowed borderless zoom expands
/// across monitor edges (removed only during genuine fullscreen mode).
unsafe fn set_window_non_rude(hwnd: HWND, non_rude: bool) {
    let prop: Vec<u16> = "NonRudeHWND\0".encode_utf16().collect();
    if non_rude {
        let _ = SetPropW(hwnd, PCWSTR(prop.as_ptr()), HANDLE(1 as *mut _));
    } else {
        let _ = RemovePropW(hwnd, PCWSTR(prop.as_ptr()));
    }
}

/// Map an oriented normalized sub-rectangle `[u0, v0, u1, v1]` back to unrotated SVG document
/// normalized coordinates so `rasterize_svg_region` + `transform_rgba` align bit-for-bit.
fn oriented_rect_to_unrotated(
    r: [f64; 4],
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
) -> [f64; 4] {
    let mut u0 = r[0].clamp(0.0, 1.0);
    let mut v0 = r[1].clamp(0.0, 1.0);
    let mut u1 = r[2].clamp(0.0, 1.0);
    let mut v1 = r[3].clamp(0.0, 1.0);
    if flip_h {
        let nu0 = 1.0 - u1;
        let nu1 = 1.0 - u0;
        u0 = nu0;
        u1 = nu1;
    }
    if flip_v {
        let nv0 = 1.0 - v1;
        let nv1 = 1.0 - v0;
        v0 = nv0;
        v1 = nv1;
    }
    match rotation_quarters % 4 {
        1 => [v0, 1.0 - u1, v1, 1.0 - u0],
        2 => [1.0 - u1, 1.0 - v1, 1.0 - u0, 1.0 - v0],
        3 => [1.0 - v1, u0, 1.0 - v0, u1],
        _ => [u0, v0, u1, v1],
    }
}

struct SvgPatchResult {
    gen: u64,
    img_ptr: usize,
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
    raster_zoom: f64,
    oriented_norm_rect: [f64; 4],
    frame: DecodedFrame,
}

struct SvgRasterJob {
    gen: u64,
    svg_bytes: Arc<Vec<u8>>,
    unrot_rect: [f64; 4],
    unrot_w: u32,
    unrot_h: u32,
    img_ptr: usize,
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
    raster_zoom: f64,
    oriented_norm_rect: [f64; 4],
}

/// Single persistent latest-wins SVG re-rasterization worker thread (zero per-zoom thread spawning).
struct SvgRasterWorker {
    pending: Arc<(Mutex<Option<SvgRasterJob>>, Condvar)>,
    cancelled: Arc<AtomicBool>,
}

impl SvgRasterWorker {
    fn spawn(
        gen_ref: Arc<AtomicU64>,
        slot_ref: Arc<Mutex<Option<SvgPatchResult>>>,
        hwnd_val: usize,
    ) -> Self {
        let pending = Arc::new((Mutex::new(None::<SvgRasterJob>), Condvar::new()));
        let cancelled = Arc::new(AtomicBool::new(false));
        let pend_w = Arc::clone(&pending);
        let cancel_w = Arc::clone(&cancelled);
        std::thread::spawn(move || loop {
            let job = {
                let (lock, cvar) = &*pend_w;
                let mut guard = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                loop {
                    if cancel_w.load(Ordering::Acquire) {
                        return;
                    }
                    if let Some(j) = guard.take() {
                        break j;
                    }
                    guard = match cvar.wait(guard) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
            };
            if cancel_w.load(Ordering::Acquire) || gen_ref.load(Ordering::Relaxed) != job.gen {
                continue;
            }
            if let Ok(frame) =
                rasterize_svg_region(&job.svg_bytes, job.unrot_rect, job.unrot_w, job.unrot_h)
            {
                if cancel_w.load(Ordering::Acquire) || gen_ref.load(Ordering::Relaxed) != job.gen {
                    continue;
                }
                if let Ok(mut slot) = slot_ref.lock() {
                    *slot = Some(SvgPatchResult {
                        gen: job.gen,
                        img_ptr: job.img_ptr,
                        rotation_quarters: job.rotation_quarters,
                        flip_h: job.flip_h,
                        flip_v: job.flip_v,
                        raster_zoom: job.raster_zoom,
                        oriented_norm_rect: job.oriented_norm_rect,
                        frame,
                    });
                }
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_val as *mut _),
                        WM_APP_ASYNC_READY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
        Self { pending, cancelled }
    }

    fn submit(&self, job: SvgRasterJob) {
        let (lock, cvar) = &*self.pending;
        if let Ok(mut g) = lock.lock() {
            *g = Some(job);
            cvar.notify_one();
        }
    }
}

impl Drop for SvgRasterWorker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let (lock, cvar) = &*self.pending;
        if let Ok(mut g) = lock.lock() {
            *g = None;
            cvar.notify_all();
        }
    }
}

/// Pure Dock wheel photo-switch step calculation (supports notched wheels & precision touchpads).
/// Returns `(next_idx, applied_signed_step)` so cyclic Dock animations glide in the exact wheel direction.
/// - Vertical wheel (`invert = false`): wheel down (`raw_delta < 0`) -> next (`+1`), wheel up (`raw_delta > 0`) -> prev (`-1`).
/// - Horizontal wheel (`invert = true`): tilt right (`raw_delta > 0`) -> next (`+1`), tilt left (`raw_delta < 0`) -> prev (`-1`).
#[allow(dead_code)]
fn compute_dock_wheel_step(
    cur_idx: usize,
    len: usize,
    delta_accum: &mut i32,
    raw_delta: i16,
    invert: bool,
    fast_spin: bool,
    boost: &mut f32,
    loop_folder: bool,
) -> Option<(usize, isize)> {
    if len <= 1 || raw_delta == 0 {
        return None;
    }
    let signed = if invert {
        raw_delta as i32
    } else {
        -(raw_delta as i32)
    };
    *delta_accum = delta_accum.saturating_add(signed);
    let raw_notches = *delta_accum / 120;
    if raw_notches == 0 {
        return None;
    }
    *delta_accum -= raw_notches * 120;

    let step: isize = if len >= 120 && fast_spin {
        *boost = (*boost + 0.35).min(3.0);
        raw_notches as isize * (*boost).floor().max(1.0) as isize
    } else {
        *boost = 1.0;
        raw_notches as isize
    };

    if loop_folder {
        let next_idx = (cur_idx as isize + step).rem_euclid(len as isize) as usize;
        if next_idx == cur_idx {
            None
        } else {
            Some((next_idx, step))
        }
    } else {
        let clamped = (cur_idx as isize + step).clamp(0, (len - 1) as isize) as usize;
        if clamped == cur_idx {
            None
        } else {
            Some((clamped, clamped as isize - cur_idx as isize))
        }
    }
}

/// Shortest continuous scroll target `u` to glide `target_idx` smoothly into the Dock center.
fn cyclic_scroll_target(
    cur_scroll: f32,
    target_idx: usize,
    len: usize,
    loop_folder: bool,
    prefer_right_tie: bool,
) -> f32 {
    let base = target_idx as f32 + 0.5;
    if !loop_folder || len <= 1 {
        return base;
    }
    let nf = len as f32;
    let mut diff = ((base - cur_scroll) + nf * 0.5).rem_euclid(nf) - nf * 0.5;
    if (diff.abs() - nf * 0.5).abs() < 1e-4 {
        diff = if prefer_right_tie { nf * 0.5 } else { -nf * 0.5 };
    }
    cur_scroll + diff
}

/// Directional scroll target `u` after stepping by `step` slots (handles `len == 2` and rapid wrap spins unambiguously).
fn step_cyclic_scroll_target(
    ref_scroll: f32,
    target_idx: usize,
    step: isize,
    len: usize,
    loop_folder: bool,
) -> f32 {
    let base = target_idx as f32 + 0.5;
    if !loop_folder || len <= 1 {
        return base;
    }
    let nf = len as f32;
    let desired = ref_scroll + step as f32;
    let k = ((desired - base) / nf).round();
    base + k * nf
}

const DOCK_WRAP_SHAKE_DUR: f32 = 0.44;
const DOCK_COAST_DRAG: f32 = 2.35;
const DOCK_SNAP_VEL: f32 = 1.25;
const DOCK_SPRING_W: f32 = 13.5;
const DOCK_STREAK_WINDOW_MS: f32 = 340.0;
/// Hard non-skipping peak speed ceiling (photos/sec): >= 66.7 ms per photo (>= 4 frames @ 60 Hz,
/// >= 9 frames @ 144 Hz), keeping high-speed wheel scrubbing buttery, readable, and guaranteed zero-skip.
const DOCK_MAX_SAFE_VEL: f32 = 15.0;
/// Gentle speed cap when rolling into cold uncached files so 2-worker preview decode stays ahead.
const DOCK_MAX_COLD_VEL: f32 = 10.5;
/// Hard per-frame slot step clamp (< 1.0) so even a 50 ms frame stall can never jump past an index.
const DOCK_MAX_STEP_SLOTS: f32 = 0.85;

#[inline]
fn dock_max_safe_vel(len: usize) -> f32 {
    if len <= 1 {
        return 0.0;
    }
    (7.5 + (len as f32).sqrt() * 1.05).clamp(9.0, DOCK_MAX_SAFE_VEL)
}

#[inline]
fn is_forward_dock_slot(cur_idx: usize, center_idx: usize, dir: i8, len: usize) -> bool {
    if len <= 1 || cur_idx == center_idx || dir == 0 {
        return false;
    }
    let fwd = (center_idx + len - cur_idx) % len;
    let bwd = (cur_idx + len - center_idx) % len;
    if dir > 0 {
        fwd > 0 && fwd <= bwd
    } else {
        bwd > 0 && bwd <= fwd
    }
}

/// Compute poised, Apple Photos-style speed-amplified flywheel velocity on the Thumbnail Dock,
/// strictly bounded within the guaranteed zero-skip velocity envelope (`<= 15.0` photos/sec).
fn compute_dock_wheel_momentum(
    cur_vel: f32,
    raw_notches: isize,
    elapsed_ms: f32,
    streak: u32,
    len: usize,
) -> f32 {
    if raw_notches == 0 || len <= 1 {
        return cur_vel;
    }
    let dir = if raw_notches > 0 { 1.0f32 } else { -1.0f32 };
    let folder_scale = ((len as f32).sqrt() / 7.2).clamp(0.70, 1.45);
    let norm_fast = (DOCK_STREAK_WINDOW_MS - elapsed_ms.clamp(0.0, DOCK_STREAK_WINDOW_MS))
        / DOCK_STREAK_WINDOW_MS;
    let cadence = 1.0 + norm_fast.powf(2.0) * 2.2;
    let ramp = (0.75 + 0.18 * (streak.min(8).saturating_sub(1) as f32)).min(1.9);
    let impulse = (raw_notches as f32) * 2.4 * cadence * ramp * folder_scale;
    let max_vel = dock_max_safe_vel(len);
    let min_cruise = (5.2 * folder_scale).clamp(4.2, 7.5) * dir;
    let base_v = if cur_vel * dir > 0.0 { cur_vel } else { 0.0 };
    let next_v = (base_v + impulse).clamp(-max_vel, max_vel);
    if next_v.abs() < min_cruise.abs() {
        min_cruise
    } else {
        next_v
    }
}

/// Exact analytical critically-damped spring step (`x'' + 2*w*x' + w^2*(x - target) = 0`).
/// 100% framerate-independent across 60–540 Hz with smooth linear cruise and zero overshoot.
fn step_dock_target_spring(pos: f32, vel: f32, target: f32, dt: f32) -> (f32, f32, bool) {
    let w = DOCK_SPRING_W;
    let d = pos - target;
    let e = (-w * dt).exp();
    let c2 = vel + w * d;
    let next_d = (d + c2 * dt) * e;
    let next_v = (vel - w * c2 * dt) * e;
    let next_pos = target + next_d;
    let settled = next_d.abs() < 0.0015 && next_v.abs() < 0.015;
    if settled {
        (target, 0.0, true)
    } else {
        (next_pos, next_v, false)
    }
}

/// Exact analytical inertial coasting step (`v(t) = v0 * exp(-DRAG * t)`).
/// Hands off into a forward-predicted center-lock target with C1 velocity continuity once speed drops below `DOCK_SNAP_VEL`.
fn step_dock_inertial_coast(
    pos: f32,
    vel: f32,
    dt: f32,
    min_sc: f32,
    max_sc: f32,
    is_cyclic: bool,
    len: usize,
) -> (f32, f32, Option<f32>) {
    let decay = (-DOCK_COAST_DRAG * dt).exp();
    let raw_delta = vel * (1.0 - decay) / DOCK_COAST_DRAG;
    // Hard zero-skip invariant: never jump >= 1.0 slot in a single animation frame!
    let delta_pos = raw_delta.clamp(-DOCK_MAX_STEP_SLOTS, DOCK_MAX_STEP_SLOTS);
    let mut next_pos = pos + delta_pos;
    let mut next_vel = vel * decay;

    if !is_cyclic {
        if next_pos <= min_sc {
            return (min_sc, 0.0, Some(min_sc));
        }
        if next_pos >= max_sc {
            return (max_sc, 0.0, Some(max_sc));
        }
    }

    if next_vel.abs() <= DOCK_SNAP_VEL {
        // Predict forward landing slot along current motion so center-lock never recoils backwards!
        let lookahead = next_pos + next_vel / DOCK_SPRING_W;
        let landing_k = if is_cyclic {
            (lookahead - 0.5).round() as isize
        } else {
            (lookahead - 0.5)
                .round()
                .clamp(0.0, len.saturating_sub(1) as f32) as isize
        };
        let target_u = landing_k as f32 + 0.5;
        return (next_pos, next_vel, Some(target_u));
    }

    if !next_vel.is_finite() || !next_pos.is_finite() {
        next_pos = pos;
        next_vel = 0.0;
    }
    (next_pos, next_vel, None)
}

/// Tactile damped horizontal micro-shake strictly on the Thumbnail Dock when crossing the circular wrap seam (`#N <-> #1`).
/// Ramps in smoothly over ~60ms as the slot glide arrives at center, then performs clear alternating micro-reversals.
fn compute_dock_wrap_shake_px(elapsed: f32, dir: f32, dpi_scale: f32) -> f32 {
    if elapsed <= 0.0 || elapsed >= DOCK_WRAP_SHAKE_DUR || dir == 0.0 || !elapsed.is_finite() {
        return 0.0;
    }
    let u = (elapsed / DOCK_WRAP_SHAKE_DUR).clamp(0.0, 1.0);
    let rise = (u / 0.14).clamp(0.0, 1.0);
    let decay = (1.0 - u).powf(1.55);
    dir * (u * 5.0 * std::f32::consts::PI).sin() * rise * decay * 18.0 * dpi_scale.clamp(1.0, 2.5)
}

/// Detect whether transitioning from `old_scroll` to `new_scroll` crosses the `#N-1 <-> #0` folder wrap boundary.
/// Returns `+1.0` on forward wrap (`#N -> #1`), `-1.0` on backward wrap (`#1 -> #N`), or `0.0` otherwise.
fn detect_wrap_seam_cross(old_scroll: f32, new_scroll: f32, len: usize, loop_folder: bool) -> f32 {
    if !loop_folder || len <= 1 {
        return 0.0;
    }
    let n = len as isize;
    let old_lap = ((old_scroll - 0.5).round() as isize).div_euclid(n);
    let new_lap = ((new_scroll - 0.5).round() as isize).div_euclid(n);
    if new_lap > old_lap {
        1.0
    } else if new_lap < old_lap {
        -1.0
    } else {
        0.0
    }
}

fn map_resize_edge(edge: ResizeEdge) -> ResizeSnapEdge {
    match edge {
        ResizeEdge::Left => ResizeSnapEdge::Left,
        ResizeEdge::Right => ResizeSnapEdge::Right,
        ResizeEdge::Top => ResizeSnapEdge::Top,
        ResizeEdge::Bottom => ResizeSnapEdge::Bottom,
        ResizeEdge::TopLeft => ResizeSnapEdge::TopLeft,
        ResizeEdge::TopRight => ResizeSnapEdge::TopRight,
        ResizeEdge::BottomLeft => ResizeSnapEdge::BottomLeft,
        ResizeEdge::BottomRight => ResizeSnapEdge::BottomRight,
    }
}

fn map_wmsz_edge(edge: u32) -> Option<ResizeSnapEdge> {
    match edge {
        WMSZ_LEFT => Some(ResizeSnapEdge::Left),
        WMSZ_RIGHT => Some(ResizeSnapEdge::Right),
        WMSZ_TOP => Some(ResizeSnapEdge::Top),
        WMSZ_BOTTOM => Some(ResizeSnapEdge::Bottom),
        WMSZ_TOPLEFT => Some(ResizeSnapEdge::TopLeft),
        WMSZ_TOPRIGHT => Some(ResizeSnapEdge::TopRight),
        WMSZ_BOTTOMLEFT => Some(ResizeSnapEdge::BottomLeft),
        WMSZ_BOTTOMRIGHT => Some(ResizeSnapEdge::BottomRight),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
struct DockDragState {
    start_cx: f32,
    start_scroll: f32,
    last_cx: f32,
    last_t: Instant,
    vel_est: f32,
    moved: bool,
    pressed_item: Option<usize>,
}

fn is_interactive_osc_button(hit: OscHit) -> bool {
    !matches!(
        hit,
        OscHit::None
            | OscHit::TopTitleDrag
            | OscHit::BottomBarBg
            | OscHit::ThumbDockBg
            | OscHit::ThumbDockItem(_)
            | OscHit::PlaylistHeader
            | OscHit::ScrubBar(_)
            | OscHit::PlaylistScrollbar(_)
    )
}

struct ViewerApp {
    hwnd: HWND,
    exe_dir: PathBuf,
    config: ZeroConfig,
    config_dirty: bool,
    no_activate: bool,
    saved_on_close: bool,
    library: Option<ImageLibrary>,
    playlist_names: Vec<String>,
    thumb_aspects: Vec<f32>,
    current_image: Option<Arc<DecodedImage>>,
    current_frame_idx: usize,
    anim_playing: bool,
    rotation_quarters: u8,
    flip_h: bool,
    flip_v: bool,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    target_zoom: f64,
    target_pan_x: f64,
    target_pan_y: f64,
    win_zoom_anim: bool,
    zoom_envelope_active: bool,
    zoom_envelope_origin: (i32, i32),
    win_zoom_center: (f64, f64),
    target_win_zoom_center: (f64, f64),
    last_zoom_input_at: Option<Instant>,
    zoom_toast_pct: u32,
    zoom_toast_until: Option<Instant>,
    status_toast: Option<(String, Instant)>,
    svg_job_gen: Arc<AtomicU64>,
    svg_ready_slot: Arc<Mutex<Option<SvgPatchResult>>>,
    svg_worker: Option<SvgRasterWorker>,
    svg_last_req_zoom: f64,
    svg_last_req_rect: [f64; 4],
    in_main_loop: bool,
    is_fullscreen: bool,
    in_sizemove: bool,
    modal_last_tick: Instant,
    needs_redraw: bool,
    closing: bool,
    pre_fs_rect: RECT,
    pre_fs_zoom: f64,
    pre_fs_pan_x: f64,
    pre_fs_pan_y: f64,
    pre_fs_img_ptr: usize,
    pre_fs_locked_vp: Option<[f64; 4]>,
    locked_viewport: Option<[f64; 4]>,
    /// Active menu/Dock/playlist screen-space anchor rectangle, frozen while interacting with open menus
    /// and released on dismiss so the next trigger re-adapts strictly to the current photo's real size!
    menu_anchor_rect: Option<[f64; 4]>,
    drag_start_menu_anchor: Option<[f64; 4]>,
    zoom_anim_union_bounds: Option<[f64; 4]>,
    always_on_top: bool,
    show_osd: bool,
    top_osc_visible: bool,
    top_osc_spring: Spring1D,
    bot_osc_visible: bool,
    bot_osc_spring: Spring1D,
    welcome_enter: Spring1D,
    playlist_spring: Spring1D,
    osd_spring: Spring1D,
    playlist_scroll_spring: Spring1D,
    dock_scroll_pos: f32,
    dock_scroll_vel: f32,
    dock_scroll_target: Option<f32>,
    dock_wrap_shake_t: f32,
    dock_wrap_shake_dir: f32,
    dock_tip_hover_idx: Option<usize>,
    dock_tip_shown_idx: Option<usize>,
    dock_tip_alpha: f32,
    dock_tip_target: f32,
    dock_last_wheel_at: Option<Instant>,
    #[allow(dead_code)]
    dock_wheel_boost: f32,
    dock_wheel_accum: i32,
    dock_wheel_streak: u32,
    dock_wheel_last_dir: i8,
    dock_coast_preview_at: Option<Instant>,
    current_image_idx: Option<(u64, usize)>,
    dock_drag: Option<DockDragState>,
    dock_switch_anchor_bottom: Option<i32>,
    synced_thumb_state: (u64, u64, isize, isize),
    ambient_phase: f32,
    playlist_visible: bool,
    playlist_scroll: i32,
    playlist_dragging_scroll: bool,
    hover_hit: OscHit,
    pressed_hit: OscHit,
    hit_springs: Vec<(OscHit, TactileSpring)>,
    hit_spring_snapshot: Vec<(OscHit, f32, f32)>,
    hover_x: f32,
    hover_y: f32,
    mouse_tracked: bool,
    scrubbing: bool,
    scrub_anchor: Option<ScrubAnchor>,
    drag: MouseDragState,
    last_lbtn_was_drag: bool,
    touch_points: HashMap<u32, (f64, f64)>,
    touch_pinch_prev: Option<(f64, f64, f64)>,
    prefs: Option<EmbeddedPrefs>,
    wallpaper_crop: Option<EmbeddedWallpaperCrop>,
    pre_wp_view: Option<(f64, f64, f64, (f64, f64), Option<[f64; 4]>)>,
    saved_cfg_before_prefs: Option<ZeroConfig>,
    pre_prefs_rect: Option<RECT>,
    self_test_prefs_close_at: Option<Instant>,
    renderer: Renderer,
    stage_rect: RECT,
    stage_rgn_applied: Option<([i32; 4], Option<[i32; 4]>)>,
    client_w: i32,
    client_h: i32,
}

impl ViewerApp {
    fn ui_lang(&self) -> UiLang {
        self.config.general.effective_language()
    }

    fn open_path_initial(
        hwnd: HWND,
        initial_path: Option<&Path>,
        no_activate: bool,
        use_dcomp: bool,
        initial_prefs: Option<(PrefsTab, Option<u32>)>,
        lang_override: Option<LanguagePref>,
    ) -> Result<Box<Self>, String> {
        let exe_dir = get_current_exe_dir();
        let mut config = ZeroConfig::load_or_default(&exe_dir);
        if let Some(lp) = lang_override {
            config.general.language = lp;
        }
        let always_on_top = config.general.always_on_top;

        let mut library = None;
        let mut playlist_names = Vec::new();
        let mut current_image = None;

        // Parallel Zero-Contention Cold Start:
        // When opening a regular image file, launch fast Tier 2 decode (Win11 thumbcache_1280.db <0.5ms
        // or zero-copy WIC DCT ~5-12ms) AND sibling directory scan IN PARALLEL on background threads
        // while the main thread initializes D3D11/D2D/DComp — cutting cold-start latency nearly in half!
        let mut parallel_single_file = false;
        let mut decode_handle: Option<std::thread::JoinHandle<Result<DecodedImage, String>>> = None;
        let mut scan_handle: Option<std::thread::JoinHandle<(Vec<PathBuf>, usize)>> = None;

        if let Some(p) = initial_path {
            if p.exists() {
                let d_opts = DecodeOptions {
                    enable_icc: config.general.enable_icc,
                    enable_exif_orient: config.general.enable_exif_orient,
                };
                let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                let is_arc = abs
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|e| is_supported_archive_ext(&e.to_ascii_lowercase()))
                    .unwrap_or(false);
                if !abs.is_dir() && !is_arc {
                    parallel_single_file = true;
                    let p_dec = abs.clone();
                    decode_handle = Some(std::thread::spawn(move || {
                        decode_preview_fast_with_win11_cache(&p_dec, d_opts, true)
                    }));
                    let p_scan = abs;
                    let sort_ord = config.general.sort_order;
                    scan_handle = Some(std::thread::spawn(move || {
                        list_sibling_images_sorted(&p_scan, sort_ord)
                    }));
                } else {
                    let mut lib = ImageLibrary::open_with_options_ex(
                        p,
                        config.general.sort_order,
                        config.general.prefetch_neighbors,
                        d_opts,
                        false,
                    )?;
                    lib.bind_thumb_notify(hwnd.0 as usize, WM_APP_ASYNC_READY);
                    let img = lib.load_current_progressive()?;
                    playlist_names = lib.all_display_names();
                    library = Some(lib);
                    current_image = Some(img);
                }
            }
        }

        let mem_enabled = config.general.remember_window && initial_prefs.is_none();
        let saved_anchor = if mem_enabled {
            match (config.general.last_win_x, config.general.last_win_y) {
                (Some(lx), Some(ly)) => {
                    let sw = config.general.last_win_w.or(config.general.last_welcome_w);
                    let sh = config.general.last_win_h.or(config.general.last_welcome_h);
                    Some((lx, ly, sw, sh))
                }
                _ => None,
            }
        } else {
            None
        };

        let (work, mon, init_dpi) = if let Some((lx, ly, sw, sh)) = saved_anchor {
            let rx = lx + sw.unwrap_or(860) / 2;
            let ry = ly + sh.unwrap_or(620) / 2;
            (
                get_monitor_work_rect_for_pt(rx, ry),
                get_monitor_full_rect_for_pt(rx, ry),
                get_dpi_scale_for_pt(rx, ry, hwnd),
            )
        } else {
            let mut cpt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut cpt);
            }
            (
                get_monitor_work_rect_for_pt(cpt.x, cpt.y),
                get_monitor_full_rect_for_pt(cpt.x, cpt.y),
                get_dpi_scale_for_pt(cpt.x, cpt.y, hwnd),
            )
        };
        let work_w = (work.right - work.left).max(320);
        let work_h = (work.bottom - work.top).max(240);

        // Initialize D3D11/D2D/DComp IN PARALLEL with first-photo decoding!
        let pre_init_stage = use_dcomp && (parallel_single_file || current_image.is_some());
        let pre_stage_rect = if always_on_top { mon } else { work };
        let init_ren_w = if pre_init_stage {
            (pre_stage_rect.right - pre_stage_rect.left).max(320)
        } else {
            default_welcome_window_size(init_dpi, work_w, work_h).0
        };
        let init_ren_h = if pre_init_stage {
            (pre_stage_rect.bottom - pre_stage_rect.top).max(240)
        } else {
            default_welcome_window_size(init_dpi, work_w, work_h).1
        };
        let mut renderer = Renderer::new(hwnd, init_ren_w as u32, init_ren_h as u32, use_dcomp)?;

        if parallel_single_file {
            let decoded = decode_handle
                .take()
                .and_then(|h| h.join().ok())
                .ok_or_else(|| "首图解码线程异常".to_string())??;
            let first_arc = Arc::new(decoded);
            let (files, idx) = scan_handle
                .take()
                .and_then(|h| h.join().ok())
                .unwrap_or_else(|| (Vec::new(), 0));
            let d_opts = DecodeOptions {
                enable_icc: config.general.enable_icc,
                enable_exif_orient: config.general.enable_exif_orient,
            };
            let mut lib = ImageLibrary::from_predecoded_folder(
                files,
                idx,
                Arc::clone(&first_arc),
                config.general.sort_order,
                config.general.prefetch_neighbors,
                d_opts,
            );
            lib.bind_thumb_notify(hwnd.0 as usize, WM_APP_ASYNC_READY);
            if first_arc.is_preview {
                let _ = lib.request_full_upgrade_current();
            }
            playlist_names = lib.all_display_names();
            library = Some(lib);
            current_image = Some(first_arc);
        }
        let work_r = WinRect {
            left: work.left,
            top: work.top,
            right: work.right,
            bottom: work.bottom,
        };
        let mon_r = WinRect {
            left: mon.left,
            top: mon.top,
            right: mon.right,
            bottom: mon.bottom,
        };

        let (win_w, win_h, fit_zoom) = if let Some(ref img) = current_image {
            compute_autofit_window_size(img.width, img.height, work_w, work_h)
        } else {
            let (def_w, def_h) = default_welcome_window_size(init_dpi, work_w, work_h);
            let min_w = ((560.0 * init_dpi).round() as i32).min(work_w);
            let min_h = ((420.0 * init_dpi).round() as i32).min(work_h);
            let (ww, wh) = if mem_enabled {
                let rw = config.general.last_welcome_w.unwrap_or(def_w).clamp(min_w, work_w.max(min_w));
                let rh = config.general.last_welcome_h.unwrap_or(def_h).clamp(min_h, work_h.max(min_h));
                (rw, rh)
            } else {
                (def_w, def_h)
            };
            (ww, wh, 1.0)
        };

        let (x, y) = if let Some((lx, ly, sw, sh)) = saved_anchor {
            compute_restored_window_pos(lx, ly, sw, sh, win_w, win_h, work_r, mon_r)
        } else {
            // Remember-position OFF (or first launch): dead-center in monitor work area!
            (work.left + (work_w - win_w) / 2, work.top + (work_h - win_h) / 2)
        };

        let init_stage = use_dcomp && current_image.is_some();
        let init_stage_rect = if always_on_top { mon } else { work };
        let (hwnd_x, hwnd_y, hwnd_w, hwnd_h) = if init_stage {
            (
                init_stage_rect.left,
                init_stage_rect.top,
                (init_stage_rect.right - init_stage_rect.left).max(320),
                (init_stage_rect.bottom - init_stage_rect.top).max(240),
            )
        } else {
            (x, y, win_w, win_h)
        };

        unsafe {
            let z_after = if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            set_window_non_rude(hwnd, true);
            let _ = SetWindowPos(
                hwnd,
                z_after,
                hwnd_x,
                hwnd_y,
                hwnd_w,
                hwnd_h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
            apply_shadowless_win11_style(hwnd);
        }

        if hwnd_w != init_ren_w || hwnd_h != init_ren_h {
            let _ = renderer.resize(hwnd_w as u32, hwnd_h as u32);
        }
        if !renderer.has_dcomp() {
            unsafe {
                apply_window_opacity(hwnd, config.general.window_opacity);
            }
        }
        // Skip decoding welcome-page custom wallpaper during image cold-start (loaded lazily if user closes image or opens F5)!
        if current_image.is_none() && !config.general.wallpaper_path.trim().is_empty() {
            renderer.ensure_wallpaper_loaded(&config.general.wallpaper_path);
        }
        if let Some(ref img) = current_image {
            if let Some(frame0) = img.frames.first() {
                let init_key = library.as_ref().map(|l| GpuTexKey {
                    lib_id: l.library_id(),
                    img_idx: l.current_index(),
                    frame_idx: 0,
                    is_preview: img.is_preview,
                    is_hdr: false,
                    rot: 0,
                    flip_h: false,
                    flip_v: false,
                });
                renderer.upload_frame_cached(
                    init_key,
                    img.width,
                    img.height,
                    frame0,
                    0,
                    false,
                    false,
                    img.is_preview,
                    true,
                )?;
            }
        }

        let has_img = current_image.is_some();
        let init_top_alpha = if has_img { 0.0 } else { 1.0 };
        let init_img_ptr = current_image
            .as_ref()
            .map(Arc::as_ptr)
            .map(|p| p as usize)
            .unwrap_or(0);
        let mut welcome_enter = Spring1D::new(if has_img || initial_prefs.is_some() { 1.0 } else { 0.0 });
        welcome_enter.target = 1.0;

        let mut thumb_aspects = vec![1.33f32; playlist_names.len()];
        if let (Some(ref lib), Some(ref img)) = (&library, &current_image) {
            if let Some(slot) = thumb_aspects.get_mut(lib.current_index()) {
                *slot = img.width.max(1) as f32 / img.height.max(1) as f32;
            }
        }

        let init_image_idx = if has_img {
            library.as_ref().map(|l| (l.library_id(), l.current_index()))
        } else {
            None
        };
        let init_dock_scroll = library
            .as_ref()
            .map(|l| l.current_index() as f32 + 0.5)
            .unwrap_or(0.5);
        let init_center = (x as f64 + win_w as f64 * 0.5, y as f64 + win_h as f64 * 0.5);

        let mut app = Box::new(Self {
            hwnd,
            exe_dir,
            config,
            config_dirty: false,
            no_activate,
            saved_on_close: false,
            library,
            playlist_names,
            thumb_aspects,
            current_image,
            current_frame_idx: 0,
            anim_playing: true,
            rotation_quarters: 0,
            flip_h: false,
            flip_v: false,
            zoom: fit_zoom,
            pan_x: 0.0,
            pan_y: 0.0,
            target_zoom: fit_zoom,
            target_pan_x: 0.0,
            target_pan_y: 0.0,
            win_zoom_anim: false,
            zoom_envelope_active: false,
            zoom_envelope_origin: (x, y),
            win_zoom_center: init_center,
            target_win_zoom_center: init_center,
            last_zoom_input_at: None,
            zoom_toast_pct: 100,
            zoom_toast_until: None,
            status_toast: None,
            svg_job_gen: Arc::new(AtomicU64::new(0)),
            svg_ready_slot: Arc::new(Mutex::new(None)),
            svg_worker: None,
            svg_last_req_zoom: 0.0,
            svg_last_req_rect: [0.0; 4],
            in_main_loop: false,
            is_fullscreen: false,
            in_sizemove: false,
            modal_last_tick: Instant::now(),
            needs_redraw: false,
            closing: false,
            pre_fs_rect: RECT {
                left: x,
                top: y,
                right: x + win_w,
                bottom: y + win_h,
            },
            pre_fs_zoom: fit_zoom,
            pre_fs_pan_x: 0.0,
            pre_fs_pan_y: 0.0,
            pre_fs_img_ptr: init_img_ptr,
            pre_fs_locked_vp: None,
            locked_viewport: None,
            menu_anchor_rect: None,
            drag_start_menu_anchor: None,
            zoom_anim_union_bounds: None,
            always_on_top,
            show_osd: false,
            top_osc_visible: !has_img,
            top_osc_spring: Spring1D::new(init_top_alpha),
            bot_osc_visible: false,
            bot_osc_spring: Spring1D::new(0.0),
            welcome_enter,
            playlist_spring: Spring1D::new(0.0),
            osd_spring: Spring1D::new(0.0),
            playlist_scroll_spring: Spring1D::new(0.0),
            dock_scroll_pos: init_dock_scroll,
            dock_scroll_vel: 0.0,
            dock_scroll_target: None,
            dock_wrap_shake_t: DOCK_WRAP_SHAKE_DUR,
            dock_wrap_shake_dir: 0.0,
            dock_tip_hover_idx: None,
            dock_tip_shown_idx: None,
            dock_tip_alpha: 0.0,
            dock_tip_target: 0.0,
            dock_last_wheel_at: None,
            dock_wheel_boost: 1.0,
            dock_wheel_accum: 0,
            dock_wheel_streak: 0,
            dock_wheel_last_dir: 0,
            dock_coast_preview_at: None,
            current_image_idx: init_image_idx,
            dock_drag: None,
            dock_switch_anchor_bottom: None,
            synced_thumb_state: (0, 0, isize::MIN, isize::MIN),
            ambient_phase: 0.4,
            playlist_visible: false,
            playlist_scroll: 0,
            playlist_dragging_scroll: false,
            hover_hit: OscHit::None,
            pressed_hit: OscHit::None,
            hit_springs: Vec::new(),
            hit_spring_snapshot: Vec::new(),
            hover_x: 0.0,
            hover_y: 0.0,
            mouse_tracked: false,
            scrubbing: false,
            scrub_anchor: None,
            drag: MouseDragState::default(),
            last_lbtn_was_drag: false,
            touch_points: HashMap::new(),
            touch_pinch_prev: None,
            prefs: None,
            wallpaper_crop: None,
            pre_wp_view: None,
            saved_cfg_before_prefs: None,
            pre_prefs_rect: None,
            self_test_prefs_close_at: None,
            renderer,
            stage_rect: init_stage_rect,
            stage_rgn_applied: None,
            client_w: hwnd_w,
            client_h: hwnd_h,
        });

        if let Some((tab, close_ms)) = initial_prefs {
            app.open_preferences_window(tab);
            if let Some(ms) = close_ms {
                let dur = Duration::from_millis(ms.max(50) as u64);
                app.self_test_prefs_close_at = Some(Instant::now() + dur);
                unsafe {
                    let _ = SetTimer(hwnd, TIMER_SELFTEST_CLOSE_ID, ms.max(50), None);
                }
            }
        }

        app.update_window_title();
        app.redraw();
        app.schedule_anim_timer();

        unsafe {
            let _ = ShowWindow(hwnd, if no_activate { SW_SHOWNOACTIVATE } else { SW_SHOW });
        }
        Ok(app)
    }

    fn is_stage_mode(&self) -> bool {
        self.renderer.has_dcomp() && self.current_image.is_some() && !self.is_fullscreen
    }

    fn clear_stage_hit_region(&mut self) {
        if self.stage_rgn_applied.take().is_some() {
            IN_PROGRAMMATIC_RESIZE.store(true, Ordering::SeqCst);
            unsafe {
                let _ = SetWindowRgn(self.hwnd, HRGN::default(), false);
            }
            IN_PROGRAMMATIC_RESIZE.store(false, Ordering::SeqCst);
        }
    }

    /// Synchronize Win32 hit-testing region (`SetWindowRgn`) to the exact virtual image bounds
    /// (plus any active `F5` Settings panel) while keeping the DirectComposition stage HWND stationary:
    /// - Outside the virtual image: 100% native Windows 11 desktop click-through + automatic `WM_MOUSELEAVE`.
    /// - During active zoom animation: covers `union(current_rect, target_rect)` so growing/shrinking quads
    ///   are never clipped 1 VBlank early, then tightens cleanly upon settle with 0px shift and 0 flicker.
    fn sync_stage_hit_region(&mut self) {
        if !self.is_stage_mode() {
            self.clear_stage_hit_region();
            return;
        }
        let (mut il, mut it, mut ir, mut ib) = if let Some([ul, ut, ur, ub]) = self.zoom_anim_union_bounds {
            // Constant union envelope during zoom-in/zoom-out -> 0 per-frame SetWindowRgn DWM churn!
            let ox = self.stage_rect.left as f64;
            let oy = self.stage_rect.top as f64;
            (
                (ul - ox).floor() as i32,
                (ut - oy).floor() as i32,
                (ur - ox).ceil() as i32,
                (ub - oy).ceil() as i32,
            )
        } else {
            let [ql, qt, qr, qb] = self.virtual_image_client_bounds();
            (
                ql.floor() as i32,
                qt.floor() as i32,
                qr.ceil() as i32,
                qb.ceil() as i32,
            )
        };

        let menus_drawn = self.top_osc_spring.val > 0.004
            || self.bot_osc_spring.val > 0.004
            || self.playlist_spring.val > 0.004;
        if menus_drawn {
            if let Some([mal, mat, mar, mab]) = self.menu_anchor_rect {
                let ox = self.stage_rect.left as f64;
                let oy = self.stage_rect.top as f64;
                il = il.min((mal - ox).floor() as i32);
                it = it.min((mat - oy).floor() as i32);
                ir = ir.max((mar - ox).ceil() as i32);
                ib = ib.max((mab - oy).ceil() as i32);
            }
        }

        if self.zoom_anim_union_bounds.is_none() {
            let animating_zoom = self.win_zoom_anim
                || (self.target_zoom - self.zoom).abs() > 1e-4
                || (self.target_win_zoom_center.0 - self.win_zoom_center.0).abs() > 0.05
                || (self.target_win_zoom_center.1 - self.win_zoom_center.1).abs() > 0.05;
            if animating_zoom {
                let [tl, tt, tr, tb] =
                    self.virtual_image_screen_bounds(self.target_zoom, self.target_win_zoom_center);
                let ox = self.stage_rect.left as f64;
                let oy = self.stage_rect.top as f64;
                il = il.min((tl - ox).floor() as i32);
                it = it.min((tt - oy).floor() as i32);
                ir = ir.max((tr - ox).ceil() as i32);
                ib = ib.max((tb - oy).ceil() as i32);
            }
        }

        let cw = self.client_w.max(1);
        let ch = self.client_h.max(1);
        il = il.clamp(0, cw - 1);
        it = it.clamp(0, ch - 1);
        ir = ir.clamp(il + 1, cw);
        ib = ib.clamp(it + 1, ch);

        let modal_rc = self
            .prefs
            .as_ref()
            .map(|p| p.panel_rect())
            .or_else(|| self.wallpaper_crop.as_ref().map(|w| w.toolbar_rect()))
            .map(|pr| {
                let pad = 1i32;
                let pl = (pr.left.floor() as i32 - pad).clamp(0, cw - 1);
                let pt = (pr.top.floor() as i32 - pad).clamp(0, ch - 1);
                let pr_i = (pr.right.ceil() as i32 + pad).clamp(pl + 1, cw);
                let pb_i = (pr.bottom.ceil() as i32 + pad).clamp(pt + 1, ch);
                [pl, pt, pr_i, pb_i]
            });

        let key = ([il, it, ir, ib], modal_rc);
        if self.stage_rgn_applied == Some(key) {
            return;
        }
        self.stage_rgn_applied = Some(key);

        IN_PROGRAMMATIC_RESIZE.store(true, Ordering::SeqCst);
        unsafe {
            let hrgn_img = CreateRectRgn(il, it, ir, ib);
            if !hrgn_img.is_invalid() && !hrgn_img.0.is_null() {
                let final_rgn = if let Some([pl, pt, pr, pb]) = modal_rc {
                    let hrgn_prefs = CreateRectRgn(pl, pt, pr, pb);
                    let hrgn_dst = CreateRectRgn(0, 0, 0, 0);
                    if !hrgn_prefs.is_invalid()
                        && !hrgn_prefs.0.is_null()
                        && !hrgn_dst.is_invalid()
                        && !hrgn_dst.0.is_null()
                    {
                        let _ = CombineRgn(hrgn_dst, hrgn_img, hrgn_prefs, RGN_OR);
                        let _ = DeleteObject(hrgn_img);
                        let _ = DeleteObject(hrgn_prefs);
                        hrgn_dst
                    } else {
                        if !hrgn_prefs.is_invalid() && !hrgn_prefs.0.is_null() {
                            let _ = DeleteObject(hrgn_prefs);
                        }
                        if !hrgn_dst.is_invalid() && !hrgn_dst.0.is_null() {
                            let _ = DeleteObject(hrgn_dst);
                        }
                        hrgn_img
                    }
                } else {
                    hrgn_img
                };
                if SetWindowRgn(self.hwnd, final_rgn, false) == 0 {
                    let _ = DeleteObject(final_rgn);
                }
            }
        }
        IN_PROGRAMMATIC_RESIZE.store(false, Ordering::SeqCst);
    }

    fn virtual_image_screen_bounds(&self, zoom: f64, center: (f64, f64)) -> [f64; 4] {
        let (iw, ih) = self.effective_image_dims();
        let sw = (iw.max(1) as f64 * zoom).max(1.0);
        let sh = (ih.max(1) as f64 * zoom).max(1.0);
        [
            center.0 - sw * 0.5,
            center.1 - sh * 0.5,
            center.0 + sw * 0.5,
            center.1 + sh * 0.5,
        ]
    }

    fn virtual_image_screen_rect(&self) -> RECT {
        let [l, t, r, b] = self.virtual_image_screen_bounds(self.zoom, self.win_zoom_center);
        let rl = l.round() as i32;
        let rt = t.round() as i32;
        let rr = (r.round() as i32).max(rl + 1);
        let rb = (b.round() as i32).max(rt + 1);
        RECT {
            left: rl,
            top: rt,
            right: rr,
            bottom: rb,
        }
    }

    fn virtual_image_client_bounds(&self) -> [f32; 4] {
        let [l, t, r, b] = self.virtual_image_screen_bounds(self.zoom, self.win_zoom_center);
        let ox = self.stage_rect.left as f64;
        let oy = self.stage_rect.top as f64;
        [
            (l - ox) as f32,
            (t - oy) as f32,
            (r - ox) as f32,
            (b - oy) as f32,
        ]
    }

    fn current_vis_screen_bounds(&self) -> [f64; 4] {
        if self.is_stage_mode() {
            let [vl, vt, vr, vb] = self.visible_client_rect();
            let ox = self.stage_rect.left as f64;
            let oy = self.stage_rect.top as f64;
            [ox + vl as f64, oy + vt as f64, ox + vr as f64, oy + vb as f64]
        } else {
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut wr);
            }
            [wr.left as f64, wr.top as f64, wr.right as f64, wr.bottom as f64]
        }
    }

    fn target_stage_rect_for_pt(&self, x: i32, y: i32) -> RECT {
        if self.always_on_top {
            get_monitor_full_rect_for_pt(x, y)
        } else {
            get_monitor_work_rect_for_pt(x, y)
        }
    }

    fn target_stage_rect_for_window(&self) -> RECT {
        if self.always_on_top {
            get_window_monitor_full_rect(self.hwnd)
        } else {
            get_window_monitor_work_rect(self.hwnd)
        }
    }

    unsafe fn apply_topmost_zorder(&self, topmost: bool) {
        if topmost && TOPMOST_SUSPENDED.load(Ordering::SeqCst) {
            return;
        }
        let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        IN_PROGRAMMATIC_RESIZE.store(true, Ordering::SeqCst);
        let _ = SetWindowPos(
            self.hwnd,
            z,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
        IN_PROGRAMMATIC_RESIZE.store(false, Ordering::SeqCst);
    }

    fn ensure_stage_on_rect(&mut self, target: RECT) {
        if !self.is_stage_mode() {
            return;
        }
        let ww = (target.right - target.left).max(320);
        let wh = (target.bottom - target.top).max(240);
        let mut cur_wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut cur_wr);
        }
        if cur_wr.left == target.left
            && cur_wr.top == target.top
            && (cur_wr.right - cur_wr.left) == ww
            && (cur_wr.bottom - cur_wr.top) == wh
            && self.client_w == ww
            && self.client_h == wh
        {
            self.stage_rect = target;
            return;
        }
        self.stage_rect = target;
        self.client_w = ww;
        self.client_h = wh;
        self.stage_rgn_applied = None;
        self.renderer.reset_dcomp_offset_and_commit();
        self.set_window_pos_guarded(
            None,
            target.left,
            target.top,
            ww,
            wh,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW | SWP_NOOWNERZORDER,
        );
        let _ = self.renderer.resize(ww as u32, wh as u32);
    }

    fn hit_virtual_resize_edge(&self, cx: f32, cy: f32) -> Option<ResizeEdge> {
        if !self.is_stage_mode() || self.prefs.is_some() || self.wallpaper_crop.is_some() {
            return None;
        }
        let [ql, qt, qr, qb] = self.virtual_image_client_bounds();
        let border = (6.0 * self.dpi_scale()).max(5.0);
        if cx < ql - 2.0 || cx > qr + 2.0 || cy < qt - 2.0 || cy > qb + 2.0 {
            return None;
        }
        let left = cx < ql + border;
        let right = cx > qr - border;
        let top = cy < qt + border;
        let bottom = cy > qb - border;
        if !(left || right || top || bottom) {
            return None;
        }
        let osc = self.make_osc_view();
        if osc_hit_test(&osc, cx, cy) != OscHit::None {
            return None;
        }
        match (top, bottom, left, right) {
            (true, _, true, _) => Some(ResizeEdge::TopLeft),
            (true, _, _, true) => Some(ResizeEdge::TopRight),
            (_, true, true, _) => Some(ResizeEdge::BottomLeft),
            (_, true, _, true) => Some(ResizeEdge::BottomRight),
            (_, _, true, _) => Some(ResizeEdge::Left),
            (_, _, _, true) => Some(ResizeEdge::Right),
            (true, _, _, _) => Some(ResizeEdge::Top),
            (_, true, _, _) => Some(ResizeEdge::Bottom),
            _ => None,
        }
    }

    fn set_window_pos_guarded(
        &mut self,
        insert_after: Option<HWND>,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS,
    ) {
        IN_PROGRAMMATIC_RESIZE.store(true, Ordering::SeqCst);
        unsafe {
            let _ = SetWindowPos(self.hwnd, insert_after.unwrap_or_default(), x, y, cx, cy, flags);
        }
        IN_PROGRAMMATIC_RESIZE.store(false, Ordering::SeqCst);
    }

    fn current_img_ptr(&self) -> usize {
        self.current_image
            .as_ref()
            .map(Arc::as_ptr)
            .map(|p| p as usize)
            .unwrap_or(0)
    }

    fn sync_hit_spring_targets(&mut self) {
        let mut active_hits = [OscHit::None; 2];
        let mut count = 0usize;
        if is_interactive_osc_button(self.hover_hit) {
            active_hits[count] = self.hover_hit;
            count += 1;
        }
        if is_interactive_osc_button(self.pressed_hit) && self.pressed_hit != self.hover_hit {
            active_hits[count] = self.pressed_hit;
            count += 1;
        }
        for h in active_hits[..count].iter().copied() {
            if !self.hit_springs.iter().any(|(k, _)| *k == h) {
                self.hit_springs.push((h, TactileSpring::new()));
            }
        }
        for (k, sp) in &mut self.hit_springs {
            sp.hover.target = if *k == self.hover_hit { 1.0 } else { 0.0 };
            sp.press.target = if *k == self.pressed_hit { 1.0 } else { 0.0 };
        }
    }

    fn is_dynamic_wallpaper_live(&self) -> bool {
        (self.current_image.is_none() || self.prefs.is_some())
            && self.config.general.ui_theme == UiTheme::LiquidGlass
            && self.config.general.wallpaper_path.trim().is_empty()
    }

    fn show_zoom_toast(&mut self, zoom: f64) {
        self.zoom_toast_pct = (zoom * 100.0).round().clamp(1.0, 9999.0) as u32;
        self.zoom_toast_until = Some(Instant::now() + Duration::from_millis(ZOOM_TOAST_DURATION_MS));
    }

    fn show_status_toast(&mut self, msg: String) {
        self.status_toast = Some((msg, Instant::now() + Duration::from_millis(1600)));
        self.needs_redraw = true;
    }

    fn status_toast_state(&self) -> Option<(&str, f32)> {
        let (ref msg, until) = self.status_toast.as_ref()?;
        let now = Instant::now();
        if now >= *until {
            return None;
        }
        let rem_ms = until.duration_since(now).as_secs_f32() * 1000.0;
        let alpha = (rem_ms / 320.0).clamp(0.0, 1.0);
        Some((msg.as_str(), alpha))
    }

    fn zoom_toast_state(&self) -> Option<(u32, f32)> {
        let until = self.zoom_toast_until?;
        let now = Instant::now();
        if now >= until {
            return None;
        }
        let rem_ms = until.duration_since(now).as_secs_f32() * 1000.0;
        let alpha = (rem_ms / ZOOM_TOAST_FADE_MS).clamp(0.0, 1.0);
        Some((self.zoom_toast_pct, alpha))
    }

    fn compute_tight_rect_at(&self, zoom: f64, center: (f64, f64)) -> (i32, i32, i32, i32) {
        let (iw, ih) = self.effective_image_dims();
        let sw_f = (iw.max(1) as f64 * zoom).max(1.0);
        let sh_f = (ih.max(1) as f64 * zoom).max(1.0);
        let max_dim = MAX_WINDOW_ZOOM_DIM as f64;
        let nw = sw_f.round().clamp(1.0, max_dim) as i32;
        let nh = sh_f.round().clamp(1.0, max_dim) as i32;
        let work = get_window_monitor_work_rect(self.hwnd);
        let work_w = (work.right - work.left).max(128);
        let work_h = (work.bottom - work.top).max(128);
        let (win_cx, win_cy) = center;
        let min_vis_x = 80.min(nw).min(work_w);
        let min_vis_y = 60.min(nh).min(work_h);
        let min_x = work.left - nw + min_vis_x;
        let max_x = (work.right - min_vis_x).max(min_x);
        let min_y = work.top - nh + min_vis_y;
        let max_y = (work.bottom - min_vis_y).max(min_y);
        let nx = ((win_cx - nw as f64 * 0.5).round() as i32).clamp(min_x, max_x);
        let ny = ((win_cy - nh as f64 * 0.5).round() as i32).clamp(min_y, max_y);
        (nx, ny, nw, nh)
    }

    fn compute_tight_rect_for_zoom(&self, zoom: f64) -> (i32, i32, i32, i32) {
        self.compute_tight_rect_at(zoom, self.win_zoom_center)
    }

    fn reset_svg_patch_state(&mut self) {
        self.svg_job_gen.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut slot) = self.svg_ready_slot.lock() {
            *slot = None;
        }
        self.svg_last_req_zoom = 0.0;
        self.svg_last_req_rect = [0.0; 4];
        self.renderer.clear_vector_patch();
    }

    fn consume_ready_svg_patch(&mut self) -> bool {
        let ready = self.svg_ready_slot.lock().ok().and_then(|mut s| s.take());
        let Some(res) = ready else {
            return false;
        };
        if res.img_ptr != self.current_img_ptr()
            || res.rotation_quarters != self.rotation_quarters
            || res.flip_h != self.flip_h
            || res.flip_v != self.flip_v
            || res.gen != self.svg_job_gen.load(Ordering::Relaxed)
        {
            return false;
        }
        if self.target_zoom <= 1.02 {
            self.renderer.clear_vector_patch();
            return false;
        }
        if self
            .renderer
            .upload_vector_patch(
                &res.frame,
                res.rotation_quarters,
                res.flip_h,
                res.flip_v,
                res.raster_zoom,
                res.oriented_norm_rect,
            )
            .is_ok()
        {
            self.needs_redraw = true;
            return true;
        }
        false
    }

    /// Schedule background high-DPI vector re-rasterization for `.svg` / `.svgz` whenever zoomed > 105%.
    fn maybe_schedule_svg_reraster(&mut self) {
        let Some(ref img) = self.current_image else {
            return;
        };
        let Some(ref svg_arc) = img.vector_svg_data else {
            return;
        };
        let target_z = self.target_zoom;
        if target_z <= 1.04 {
            if self.renderer.vector_patch.is_some() || self.svg_last_req_zoom > 0.0 {
                self.reset_svg_patch_state();
            }
            return;
        }

        let (iw, ih) = self.effective_image_dims();
        let sw = (iw.max(1) as f64 * target_z).max(1.0);
        let sh = (ih.max(1) as f64 * target_z).max(1.0);

        const MAX_PATCH_EDGE: f64 = 3840.0;
        let oriented_rect = if sw <= MAX_PATCH_EDGE && sh <= MAX_PATCH_EDGE {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            let (vp_w, vp_h, ox, oy) = if self.is_stage_mode() {
                (
                    self.client_w.max(1) as f64,
                    self.client_h.max(1) as f64,
                    self.target_win_zoom_center.0 - self.stage_rect.left as f64 - sw * 0.5,
                    self.target_win_zoom_center.1 - self.stage_rect.top as f64 - sh * 0.5,
                )
            } else if self.zoom_envelope_active {
                let (_, _, nw, nh) =
                    self.compute_tight_rect_at(target_z, self.target_win_zoom_center);
                (
                    nw as f64,
                    nh as f64,
                    (nw as f64 - sw) * 0.5 + self.target_pan_x,
                    (nh as f64 - sh) * 0.5 + self.target_pan_y,
                )
            } else {
                (
                    self.client_w.max(1) as f64,
                    self.client_h.max(1) as f64,
                    (self.client_w as f64 - sw) * 0.5 + self.target_pan_x,
                    (self.client_h as f64 - sh) * 0.5 + self.target_pan_y,
                )
            };
            let vis_u0 = (-ox / sw).clamp(0.0, 0.9999);
            let vis_v0 = (-oy / sh).clamp(0.0, 0.9999);
            let vis_u1 = ((vp_w - ox) / sw).clamp((vis_u0 + 1e-4).min(1.0), 1.0);
            let vis_v1 = ((vp_h - oy) / sh).clamp((vis_v0 + 1e-4).min(1.0), 1.0);

            let max_du = (MAX_PATCH_EDGE / sw).min(1.0);
            let max_dv = (MAX_PATCH_EDGE / sh).min(1.0);
            let pad_u = ((vis_u1 - vis_u0) * 0.45).min((max_du - (vis_u1 - vis_u0)).max(0.0) * 0.5);
            let pad_v = ((vis_v1 - vis_v0) * 0.45).min((max_dv - (vis_v1 - vis_v0)).max(0.0) * 0.5);
            let mut u0 = (vis_u0 - pad_u).max(0.0);
            let mut u1 = (vis_u1 + pad_u).min(1.0);
            let mut v0 = (vis_v0 - pad_v).max(0.0);
            let mut v1 = (vis_v1 + pad_v).min(1.0);
            if u1 - u0 > max_du {
                let mid = (u0 + u1) * 0.5;
                u0 = (mid - max_du * 0.5).max(0.0);
                u1 = (u0 + max_du).min(1.0);
            }
            if v1 - v0 > max_dv {
                let mid = (v0 + v1) * 0.5;
                v0 = (mid - max_dv * 0.5).max(0.0);
                v1 = (v0 + max_dv).min(1.0);
            }
            [u0, v0, u1, v1]
        };

        let zoom_close = self.svg_last_req_zoom > 0.0
            && (target_z / self.svg_last_req_zoom - 1.0).abs() < 0.04;
        let rect_covered = zoom_close
            && oriented_rect[0] >= self.svg_last_req_rect[0] - 0.02
            && oriented_rect[1] >= self.svg_last_req_rect[1] - 0.02
            && oriented_rect[2] <= self.svg_last_req_rect[2] + 0.02
            && oriented_rect[3] <= self.svg_last_req_rect[3] + 0.02;
        if rect_covered {
            return;
        }

        self.svg_last_req_zoom = target_z;
        self.svg_last_req_rect = oriented_rect;

        let unrot_rect = oriented_rect_to_unrotated(
            oriented_rect,
            self.rotation_quarters,
            self.flip_h,
            self.flip_v,
        );
        let unrot_w = ((img.width as f64 * target_z) * (unrot_rect[2] - unrot_rect[0]))
            .round()
            .clamp(1.0, MAX_PATCH_EDGE) as u32;
        let unrot_h = ((img.height as f64 * target_z) * (unrot_rect[3] - unrot_rect[1]))
            .round()
            .clamp(1.0, MAX_PATCH_EDGE) as u32;

        let gen = self.svg_job_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let svg_bytes = Arc::clone(svg_arc);
        let img_ptr = self.current_img_ptr();
        let rot = self.rotation_quarters;
        let fh = self.flip_h;
        let fv = self.flip_v;
        let hwnd_val = self.hwnd.0 as usize;
        let gen_ref = Arc::clone(&self.svg_job_gen);
        let slot_ref = Arc::clone(&self.svg_ready_slot);
        let worker = self
            .svg_worker
            .get_or_insert_with(|| SvgRasterWorker::spawn(gen_ref, slot_ref, hwnd_val));
        worker.submit(SvgRasterJob {
            gen,
            svg_bytes,
            unrot_rect,
            unrot_w,
            unrot_h,
            img_ptr,
            rotation_quarters: rot,
            flip_h: fh,
            flip_v: fv,
            raster_zoom: target_z,
            oriented_norm_rect: oriented_rect,
        });
    }

    fn schedule_zoom_settle_timer(&mut self) {
        self.last_zoom_input_at = Some(Instant::now());
        unsafe {
            let _ = SetTimer(
                self.hwnd,
                TIMER_ZOOM_SETTLE_ID,
                ZOOM_ENVELOPE_SETTLE_IDLE_MS,
                None,
            );
        }
    }

    fn cancel_zoom_settle_timer(&mut self) {
        self.last_zoom_input_at = None;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_ZOOM_SETTLE_ID);
        }
    }

    fn live_envelope_quad_center(&self) -> (f32, f32) {
        let (iw, ih) = self.effective_image_dims();
        let sw_f = (iw.max(1) as f64 * self.zoom).max(1.0);
        let sh_f = (ih.max(1) as f64 * self.zoom).max(1.0);
        let max_dim = MAX_WINDOW_ZOOM_DIM as f64;
        let eff_w = sw_f.min(max_dim);
        let eff_h = sh_f.min(max_dim);
        let work = get_window_monitor_work_rect(self.hwnd);
        let work_w = (work.right - work.left).max(128) as f64;
        let work_h = (work.bottom - work.top).max(128) as f64;
        let min_vis_x = 80.0_f64.min(eff_w).min(work_w);
        let min_vis_y = 60.0_f64.min(eff_h).min(work_h);
        let cx_lo = work.left as f64 - eff_w * 0.5 + min_vis_x;
        let cx_hi = (work.right as f64 + eff_w * 0.5 - min_vis_x).max(cx_lo);
        let cy_lo = work.top as f64 - eff_h * 0.5 + min_vis_y;
        let cy_hi = (work.bottom as f64 + eff_h * 0.5 - min_vis_y).max(cy_lo);
        let cx = self.win_zoom_center.0.clamp(cx_lo, cx_hi);
        let cy = self.win_zoom_center.1.clamp(cy_lo, cy_hi);
        (
            (cx - self.zoom_envelope_origin.0 as f64) as f32,
            (cy - self.zoom_envelope_origin.1 as f64) as f32,
        )
    }

    /// Zero-flicker two-phase DirectComposition envelope transition (both Expand and Settle):
    /// 1. Stage a new composition swapchain while keeping the old swapchain live on `dcomp_visual`.
    /// 2. Render & `Present(0)` the exact screen-matching frame into the new swapchain.
    /// 3. Atomically switch `dcomp_visual.SetContent(&new_sc)` + `SetOffsetX2/Y2(new - old)` + `Commit()` + `DwmFlush()`.
    /// 4. At the start of the fresh VBlank, reset visual offset to `(0, 0)`, commit, and move/resize the HWND with `SWP_NOREDRAW`.
    fn transition_dcomp_envelope(
        &mut self,
        new_x: i32,
        new_y: i32,
        new_w: i32,
        new_h: i32,
        active_after: bool,
    ) {
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
        }
        let old_x = wr.left;
        let old_y = wr.top;
        let old_w = self.client_w;
        let old_h = self.client_h;

        self.zoom_envelope_active = active_after;
        if active_after {
            self.zoom_envelope_origin = (new_x, new_y);
        }
        self.client_w = new_w;
        self.client_h = new_h;

        if old_x == new_x && old_y == new_y && old_w == new_w && old_h == new_h {
            self.renderer.reset_dcomp_offset_and_commit();
            if !active_after {
                self.renderer.release_unused_glass_targets();
            }
            self.redraw_with_sync(0);
            return;
        }

        if self.renderer.has_dcomp() {
            if let Ok(staged_old) = self.renderer.stage_new_dcomp_swapchain(new_w as u32, new_h as u32) {
                self.redraw_with_sync(0);
                self.renderer
                    .commit_staged_dcomp_visual((new_x - old_x) as f32, (new_y - old_y) as f32);
                self.renderer.reset_dcomp_offset_and_commit();
                self.set_window_pos_guarded(
                    None,
                    new_x,
                    new_y,
                    new_w,
                    new_h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW,
                );
                drop(staged_old);
                if !active_after {
                    self.renderer.release_unused_glass_targets();
                }
                return;
            }
        }

        let _ = self
            .renderer
            .resize_streaming(new_w as u32, new_h as u32, active_after);
        self.redraw_with_sync(0);
        self.set_window_pos_guarded(
            None,
            new_x,
            new_y,
            new_w,
            new_h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW,
        );
    }

    fn settle_zoom_envelope_now(&mut self) {
        self.cancel_zoom_settle_timer();
        if !self.zoom_envelope_active {
            self.win_zoom_anim = false;
            return;
        }
        self.win_zoom_anim = false;
        self.zoom = self.target_zoom;
        self.pan_x = self.target_pan_x;
        self.pan_y = self.target_pan_y;
        self.win_zoom_center = self.target_win_zoom_center;
        if self.current_image.is_some() && !self.is_fullscreen {
            let (nx, ny, nw, nh) = self.compute_tight_rect_for_zoom(self.zoom);
            if self.closing {
                self.zoom_envelope_active = false;
                self.client_w = nw;
                self.client_h = nh;
                self.renderer.reset_dcomp_offset_and_commit();
                self.set_window_pos_guarded(
                    None,
                    nx,
                    ny,
                    nw,
                    nh,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW,
                );
            } else {
                self.transition_dcomp_envelope(nx, ny, nw, nh, false);
            }
        } else {
            self.zoom_envelope_active = false;
            self.renderer.reset_dcomp_offset_and_commit();
        }
    }

    fn resolved_theme_visuals(&mut self) -> (bool, bool, [f32; 3], bool) {
        if !self.config.general.wallpaper_path.trim().is_empty() {
            self.renderer
                .ensure_wallpaper_loaded(&self.config.general.wallpaper_path);
        }
        let (backdrop_is_light, card_is_dark) = self.renderer.resolve_theme_polarity(
            self.config.general.ui_theme,
            self.config.general.theme_tone,
            &self.config.general.wallpaper_path,
            &self.config.general.dynamic_wallpaper,
            self.config.general.card_bg_preset,
        );
        let eff_hex = if self.config.general.accent_hex.trim().is_empty() {
            if self.config.general.ui_theme == UiTheme::LiquidGlass {
                "#0A84FF"
            } else {
                "#EB457D"
            }
        } else {
            self.config.general.accent_hex.as_str()
        };
        let is_dark_ui = if self.config.general.ui_theme == UiTheme::LiquidGlass {
            !backdrop_is_light
        } else {
            card_is_dark
        };
        let (accent_rgb, accent_fg_dark) = resolve_accent_rgb_f32(eff_hex, is_dark_ui);
        (backdrop_is_light, card_is_dark, accent_rgb, accent_fg_dark)
    }

    fn current_normal_window_rect(&self) -> RECT {
        if self.is_fullscreen {
            return self.pre_fs_rect;
        }
        if self.is_stage_mode() {
            let mut rc = self.virtual_image_screen_rect();
            if let Some([lvl, lvt, lvr, lvb]) = self.locked_viewport {
                rc.left = rc.left.min(lvl.round() as i32);
                rc.top = rc.top.min(lvt.round() as i32);
                rc.right = rc.right.max(lvr.round() as i32);
                rc.bottom = rc.bottom.max(lvb.round() as i32);
            }
            return rc;
        }
        let live_rc = unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.hwnd, &mut wp).is_ok() {
                    wp.rcNormalPosition
                } else {
                    let mut cur = RECT::default();
                    let _ = GetWindowRect(self.hwnd, &mut cur);
                    cur
                }
            } else {
                let mut cur = RECT::default();
                let _ = GetWindowRect(self.hwnd, &mut cur);
                cur
            }
        };
        if let Some(pre) = self.pre_prefs_rect {
            let pw = (pre.right - pre.left).max(64);
            let ph = (pre.bottom - pre.top).max(64);
            let lcx = (live_rc.left + live_rc.right) / 2;
            let lcy = (live_rc.top + live_rc.bottom) / 2;
            let nl = lcx - pw / 2;
            let nt = lcy - ph / 2;
            return RECT {
                left: nl,
                top: nt,
                right: nl + pw,
                bottom: nt + ph,
            };
        }
        live_rc
    }

    fn save_window_memory_if_needed(&mut self) {
        if self.saved_on_close {
            return;
        }
        self.saved_on_close = true;
        if self.no_activate || self.self_test_prefs_close_at.is_some() {
            return;
        }
        self.settle_zoom_envelope_now();
        let mut need_save = self.config_dirty;
        if self.config.general.remember_window {
            let raw_rc = self.current_normal_window_rect();
            let raw_w = raw_rc.right - raw_rc.left;
            let raw_h = raw_rc.bottom - raw_rc.top;
            if raw_w >= 120 && raw_h >= 80 && raw_rc.left > -20000 && raw_rc.top > -20000 {
                let cx = (raw_rc.left + raw_rc.right) / 2;
                let cy = (raw_rc.top + raw_rc.bottom) / 2;
                let work = get_monitor_work_rect_for_pt(cx, cy);
                let mon = get_monitor_full_rect_for_pt(cx, cy);
                let norm = normalize_window_rect_for_memory(
                    WinRect {
                        left: raw_rc.left,
                        top: raw_rc.top,
                        right: raw_rc.right,
                        bottom: raw_rc.bottom,
                    },
                    WinRect {
                        left: work.left,
                        top: work.top,
                        right: work.right,
                        bottom: work.bottom,
                    },
                    WinRect {
                        left: mon.left,
                        top: mon.top,
                        right: mon.right,
                        bottom: mon.bottom,
                    },
                );
                let nw = norm.width();
                let nh = norm.height();
                if nw >= 120 && nh >= 80 {
                    self.config.general.last_win_x = Some(norm.left);
                    self.config.general.last_win_y = Some(norm.top);
                    self.config.general.last_win_w = Some(nw);
                    self.config.general.last_win_h = Some(nh);
                    if self.current_image.is_none() && self.prefs.is_none() {
                        self.config.general.last_welcome_w = Some(nw);
                        self.config.general.last_welcome_h = Some(nh);
                    }
                    need_save = true;
                }
            }
        } else if self.config.general.last_win_x.is_some()
            || self.config.general.last_win_y.is_some()
            || self.config.general.last_win_w.is_some()
            || self.config.general.last_win_h.is_some()
            || self.config.general.last_welcome_w.is_some()
            || self.config.general.last_welcome_h.is_some()
        {
            self.config.general.clear_window_memory();
            need_save = true;
        }
        if need_save {
            let _ = self.config.save(&self.exe_dir);
            self.config_dirty = false;
        }
    }

    fn has_fast_motion(&self) -> bool {
        self.win_zoom_anim
            || self.zoom_toast_until.is_some()
            || self.status_toast.is_some()
            || self.prefs.as_ref().map(|p| p.is_animating()).unwrap_or(false)
            || self.top_osc_spring.is_active()
            || self.bot_osc_spring.is_active()
            || self.dock_scroll_vel.abs() > 0.015
            || self.dock_scroll_target.is_some()
            || self.dock_wrap_shake_t < DOCK_WRAP_SHAKE_DUR
            || (self.dock_tip_target - self.dock_tip_alpha).abs() > 0.002
            || self.welcome_enter.is_active()
            || self.playlist_spring.is_active()
            || self.osd_spring.is_active()
            || self.playlist_scroll_spring.is_active()
            || (self.target_zoom - self.zoom).abs() > 1e-4
            || (self.target_pan_x - self.pan_x).abs() > 0.25
            || (self.target_pan_y - self.pan_y).abs() > 0.25
            || self
                .hit_springs
                .iter()
                .any(|(_, sp)| sp.hover.is_active() || sp.press.is_active())
    }

    fn sync_window_opacity(&mut self) {
        unsafe {
            if self.renderer.has_dcomp() {
                apply_window_opacity(self.hwnd, 100);
            } else {
                apply_window_opacity(self.hwnd, self.config.general.window_opacity);
            }
        }
    }

    fn is_animating(&self) -> bool {
        if self.closing || self.in_sizemove {
            return false;
        }
        self.needs_redraw || self.has_fast_motion() || self.is_dynamic_wallpaper_live()
    }

    fn step_animations(&mut self, dt: f32) {
        // Support true uncapped high-Hz (up to 20,000 FPS) with frame-rate independent spring physics!
        let dt = dt.clamp(0.00005, 0.05);

        // 1. Continuous smooth hardware-VSync dynamic wallpaper (zero start-stop decay stutter!)
        if self.is_dynamic_wallpaper_live() {
            self.ambient_phase += dt;
        }

        // 2. Embedded Preferences spring physics
        if let Some(ref mut prefs) = self.prefs {
            prefs.step_animations(dt);
        }

        // 3. Zoom percentage & status toast fade timers
        if let Some(until) = self.zoom_toast_until {
            if Instant::now() >= until {
                self.zoom_toast_until = None;
                self.needs_redraw = true;
            }
        }
        if let Some((_, until)) = self.status_toast {
            if Instant::now() >= until {
                self.status_toast = None;
                self.needs_redraw = true;
            }
        }

        // 4. Smooth damped springs for OSC, macOS Thumbnail Dock & overlays
        self.welcome_enter.step(340.0, 26.0, dt, 0.0, 1.03);
        let (tk, td) = if self.top_osc_spring.target > 0.5 { (380.0, 27.0) } else { (340.0, 31.0) };
        self.top_osc_spring.step(tk, td, dt, 0.0, 1.03);
        let (bk, bd) = if self.bot_osc_spring.target > 0.5 { (380.0, 27.0) } else { (340.0, 31.0) };
        self.bot_osc_spring.step(bk, bd, dt, 0.0, 1.03);
        self.playlist_spring.step(380.0, 27.0, dt, 0.0, 1.03);
        self.osd_spring.step(420.0, 28.0, dt, 0.0, 1.03);
        self.playlist_scroll_spring.step(360.0, 32.0, dt, 0.0, self.playlist_names.len() as f32);

        if self.dock_wrap_shake_t < DOCK_WRAP_SHAKE_DUR {
            self.dock_wrap_shake_t = (self.dock_wrap_shake_t + dt).min(DOCK_WRAP_SHAKE_DUR);
        }

        // Smooth 200ms fade-in & 180ms fade-out for delayed 1s Thumbnail Dock hover details pill
        if (self.dock_tip_target - self.dock_tip_alpha).abs() > 0.001 {
            if self.dock_tip_target > self.dock_tip_alpha {
                self.dock_tip_alpha = (self.dock_tip_alpha + dt / 0.20).min(self.dock_tip_target);
            } else {
                self.dock_tip_alpha = (self.dock_tip_alpha - dt / 0.18).max(self.dock_tip_target);
            }
            if self.dock_tip_target <= 0.001 && self.dock_tip_alpha <= 0.002 {
                self.dock_tip_alpha = 0.0;
                self.dock_tip_shown_idx = None;
            }
        }

        // Once all menus & playlist have finished hiding, release the frozen menu anchor so the next
        // menu trigger re-adapts strictly to the current photo's real bounds!
        if !self.top_osc_visible
            && !self.bot_osc_visible
            && !self.playlist_visible
            && self.top_osc_spring.val <= 0.004
            && self.bot_osc_spring.val <= 0.004
            && self.playlist_spring.val <= 0.004
            && self.menu_anchor_rect.take().is_some()
        {
            self.needs_redraw = true;
        }

        // 4b. Center-locked Thumbnail Dock unified linear-inertial glide + C1 critically-damped center-lock
        if self.current_image.is_some() && self.dock_drag.is_none() {
            let mut dock_moved = false;
            let mut dock_settled_now = false;
            let mut live_photo_switch: Option<(usize, i8, bool)> = None; // (idx, scroll_dir, is_fast_scrub)
            let metrics = {
                let osc = self.make_osc_view();
                dock_metrics(&osc).map(|(_, _, _, _, _, lo, hi, cyc, _)| (lo, hi, cyc))
            };
            let lib_len = self.library.as_ref().map(|l| l.len()).unwrap_or(0);
            if let (Some((min_sc, max_sc, is_cyclic)), true) = (metrics, lib_len > 1) {
                let nf = lib_len as f32;
                if let Some(tgt) = self.dock_scroll_target {
                    let eff_tgt = if is_cyclic { tgt } else { tgt.clamp(min_sc, max_sc) };
                    let cur_vis = if is_cyclic {
                        self.dock_scroll_pos
                    } else {
                        self.dock_scroll_pos.clamp(min_sc, max_sc)
                    };
                    let (next_pos, next_vel, settled) =
                        step_dock_target_spring(cur_vis, self.dock_scroll_vel, eff_tgt, dt);
                    dock_moved = true;
                    if settled {
                        self.dock_scroll_pos = if is_cyclic {
                            eff_tgt.rem_euclid(nf)
                        } else {
                            eff_tgt
                        };
                        self.dock_scroll_vel = 0.0;
                        self.dock_scroll_target = None;
                        dock_settled_now = true;
                        let final_k = (self.dock_scroll_pos - 0.5).round() as isize;
                        let dir = self.dock_wheel_last_dir;
                        live_photo_switch =
                            Some((final_k.rem_euclid(lib_len as isize) as usize, dir, false));
                    } else {
                        self.dock_scroll_pos = next_pos;
                        self.dock_scroll_vel = next_vel;
                    }
                } else if self.dock_scroll_vel.abs() > 0.015 {
                    let prev_pos = if is_cyclic {
                        self.dock_scroll_pos
                    } else {
                        self.dock_scroll_pos.clamp(min_sc, max_sc)
                    };
                    let (decode_behind, cur_lib_idx, cur_failed, next_slot_hot) =
                        if let Some(ref lib) = self.library {
                            let cur_i = lib.current_index();
                            let behind =
                                self.current_image_idx != Some((lib.library_id(), cur_i));
                            let failed = behind && lib.is_preview_failed(cur_i);
                            let dir_step: isize = if self.dock_scroll_vel >= 0.0 { 1 } else { -1 };
                            let next_i = if is_cyclic {
                                (cur_i as isize + dir_step).rem_euclid(lib_len as isize) as usize
                            } else {
                                (cur_i as isize + dir_step).clamp(0, (lib_len - 1) as isize)
                                    as usize
                            };
                            (behind, cur_i, failed, lib.has_hot_cache_for(next_i))
                        } else {
                            (false, 0, false, true)
                        };
                    // Adaptive zero-skip speed governor: cruise up to DOCK_MAX_SAFE_VEL (<=15/s) when warm,
                    // gently pace to DOCK_MAX_COLD_VEL (<=10.5/s) when entering cold uncached files.
                    let max_v = if next_slot_hot {
                        dock_max_safe_vel(lib_len)
                    } else {
                        dock_max_safe_vel(lib_len).min(DOCK_MAX_COLD_VEL)
                    };
                    let paced_vel = if self.dock_scroll_vel.abs() > max_v {
                        let s = self.dock_scroll_vel.signum();
                        (self.dock_scroll_vel.abs() * 0.88).max(max_v) * s
                    } else {
                        self.dock_scroll_vel
                    };
                    let (mut next_pos, mut next_vel, mut handoff_target) =
                        step_dock_inertial_coast(
                            prev_pos,
                            paced_vel,
                            dt,
                            min_sc,
                            max_sc,
                            is_cyclic,
                            lib_len,
                        );
                    // Decode-paced boundary guard: if the currently focused cold heavy photo hasn't painted
                    // yet (and hasn't failed or hit the 180ms fail-safe), hold cleanly at its exit edge
                    // until its preview displays — guaranteeing ZERO skipped photos even on cold RAW/PSD!
                    let wait_ms = self
                        .dock_coast_preview_at
                        .map(|t| t.elapsed().as_millis() as u64)
                        .unwrap_or(0);
                    let hold_for_decode = decode_behind && !cur_failed && wait_ms < 180;
                    if hold_for_decode {
                        let prev_k = (prev_pos - 0.5).round() as isize;
                        let next_k = (next_pos - 0.5).round() as isize;
                        if next_k != prev_k
                            && prev_k.rem_euclid(lib_len as isize) as usize == cur_lib_idx
                        {
                            next_pos = if next_k > prev_k {
                                prev_k as f32 + 0.96
                            } else {
                                prev_k as f32 + 0.04
                            };
                            let dir_sign = if next_vel >= 0.0 { 1.0 } else { -1.0 };
                            next_vel = (next_vel.abs() * 0.92).max(4.5) * dir_sign;
                            handoff_target = None;
                        }
                    }
                    let wrap_dir = detect_wrap_seam_cross(prev_pos, next_pos, lib_len, is_cyclic);
                    if wrap_dir != 0.0 {
                        self.dock_wrap_shake_t = 0.0;
                        self.dock_wrap_shake_dir = wrap_dir;
                    }
                    self.dock_scroll_pos = next_pos;
                    self.dock_scroll_vel = next_vel;
                    let dir: i8 = if next_vel >= 0.0 { 1 } else { -1 };
                    if let Some(tgt_u) = handoff_target {
                        // C1 velocity-continuous handoff into forward-predicted center-lock:
                        // trigger Tier 3 full-res upgrade immediately so full detail is ready on landing!
                        let tgt_wrap = detect_wrap_seam_cross(next_pos, tgt_u, lib_len, is_cyclic);
                        if tgt_wrap != 0.0 {
                            self.dock_wrap_shake_t = 0.0;
                            self.dock_wrap_shake_dir = tgt_wrap;
                        }
                        self.dock_scroll_target = Some(tgt_u);
                        let landing_k = (tgt_u - 0.5).round() as isize;
                        live_photo_switch =
                            Some((landing_k.rem_euclid(lib_len as isize) as usize, dir, false));
                    } else {
                        let center_k = (next_pos - 0.5).round() as isize;
                        let center_idx = center_k.rem_euclid(lib_len as isize) as usize;
                        // Unconditional zero-skip slot switch: every forward slot crossed immediately
                        // switches (zero 32ms drop throttle, and never backtracks on notch-1->2 handoff!).
                        if is_forward_dock_slot(cur_lib_idx, center_idx, dir, lib_len) {
                            let is_fast = next_vel.abs() > 5.5;
                            live_photo_switch = Some((center_idx, dir, is_fast));
                        } else if next_vel.abs() <= 5.5 && center_idx == cur_lib_idx {
                            live_photo_switch = Some((center_idx, dir, false));
                        }
                    }
                    dock_moved = true;
                }
            } else {
                self.dock_scroll_vel = 0.0;
                self.dock_scroll_target = None;
            }
            if dock_moved {
                if let Some(ref lib) = self.library {
                    let n = lib.len().max(1) as isize;
                    let focus = ((self.dock_scroll_pos - 0.5).round() as isize).rem_euclid(n) as usize;
                    let dir = if self.dock_scroll_vel > 0.05 {
                        1
                    } else if self.dock_scroll_vel < -0.05 {
                        -1
                    } else {
                        self.dock_wheel_last_dir
                    };
                    lib.set_thumb_focus(focus);
                    lib.set_preview_focus(focus, dir);
                }
                if self.bot_osc_visible {
                    let new_hit = {
                        let osc = self.make_osc_view();
                        osc_hit_test(&osc, self.hover_x, self.hover_y)
                    };
                    self.hover_hit = new_hit;
                    if self.dock_scroll_target.is_none() && self.dock_scroll_vel.abs() <= 0.015 {
                        self.sync_dock_tip_hover(new_hit);
                    }
                }
            }
            if let Some((idx, scroll_dir, is_fast_scrub)) = live_photo_switch {
                let need_sw = self
                    .library
                    .as_ref()
                    .map(|l| l.current_index() != idx)
                    .unwrap_or(false);
                if need_sw {
                    self.dock_coast_preview_at = Some(Instant::now());
                    let fast_img = self
                        .library
                        .as_mut()
                        .and_then(|lib| lib.switch_to_progressive(idx, scroll_dir, is_fast_scrub));
                    if let Some(img) = fast_img {
                        if !self.is_fullscreen {
                            let bottom_y = if self.is_stage_mode() {
                                self.stage_rect.top + self.visible_client_rect()[3].round() as i32
                            } else {
                                let mut wr = RECT::default();
                                unsafe {
                                    let _ = GetWindowRect(self.hwnd, &mut wr);
                                }
                                wr.bottom
                            };
                            self.dock_switch_anchor_bottom = Some(bottom_y);
                        }
                        self.apply_loaded_image(img);
                    } else {
                        self.update_window_title();
                        self.needs_redraw = true;
                    }
                } else if !is_fast_scrub {
                    self.ensure_full_res_async();
                }
            }
            if dock_settled_now {
                self.ensure_full_res_async();
                if self.renderer.current_grid_needs_mips() {
                    self.upload_current_frame_ex(true);
                    self.needs_redraw = true;
                }
            }
        }

        // 5. Per-button tactile hover/press elastic springs
        for (_, sp) in &mut self.hit_springs {
            sp.step(dt);
        }
        self.hit_springs.retain(|(_, sp)| !sp.is_idle_zero());

        // 6. Smooth whole-window zoom interpolation:
        //    - With DirectComposition: Transparent Envelope GPU Zoom (0 SetWindowPos, 0 ResizeBuffers, 0 ghosting!)
        //    - Fallback (non-DComp): direct resize streaming
        if self.win_zoom_anim {
            if self.current_image.is_none() || self.is_fullscreen {
                self.win_zoom_anim = false;
                self.zoom_envelope_active = false;
                self.zoom_anim_union_bounds = None;
            } else {
                let prev_z = self.zoom.max(1e-4);
                let ln_cur = prev_z.ln();
                let ln_tgt = self.target_zoom.max(1e-4).ln();
                let a = 1.0 - (-22.0 * dt as f64).exp();
                let settled = (ln_tgt - ln_cur).abs() < 3e-4
                    && (self.target_win_zoom_center.0 - self.win_zoom_center.0).abs() < 0.05
                    && (self.target_win_zoom_center.1 - self.win_zoom_center.1).abs() < 0.05;
                let next_z = if settled {
                    self.target_zoom
                } else {
                    (ln_cur + (ln_tgt - ln_cur) * a).exp()
                };
                // Exact linear-in-zoom fraction prevents parabolic wobble during log-space zoom!
                let f = if settled {
                    1.0
                } else {
                    zoom_anchor_progress(prev_z, next_z, self.target_zoom, a)
                };

                self.zoom = next_z;
                if settled {
                    self.pan_x = self.target_pan_x;
                    self.pan_y = self.target_pan_y;
                    self.win_zoom_center = self.target_win_zoom_center;
                } else {
                    self.pan_x += (self.target_pan_x - self.pan_x) * f;
                    self.pan_y += (self.target_pan_y - self.pan_y) * f;
                    self.win_zoom_center.0 +=
                        (self.target_win_zoom_center.0 - self.win_zoom_center.0) * f;
                    self.win_zoom_center.1 +=
                        (self.target_win_zoom_center.1 - self.win_zoom_center.1) * f;
                }

                if self.is_stage_mode() {
                    if settled {
                        self.win_zoom_anim = false;
                        self.zoom_anim_union_bounds = None;
                        self.needs_redraw = true;
                    }
                } else if self.zoom_envelope_active {
                    if settled {
                        self.win_zoom_anim = false;
                        let idle_ready = self
                            .last_zoom_input_at
                            .map(|t| t.elapsed() >= Duration::from_millis(ZOOM_ENVELOPE_SETTLE_IDLE_MS as u64))
                            .unwrap_or(true);
                        if idle_ready {
                            self.settle_zoom_envelope_now();
                        }
                    }
                } else {
                    if settled {
                        self.win_zoom_anim = false;
                    }
                    let (nx, ny, nw, nh) = self.compute_tight_rect_for_zoom(next_z);
                    let mut cur_r = RECT::default();
                    unsafe {
                        let _ = GetWindowRect(self.hwnd, &mut cur_r);
                    }
                    if nx != cur_r.left || ny != cur_r.top || nw != self.client_w || nh != self.client_h {
                        self.client_w = nw;
                        self.client_h = nh;
                        self.set_window_pos_guarded(
                            None,
                            nx,
                            ny,
                            nw,
                            nh,
                            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW,
                        );
                        let _ = self.renderer.resize_streaming(nw as u32, nh as u32, self.win_zoom_anim);
                    } else if !self.win_zoom_anim {
                        let _ = self.renderer.resize_streaming(nw as u32, nh as u32, false);
                    }
                }
            }
        } else {
            // 7. Smooth cursor-anchored zoom & pan interpolation (Fullscreen / Maximized / Oversized)
            let prev_z = self.zoom.max(1e-4);
            let ln_cur = prev_z.ln();
            let ln_tgt = self.target_zoom.max(1e-4).ln();
            let dpx = (self.target_pan_x - self.pan_x).abs();
            let dpy = (self.target_pan_y - self.pan_y).abs();
            if (ln_tgt - ln_cur).abs() > 3e-4 || dpx > 0.05 || dpy > 0.05 {
                let a = 1.0 - (-24.0 * dt as f64).exp();
                let next_z = (ln_cur + (ln_tgt - ln_cur) * a).exp();
                let f = zoom_anchor_progress(prev_z, next_z, self.target_zoom, a);
                self.zoom = next_z;
                self.pan_x += (self.target_pan_x - self.pan_x) * f;
                self.pan_y += (self.target_pan_y - self.pan_y) * f;
                if (self.target_zoom.max(1e-4).ln() - self.zoom.max(1e-4).ln()).abs() <= 3e-4 {
                    self.zoom = self.target_zoom;
                }
                if (self.target_pan_x - self.pan_x).abs() <= 0.05 {
                    self.pan_x = self.target_pan_x;
                }
                if (self.target_pan_y - self.pan_y).abs() <= 0.05 {
                    self.pan_y = self.target_pan_y;
                }
            }
        }
    }

    fn dpi_scale(&self) -> f32 {
        let dpi = unsafe { GetDpiForWindow(self.hwnd).max(96) };
        (dpi as f32 / 96.0).clamp(1.0, 2.5)
    }

    fn effective_image_dims(&self) -> (u32, u32) {
        let Some(ref img) = self.current_image else {
            return (1, 1);
        };
        if self.rotation_quarters % 2 == 1 {
            (img.height, img.width)
        } else {
            (img.width, img.height)
        }
    }

    fn update_window_title(&self) {
        let title = if let Some(ref lib) = self.library {
            format!(
                "{} [{}/{}] — Zero",
                lib.current_display_name(),
                lib.current_index() + 1,
                lib.len()
            )
        } else {
            strings(self.ui_lang()).app_title_blank.to_string()
        };
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(wide.as_ptr()));
        }
    }

    fn apply_loaded_image(&mut self, img: Arc<DecodedImage>) {
        self.stop_anim_timer();
        self.cancel_zoom_settle_timer();
        self.reset_dock_tip(true);
        self.win_zoom_anim = false;
        self.zoom_envelope_active = false;
        self.zoom_anim_union_bounds = None;
        self.renderer.reset_dcomp_offset_and_commit();
        self.zoom_toast_until = None;
        self.prefs = None;
        self.wallpaper_crop = None;
        self.pre_prefs_rect = None;
        self.saved_cfg_before_prefs = None;
        let was_blank = self.current_image.is_none();
        if !was_blank
            && !self.is_fullscreen
            && !self.scrubbing
            && self.config.general.keep_window_size_on_switch
        {
            let vp = self
                .locked_viewport
                .unwrap_or_else(|| self.current_vis_screen_bounds());
            self.locked_viewport = Some(vp);
        } else if was_blank || !self.config.general.keep_window_size_on_switch {
            self.locked_viewport = None;
        }
        if was_blank && !self.is_fullscreen {
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut wr);
            }
            self.win_zoom_center = (
                (wr.left + wr.right) as f64 * 0.5,
                (wr.top + wr.bottom) as f64 * 0.5,
            );
            self.target_win_zoom_center = self.win_zoom_center;
        }
        self.current_image = Some(img);
        self.current_image_idx = self.library.as_ref().map(|l| (l.library_id(), l.current_index()));
        self.current_frame_idx = 0;
        self.anim_playing = true;
        self.rotation_quarters = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.target_pan_x = 0.0;
        self.target_pan_y = 0.0;
        self.reset_svg_patch_state();

        let menu_active = self.top_osc_visible || self.bot_osc_visible || self.playlist_visible;
        if !menu_active {
            self.menu_anchor_rect = None;
        }
        if let Some(ref lib) = self.library {
            let cur_idx = lib.current_index();
            let len = lib.len();
            if self.thumb_aspects.len() != len {
                self.thumb_aspects.resize(len, 1.33);
            }
            if let Some(ref cur_img) = self.current_image {
                if let Some(slot) = self.thumb_aspects.get_mut(cur_idx) {
                    *slot = cur_img.width.max(1) as f32 / cur_img.height.max(1) as f32;
                }
            }
            lib.set_thumb_focus(cur_idx);
            let loop_f = self.config.general.loop_folder;
            let already_targeting = self.dock_scroll_target.map(|t| {
                let tk = (t - 0.5).round() as isize;
                len > 0 && tk.rem_euclid(len as isize) as usize == cur_idx
            }).unwrap_or(false);
            let is_coasting = self.dock_scroll_target.is_none() && self.dock_scroll_vel.abs() > 0.015;
            if !already_targeting && !is_coasting {
                self.dock_scroll_vel = 0.0;
                if self.bot_osc_visible || self.bot_osc_spring.val > 0.004 {
                    let old_u = self.dock_scroll_target.unwrap_or(self.dock_scroll_pos);
                    let new_u = cyclic_scroll_target(
                        self.dock_scroll_pos,
                        cur_idx,
                        len,
                        loop_f,
                        true,
                    );
                    let wrap_dir = detect_wrap_seam_cross(old_u, new_u, len, loop_f);
                    if wrap_dir != 0.0 {
                        self.dock_wrap_shake_t = 0.0;
                        self.dock_wrap_shake_dir = wrap_dir;
                    }
                    self.dock_scroll_target = Some(new_u);
                } else {
                    self.dock_scroll_pos = cur_idx as f32 + 0.5;
                    self.dock_scroll_target = None;
                }
            }
        }

        self.upload_current_frame();
        self.update_window_title();
        self.refit_window_to_image();
        self.dock_switch_anchor_bottom = None;
        if was_blank {
            // Immediately clear welcome top bar unless cursor is genuinely inside the top hover zone!
            self.menu_anchor_rect = None;
            self.set_top_osc_visible(false);
            self.set_bot_osc_visible(false);
            self.top_osc_spring.snap(0.0);
            self.bot_osc_spring.snap(0.0);
        }
        if !(self.scrubbing && self.scrub_anchor.is_some() && !self.is_fullscreen) {
            self.redraw();
        }
        self.schedule_anim_timer();
    }

    fn upload_current_frame(&mut self) {
        let is_fast_scrub = self.dock_scroll_target.is_none() && self.dock_scroll_vel.abs() > 5.5;
        self.upload_current_frame_ex(!is_fast_scrub);
    }

    fn upload_current_frame_ex(&mut self, with_mips: bool) {
        self.reset_svg_patch_state();
        if let Some(ref img) = self.current_image {
            if let Some(frame) = img.frames.get(self.current_frame_idx) {
                let cache_key = self.library.as_ref().map(|l| GpuTexKey {
                    lib_id: l.library_id(),
                    img_idx: l.current_index(),
                    frame_idx: self.current_frame_idx,
                    is_preview: img.is_preview,
                    is_hdr: false,
                    rot: self.rotation_quarters % 4,
                    flip_h: self.flip_h,
                    flip_v: self.flip_v,
                });
                let _ = self.renderer.upload_frame_cached(
                    cache_key,
                    img.width,
                    img.height,
                    frame,
                    self.rotation_quarters,
                    self.flip_h,
                    self.flip_v,
                    img.is_preview,
                    with_mips,
                );
            }
        }
        self.maybe_schedule_svg_reraster();
    }

    /// Zero-flash Apple Photos-style in-place detail upgrade from Tier 2 viewport preview to Tier 3
    /// 100% lossless original: preserves exact zoom, pan, window bounds, rotation & flip with ZERO jump!
    fn upgrade_current_image_in_place(&mut self, full_img: Arc<DecodedImage>) {
        let was_anim = self
            .current_image
            .as_ref()
            .map(|i| i.is_animated())
            .unwrap_or(false);
        let old_logical_w = self.effective_image_dims().0;
        self.current_image = Some(full_img);
        self.current_image_idx = self.library.as_ref().map(|l| (l.library_id(), l.current_index()));
        let new_logical_w = self.effective_image_dims().0;
        // When upgrading from Win11 `thumbcache_1280.db` (e.g. 1280px) to full 6000px original,
        // rescale zoom identically by `old_w / new_w` so rendered screen size stays 0.000px unchanged!
        if old_logical_w > 0 && new_logical_w > 0 && old_logical_w != new_logical_w {
            let scale_fix = old_logical_w as f64 / new_logical_w as f64;
            self.zoom *= scale_fix;
            self.target_zoom *= scale_fix;
        }
        if let Some(ref img) = self.current_image {
            if self.current_frame_idx >= img.frames.len() {
                self.current_frame_idx = 0;
            }
        }
        self.upload_current_frame_ex(true);
        if !was_anim
            && self
                .current_image
                .as_ref()
                .map(|i| i.is_animated())
                .unwrap_or(false)
        {
            self.schedule_anim_timer();
        }
        self.needs_redraw = true;
        self.redraw();
    }

    fn ensure_full_res_async(&mut self) {
        let is_prev = self
            .current_image
            .as_ref()
            .map(|i| i.is_preview)
            .unwrap_or(false);
        if !is_prev {
            return;
        }
        if let Some(full) = self
            .library
            .as_mut()
            .and_then(|lib| lib.request_full_upgrade_current())
        {
            self.upgrade_current_image_in_place(full);
        }
    }

    fn ensure_full_res_sync(&mut self) {
        let is_prev = self
            .current_image
            .as_ref()
            .map(|i| i.is_preview)
            .unwrap_or(false);
        if !is_prev {
            return;
        }
        if let Some(Ok(full)) = self.library.as_mut().map(|lib| lib.load_current()) {
            self.upgrade_current_image_in_place(full);
        }
    }

    fn refit_window_to_image(&mut self) {
        let prev_env_center = if self.zoom_envelope_active {
            Some((
                self.win_zoom_center.0.round() as i32,
                self.win_zoom_center.1.round() as i32,
            ))
        } else {
            None
        };
        self.cancel_zoom_settle_timer();
        self.win_zoom_anim = false;
        self.zoom_anim_union_bounds = None;
        if self.zoom_envelope_active {
            self.zoom_envelope_active = false;
            self.renderer.reset_dcomp_offset_and_commit();
        }
        // Blank Welcome Page: NEVER shrink to (1,1) -> 64x64 tiny square!
        if self.current_image.is_none() {
            if self.is_fullscreen {
                return;
            }
            let work = get_window_monitor_work_rect(self.hwnd);
            let work_w = (work.right - work.left).max(320);
            let work_h = (work.bottom - work.top).max(240);
            let (win_w, win_h) = default_welcome_window_size(self.dpi_scale(), work_w, work_h);
            let (new_x, new_y) = if self.config.general.remember_window {
                let mut cur = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut cur);
                }
                let cx = (cur.left + cur.right) / 2;
                let cy = (cur.top + cur.bottom) / 2;
                (
                    (cx - win_w / 2).clamp(work.left, (work.right - win_w).max(work.left)),
                    (cy - win_h / 2).clamp(work.top, (work.bottom - win_h).max(work.top)),
                )
            } else {
                (work.left + (work_w - win_w) / 2, work.top + (work_h - win_h) / 2)
            };
            self.zoom = 1.0;
            self.target_zoom = 1.0;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.target_pan_x = 0.0;
            self.target_pan_y = 0.0;
            self.client_w = win_w;
            self.client_h = win_h;
            self.set_window_pos_guarded(None, new_x, new_y, win_w, win_h, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = self.renderer.resize(win_w as u32, win_h as u32);
            return;
        }

        let (iw, ih) = self.effective_image_dims();
        if self.is_fullscreen {
            let cover = compute_fullscreen_cover_zoom(iw, ih, self.client_w, self.client_h);
            self.zoom = cover;
            self.target_zoom = cover;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.target_pan_x = 0.0;
            self.target_pan_y = 0.0;
            return;
        }

        if let Some([lvl, lvt, lvr, lvb]) = self.locked_viewport {
            if !self.scrubbing {
                let vp_w = (lvr - lvl).max(120.0);
                let vp_h = (lvb - lvt).max(80.0);
                let fit_zoom = (vp_w / iw.max(1) as f64).min(vp_h / ih.max(1) as f64);
                let cx = (lvl + lvr) * 0.5;
                let cy = (lvt + lvb) * 0.5;
                self.zoom = fit_zoom;
                self.target_zoom = fit_zoom;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.target_pan_x = 0.0;
                self.target_pan_y = 0.0;
                self.win_zoom_center = (cx, cy);
                self.target_win_zoom_center = (cx, cy);
                if self.is_stage_mode() {
                    let target = self.target_stage_rect_for_pt(cx.round() as i32, cy.round() as i32);
                    self.ensure_stage_on_rect(target);
                } else {
                    let nx = lvl.round() as i32;
                    let ny = lvt.round() as i32;
                    let nw = vp_w.round() as i32;
                    let nh = vp_h.round() as i32;
                    if nw != self.client_w || nh != self.client_h {
                        self.client_w = nw;
                        self.client_h = nh;
                        self.set_window_pos_guarded(None, nx, ny, nw, nh, SWP_NOZORDER | SWP_NOACTIVATE);
                        let _ = self.renderer.resize(nw as u32, nh as u32);
                    }
                }
                return;
            }
        }

        if self.is_stage_mode() {
            let (ref_cx, ref_cy) = (
                self.win_zoom_center.0.round() as i32,
                self.win_zoom_center.1.round() as i32,
            );
            let work = get_monitor_work_rect_for_pt(ref_cx, ref_cy);
            let target_stage = self.target_stage_rect_for_pt(ref_cx, ref_cy);
            self.ensure_stage_on_rect(target_stage);
            let work_w = (work.right - work.left).max(320);
            let work_h = (work.bottom - work.top).max(240);

            if self.scrubbing {
                if let Some(anc) = self.scrub_anchor {
                    let work_r = WinRect {
                        left: work.left,
                        top: work.top,
                        right: work.right,
                        bottom: work.bottom,
                    };
                    let (new_x, new_y, win_w, win_h, fit_zoom) = compute_width_locked_scrub_rect(
                        iw,
                        ih,
                        anc.locked_x,
                        anc.locked_w,
                        anc.locked_bottom,
                        work_r,
                        self.dpi_scale(),
                    );
                    self.zoom = fit_zoom;
                    self.target_zoom = fit_zoom;
                    self.pan_x = 0.0;
                    self.pan_y = 0.0;
                    self.target_pan_x = 0.0;
                    self.target_pan_y = 0.0;
                    self.win_zoom_center = (
                        new_x as f64 + win_w as f64 * 0.5,
                        new_y as f64 + win_h as f64 * 0.5,
                    );
                    self.target_win_zoom_center = self.win_zoom_center;
                    self.needs_redraw = true;
                    return;
                }
            }

            let (win_w, win_h, fit_zoom) = compute_autofit_window_size(iw, ih, work_w, work_h);
            let new_x = (ref_cx - win_w / 2).clamp(work.left, (work.right - win_w).max(work.left));
            let new_y = if let Some(anchor_b) = self.dock_switch_anchor_bottom {
                (anchor_b - win_h).clamp(work.top, (work.bottom - win_h).max(work.top))
            } else {
                (ref_cy - win_h / 2).clamp(work.top, (work.bottom - win_h).max(work.top))
            };
            self.zoom = fit_zoom;
            self.target_zoom = fit_zoom;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.target_pan_x = 0.0;
            self.target_pan_y = 0.0;
            self.win_zoom_center = (
                new_x as f64 + win_w as f64 * 0.5,
                new_y as f64 + win_h as f64 * 0.5,
            );
            self.target_win_zoom_center = self.win_zoom_center;
            return;
        }

        if self.scrubbing {
            if let Some(anc) = self.scrub_anchor {
                let work = get_window_monitor_work_rect(self.hwnd);
                let work_r = WinRect {
                    left: work.left,
                    top: work.top,
                    right: work.right,
                    bottom: work.bottom,
                };
                let (new_x, new_y, win_w, win_h, fit_zoom) = compute_width_locked_scrub_rect(
                    iw,
                    ih,
                    anc.locked_x,
                    anc.locked_w,
                    anc.locked_bottom,
                    work_r,
                    self.dpi_scale(),
                );
                self.zoom = fit_zoom;
                self.target_zoom = fit_zoom;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.target_pan_x = 0.0;
                self.target_pan_y = 0.0;
                self.client_w = win_w;
                self.client_h = win_h;
                let _ = self.renderer.resize_streaming(win_w as u32, win_h as u32, true);
                self.redraw_with_sync(0);
                self.set_window_pos_guarded(
                    None,
                    new_x,
                    new_y,
                    win_w,
                    win_h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW,
                );
                return;
            }
        }

        let work = get_window_monitor_work_rect(self.hwnd);
        let work_w = (work.right - work.left).max(320);
        let work_h = (work.bottom - work.top).max(240);
        let (win_w, win_h, fit_zoom) = compute_autofit_window_size(iw, ih, work_w, work_h);

        let (cx, cy) = if let Some(pc) = prev_env_center {
            pc
        } else {
            let mut cur = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut cur);
            }
            ((cur.left + cur.right) / 2, (cur.top + cur.bottom) / 2)
        };
        let new_x = (cx - win_w / 2).clamp(work.left, (work.right - win_w).max(work.left));
        let new_y = if let Some(anchor_b) = self.dock_switch_anchor_bottom {
            (anchor_b - win_h).clamp(work.top, (work.bottom - win_h).max(work.top))
        } else {
            (cy - win_h / 2).clamp(work.top, (work.bottom - win_h).max(work.top))
        };

        self.zoom = fit_zoom;
        self.target_zoom = fit_zoom;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.target_pan_x = 0.0;
        self.target_pan_y = 0.0;
        self.win_zoom_center = (
            new_x as f64 + win_w as f64 * 0.5,
            new_y as f64 + win_h as f64 * 0.5,
        );
        self.target_win_zoom_center = self.win_zoom_center;
        self.client_w = win_w;
        self.client_h = win_h;

        self.set_window_pos_guarded(None, new_x, new_y, win_w, win_h, SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = self.renderer.resize(win_w as u32, win_h as u32);
    }

    fn set_zoom_scale_centered(&mut self, desired_zoom: f64) {
        if self.current_image.is_none() {
            return;
        }
        let wr = if self.is_stage_mode() {
            self.virtual_image_screen_rect()
        } else {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut r);
            }
            r
        };
        let cx = (wr.left + wr.right) / 2;
        let (iw, ih) = self.effective_image_dims();
        let work = if self.is_stage_mode() {
            self.stage_rect
        } else {
            get_window_monitor_work_rect(self.hwnd)
        };
        let work_h = (work.bottom - work.top).max(128) as f64;
        // For ultra-long vertical strips (e.g. 960x9600), zooming in via "原分辨率"/hotkey from autofit
        // anchors at the very top edge (`0px`) so the top of the long image is immediately visible!
        let cy = if ih >= iw.saturating_mul(2)
            && desired_zoom > self.target_zoom
            && (ih as f64 * self.target_zoom) <= work_h + 4.0
        {
            wr.top.max(work.top)
        } else {
            (wr.top + wr.bottom) / 2
        };
        self.apply_zoom_at_screen_pt(desired_zoom, cx, cy);
    }

    fn zoom_by_factor_at_screen_pt(&mut self, factor: f64, screen_x: i32, screen_y: i32) {
        if self.current_image.is_none() {
            return;
        }
        let desired = self.target_zoom * factor;
        self.apply_zoom_at_screen_pt(desired, screen_x, screen_y);
    }

    fn zoom_step_at_screen_pt(&mut self, zoom_in: bool, screen_x: i32, screen_y: i32) {
        let step = self.config.general.zoom_step.clamp(1.05, 1.5);
        let factor = if zoom_in { step } else { 1.0 / step };
        self.zoom_by_factor_at_screen_pt(factor, screen_x, screen_y);
    }

    /// DirectComposition Transparent Envelope GPU Zoom (zero per-frame SetWindowPos/ResizeBuffers -> zero ghosting!)
    fn apply_zoom_at_screen_pt(&mut self, desired_zoom: f64, screen_x: i32, screen_y: i32) {
        self.ensure_full_res_async();
        self.menu_anchor_rect = None;
        let (iw, ih) = self.effective_image_dims();

        if self.is_stage_mode() && self.config.general.resize_window_on_zoom {
            // Stationary DirectComposition Stage Canvas Map-Style Zoom:
            // Pure 64-bit float cursor-anchored scaling (ZERO integer rounding drift, ZERO SetWindowPos,
            // ZERO flicker!) — pins the exact visual pixel under the mouse on BOTH axes when zooming IN or OUT!
            let work = self.stage_rect;
            let work_w = (work.right - work.left).max(128);
            let work_h = (work.bottom - work.top).max(128);
            let work_r = WinRect {
                left: work.left,
                top: work.top,
                right: work.right,
                bottom: work.bottom,
            };

            let prev_target_z = self.target_zoom;
            let ((new_cx, new_cy), new_zoom) = compute_cursor_anchored_zoom_f64(
                iw,
                ih,
                self.zoom,
                desired_zoom,
                self.win_zoom_center,
                screen_x as f64,
                screen_y as f64,
                work_r,
            );
            if let Some([lvl, lvt, lvr, lvb]) = self.locked_viewport {
                let nsw = (iw.max(1) as f64 * new_zoom).max(1.0);
                let nsh = (ih.max(1) as f64 * new_zoom).max(1.0);
                let nl = new_cx - nsw * 0.5;
                let nt = new_cy - nsh * 0.5;
                let nr = new_cx + nsw * 0.5;
                let nb = new_cy + nsh * 0.5;
                let old_vpw = (lvr - lvl).max(1.0);
                let old_vph = (lvb - lvt).max(1.0);
                if new_zoom < prev_target_z - 1e-5 && nsw < old_vpw && nsh < old_vph {
                    let ratio = (new_zoom / prev_target_z.max(1e-6)).clamp(0.25, 1.0);
                    let s = self.dpi_scale() as f64;
                    let nvpw = (old_vpw * ratio).max(120.0 * s).max(nsw);
                    let nvph = (old_vph * ratio).max(80.0 * s).max(nsh);
                    self.locked_viewport = Some([
                        new_cx - nvpw * 0.5,
                        new_cy - nvph * 0.5,
                        new_cx + nvpw * 0.5,
                        new_cy + nvph * 0.5,
                    ]);
                } else if new_zoom > prev_target_z + 1e-5
                    && nsw <= work_w as f64
                    && nsh <= work_h as f64
                {
                    self.locked_viewport = Some([
                        lvl.min(nl),
                        lvt.min(nt),
                        lvr.max(nr),
                        lvb.max(nb),
                    ]);
                }
            }
            let cur_b = self.virtual_image_screen_bounds(self.zoom, self.win_zoom_center);
            let tgt_b = self.virtual_image_screen_bounds(new_zoom, (new_cx, new_cy));
            let mut ub = [
                cur_b[0].min(tgt_b[0]),
                cur_b[1].min(tgt_b[1]),
                cur_b[2].max(tgt_b[2]),
                cur_b[3].max(tgt_b[3]),
            ];
            if let Some(prev) = self.zoom_anim_union_bounds {
                ub = [
                    ub[0].min(prev[0]),
                    ub[1].min(prev[1]),
                    ub[2].max(prev[2]),
                    ub[3].max(prev[3]),
                ];
            }
            self.zoom_anim_union_bounds = Some(ub);
            self.show_zoom_toast(new_zoom);
            self.target_zoom = new_zoom;
            self.target_win_zoom_center = (new_cx, new_cy);
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.target_pan_x = 0.0;
            self.target_pan_y = 0.0;
            self.win_zoom_anim = true;
            self.maybe_schedule_svg_reraster();
            self.needs_redraw = true;
            return;
        }

        if !self.is_fullscreen && self.config.general.resize_window_on_zoom {
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut wr);
            }
            let old_win = if !self.win_zoom_anim && !self.zoom_envelope_active {
                let c = (
                    (wr.left + wr.right) as f64 * 0.5,
                    (wr.top + wr.bottom) as f64 * 0.5,
                );
                self.win_zoom_center = c;
                self.target_win_zoom_center = c;
                self.zoom_envelope_origin = (wr.left, wr.top);
                WinRect {
                    left: wr.left,
                    top: wr.top,
                    right: wr.right,
                    bottom: wr.bottom,
                }
            } else {
                // Use the true previous tight quad rect (NEVER the inflated DComp envelope `wr`!)
                let (ox, oy, ow, oh) =
                    self.compute_tight_rect_at(self.target_zoom, self.target_win_zoom_center);
                WinRect {
                    left: ox,
                    top: oy,
                    right: ox + ow,
                    bottom: oy + oh,
                }
            };
            let work = get_window_monitor_work_rect(self.hwnd);
            let work_r = WinRect {
                left: work.left,
                top: work.top,
                right: work.right,
                bottom: work.bottom,
            };
            let (new_rc, new_zoom, new_px, new_py) = compute_window_zoom_rect(
                iw,
                ih,
                self.target_zoom,
                desired_zoom,
                old_win,
                self.target_pan_x,
                self.target_pan_y,
                screen_x,
                screen_y,
                work_r,
            );

            self.show_zoom_toast(new_zoom);
            self.target_zoom = new_zoom;
            self.target_pan_x = new_px;
            self.target_pan_y = new_py;
            self.target_win_zoom_center = (
                (new_rc.left + new_rc.right) as f64 * 0.5,
                (new_rc.top + new_rc.bottom) as f64 * 0.5,
            );

            let tx = new_rc.left;
            let ty = new_rc.top;
            let tw = new_rc.width();
            let th = new_rc.height();
            let same_zoom = (new_zoom - self.zoom).abs() <= 1e-4
                && (self.target_win_zoom_center.0 - self.win_zoom_center.0).abs() < 0.5
                && (self.target_win_zoom_center.1 - self.win_zoom_center.1).abs() < 0.5
                && !self.zoom_envelope_active;
            if same_zoom && tw == self.client_w && th == self.client_h {
                self.win_zoom_anim = false;
                self.maybe_schedule_svg_reraster();
                self.needs_redraw = true;
                return;
            }

            if self.renderer.has_dcomp() {
                self.schedule_zoom_settle_timer();
                let cur_l = wr.left;
                let cur_t = wr.top;
                let cur_r = wr.left + self.client_w;
                let cur_b = wr.top + self.client_h;
                let fits_inside_cur = tx >= cur_l && ty >= cur_t && (tx + tw) <= cur_r && (ty + th) <= cur_b;

                if !fits_inside_cur {
                    // Expand transparent DComp envelope ONCE to cover current/target quads, never crossing taskbar unnecessarily!
                    let (cur_ql, cur_qt, cur_qr, cur_qb) = if self.zoom_envelope_active {
                        let (qcx, qcy) = self.live_envelope_quad_center();
                        let cur_sw = ((iw.max(1) as f64 * self.zoom).max(1.0)).min(MAX_WINDOW_ZOOM_DIM as f64);
                        let cur_sh = ((ih.max(1) as f64 * self.zoom).max(1.0)).min(MAX_WINDOW_ZOOM_DIM as f64);
                        let scx = self.zoom_envelope_origin.0 as f64 + qcx as f64;
                        let scy = self.zoom_envelope_origin.1 as f64 + qcy as f64;
                        (
                            (scx - cur_sw * 0.5).floor() as i32,
                            (scy - cur_sh * 0.5).floor() as i32,
                            (scx + cur_sw * 0.5).ceil() as i32,
                            (scy + cur_sh * 0.5).ceil() as i32,
                        )
                    } else {
                        (cur_l, cur_t, cur_r, cur_b)
                    };

                    let work_w = (work.right - work.left).max(128);
                    let work_h = (work.bottom - work.top).max(128);
                    let (cx, cy) = self.target_win_zoom_center;
                    let headroom = if tw > work_w || th > work_h { 1.4 } else { 1.0 };
                    let hw = ((tw as f64 * headroom).round() as i32).min(MAX_WINDOW_ZOOM_DIM);
                    let hh = ((th as f64 * headroom).round() as i32).min(MAX_WINDOW_ZOOM_DIM);
                    let hl = (cx - hw as f64 * 0.5).floor() as i32;
                    let ht = (cy - hh as f64 * 0.5).floor() as i32;
                    let hr = hl + hw;
                    let hb = ht + hh;

                    let req_l = cur_ql.min(tx);
                    let req_r = cur_qr.max(tx + tw);
                    let req_t = cur_qt.min(ty);
                    let req_b = cur_qb.max(ty + th);

                    let mut opt_l = req_l.min(hl);
                    let mut opt_r = req_r.max(hr);
                    let mut opt_t = req_t.min(ht);
                    let mut opt_b = req_b.max(hb);
                    if work_w <= MAX_WINDOW_ZOOM_DIM {
                        opt_l = opt_l.min(work.left);
                        opt_r = opt_r.max(work.right);
                    }
                    if work_h <= MAX_WINDOW_ZOOM_DIM {
                        opt_t = opt_t.min(work.top);
                        opt_b = opt_b.max(work.bottom);
                    }
                    if req_l >= work.left {
                        opt_l = opt_l.max(work.left);
                    }
                    if req_r <= work.right {
                        opt_r = opt_r.min(work.right);
                    }
                    if req_t >= work.top {
                        opt_t = opt_t.max(work.top);
                    }
                    if req_b <= work.bottom {
                        opt_b = opt_b.min(work.bottom);
                    }
                    if cur_r.max(opt_r) - cur_l.min(opt_l) <= MAX_WINDOW_ZOOM_DIM {
                        opt_l = opt_l.min(cur_l);
                        opt_r = opt_r.max(cur_r);
                    }
                    if cur_b.max(opt_b) - cur_t.min(opt_t) <= MAX_WINDOW_ZOOM_DIM {
                        opt_t = opt_t.min(cur_t);
                        opt_b = opt_b.max(cur_b);
                    }

                    let (env_l, env_w) = compute_envelope_span(req_l, req_r, opt_l, opt_r, MAX_WINDOW_ZOOM_DIM);
                    let (env_t, env_h) = compute_envelope_span(req_t, req_b, opt_t, opt_b, MAX_WINDOW_ZOOM_DIM);

                    self.transition_dcomp_envelope(env_l, env_t, env_w, env_h, true);
                } else {
                    self.zoom_envelope_active = true;
                    self.zoom_envelope_origin = (cur_l, cur_t);
                }
                self.win_zoom_anim = true;
                self.maybe_schedule_svg_reraster();
                self.needs_redraw = true;
            } else {
                self.win_zoom_anim = true;
                self.maybe_schedule_svg_reraster();
                self.needs_redraw = true;
            }
        } else {
            // Fullscreen / Maximized viewport smooth GPU zoom anchored at cursor
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut wr);
            }
            let client_x = (screen_x - wr.left) as f64;
            let client_y = (screen_y - wr.top) as f64;
            let fs_fit = (self.client_w as f64 / iw.max(1) as f64)
                .min(self.client_h as f64 / ih.max(1) as f64);
            let min_z = (fs_fit * 0.25)
                .max(220.0 / iw.max(ih).max(1) as f64)
                .min(fs_fit)
                .clamp(0.02, 32.0);
            let old_zoom = self.zoom.max(1e-6);
            let new_zoom = desired_zoom.clamp(min_z, 32.0);
            self.show_zoom_toast(new_zoom);
            let cx = self.client_w as f64 * 0.5;
            let cy = self.client_h as f64 * 0.5;
            let cur_sw = (iw.max(1) as f64 * old_zoom).max(1.0);
            let cur_sh = (ih.max(1) as f64 * old_zoom).max(1.0);
            let img_l = cx + self.pan_x - cur_sw * 0.5;
            let img_t = cy + self.pan_y - cur_sh * 0.5;
            let ax = client_x.clamp(img_l, img_l + cur_sw);
            let ay = client_y.clamp(img_t, img_t + cur_sh);
            let ratio = new_zoom / old_zoom;
            self.target_pan_x = (ax - cx) - ((ax - cx) - self.pan_x) * ratio;
            self.target_pan_y = (ay - cy) - ((ay - cy) - self.pan_y) * ratio;
            self.target_zoom = new_zoom;
            self.clamp_target_pan();
            self.maybe_schedule_svg_reraster();
            self.needs_redraw = true;
        }
    }

    fn snapshot_pre_fs_state(&mut self) {
        self.settle_zoom_envelope_now();
        let cur = if self.is_stage_mode() {
            self.virtual_image_screen_rect()
        } else {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut r);
            }
            r
        };
        self.pre_fs_rect = cur;
        self.pre_fs_zoom = self.target_zoom;
        self.pre_fs_pan_x = self.target_pan_x;
        self.pre_fs_pan_y = self.target_pan_y;
        self.pre_fs_img_ptr = self.current_img_ptr();
        self.pre_fs_locked_vp = self.locked_viewport;
    }

    fn restore_from_fullscreen(&mut self) {
        let z_after = if self.always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let work = get_window_monitor_work_rect(self.hwnd);
        let target_stage = self.target_stage_rect_for_window();
        let work_w = (work.right - work.left).max(320);
        let work_h = (work.bottom - work.top).max(240);

        if self.current_image.is_none() {
            let s = self.dpi_scale();
            let (def_w, def_h) = default_welcome_window_size(s, work_w, work_h);
            let r = self.pre_fs_rect;
            let min_w = ((560.0 * s).round() as i32).min(def_w);
            let min_h = ((360.0 * s).round() as i32).min(def_h);
            let mut rw = r.right - r.left;
            let mut rh = r.bottom - r.top;
            let (rx, ry) = if rw < min_w || rh < min_h || rw >= work_w && rh >= work_h {
                rw = def_w;
                rh = def_h;
                (work.left + (work_w - rw) / 2, work.top + (work_h - rh) / 2)
            } else {
                rw = rw.min(work_w);
                rh = rh.min(work_h);
                (
                    r.left.clamp(work.left, (work.right - rw).max(work.left)),
                    r.top.clamp(work.top, (work.bottom - rh).max(work.top)),
                )
            };
            self.zoom = 1.0;
            self.target_zoom = 1.0;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.target_pan_x = 0.0;
            self.target_pan_y = 0.0;
            self.client_w = rw;
            self.client_h = rh;
            self.set_window_pos_guarded(Some(z_after), rx, ry, rw, rh, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
            let _ = self.renderer.resize(rw as u32, rh as u32);
            return;
        }

        if self.is_stage_mode() {
            let sw = (target_stage.right - target_stage.left).max(320);
            let sh = (target_stage.bottom - target_stage.top).max(240);
            self.stage_rect = target_stage;
            self.stage_rgn_applied = None;
            self.client_w = sw;
            self.client_h = sh;
            self.set_window_pos_guarded(
                Some(z_after),
                target_stage.left,
                target_stage.top,
                sw,
                sh,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
            let _ = self.renderer.resize(sw as u32, sh as u32);
            let r = self.pre_fs_rect;
            let rw = r.right - r.left;
            let rh = r.bottom - r.top;
            let same_img = self.current_img_ptr() == self.pre_fs_img_ptr && self.pre_fs_img_ptr != 0;
            if same_img && rw >= 120 && rh >= 80 && self.pre_fs_zoom > 0.01 {
                let min_vx = 80.min(rw).min(work_w);
                let min_vy = 60.min(rh).min(work_h);
                let rx_lo = work.left - rw + min_vx;
                let ry_lo = work.top - rh + min_vy;
                let rx = r.left.clamp(rx_lo, (work.right - min_vx).max(rx_lo));
                let ry = r.top.clamp(ry_lo, (work.bottom - min_vy).max(ry_lo));
                self.zoom = self.pre_fs_zoom;
                self.target_zoom = self.pre_fs_zoom;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.target_pan_x = 0.0;
                self.target_pan_y = 0.0;
                self.win_zoom_center = (
                    rx as f64 + rw as f64 * 0.5,
                    ry as f64 + rh as f64 * 0.5,
                );
                self.target_win_zoom_center = self.win_zoom_center;
                self.locked_viewport = self.pre_fs_locked_vp;
            } else {
                self.locked_viewport = None;
                self.win_zoom_center = (
                    (work.left + work.right) as f64 * 0.5,
                    (work.top + work.bottom) as f64 * 0.5,
                );
                self.target_win_zoom_center = self.win_zoom_center;
                self.refit_window_to_image();
            }
            return;
        }

        let r = self.pre_fs_rect;
        let rw = r.right - r.left;
        let rh = r.bottom - r.top;
        let same_img = self.current_img_ptr() == self.pre_fs_img_ptr && self.pre_fs_img_ptr != 0;
        if same_img
            && rw >= 120
            && rh >= 80
            && rw <= MAX_WINDOW_ZOOM_DIM
            && rh <= MAX_WINDOW_ZOOM_DIM
            && self.pre_fs_zoom > 0.01
        {
            let min_vx = 80.min(rw).min(work_w);
            let min_vy = 60.min(rh).min(work_h);
            let rx_lo = work.left - rw + min_vx;
            let ry_lo = work.top - rh + min_vy;
            let rx = r.left.clamp(rx_lo, (work.right - min_vx).max(rx_lo));
            let ry = r.top.clamp(ry_lo, (work.bottom - min_vy).max(ry_lo));
            self.zoom = self.pre_fs_zoom;
            self.target_zoom = self.pre_fs_zoom;
            self.pan_x = self.pre_fs_pan_x;
            self.pan_y = self.pre_fs_pan_y;
            self.target_pan_x = self.pre_fs_pan_x;
            self.target_pan_y = self.pre_fs_pan_y;
            self.client_w = rw;
            self.client_h = rh;
            self.set_window_pos_guarded(Some(z_after), rx, ry, rw, rh, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
            let _ = self.renderer.resize(rw as u32, rh as u32);
            self.clamp_pan();
            self.clamp_target_pan();
        } else {
            self.set_window_pos_guarded(
                Some(z_after),
                work.left,
                work.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
            self.refit_window_to_image();
        }
    }

    fn toggle_fullscreen(&mut self) {
        self.settle_zoom_envelope_now();
        self.zoom_anim_union_bounds = None;
        self.menu_anchor_rect = None;
        if !self.is_fullscreen {
            self.snapshot_pre_fs_state();
            let mon = get_window_monitor_full_rect(self.hwnd);
            let mw = (mon.right - mon.left).max(320);
            let mh = (mon.bottom - mon.top).max(240);
            self.is_fullscreen = true;
            self.clear_stage_hit_region();
            self.client_w = mw;
            self.client_h = mh;
            unsafe {
                set_window_non_rude(self.hwnd, false);
            }
            let z_after = if self.always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            self.set_window_pos_guarded(
                Some(z_after),
                mon.left,
                mon.top,
                mw,
                mh,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
            let _ = self.renderer.resize(mw as u32, mh as u32);
            if self.current_image.is_some() {
                let (iw, ih) = self.effective_image_dims();
                let cover = compute_fullscreen_cover_zoom(iw, ih, mw, mh);
                self.zoom = cover;
                self.target_zoom = cover;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.target_pan_x = 0.0;
                self.target_pan_y = 0.0;
                self.maybe_schedule_svg_reraster();
            }
        } else {
            self.is_fullscreen = false;
            unsafe {
                set_window_non_rude(self.hwnd, true);
            }
            self.restore_from_fullscreen();
            self.maybe_schedule_svg_reraster();
        }
        self.redraw();
    }

    fn center_window_on_monitor(&mut self) {
        self.settle_zoom_envelope_now();
        if self.is_fullscreen {
            return;
        }
        if self.is_stage_mode() {
            let work = self.stage_rect;
            let ncx = (work.left + work.right) as f64 * 0.5;
            let ncy = (work.top + work.bottom) as f64 * 0.5;
            if let Some([lvl, lvt, lvr, lvb]) = self.locked_viewport {
                let dx = ncx - (lvl + lvr) * 0.5;
                let dy = ncy - (lvt + lvb) * 0.5;
                self.locked_viewport = Some([lvl + dx, lvt + dy, lvr + dx, lvb + dy]);
                self.win_zoom_center = (self.win_zoom_center.0 + dx, self.win_zoom_center.1 + dy);
                if let Some([ml, mt, mr, mb]) = self.menu_anchor_rect {
                    self.menu_anchor_rect = Some([ml + dx, mt + dy, mr + dx, mb + dy]);
                }
            } else {
                let dx = ncx - self.win_zoom_center.0;
                let dy = ncy - self.win_zoom_center.1;
                self.win_zoom_center = (ncx, ncy);
                if let Some([ml, mt, mr, mb]) = self.menu_anchor_rect {
                    self.menu_anchor_rect = Some([ml + dx, mt + dy, mr + dx, mb + dy]);
                }
            }
            self.target_win_zoom_center = self.win_zoom_center;
            self.redraw();
            return;
        }
        let work = get_window_monitor_work_rect(self.hwnd);
        let nx = work.left + ((work.right - work.left) - self.client_w) / 2;
        let ny = work.top + ((work.bottom - work.top) - self.client_h) / 2;
        self.set_window_pos_guarded(None, nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }

    fn clamp_pan(&mut self) {
        let (iw, ih) = self.effective_image_dims();
        let sw = iw as f64 * self.zoom;
        let sh = ih as f64 * self.zoom;
        let vw = self.client_w as f64;
        let vh = self.client_h as f64;

        if sw <= vw {
            self.pan_x = 0.0;
        } else {
            let max_x = (sw - vw) * 0.5;
            self.pan_x = self.pan_x.clamp(-max_x, max_x);
        }
        if sh <= vh {
            self.pan_y = 0.0;
        } else {
            let max_y = (sh - vh) * 0.5;
            self.pan_y = self.pan_y.clamp(-max_y, max_y);
        }
    }

    fn clamp_target_pan(&mut self) {
        let (iw, ih) = self.effective_image_dims();
        let sw = iw as f64 * self.target_zoom;
        let sh = ih as f64 * self.target_zoom;
        let vw = self.client_w as f64;
        let vh = self.client_h as f64;

        if sw <= vw {
            self.target_pan_x = 0.0;
        } else {
            let max_x = (sw - vw) * 0.5;
            self.target_pan_x = self.target_pan_x.clamp(-max_x, max_x);
        }
        if sh <= vh {
            self.target_pan_y = 0.0;
        } else {
            let max_y = (sh - vh) * 0.5;
            self.target_pan_y = self.target_pan_y.clamp(-max_y, max_y);
        }
    }

    /// Start direct coalesced user-space window drag (zero startup hitch, unrestricted above monitor top,
    /// preserves 8px magnetic edge snapping and continuous dynamic wallpaper VSync!).
    fn begin_custom_window_drag(&mut self, client_pt: Option<(f32, f32)>) {
        if self.is_fullscreen {
            return;
        }
        self.settle_zoom_envelope_now();
        self.zoom_anim_union_bounds = None;
        let mut wr = RECT::default();
        let (sx, sy) = unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
            SetCapture(self.hwnd);
            if let Some((cx, cy)) = client_pt {
                (wr.left + cx.round() as i32, wr.top + cy.round() as i32)
            } else {
                let mut sp = POINT::default();
                let _ = GetCursorPos(&mut sp);
                (sp.x, sp.y)
            }
        };
        self.drag = MouseDragState {
            mode: DragMode::WindowDrag,
            start_screen_x: sx,
            start_screen_y: sy,
            start_win_x: wr.left,
            start_win_y: wr.top,
            start_pan_x: self.pan_x,
            start_pan_y: self.pan_y,
            start_center: self.win_zoom_center,
            start_bounds: [0.0; 4],
            start_locked_vp: self.locked_viewport,
        };
        self.drag_start_menu_anchor = self.menu_anchor_rect;
        self.last_lbtn_was_drag = true;
    }

    fn build_hud_data(&self) -> Option<ImageHudData> {
        if !self.show_osd && self.osd_spring.val <= 0.005 {
            return None;
        }
        let img = self.current_image.as_ref()?;
        let loc = strings(self.ui_lang());
        let (title, index_badge) = match &self.library {
            Some(l) => (
                l.current_display_name(),
                format!("[{}/{}]", l.current_index() + 1, l.len()),
            ),
            None => ("Zero".into(), String::new()),
        };
        let size_kb = img.source_bytes as f64 / 1024.0;
        let size_str = if size_kb >= 1024.0 {
            format!("{:.2} MB", size_kb / 1024.0)
        } else {
            format!("{:.1} KB", size_kb)
        };
        let mp = (img.width as f64 * img.height as f64) / 1_000_000.0;
        let mut rows: Vec<(&'static str, String)> = vec![
            (loc.hud_size, format!("{} × {} px ({:.2} MP)", img.width, img.height, mp)),
            (
                loc.hud_zoom,
                if (self.zoom - 1.0).abs() < 0.01 {
                    loc.hud_zoom_100.to_string()
                } else {
                    format!("{:.0}%", self.zoom * 100.0)
                },
            ),
            (loc.hud_filesize, size_str),
            (loc.hud_color, img.color_info.clone()),
            (loc.hud_decode, format!("{:.1} ms", img.decode_ms)),
        ];
        if img.is_animated() {
            rows.push((
                loc.hud_frames,
                format!(
                    "{} / {} ({})",
                    self.current_frame_idx + 1,
                    img.frames.len(),
                    if self.anim_playing { loc.hud_playing } else { loc.hud_paused }
                ),
            ));
        }
        if let Some(ref cam) = img.exif.camera {
            rows.push((loc.hud_device, cam.clone()));
        }
        if let Some(exif_line) = img.exif.format_one_line() {
            rows.push((loc.hud_exif, exif_line));
        }
        Some(ImageHudData {
            title,
            index_badge,
            format_badge: img.format_name.clone(),
            rows,
        })
    }

    fn build_structured_props(&self) -> StructuredProps {
        let lang = self.ui_lang();
        let loc = strings(lang);
        let Some(ref img) = self.current_image else {
            return StructuredProps::empty(lang);
        };
        let file_path = self.library.as_ref().map(|l| clean_display_path(l.current_fs_path()));
        let folder_path = file_path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf()));
        let dir_str = folder_path
            .as_ref()
            .map(|d| d.to_string_lossy().to_string())
            .unwrap_or_else(|| "—".into());
        let name = self
            .library
            .as_ref()
            .map(|l| format!("{}  ({}/{})", l.current_display_name(), l.current_index() + 1, l.len()))
            .unwrap_or_else(|| "Zero".into());
        let size_kb = img.source_bytes as f64 / 1024.0;
        let size_str = if size_kb >= 1024.0 {
            format!("{:.2} MB ({} {})", size_kb / 1024.0, img.source_bytes, loc.prop_bytes)
        } else {
            format!("{:.1} KB ({} {})", size_kb, img.source_bytes, loc.prop_bytes)
        };
        let mp = (img.width as f64 * img.height as f64) / 1_000_000.0;

        let file_rows = vec![
            (loc.prop_name, name),
            (loc.prop_folder, dir_str),
            (loc.hud_filesize, size_str),
        ];

        let mut img_rows = vec![
            (loc.hud_size, format!("{} × {} px ({:.2} MP)", img.width, img.height, mp)),
            (
                loc.hud_zoom,
                if (self.zoom - 1.0).abs() < 0.01 {
                    loc.hud_zoom_100.to_string()
                } else {
                    format!("{:.0}%", self.zoom * 100.0)
                },
            ),
            (loc.prop_format, format!("{}  ·  {}", img.format_name, img.color_info)),
            (loc.hud_decode, format!("{:.2} ms", img.decode_ms)),
        ];
        if img.is_animated() {
            img_rows.push((loc.hud_frames, format!("{} {}", img.frames.len(), loc.prop_frame_unit)));
        }

        let mut exif_rows = Vec::new();
        if let Some(ref cam) = img.exif.camera {
            exif_rows.push((loc.prop_camera, cam.clone()));
        }
        if let Some(ref lens) = img.exif.lens {
            exif_rows.push((loc.prop_lens, lens.clone()));
        }
        if let Some(exif_line) = img.exif.format_one_line() {
            exif_rows.push((loc.prop_exposure, exif_line));
        }
        if let Some(ref dt) = img.exif.date_time {
            exif_rows.push((loc.prop_date, dt.clone()));
        }

        let mut groups = vec![
            PropGroup { title: loc.prop_group_file, rows: file_rows },
            PropGroup { title: loc.prop_group_image, rows: img_rows },
        ];
        if !exif_rows.is_empty() {
            groups.push(PropGroup { title: loc.prop_group_exif, rows: exif_rows });
        }

        let mut plain_lines = Vec::new();
        for g in &groups {
            plain_lines.push(format!("[{}]", g.title));
            for (k, v) in &g.rows {
                plain_lines.push(format!("{k}: {v}"));
            }
        }
        if let Some(ref p) = file_path {
            plain_lines.push(format!("{}: {}", loc.prop_full_path, p.display()));
        }

        StructuredProps {
            has_image: true,
            groups,
            plain_text: plain_lines.join("\n"),
            file_path,
        }
    }

    /// Clamp a client-space rect cleanly to the visible client viewport when an axis exceeds it.
    fn clamp_rect_to_stage_view(&self, ql: f32, qt: f32, qr: f32, qb: f32) -> [f32; 4] {
        let cw = self.client_w.max(1) as f32;
        let ch = self.client_h.max(1) as f32;
        let sw = (qr - ql).max(1.0);
        let sh = (qb - qt).max(1.0);
        let s = self.dpi_scale();
        let (l, r) = if sw <= cw {
            (ql, qr)
        } else {
            let mut vl = ql.clamp(0.0, cw);
            let mut vr = qr.clamp(0.0, cw);
            let min_span = (260.0 * s).min(cw);
            if vr - vl < min_span {
                let mid = (vl + vr) * 0.5;
                vl = (mid - min_span * 0.5).clamp(0.0, (cw - min_span).max(0.0));
                vr = (vl + min_span).min(cw);
            }
            (vl, vr)
        };
        let (t, b) = if sh <= ch {
            (qt, qb)
        } else {
            let mut vt = qt.clamp(0.0, ch);
            let mut vb = qb.clamp(0.0, ch);
            let min_span = (180.0 * s).min(ch);
            if vb - vt < min_span {
                let mid = (vt + vb) * 0.5;
                vt = (mid - min_span * 0.5).clamp(0.0, (ch - min_span).max(0.0));
                vb = (vt + min_span).min(ch);
            }
            (vt, vb)
        };
        [l, t, r, b]
    }

    /// Actual visible bounds of the CURRENT photo in client coordinates (never inflated by `locked_viewport`!).
    fn actual_image_vis_client_rect(&self) -> [f32; 4] {
        let cw = self.client_w.max(1) as f32;
        let ch = self.client_h.max(1) as f32;
        if self.is_fullscreen {
            if self.prefs.is_some() || self.wallpaper_crop.is_some() || self.current_image.is_none() {
                return [0.0, 0.0, cw, ch];
            }
            let (iw, ih) = self.effective_image_dims();
            return compute_fullscreen_image_vis_rect(
                iw,
                ih,
                self.zoom,
                self.pan_x,
                self.pan_y,
                cw,
                ch,
            );
        }
        if self.is_stage_mode() {
            let [ql, qt, qr, qb] = self.virtual_image_client_bounds();
            return self.clamp_rect_to_stage_view(ql, qt, qr, qb);
        }
        if self.prefs.is_some() || self.wallpaper_crop.is_some() {
            return [0.0, 0.0, cw, ch];
        }
        if self.zoom_envelope_active {
            let (iw, ih) = self.effective_image_dims();
            let sw = (iw as f64 * self.zoom) as f32;
            let sh = (ih as f64 * self.zoom) as f32;
            let (qcx, qcy) = self.live_envelope_quad_center();
            let l = (qcx - sw * 0.5).clamp(0.0, cw);
            let t = (qcy - sh * 0.5).clamp(0.0, ch);
            let r = (qcx + sw * 0.5).clamp((l + 1.0).min(cw), cw);
            let b = (qcy + sh * 0.5).clamp((t + 1.0).min(ch), ch);
            return [l, t, r, b];
        }
        let mut wr = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut wr).is_err() {
                return [0.0, 0.0, cw, ch];
            }
        }
        let mon = get_window_monitor_work_rect(self.hwnd);
        let mon_w = (mon.right - mon.left).max(1);
        let mon_h = (mon.bottom - mon.top).max(1);
        let s = self.dpi_scale();
        let (l, r) = if self.client_w <= mon_w {
            (0.0, cw)
        } else {
            let mut vl = (mon.left - wr.left).clamp(0, self.client_w);
            let mut vr = (mon.right - wr.left).clamp(0, self.client_w);
            let min_span = ((260.0 * s).round() as i32).min(self.client_w);
            if vr - vl < min_span {
                let mid = (vl + vr) / 2;
                vl = (mid - min_span / 2).clamp(0, (self.client_w - min_span).max(0));
                vr = (vl + min_span).min(self.client_w);
            }
            (vl as f32, vr as f32)
        };
        let (t, b) = if self.client_h <= mon_h {
            (0.0, ch)
        } else {
            let mut vt = (mon.top - wr.top).clamp(0, self.client_h);
            let mut vb = (mon.bottom - wr.top).clamp(0, self.client_h);
            let min_span = ((180.0 * s).round() as i32).min(self.client_h);
            if vb - vt < min_span {
                let mid = (vt + vb) / 2;
                vt = (mid - min_span / 2).clamp(0, (self.client_h - min_span).max(0));
                vb = (vt + min_span).min(self.client_h);
            }
            (vt as f32, vb as f32)
        };
        [l, t, r, b]
    }

    /// Screen-space rectangle of the CURRENT actual visible photo (used to latch fresh menu anchors).
    fn actual_image_vis_screen_bounds(&self) -> [f64; 4] {
        let [vl, vt, vr, vb] = self.actual_image_vis_client_rect();
        if self.is_stage_mode() {
            let ox = self.stage_rect.left as f64;
            let oy = self.stage_rect.top as f64;
            [ox + vl as f64, oy + vt as f64, ox + vr as f64, oy + vb as f64]
        } else {
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(self.hwnd, &mut wr);
            }
            [
                wr.left as f64 + vl as f64,
                wr.top as f64 + vt as f64,
                wr.left as f64 + vr as f64,
                wr.top as f64 + vb as f64,
            ]
        }
    }

    /// Menu/HUD layout rectangle in client coordinates:
    /// - While menus or playlist are open/fading out, uses the latched `menu_anchor_rect` so controls stay
    ///   rock-steady during continuous photo switching.
    /// - Once menus dismiss and re-trigger, latches fresh to `actual_image_vis_client_rect()` so small/narrow
    ///   photos immediately re-adapt to the right responsive tier (even hiding excess menus!).
    fn visible_client_rect(&self) -> [f32; 4] {
        if self.prefs.is_some() || self.wallpaper_crop.is_some() || self.current_image.is_none() {
            return self.actual_image_vis_client_rect();
        }
        if let Some([al, at, ar, ab]) = self.menu_anchor_rect {
            if self.is_stage_mode() {
                let ox = self.stage_rect.left as f64;
                let oy = self.stage_rect.top as f64;
                return self.clamp_rect_to_stage_view(
                    (al - ox) as f32,
                    (at - oy) as f32,
                    (ar - ox) as f32,
                    (ab - oy) as f32,
                );
            } else if self.is_fullscreen {
                let mut wr = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut wr);
                }
                return self.clamp_rect_to_stage_view(
                    (al - wr.left as f64) as f32,
                    (at - wr.top as f64) as f32,
                    (ar - wr.left as f64) as f32,
                    (ab - wr.top as f64) as f32,
                );
            }
        }
        self.actual_image_vis_client_rect()
    }

    fn make_osc_view(&self) -> OscViewData<'_> {
        let (backdrop_is_light, card_is_dark) = self.renderer.resolve_theme_polarity(
            self.config.general.ui_theme,
            self.config.general.theme_tone,
            &self.config.general.wallpaper_path,
            &self.config.general.dynamic_wallpaper,
            self.config.general.card_bg_preset,
        );
        let eff_hex = if self.config.general.accent_hex.trim().is_empty() {
            if self.config.general.ui_theme == UiTheme::LiquidGlass {
                "#0A84FF"
            } else {
                "#EB457D"
            }
        } else {
            self.config.general.accent_hex.as_str()
        };
        let is_dark_ui = if self.config.general.ui_theme == UiTheme::LiquidGlass {
            !backdrop_is_light
        } else {
            card_is_dark
        };
        let (accent_rgb, accent_fg_dark) = resolve_accent_rgb_f32(eff_hex, is_dark_ui);
        let (img_w, img_h) = if self.current_image.is_some() {
            self.effective_image_dims()
        } else {
            (0, 0)
        };
        let (is_animated, frame_count, format_badge) = match &self.current_image {
            Some(img) => (img.is_animated(), img.frames.len(), img.format_name.as_str()),
            None => (false, 0, ""),
        };
        let lang = self.ui_lang();
        let (library_id, item_index, item_count, filename) = match &self.library {
            Some(lib) => (
                lib.library_id(),
                lib.current_index(),
                lib.len(),
                self.playlist_names
                    .get(lib.current_index())
                    .map(|s| s.as_str())
                    .unwrap_or("Zero"),
            ),
            None => (0, 0, 0, strings(lang).app_title_blank),
        };
        OscViewData {
            vis_rect: self.visible_client_rect(),
            dpi_scale: self.dpi_scale(),
            lang,
            ui_theme: self.config.general.ui_theme,
            glass_optics: self.config.general.glass_optics(),
            backdrop_is_light,
            card_is_dark,
            accent_rgb,
            accent_fg_dark,
            has_image: self.current_image.is_some(),
            can_delete: self.can_delete_current_media(),
            top_alpha: self.top_osc_spring.val.clamp(0.0, 1.0),
            top_slide: self.top_osc_spring.val,
            bot_alpha: self.bot_osc_spring.val.clamp(0.0, 1.0),
            bot_slide: self.bot_osc_spring.val,
            welcome_enter: self.welcome_enter.val,
            playlist_visible: self.playlist_visible,
            playlist_anim: self.playlist_spring.val,
            osd_anim: self.osd_spring.val,
            is_fullscreen: self.is_fullscreen,
            always_on_top: self.always_on_top,
            show_osd: self.show_osd,
            is_animated,
            anim_playing: self.anim_playing,
            filename,
            format_badge,
            img_w,
            img_h,
            zoom: self.zoom,
            library_id,
            item_index,
            item_count,
            frame_index: self.current_frame_idx,
            frame_count,
            hover_hit: self.hover_hit,
            pressed_hit: self.pressed_hit,
            hit_springs: &self.hit_spring_snapshot,
            hover_x: self.hover_x,
            playlist_names: &self.playlist_names,
            thumb_aspects: &self.thumb_aspects,
            playlist_scroll_pos: self.playlist_scroll_spring.val,
            dock_scroll_pos: self.dock_scroll_pos,
            dock_wrap_shake_px: compute_dock_wrap_shake_px(
                self.dock_wrap_shake_t,
                self.dock_wrap_shake_dir,
                self.dpi_scale(),
            ),
            dock_tip_item: self.dock_tip_shown_idx,
            dock_tip_alpha: self.dock_tip_alpha,
            loop_folder: self.config.general.loop_folder,
        }
    }

    fn reset_dock_tip(&mut self, immediate: bool) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_DOCK_TIP_ID);
        }
        self.dock_tip_hover_idx = None;
        self.dock_tip_target = 0.0;
        if immediate {
            self.dock_tip_alpha = 0.0;
            self.dock_tip_shown_idx = None;
        }
    }

    fn sync_dock_tip_hover(&mut self, new_hit: OscHit) {
        let eligible = self.current_image.is_some()
            && self.bot_osc_visible
            && self.dock_drag.is_none()
            && !self.scrubbing
            && self.prefs.is_none()
            && self.wallpaper_crop.is_none();
        let cand = if eligible {
            match new_hit {
                OscHit::ThumbDockItem(idx) => Some(idx),
                _ => None,
            }
        } else {
            None
        };
        if cand != self.dock_tip_hover_idx {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DOCK_TIP_ID);
            }
            self.dock_tip_hover_idx = cand;
            // Smoothly fade out any previously shown thumbnail tooltip before waiting 1.0s for the new card
            self.dock_tip_target = 0.0;
            if cand.is_some() {
                unsafe {
                    let _ = SetTimer(self.hwnd, TIMER_DOCK_TIP_ID, DOCK_TIP_DELAY_MS, None);
                }
            }
        }
    }

    fn set_top_osc_visible(&mut self, vis: bool) {
        self.top_osc_visible = vis;
        self.top_osc_spring.target = if vis { 1.0 } else { 0.0 };
    }

    fn set_bot_osc_visible(&mut self, vis: bool) {
        self.bot_osc_visible = vis;
        self.bot_osc_spring.target = if vis { 1.0 } else { 0.0 };
    }

    fn update_osc_hover_zones(&mut self, cx: f32, cy: f32) -> bool {
        let prev_top = self.top_osc_visible;
        let prev_bot = self.bot_osc_visible;
        let was_any_menu_wanted = prev_top || prev_bot || self.playlist_visible;
        if self.current_image.is_none() {
            self.set_top_osc_visible(true);
            self.set_bot_osc_visible(false);
        } else if self.scrubbing || self.dock_drag.is_some() {
            self.set_top_osc_visible(false);
            self.set_bot_osc_visible(true);
        } else {
            // When menus are hidden, probe strictly against the CURRENT actual image bounds so re-triggering
            // re-adapts size/tier cleanly; when already open, probe against the active latched menu anchor!
            let [vl, vt, vr, vb] = if was_any_menu_wanted {
                self.visible_client_rect()
            } else {
                self.actual_image_vis_client_rect()
            };
            let vh = (vb - vt).max(1.0);
            let s = self.dpi_scale();
            let in_x = cx >= vl - 12.0 * s && cx <= vr + 12.0 * s;
            let has_dock = self.library.as_ref().map(|l| l.len() > 1).unwrap_or(false);
            let top_zone = (48.0 * s).min(vh * 0.24);
            // Generous bottom entry zone reaching up to the 2nd-tallest thumbnail height (~118dp)
            let bot_entry = if has_dock {
                (118.0 * s).min(vh * 0.44)
            } else {
                (78.0 * s).min(vh * 0.34)
            };
            let bot_stay = if has_dock {
                (160.0 * s).min(vh * 0.52)
            } else {
                (78.0 * s).min(vh * 0.34)
            };
            let bot_zone = if self.bot_osc_visible { bot_stay } else { bot_entry };
            let (want_top, want_bot) = match self.config.general.auto_hide_osc {
                AutoHideMode::EdgeOnly => {
                    let in_top = in_x
                        && cy >= vt
                        && cy <= vt + top_zone
                        && (top_zone + bot_entry <= vh || cy < vt + vh * 0.5);
                    let in_bot = in_x && !in_top && cy <= vb && cy >= vb - bot_zone;
                    (in_top, in_bot)
                }
                AutoHideMode::MoveShow => (in_x, in_x),
                AutoHideMode::AlwaysHidden => (false, false),
            };
            if !was_any_menu_wanted && (want_top || want_bot) {
                self.menu_anchor_rect = Some(self.actual_image_vis_screen_bounds());
            }
            self.set_top_osc_visible(want_top);
            self.set_bot_osc_visible(want_bot);
            if !want_bot {
                self.reset_dock_tip(false);
            }
        }
        prev_top != self.top_osc_visible || prev_bot != self.bot_osc_visible
    }

    fn redraw(&mut self) {
        if self.in_main_loop && !self.in_sizemove {
            self.needs_redraw = true;
        } else {
            self.redraw_with_sync_waitable(1, false);
        }
    }

    fn redraw_with_sync(&mut self, sync_interval: u32) {
        self.redraw_with_sync_waitable(sync_interval, false);
    }

    fn redraw_with_sync_waitable(&mut self, sync_interval: u32, wait_consumed: bool) {
        self.sync_stage_hit_region();
        self.hit_spring_snapshot.clear();
        for &(h, ref sp) in &self.hit_springs {
            self.hit_spring_snapshot.push((h, sp.hover.val, sp.press.val));
        }
        let (backdrop_is_light, card_is_dark, accent_rgb, accent_fg_dark) =
            self.resolved_theme_visuals();
        let bg = self.config.canvas_bg_rgba_mode();
        let hud = if self.prefs.is_none()
            && self.wallpaper_crop.is_none()
            && (self.show_osd || self.osd_spring.val > 0.005)
        {
            self.build_hud_data()
        } else {
            None
        };
        let phase = self.ambient_phase;
        let render_zoom = self.zoom;
        let pan_x = self.pan_x;
        let pan_y = self.pan_y;
        let vis_rect = self.visible_client_rect();
        let stage_mode = self.is_stage_mode();
        let is_zoom_animating = self.win_zoom_anim
            || (self.target_zoom - self.zoom).abs() > 1e-4
            || (self.target_win_zoom_center.0 - self.win_zoom_center.0).abs() > 0.05
            || (self.target_win_zoom_center.1 - self.win_zoom_center.1).abs() > 0.05;
        let quad_center_override = if stage_mode {
            Some((
                self.win_zoom_center.0 - self.stage_rect.left as f64,
                self.win_zoom_center.1 - self.stage_rect.top as f64,
            ))
        } else if self.zoom_envelope_active {
            let (qcx, qcy) = self.live_envelope_quad_center();
            Some((qcx as f64, qcy as f64))
        } else {
            None
        };
        if self.wallpaper_crop.is_some() {
            let ir = self.current_live_image_client_rect();
            let cw = self.client_w as f32;
            let ch = self.client_h as f32;
            let dpi = self.dpi_scale();
            if let Some(ref mut wp) = self.wallpaper_crop {
                wp.update_bounds(ir, cw, ch, dpi, stage_mode);
            }
            self.sync_stage_hit_region();
        }
        let zoom_toast = self.zoom_toast_state();
        let (img_w, img_h) = if self.current_image.is_some() {
            self.effective_image_dims()
        } else {
            (0, 0)
        };
        let (is_animated, frame_count, format_badge) = match &self.current_image {
            Some(img) => (img.is_animated(), img.frames.len(), img.format_name.as_str()),
            None => (false, 0, ""),
        };
        let lang = self.ui_lang();
        let (library_id, item_index, item_count, filename) = match &self.library {
            Some(lib) => (
                lib.library_id(),
                lib.current_index(),
                lib.len(),
                self.playlist_names
                    .get(lib.current_index())
                    .map(|s| s.as_str())
                    .unwrap_or("Zero"),
            ),
            None => (0, 0, 0, strings(lang).app_title_blank),
        };
        if self.bot_osc_spring.val > 0.004 && item_count > 1 {
            if let Some(ref lib) = self.library {
                let ready_seq = lib.thumb_ready_seq();
                if self.thumb_aspects.len() != item_count {
                    self.thumb_aspects.resize(item_count, 1.33);
                    self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
                }
                if self.synced_thumb_state.0 != library_id || self.synced_thumb_state.1 != ready_seq {
                    lib.sync_all_ready_thumb_aspects(&mut self.thumb_aspects);
                }
                let probe_osc = OscViewData {
                    vis_rect,
                    dpi_scale: self.dpi_scale(),
                    lang,
                    ui_theme: self.config.general.ui_theme,
                    glass_optics: self.config.general.glass_optics(),
                    backdrop_is_light,
                    card_is_dark,
                    accent_rgb,
                    accent_fg_dark,
                    has_image: self.current_image.is_some(),
                    can_delete: self.can_delete_current_media(),
                    top_alpha: self.top_osc_spring.val.clamp(0.0, 1.0),
                    top_slide: self.top_osc_spring.val,
                    bot_alpha: self.bot_osc_spring.val.clamp(0.0, 1.0),
                    bot_slide: self.bot_osc_spring.val,
                    welcome_enter: self.welcome_enter.val,
                    playlist_visible: self.playlist_visible,
                    playlist_anim: self.playlist_spring.val,
                    osd_anim: self.osd_spring.val,
                    is_fullscreen: self.is_fullscreen,
                    always_on_top: self.always_on_top,
                    show_osd: self.show_osd,
                    is_animated,
                    anim_playing: self.anim_playing,
                    filename,
                    format_badge,
                    img_w,
                    img_h,
                    zoom: self.zoom,
                    library_id,
                    item_index,
                    item_count,
                    frame_index: self.current_frame_idx,
                    frame_count,
                    hover_hit: self.hover_hit,
                    pressed_hit: self.pressed_hit,
                    hit_springs: &self.hit_spring_snapshot,
                    hover_x: self.hover_x,
                    playlist_names: &self.playlist_names,
                    thumb_aspects: &self.thumb_aspects,
                    playlist_scroll_pos: self.playlist_scroll_spring.val,
                    dock_scroll_pos: self.dock_scroll_pos,
                    dock_wrap_shake_px: 0.0,
                    dock_tip_item: None,
                    dock_tip_alpha: 0.0,
                    loop_folder: self.config.general.loop_folder,
                };
                if let Some((k_lo, k_hi, indices)) = dock_visible_indices(&probe_osc) {
                    let state = (library_id, ready_seq, k_lo, k_hi);
                    if self.synced_thumb_state != state {
                        self.renderer.sync_visible_thumb_bitmaps(
                            lib,
                            &indices,
                            item_index,
                            &mut self.thumb_aspects,
                        );
                        self.synced_thumb_state = state;
                    }
                }
            }
        }
        let osc = OscViewData {
            vis_rect,
            dpi_scale: self.dpi_scale(),
            lang,
            ui_theme: self.config.general.ui_theme,
            glass_optics: self.config.general.glass_optics(),
            backdrop_is_light,
            card_is_dark,
            accent_rgb,
            accent_fg_dark,
            has_image: self.current_image.is_some(),
            can_delete: self.can_delete_current_media(),
            top_alpha: self.top_osc_spring.val.clamp(0.0, 1.0),
            top_slide: self.top_osc_spring.val,
            bot_alpha: self.bot_osc_spring.val.clamp(0.0, 1.0),
            bot_slide: self.bot_osc_spring.val,
            welcome_enter: self.welcome_enter.val,
            playlist_visible: self.playlist_visible,
            playlist_anim: self.playlist_spring.val,
            osd_anim: self.osd_spring.val,
            is_fullscreen: self.is_fullscreen,
            always_on_top: self.always_on_top,
            show_osd: self.show_osd,
            is_animated,
            anim_playing: self.anim_playing,
            filename,
            format_badge,
            img_w,
            img_h,
            zoom: self.zoom,
            library_id,
            item_index,
            item_count,
            frame_index: self.current_frame_idx,
            frame_count,
            hover_hit: self.hover_hit,
            pressed_hit: self.pressed_hit,
            hit_springs: &self.hit_spring_snapshot,
            hover_x: self.hover_x,
            playlist_names: &self.playlist_names,
            thumb_aspects: &self.thumb_aspects,
            playlist_scroll_pos: self.playlist_scroll_spring.val,
            dock_scroll_pos: self.dock_scroll_pos,
            dock_wrap_shake_px: compute_dock_wrap_shake_px(
                self.dock_wrap_shake_t,
                self.dock_wrap_shake_dir,
                self.dpi_scale(),
            ),
            dock_tip_item: self.dock_tip_shown_idx,
            dock_tip_alpha: self.dock_tip_alpha,
            loop_folder: self.config.general.loop_folder,
        };
        let corner_radius = if self.current_image.is_some() || self.is_fullscreen {
            0.0
        } else {
            (10.0 * self.dpi_scale()).round()
        };
        let win_opacity = (self.config.general.window_opacity.clamp(30, 100) as f32) / 100.0;
        let status_toast_owned = self.status_toast_state().map(|(s, a)| (s.to_string(), a));
        let status_toast = status_toast_owned.as_ref().map(|(s, a)| (s.as_str(), *a));
        let style = FrameStyle {
            wallpaper_path: &self.config.general.wallpaper_path,
            dyn_wallpaper_id: &self.config.general.dynamic_wallpaper,
            card_bg_preset: self.config.general.card_bg_preset,
            backdrop_is_light,
            card_is_dark,
            accent_rgb,
            accent_fg_dark,
            quad_center_override,
            is_stage_mode: stage_mode,
            is_zoom_animating,
            zoom_toast,
            status_toast,
            corner_radius_px: corner_radius,
            window_opacity: win_opacity,
            sync_interval,
            wait_consumed,
        };
        let _ = self.renderer.render_with_sync(
            render_zoom,
            pan_x,
            pan_y,
            bg,
            hud.as_ref(),
            Some(&osc),
            phase,
            &style,
            self.prefs.as_mut(),
            self.wallpaper_crop.as_mut(),
        );
    }

    /// Exact live rendered image rectangle in client coordinates for the in-place wallpaper cropper.
    fn current_live_image_client_rect(&self) -> [f32; 4] {
        let cw = self.client_w.max(1) as f32;
        let ch = self.client_h.max(1) as f32;
        if self.is_stage_mode() {
            let [l, t, r, b] = self.virtual_image_client_bounds();
            let cl = l.clamp(0.0, cw);
            let ct = t.clamp(0.0, ch);
            let cr = r.clamp((cl + 1.0).min(cw), cw);
            let cb = b.clamp((ct + 1.0).min(ch), ch);
            [cl, ct, cr, cb]
        } else if self.current_image.is_some() {
            let (iw, ih) = self.effective_image_dims();
            compute_fullscreen_image_vis_rect(iw, ih, self.zoom, self.pan_x, self.pan_y, cw, ch)
        } else {
            [0.0, 0.0, cw, ch]
        }
    }

    /// Schedule a post-settle one-shot check ONLY if Windows actually stripped `WS_EX_TOPMOST`.
    /// Never calls `SetWindowPos(HWND_TOPMOST)` synchronously inside `WM_SIZE` / `WM_ACTIVATE` /
    /// `WM_WINDOWPOSCHANGED` / `WM_SYSCOMMAND`, which would race Explorer's Show Desktop batch
    /// and cause `win32kfull` to promote other apps (like Chrome) into the topmost band.
    unsafe fn schedule_topmost_heal_if_lost(&self) {
        if !self.always_on_top
            || TOPMOST_SUSPENDED.load(Ordering::SeqCst)
            || IsIconic(self.hwnd).as_bool()
        {
            return;
        }
        let has_tm =
            (GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize) != 0;
        if !has_tm {
            let _ = SetTimer(self.hwnd, TIMER_TOPMOST_HEAL_ID, 250, None);
        }
    }

    fn reset_osc_hide_timer(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_OSC_HIDE_ID);
            if self.current_image.is_some()
                && (self.top_osc_visible || self.bot_osc_visible)
                && self.config.general.auto_hide_osc == AutoHideMode::MoveShow
            {
                let _ = SetTimer(self.hwnd, TIMER_OSC_HIDE_ID, OSC_HIDE_DELAY_MS, None);
            }
        }
    }

    fn stop_anim_timer(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_ANIM_ID);
        }
    }

    fn schedule_anim_timer(&self) {
        let Some(ref img) = self.current_image else {
            return;
        };
        if !img.is_animated() || !self.anim_playing {
            return;
        }
        let delay = img
            .frames
            .get(self.current_frame_idx)
            .map(|f| f.delay_ms.max(16))
            .unwrap_or(100);
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_ANIM_ID, delay, None);
        }
    }

    fn step_anim_frame(&mut self, delta: isize) {
        let Some(ref img) = self.current_image else {
            return;
        };
        if !img.is_animated() {
            return;
        }
        let n = img.frames.len() as isize;
        self.current_frame_idx = ((self.current_frame_idx as isize + delta).rem_euclid(n)) as usize;
        self.upload_current_frame();
        self.redraw();
    }

    fn begin_scrub(&mut self, t: f32) {
        self.scrubbing = true;
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
        }
        let (sl, sr, vis) = {
            let osc = self.make_osc_view();
            let (sl, sr) = scrub_track_bounds(&osc);
            (sl, sr, osc.vis_rect)
        };
        let track_screen_l = wr.left as f32 + sl;
        let track_screen_r = (wr.left as f32 + sr).max(track_screen_l + 1.0);
        let work = get_window_monitor_work_rect(self.hwnd);
        let work_w = (work.right - work.left).max(320);
        let min_w = ((342.0 * self.dpi_scale()).ceil() as i32).min(work_w).max(1);
        let locked_w = ((vis[2] - vis[0]).round() as i32)
            .max(min_w)
            .min(MAX_WINDOW_ZOOM_DIM);
        let locked_x = wr.left + vis[0].round() as i32;
        let locked_bottom = wr.top + vis[3].round() as i32;
        self.scrub_anchor = Some(ScrubAnchor {
            locked_x,
            locked_w,
            locked_bottom,
            track_screen_l,
            track_screen_r,
        });
        let t_clamped = t.clamp(0.0, 1.0);
        self.hover_hit = OscHit::ScrubBar(t_clamped);
        self.sync_hit_spring_targets();
        self.scrub_to(t_clamped);
    }

    fn finish_scrub(&mut self) {
        self.scrubbing = false;
        let Some(anc) = self.scrub_anchor.take() else {
            return;
        };
        self.renderer.release_unused_glass_targets();
        if self.current_image.is_none() || self.is_fullscreen {
            return;
        }
        if self.is_stage_mode() {
            self.redraw();
            return;
        }
        let (iw, ih) = self.effective_image_dims();
        let tight_w = ((iw.max(1) as f64 * self.zoom).round() as i32).clamp(1, MAX_WINDOW_ZOOM_DIM);
        let tight_h = ((ih.max(1) as f64 * self.zoom).round() as i32).clamp(1, MAX_WINDOW_ZOOM_DIM);
        if (tight_w - self.client_w).abs() > 2 || (tight_h - self.client_h).abs() > 2 {
            let work = get_window_monitor_work_rect(self.hwnd);
            let fx = anc.locked_x + (anc.locked_w - tight_w) / 2;
            let fy = anc.locked_bottom.max(work.top + tight_h) - tight_h;
            self.transition_dcomp_envelope(fx, fy, tight_w, tight_h, false);
        }
    }

    fn scrub_to(&mut self, t: f32) {
        let t = t.clamp(0.0, 1.0);
        if let Some(ref img) = self.current_image {
            if img.is_animated() && img.frames.len() > 1 {
                let target = (t * (img.frames.len() - 1) as f32).round() as usize;
                if target != self.current_frame_idx {
                    self.current_frame_idx = target;
                    self.upload_current_frame();
                    self.redraw();
                }
                return;
            }
        }
        if let Some(ref mut lib) = self.library {
            if lib.len() > 1 {
                let target = (t * (lib.len() - 1) as f32).round() as usize;
                if target != lib.current_index() {
                    if let Ok(img) = lib.jump_to(target) {
                        self.apply_loaded_image(img);
                    }
                }
            }
        }
    }

    fn step_dock_wheel_photo(&mut self, raw_delta: i16, invert: bool) {
        let Some((cur_idx, len)) = self.library.as_ref().map(|l| (l.current_index(), l.len())) else {
            return;
        };
        if len <= 1 || raw_delta == 0 {
            return;
        }
        let now = Instant::now();
        let elapsed_ms = self
            .dock_last_wheel_at
            .map(|t| now.duration_since(t).as_secs_f32() * 1000.0)
            .unwrap_or(9999.0);
        let signed = if invert {
            raw_delta as i32
        } else {
            -(raw_delta as i32)
        };
        let dir: i8 = if signed > 0 { 1 } else { -1 };
        let dir_f = dir as f32;
        let loop_f = self.config.general.loop_folder;

        // Instant iOS-style finger brake when flicking opposite direction during fast flywheel flight:
        // stops dead on the currently centered thumbnail instead of overshooting backwards!
        let reversing_fast = self.dock_scroll_vel * dir_f < -3.0;
        let reversing_coast = self.dock_scroll_vel * dir_f < -0.5;
        if reversing_coast || elapsed_ms > DOCK_STREAK_WINDOW_MS || dir != self.dock_wheel_last_dir {
            self.dock_wheel_streak = 0;
            self.dock_wheel_accum = 0;
            if reversing_fast {
                let stop_k = if loop_f {
                    (self.dock_scroll_pos - 0.5).round() as isize
                } else {
                    (self.dock_scroll_pos - 0.5)
                        .round()
                        .clamp(0.0, (len - 1) as f32) as isize
                };
                let stop_idx = stop_k.rem_euclid(len as isize) as usize;
                self.dock_scroll_vel = 0.0;
                self.dock_scroll_target = Some(stop_k as f32 + 0.5);
                self.dock_last_wheel_at = Some(now);
                self.dock_wheel_last_dir = dir;
                self.reset_osc_hide_timer();
                self.reset_dock_tip(false);
                if let Some(img) = self
                    .library
                    .as_mut()
                    .and_then(|lib| lib.switch_to_progressive(stop_idx, dir, false))
                {
                    self.apply_loaded_image(img);
                } else {
                    self.update_window_title();
                    self.needs_redraw = true;
                }
                return;
            }
            if reversing_coast {
                self.dock_scroll_vel = 0.0;
                self.dock_scroll_target = None;
            }
        }
        self.dock_last_wheel_at = Some(now);
        self.reset_osc_hide_timer();
        self.reset_dock_tip(false);

        // Non-cyclic boundary check: never launch momentum into the end wall
        if !loop_f {
            let at_start = self.dock_scroll_pos <= 0.505 && dir < 0;
            let at_end = self.dock_scroll_pos >= (len - 1) as f32 + 0.495 && dir > 0;
            if at_start || at_end {
                self.dock_scroll_vel = 0.0;
                self.dock_scroll_target = None;
                self.dock_wheel_streak = 0;
                return;
            }
        }

        let already_coasting =
            self.dock_scroll_target.is_none() && self.dock_scroll_vel * dir_f > 1.0;

        // Smooth sub-notch feeding for precision touchpads / free-spin wheels during active inertial coasting
        if already_coasting && signed.abs() < 120 {
            let frac = signed as f32 / 120.0;
            let folder_scale = ((len as f32).sqrt() / 7.2).clamp(0.70, 1.45);
            let max_vel = dock_max_safe_vel(len);
            self.dock_scroll_vel =
                (self.dock_scroll_vel + frac * 5.2 * folder_scale).clamp(-max_vel, max_vel);
            self.dock_wheel_last_dir = dir;
            self.needs_redraw = true;
            return;
        }

        self.dock_wheel_accum = self.dock_wheel_accum.saturating_add(signed);
        let raw_notches = self.dock_wheel_accum / 120;
        if raw_notches == 0 {
            return;
        }
        self.dock_wheel_accum -= raw_notches * 120;
        self.dock_wheel_streak = self
            .dock_wheel_streak
            .saturating_add(raw_notches.unsigned_abs());
        self.dock_wheel_last_dir = dir;

        // Rapid continuous flick (streak >= 2 or already coasting) -> linear-feel inertial coasting ("余量")!
        if len >= 4 && (self.dock_wheel_streak >= 2 || already_coasting) {
            let next_vel = compute_dock_wheel_momentum(
                self.dock_scroll_vel,
                raw_notches as isize,
                elapsed_ms,
                self.dock_wheel_streak,
                len,
            );
            self.dock_scroll_vel = next_vel;
            self.dock_scroll_target = None;
            self.needs_redraw = true;
            return;
        }

        // Deliberate single wheel notch -> 100% exact +/-1 step with smooth linear-launch critically-damped glide!
        let step: isize = raw_notches as isize;
        let target_idx = if loop_f {
            (cur_idx as isize + step).rem_euclid(len as isize) as usize
        } else {
            (cur_idx as isize + step).clamp(0, (len - 1) as isize) as usize
        };
        if target_idx == cur_idx {
            return;
        }
        let ref_u = self.dock_scroll_target.unwrap_or(self.dock_scroll_pos);
        let new_u = step_cyclic_scroll_target(ref_u, target_idx, step, len, loop_f);
        let wrap_dir = detect_wrap_seam_cross(ref_u, new_u, len, loop_f);
        if wrap_dir != 0.0 {
            self.dock_wrap_shake_t = 0.0;
            self.dock_wrap_shake_dir = wrap_dir;
        }
        // Preserve same-direction velocity or give a smooth linear launch kick (zero harsh jump, zero overshoot)
        if self.dock_scroll_vel * dir_f < 3.0 {
            self.dock_scroll_vel = 3.0 * dir_f;
        }
        self.dock_scroll_target = Some(new_u);

        let fast_img = self
            .library
            .as_mut()
            .and_then(|lib| lib.switch_to_progressive(target_idx, dir, false));
        if let Some(img) = fast_img {
            if !self.is_fullscreen {
                let bottom_y = if self.is_stage_mode() {
                    self.stage_rect.top + self.visible_client_rect()[3].round() as i32
                } else {
                    let mut wr = RECT::default();
                    unsafe {
                        let _ = GetWindowRect(self.hwnd, &mut wr);
                    }
                    wr.bottom
                };
                self.dock_switch_anchor_bottom = Some(bottom_y);
            }
            self.apply_loaded_image(img);
        } else {
            self.update_window_title();
            self.needs_redraw = true;
        }
    }

    fn consume_ready_async_switch(&mut self) -> bool {
        let is_fast_scrub = self.dock_scroll_target.is_none() && self.dock_scroll_vel.abs() > 5.5;
        let ready = self
            .library
            .as_mut()
            .and_then(|lib| lib.take_ready_async_image(is_fast_scrub));
        let Some((idx, img, is_full_res)) = ready else {
            return false;
        };
        let cur_lib_id = self.library.as_ref().map(|l| l.library_id()).unwrap_or(0);
        let same_slot =
            self.current_image_idx == Some((cur_lib_id, idx)) && self.current_image.is_some();
        if same_slot {
            if is_full_res {
                self.upgrade_current_image_in_place(img);
            }
            return true;
        }
        if !self.is_fullscreen {
            let bottom_y = if self.is_stage_mode() {
                self.stage_rect.top + self.visible_client_rect()[3].round() as i32
            } else {
                let mut wr = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut wr);
                }
                wr.bottom
            };
            self.dock_switch_anchor_bottom = Some(bottom_y);
        }
        let needs_upgrade = img.is_preview && !is_fast_scrub;
        self.apply_loaded_image(img);
        if needs_upgrade {
            self.ensure_full_res_async();
        }
        true
    }

    fn open_new_file(&mut self, path: &Path) {
        let d_opts = DecodeOptions {
            enable_icc: self.config.general.enable_icc,
            enable_exif_orient: self.config.general.enable_exif_orient,
        };
        if let Ok(mut lib) = ImageLibrary::open_with_options_ex(
            path,
            self.config.general.sort_order,
            self.config.general.prefetch_neighbors,
            d_opts,
            false,
        ) {
            lib.bind_thumb_notify(self.hwnd.0 as usize, WM_APP_ASYNC_READY);
            if let Ok(img) = lib.load_current_progressive() {
                let init_u = lib.current_index() as f32 + 0.5;
                self.playlist_names = lib.all_display_names();
                self.thumb_aspects = vec![1.33; self.playlist_names.len()];
                self.playlist_scroll = 0;
                self.playlist_scroll_spring.snap(0.0);
                self.dock_scroll_pos = init_u;
                self.dock_scroll_vel = 0.0;
                self.dock_scroll_target = None;
                self.dock_wheel_accum = 0;
                self.dock_wheel_streak = 0;
                self.dock_wheel_last_dir = 0;
                self.reset_dock_tip(true);
                self.locked_viewport = None;
                self.menu_anchor_rect = None;
                self.zoom_anim_union_bounds = None;
                self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
                self.library = Some(lib);
                self.apply_loaded_image(img);
                if let Some(ref mut l) = self.library {
                    l.start_background_pools();
                }
            }
        }
    }

    fn close_current_media(&mut self) {
        self.stop_anim_timer();
        self.cancel_zoom_settle_timer();
        self.reset_dock_tip(true);
        self.win_zoom_anim = false;
        self.zoom_envelope_active = false;
        self.zoom_anim_union_bounds = None;
        self.renderer.reset_dcomp_offset_and_commit();
        self.reset_svg_patch_state();
        self.renderer.clear_thumb_bitmaps();
        self.current_image_idx = None;
        self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
        self.dock_wheel_accum = 0;
        self.dock_wheel_streak = 0;
        self.dock_wheel_last_dir = 0;
        self.zoom_toast_until = None;
        self.prefs = None;
        self.wallpaper_crop = None;
        self.pre_prefs_rect = None;
        self.saved_cfg_before_prefs = None;
        self.library = None;
        self.playlist_names.clear();
        self.thumb_aspects.clear();
        self.locked_viewport = None;
        self.menu_anchor_rect = None;
        self.current_image = None;
        if !self.config.general.wallpaper_path.trim().is_empty() {
            self.renderer
                .ensure_wallpaper_loaded(&self.config.general.wallpaper_path);
        }
        self.clear_stage_hit_region();
        self.renderer.current_grid = None;
        self.dock_scroll_vel = 0.0;
        self.dock_scroll_target = None;
        self.dock_drag = None;
        self.set_top_osc_visible(true);
        self.top_osc_spring.snap(1.0);
        self.set_bot_osc_visible(false);
        self.bot_osc_spring.snap(0.0);
        self.playlist_visible = false;
        self.playlist_spring.target = 0.0;
        self.show_osd = false;
        self.osd_spring.target = 0.0;
        self.welcome_enter.val = 0.0;
        self.welcome_enter.vel = 0.0;
        self.welcome_enter.target = 1.0;
        self.refit_window_to_image();
        self.update_window_title();
        self.redraw();
    }

    fn apply_config_live(&mut self, cfg: ZeroConfig, reload_media_if_needed: bool) {
        let old_sort = self.config.general.sort_order;
        let old_loop = self.config.general.loop_folder;
        let old_lang = self.config.general.effective_language();
        let old_startup_top = self.config.general.always_on_top;
        self.config = cfg;
        if old_loop != self.config.general.loop_folder {
            if let Some(ref lib) = self.library {
                self.dock_scroll_pos = lib.current_index() as f32 + 0.5;
                self.dock_scroll_target = None;
                self.dock_scroll_vel = 0.0;
                self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
            }
        }
        let new_lang = self.config.general.effective_language();
        if new_lang != old_lang {
            self.update_window_title();
            let refreshed_props = self.build_structured_props();
            if let Some(ref mut p) = self.prefs {
                p.set_props(refreshed_props);
            }
        }
        // Only overwrite runtime pin state if the user actually changed the startup-topmost setting!
        if self.config.general.always_on_top != old_startup_top {
            self.set_always_on_top_runtime(self.config.general.always_on_top);
        }
        self.sync_window_opacity();
        if !self.config.general.wallpaper_path.trim().is_empty() {
            self.renderer
                .ensure_wallpaper_loaded(&self.config.general.wallpaper_path);
        }
        if self.config.general.auto_hide_osc == AutoHideMode::AlwaysHidden && self.current_image.is_some() {
            self.set_top_osc_visible(false);
            self.set_bot_osc_visible(false);
        }
        if reload_media_if_needed {
            let d_opts = DecodeOptions {
                enable_icc: self.config.general.enable_icc,
                enable_exif_orient: self.config.general.enable_exif_orient,
            };
            let mut need_reload_img = false;
            if let Some(ref mut lib) = self.library {
                lib.set_prefetch(self.config.general.prefetch_neighbors);
                if lib.set_decode_options(d_opts) {
                    need_reload_img = true;
                }
                if lib.len() > 0 && old_sort != self.config.general.sort_order {
                    lib.set_sort_order(self.config.general.sort_order);
                    self.playlist_names = lib.all_display_names();
                    self.thumb_aspects = vec![1.33; self.playlist_names.len()];
                    self.renderer.clear_thumb_bitmaps();
                    self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
                }
            }
            if need_reload_img {
                if let Some(ref mut lib) = self.library {
                    if let Ok(img) = lib.reload_current_uncached() {
                        self.apply_loaded_image(img);
                        return;
                    }
                }
            }
        }
        self.needs_redraw = true;
    }

    fn open_preferences_window(&mut self, tab: PrefsTab) {
        if !self.config.general.wallpaper_path.trim().is_empty() {
            self.renderer
                .ensure_wallpaper_loaded(&self.config.general.wallpaper_path);
        }
        self.settle_zoom_envelope_now();
        self.reset_dock_tip(true);
        self.wallpaper_crop = None;
        let props = self.build_structured_props();
        if let Some(ref mut p) = self.prefs {
            p.set_tab_and_props(tab, props);
            self.needs_redraw = true;
            return;
        }
        self.saved_cfg_before_prefs = Some(self.config.clone());
        let s = self.dpi_scale();
        let min_w = (PREFS_PANEL_W * s).round() as i32;
        let min_h = (PREFS_PANEL_H * s).round() as i32;
        let stage_anchor = if self.is_stage_mode() {
            Some(self.visible_client_rect())
        } else {
            if !self.is_fullscreen && (self.client_w < min_w || self.client_h < min_h) {
                let mut cur = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut cur);
                }
                self.pre_prefs_rect = Some(cur);
                let work = get_window_monitor_work_rect(self.hwnd);
                let work_w = (work.right - work.left).max(320);
                let work_h = (work.bottom - work.top).max(240);
                let ew = self.client_w.max(min_w).min(work_w);
                let eh = self.client_h.max(min_h).min(work_h);
                let cx = (cur.left + cur.right) / 2;
                let cy = (cur.top + cur.bottom) / 2;
                let ex = (cx - ew / 2).clamp(work.left, (work.right - ew).max(work.left));
                let ey = (cy - eh / 2).clamp(work.top, (work.bottom - eh).max(work.top));
                self.client_w = ew;
                self.client_h = eh;
                self.set_window_pos_guarded(None, ex, ey, ew, eh, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = self.renderer.resize(ew as u32, eh as u32);
            }
            None
        };
        let mut prefs = EmbeddedPrefs::new(
            self.hwnd,
            &self.exe_dir,
            &self.config,
            tab,
            props,
            s,
            self.client_w as f32,
            self.client_h as f32,
        );
        if stage_anchor.is_some() {
            prefs.set_anchor_rect(stage_anchor);
        }
        self.prefs = Some(prefs);
        self.needs_redraw = true;
        self.redraw();
    }

    fn close_embedded_prefs(&mut self, accepted_cfg: Option<ZeroConfig>) {
        self.prefs = None;
        let saved_backup = self.saved_cfg_before_prefs.take();
        if let Some(cfg) = accepted_cfg {
            self.apply_config_live(cfg, true);
        } else if let Some(prev) = saved_backup {
            self.apply_config_live(prev, false);
        }
        if let Some(rc) = self.pre_prefs_rect.take() {
            if !self.is_fullscreen {
                let rw = (rc.right - rc.left).max(64);
                let rh = (rc.bottom - rc.top).max(64);
                let mut cur = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut cur);
                }
                let cx = (cur.left + cur.right) / 2;
                let cy = (cur.top + cur.bottom) / 2;
                let work = get_monitor_work_rect_for_pt(cx, cy);
                let nx = (cx - rw / 2).clamp(work.left, (work.right - rw).max(work.left));
                let ny = (cy - rh / 2).clamp(work.top, (work.bottom - rh).max(work.top));
                self.client_w = rw;
                self.client_h = rh;
                self.set_window_pos_guarded(None, nx, ny, rw, rh, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = self.renderer.resize(rw as u32, rh as u32);
            }
        }
        self.needs_redraw = true;
        self.redraw();
    }

    fn handle_prefs_outcome(&mut self, outcome: PrefsOutcome) {
        match outcome {
            PrefsOutcome::Stay => {
                self.needs_redraw = true;
            }
            PrefsOutcome::StartWindowDrag => {
                self.begin_custom_window_drag(None);
            }
            PrefsOutcome::LivePreview(cfg) => {
                self.apply_config_live(cfg, false);
            }
            PrefsOutcome::ApplySaved(cfg) => {
                self.saved_cfg_before_prefs = Some(cfg.clone());
                self.apply_config_live(cfg, true);
            }
            PrefsOutcome::CloseAccepted(cfg) => {
                self.close_embedded_prefs(Some(cfg));
            }
            PrefsOutcome::CloseCancelled => {
                self.close_embedded_prefs(None);
            }
            PrefsOutcome::StartUpdateAndExit => {
                self.closing = true;
                self.save_window_memory_if_needed();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
        }
    }

    fn open_wallpaper_crop(&mut self) {
        if self.current_image.is_none() {
            return;
        }
        self.ensure_full_res_sync();
        self.settle_zoom_envelope_now();
        self.reset_dock_tip(true);
        self.prefs = None;
        self.saved_cfg_before_prefs = None;
        self.playlist_visible = false;
        self.playlist_spring.target = 0.0;
        self.playlist_spring.val = 0.0;
        self.set_top_osc_visible(false);
        self.set_bot_osc_visible(false);

        let (iw, ih) = self.effective_image_dims();
        let sw = iw.max(1) as f64 * self.zoom;
        let sh = ih.max(1) as f64 * self.zoom;

        // Keep the photo completely in-place with zero dialog card.
        // Only if the photo is currently clipped by screen edges (e.g. Fullscreen Cover or zoomed > screen),
        // temporarily fit the whole photo on screen so the user can frame 100% of the image, then restore on exit.
        self.pre_wp_view = None;
        if self.is_fullscreen {
            let cw = self.client_w.max(1) as f64;
            let ch = self.client_h.max(1) as f64;
            if sw > cw + 1.5 || sh > ch + 1.5 || self.pan_x.abs() > 1.0 || self.pan_y.abs() > 1.0 {
                self.pre_wp_view = Some((
                    self.zoom,
                    self.pan_x,
                    self.pan_y,
                    self.win_zoom_center,
                    self.locked_viewport,
                ));
                let fit = (cw / iw.max(1) as f64).min(ch / ih.max(1) as f64);
                self.zoom = fit;
                self.target_zoom = fit;
                self.pan_x = 0.0;
                self.pan_y = 0.0;
                self.target_pan_x = 0.0;
                self.target_pan_y = 0.0;
            }
        } else if self.is_stage_mode() {
            let work = get_window_monitor_work_rect(self.hwnd);
            let work_w = (work.right - work.left).max(320);
            let work_h = (work.bottom - work.top).max(240);
            let [ql, qt, qr, qb] = self.virtual_image_client_bounds();
            let clipped = ql < -1.0
                || qt < -1.0
                || qr > self.client_w as f32 + 1.0
                || qb > self.client_h as f32 + 1.0;
            if clipped {
                self.pre_wp_view = Some((
                    self.zoom,
                    self.pan_x,
                    self.pan_y,
                    self.win_zoom_center,
                    self.locked_viewport,
                ));
                let (_fw, _fh, fit_z) = compute_autofit_window_size(iw, ih, work_w, work_h);
                let cx = work.left as f64 + work_w as f64 * 0.5;
                let cy = work.top as f64 + work_h as f64 * 0.5;
                self.zoom = fit_z;
                self.target_zoom = fit_z;
                self.win_zoom_center = (cx, cy);
                self.target_win_zoom_center = (cx, cy);
                self.locked_viewport = None;
            }
        }

        let img_rect = self.current_live_image_client_rect();
        let wp = EmbeddedWallpaperCrop::new(
            self.hwnd,
            self.ui_lang(),
            iw,
            ih,
            img_rect,
            self.dpi_scale(),
            self.client_w as f32,
            self.client_h as f32,
            self.is_stage_mode(),
        );
        self.wallpaper_crop = Some(wp);
        self.sync_stage_hit_region();
        self.needs_redraw = true;
        self.redraw();
    }

    fn close_wallpaper_crop(&mut self) {
        self.wallpaper_crop = None;
        if let Some((z, px, py, center, lvp)) = self.pre_wp_view.take() {
            self.zoom = z;
            self.target_zoom = z;
            self.pan_x = px;
            self.pan_y = py;
            self.target_pan_x = px;
            self.target_pan_y = py;
            self.win_zoom_center = center;
            self.target_win_zoom_center = center;
            self.locked_viewport = lvp;
        }
        self.sync_stage_hit_region();
        self.needs_redraw = true;
        self.redraw();
    }

    fn wallpaper_backdrop_rgb(&self) -> [u8; 3] {
        match self.config.general.backdrop_style {
            BackdropStyle::PureWhite => [255, 255, 255],
            BackdropStyle::PureBlack => [0, 0, 0],
            BackdropStyle::DarkGray | BackdropStyle::Checkerboard => [28, 28, 32],
            BackdropStyle::Transparent => [16, 16, 20],
        }
    }

    fn apply_wallpaper_now(&mut self, req: &WallpaperApplyRequest) -> Result<(), String> {
        let Some(ref img) = self.current_image else {
            return Err("no image".into());
        };
        let bg = self.wallpaper_backdrop_rgb();
        apply_cropped_wallpaper(
            img,
            self.current_frame_idx,
            self.rotation_quarters,
            self.flip_h,
            self.flip_v,
            bg,
            req,
        )
        .map(|_| ())
    }

    fn handle_wallpaper_outcome(&mut self, outcome: WallpaperOutcome) {
        let loc = strings(self.ui_lang());
        match outcome {
            WallpaperOutcome::Stay => {
                self.needs_redraw = true;
            }
            WallpaperOutcome::ApplyAndClose(req) => match self.apply_wallpaper_now(&req) {
                Ok(()) => {
                    self.close_wallpaper_crop();
                    self.show_status_toast(loc.wp_status_ok.to_string());
                }
                Err(e) => {
                    self.show_status_toast(format!("{}: {e}", loc.wp_status_err));
                    self.needs_redraw = true;
                }
            },
            WallpaperOutcome::CloseCancelled => {
                self.close_wallpaper_crop();
            }
        }
    }

    fn set_always_on_top_runtime(&mut self, pinned: bool) {
        self.always_on_top = pinned;
        if self.is_stage_mode() {
            let target = self.target_stage_rect_for_window();
            if !self.always_on_top && self.current_image.is_some() {
                // If an image was dragged onto the taskbar while pinned, gently nudge it back
                // inside the work area so at least `min_vis` px stays reachable above the taskbar.
                let min_vis = (60.0 * self.dpi_scale() as f64).min(120.0);
                if let Some(mut vp) = self.locked_viewport {
                    let h = (vp[3] - vp[1]).max(1.0);
                    let max_top = target.bottom as f64 - min_vis.min(h);
                    if vp[1] > max_top {
                        let dy = max_top - vp[1];
                        vp[1] += dy;
                        vp[3] += dy;
                        self.locked_viewport = Some(vp);
                    }
                } else {
                    let (_, ih) = self.effective_image_dims();
                    let sh = (ih.max(1) as f64 * self.zoom).max(1.0);
                    let top = self.win_zoom_center.1 - sh * 0.5;
                    let max_top = target.bottom as f64 - min_vis.min(sh);
                    if top > max_top {
                        self.win_zoom_center.1 += max_top - top;
                    }
                }
            }
            self.ensure_stage_on_rect(target);
            self.sync_stage_hit_region();
        }
        unsafe {
            self.apply_topmost_zorder(self.always_on_top);
        }
    }

    fn with_suspended_topmost<T>(&self, f: impl FnOnce() -> T) -> T {
        with_hwnd_topmost_suspended(self.hwnd, f)
    }

    fn perform_action(&mut self, action: Action) {
        match action {
            Action::None => {}
            Action::Exit => {
                self.closing = true;
                self.save_window_memory_if_needed();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            Action::CloseMedia => self.close_current_media(),
            Action::ToggleFullscreen => self.toggle_fullscreen(),
            Action::ZoomIn => {
                let mut sp = POINT::default();
                unsafe { let _ = GetCursorPos(&mut sp); }
                self.zoom_step_at_screen_pt(true, sp.x, sp.y);
            }
            Action::ZoomOut => {
                let mut sp = POINT::default();
                unsafe { let _ = GetCursorPos(&mut sp); }
                self.zoom_step_at_screen_pt(false, sp.x, sp.y);
            }
            Action::ZoomResetFit => {
                self.locked_viewport = None;
                self.menu_anchor_rect = None;
                self.refit_window_to_image();
                self.redraw();
            }
            Action::ZoomActual100 => self.set_zoom_scale_centered(1.0),
            Action::ZoomScale50 => self.set_zoom_scale_centered(0.5),
            Action::ZoomScale150 => self.set_zoom_scale_centered(1.5),
            Action::ZoomScale200 => self.set_zoom_scale_centered(2.0),
            Action::CenterWindow => self.center_window_on_monitor(),
            Action::NextImage => {
                self.dock_scroll_vel = 0.0;
                self.dock_wheel_streak = 0;
                let loop_f = self.config.general.loop_folder;
                if let Some(img) = self
                    .library
                    .as_mut()
                    .and_then(|lib| lib.step_progressive(1, loop_f))
                {
                    self.apply_loaded_image(img);
                } else {
                    self.update_window_title();
                    self.needs_redraw = true;
                }
            }
            Action::PrevImage => {
                self.dock_scroll_vel = 0.0;
                self.dock_wheel_streak = 0;
                let loop_f = self.config.general.loop_folder;
                if let Some(img) = self
                    .library
                    .as_mut()
                    .and_then(|lib| lib.step_progressive(-1, loop_f))
                {
                    self.apply_loaded_image(img);
                } else {
                    self.update_window_title();
                    self.needs_redraw = true;
                }
            }
            Action::FirstImage => {
                self.dock_scroll_vel = 0.0;
                self.dock_wheel_streak = 0;
                if let Some(img) = self
                    .library
                    .as_mut()
                    .and_then(|lib| lib.switch_to_progressive(0, 1, false))
                {
                    self.apply_loaded_image(img);
                } else {
                    self.update_window_title();
                    self.needs_redraw = true;
                }
            }
            Action::LastImage => {
                self.dock_scroll_vel = 0.0;
                self.dock_wheel_streak = 0;
                let last = self
                    .library
                    .as_ref()
                    .map(|l| l.len().saturating_sub(1))
                    .unwrap_or(0);
                if let Some(img) = self
                    .library
                    .as_mut()
                    .and_then(|lib| lib.switch_to_progressive(last, -1, false))
                {
                    self.apply_loaded_image(img);
                } else {
                    self.update_window_title();
                    self.needs_redraw = true;
                }
            }
            Action::RotateCw => {
                if !self.is_fullscreen
                    && self.current_image.is_some()
                    && self.config.general.keep_window_size_on_switch
                {
                    let vp = self
                        .locked_viewport
                        .unwrap_or_else(|| self.current_vis_screen_bounds());
                    self.locked_viewport = Some(vp);
                }
                self.rotation_quarters = (self.rotation_quarters + 1) % 4;
                self.upload_current_frame();
                self.refit_window_to_image();
                self.redraw();
            }
            Action::RotateCcw => {
                if !self.is_fullscreen
                    && self.current_image.is_some()
                    && self.config.general.keep_window_size_on_switch
                {
                    let vp = self
                        .locked_viewport
                        .unwrap_or_else(|| self.current_vis_screen_bounds());
                    self.locked_viewport = Some(vp);
                }
                self.rotation_quarters = (self.rotation_quarters + 3) % 4;
                self.upload_current_frame();
                self.refit_window_to_image();
                self.redraw();
            }
            Action::FlipHorizontal => {
                self.flip_h = !self.flip_h;
                self.upload_current_frame();
                self.redraw();
            }
            Action::FlipVertical => {
                self.flip_v = !self.flip_v;
                self.upload_current_frame();
                self.redraw();
            }
            Action::ToggleAlwaysOnTop => {
                self.set_always_on_top_runtime(!self.always_on_top);
                self.redraw();
            }
            Action::ToggleOsd => {
                self.show_osd = !self.show_osd;
                self.osd_spring.target = if self.show_osd { 1.0 } else { 0.0 };
                self.redraw();
            }
            Action::TogglePlaylist => {
                let opening = !self.playlist_visible;
                if opening && !self.top_osc_visible && !self.bot_osc_visible {
                    self.menu_anchor_rect = Some(self.actual_image_vis_screen_bounds());
                }
                self.playlist_visible = opening;
                self.playlist_spring.target = if self.playlist_visible { 1.0 } else { 0.0 };
                self.redraw();
            }
            Action::OpenPreferences => self.open_preferences_window(PrefsTab::General),
            Action::OpenProperties => self.open_preferences_window(PrefsTab::PropertiesAbout),
            Action::PlayPause => {
                if let Some(ref img) = self.current_image {
                    if img.is_animated() {
                        self.anim_playing = !self.anim_playing;
                        if self.anim_playing {
                            self.schedule_anim_timer();
                        } else {
                            self.stop_anim_timer();
                        }
                        self.redraw();
                    }
                }
            }
            Action::NextFrame => {
                self.anim_playing = false;
                self.stop_anim_timer();
                self.step_anim_frame(1);
            }
            Action::PrevFrame => {
                self.anim_playing = false;
                self.stop_anim_timer();
                self.step_anim_frame(-1);
            }
            Action::CopyImage => self.copy_current_image_to_clipboard(),
            Action::CopyPath => {
                if let Some(ref lib) = self.library {
                    let p = clean_display_path(lib.current_fs_path());
                    copy_text_to_clipboard_pub(self.hwnd, &p.to_string_lossy());
                }
            }
            Action::RevealInExplorer => {
                if let Some(ref lib) = self.library {
                    let p = clean_display_path(lib.current_fs_path());
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{}", p.display()))
                        .spawn();
                }
            }
            Action::OpenFile => {
                let lang = self.ui_lang();
                let hwnd = self.hwnd;
                if let Some(picked) = self.with_suspended_topmost(|| open_file_dialog(hwnd, lang)) {
                    self.open_new_file(&picked);
                }
            }
            Action::OpenFolder => {
                let title = strings(self.ui_lang()).dlg_open_folder;
                let hwnd = self.hwnd;
                if let Some(folder) = self.with_suspended_topmost(|| pick_folder_dialog(hwnd, title)) {
                    self.open_new_file(&folder);
                }
            }
            Action::ReopenCurrent => {
                if let Some(ref mut lib) = self.library {
                    if let Ok(img) = lib.reload_current_uncached() {
                        self.apply_loaded_image(img);
                    }
                }
            }
            Action::ContextMenu => self.open_context_menu(MenuKind::Context, None),
            Action::SetWallpaper => self.open_wallpaper_crop(),
            Action::PrintImage => self.print_current_image(),
            Action::DeleteFile => self.delete_current_media(),
        }
    }

    /// Invoke Windows 11 native Print Pictures wizard (`photowiz.dll`) for ANY of the 55+ formats!
    fn print_current_image(&mut self) {
        if self.current_image.is_none() {
            return;
        }
        self.ensure_full_res_sync();
        let loc = strings(self.ui_lang());

        let is_untransformed =
            self.rotation_quarters % 4 == 0 && !self.flip_h && !self.flip_v;
        if is_untransformed {
            if let Some(path) = self.library.as_ref().and_then(|l| l.current_file_path()) {
                let is_win_print_native = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|e| {
                        matches!(
                            e.to_ascii_lowercase().as_str(),
                            "jpg" | "jpeg" | "jfif" | "png" | "bmp" | "tif" | "tiff" | "gif"
                        )
                    })
                    .unwrap_or(false);
                if is_win_print_native {
                    if launch_win11_print_pictures(&path).is_err() {
                        self.show_status_toast(loc.toast_print_failed.to_string());
                    }
                    return;
                }
            }
        }

        let Some(ref img) = self.current_image else {
            return;
        };
        let Some(frame) = img.frames.get(self.current_frame_idx) else {
            return;
        };
        let rot = self.rotation_quarters % 4;
        let (out_rgba, ow, oh) = if rot == 0 && !self.flip_h && !self.flip_v {
            (frame.rgba.clone(), frame.width, frame.height)
        } else {
            let sw = frame.width as usize;
            let sh = frame.height as usize;
            let (dw, dh) = if rot % 2 == 1 { (sh, sw) } else { (sw, sh) };
            let mut dst = vec![0u8; dw * dh * 4];
            for y in 0..sh {
                for x in 0..sw {
                    let mut nx = x;
                    let mut ny = y;
                    if self.flip_h {
                        nx = sw - 1 - nx;
                    }
                    if self.flip_v {
                        ny = sh - 1 - ny;
                    }
                    let (rx, ry) = match rot {
                        1 => (sh - 1 - ny, nx),
                        2 => (sw - 1 - nx, sh - 1 - ny),
                        3 => (ny, sw - 1 - nx),
                        _ => (nx, ny),
                    };
                    let si = (y * sw + x) * 4;
                    let di = (ry * dw + rx) * 4;
                    dst[di..di + 4].copy_from_slice(&frame.rgba[si..si + 4]);
                }
            }
            (dst, dw as u32, dh as u32)
        };

        let tmp_dir = std::env::temp_dir().join("ZeroPrint");
        let _ = std::fs::create_dir_all(&tmp_dir);
        let tmp_png = tmp_dir.join(format!("zero_print_{}.png", std::process::id()));
        if let Some(rgba_img) = image::RgbaImage::from_raw(ow, oh, out_rgba) {
            if rgba_img.save(&tmp_png).is_ok() {
                if launch_win11_print_pictures(&tmp_png).is_err() {
                    self.show_status_toast(loc.toast_print_failed.to_string());
                }
                return;
            }
        }
        self.show_status_toast(loc.toast_print_failed.to_string());
    }

    fn can_delete_current_media(&self) -> bool {
        self.current_image.is_some()
            && self
                .library
                .as_ref()
                .map(|l| !l.is_archive())
                .unwrap_or(false)
    }

    fn delete_current_media(&mut self) {
        if self.current_image.is_none() {
            return;
        }
        let loc = strings(self.ui_lang());
        let is_arc = self
            .library
            .as_ref()
            .map(|l| l.is_archive())
            .unwrap_or(false);
        if is_arc {
            self.show_status_toast(loc.toast_delete_archive_unsupported.to_string());
            return;
        }
        let Some(path) = self.library.as_ref().and_then(|l| l.current_file_path()) else {
            return;
        };

        // Cancel any active inertial dock scroll before recycling
        self.dock_scroll_vel = 0.0;
        self.dock_scroll_target = None;
        self.dock_wheel_streak = 0;
        self.reset_dock_tip(true);

        if let Err(_) = move_to_recycle_bin(&path) {
            self.show_status_toast(loc.toast_delete_failed.to_string());
            return;
        }

        // Preserve bottom edge anchor so consecutive trash-can clicks stay rock-steady under the cursor!
        if !self.is_fullscreen {
            let bottom_y = if self.is_stage_mode() {
                self.stage_rect.top + self.visible_client_rect()[3].round() as i32
            } else {
                let mut wr = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut wr);
                }
                wr.bottom
            };
            self.dock_switch_anchor_bottom = Some(bottom_y);
        }

        let deleted_idx = self
            .library
            .as_ref()
            .map(|l| l.current_index())
            .unwrap_or(0);
        let advance_res = self
            .library
            .as_mut()
            .map(|lib| lib.remove_current_and_advance());

        match advance_res {
            Some(Ok(Some(next_img))) => {
                let mut new_idx = 0usize;
                if let Some(ref lib) = self.library {
                    new_idx = lib.current_index();
                    self.playlist_names = lib.all_display_names();
                    if deleted_idx < self.thumb_aspects.len() {
                        self.thumb_aspects.remove(deleted_idx);
                    }
                    self.thumb_aspects.resize(self.playlist_names.len(), 1.33);
                    self.dock_scroll_pos = new_idx as f32 + 0.5;
                    self.dock_scroll_vel = 0.0;
                    self.dock_scroll_target = None;
                    self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
                }
                self.renderer.clear_thumb_bitmaps();
                // Clamp F6 File List scroll cleanly so shrinking list never overflows scrollbar or leaves blank tail
                let max_scroll = {
                    let osc = self.make_osc_view();
                    playlist_scrollbar_metrics(&osc)
                        .map(|(_, _, m)| m as f32)
                        .unwrap_or_else(|| self.playlist_names.len().saturating_sub(1) as f32)
                };
                let mut target_scroll = self.playlist_scroll_spring.target.clamp(0.0, max_scroll);
                if (new_idx as f32) < target_scroll {
                    target_scroll = (new_idx as f32).clamp(0.0, max_scroll);
                }
                self.playlist_scroll_spring.target = target_scroll;
                self.playlist_scroll_spring.val = self.playlist_scroll_spring.val.clamp(0.0, max_scroll);
                self.playlist_scroll = target_scroll.round() as i32;

                self.apply_loaded_image(next_img);
                // Recompute live hover hit so stale old indices can never linger on F6 list or Dock
                let fresh_hit = {
                    let osc = self.make_osc_view();
                    osc_hit_test(&osc, self.hover_x, self.hover_y)
                };
                self.hover_hit = fresh_hit;
                self.show_status_toast(loc.toast_deleted_recycle.to_string());
            }
            Some(Ok(None)) | None => {
                self.close_current_media();
                self.show_status_toast(loc.toast_deleted_recycle.to_string());
            }
            Some(Err(_)) => {
                // Keep list/UI synced even if the next file in folder happens to be unreadable
                if let Some(ref lib) = self.library {
                    self.playlist_names = lib.all_display_names();
                    if deleted_idx < self.thumb_aspects.len() {
                        self.thumb_aspects.remove(deleted_idx);
                    }
                    self.thumb_aspects.resize(self.playlist_names.len(), 1.33);
                    self.dock_scroll_pos = lib.current_index() as f32 + 0.5;
                    self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
                }
                self.renderer.clear_thumb_bitmaps();
                if self.playlist_names.is_empty() {
                    self.close_current_media();
                } else {
                    self.needs_redraw = true;
                }
                self.show_status_toast(loc.toast_deleted_recycle.to_string());
            }
        }
    }

    fn open_context_menu(&mut self, kind: MenuKind, anchor: Option<(i32, i32)>) {
        let (_, card_is_dark, accent_rgb, _) = self.resolved_theme_visuals();
        let st = MenuState {
            lang: self.ui_lang(),
            has_image: self.current_image.is_some(),
            can_delete: self.can_delete_current_media(),
            ui_theme: self.config.general.ui_theme,
            card_is_dark,
            accent_rgb,
            dynamic_wallpaper: self.config.general.dynamic_wallpaper.clone(),
            card_bg_preset: self.config.general.card_bg_preset,
            has_custom_wallpaper: !self.config.general.wallpaper_path.trim().is_empty(),
            is_animated: self
                .current_image
                .as_ref()
                .map(|i| i.is_animated())
                .unwrap_or(false),
            is_fullscreen: self.is_fullscreen,
            always_on_top: self.always_on_top,
            show_osd: self.show_osd,
            playlist_visible: self.playlist_visible,
            rotation_quarters: self.rotation_quarters,
            flip_h: self.flip_h,
            flip_v: self.flip_v,
            backdrop: self.config.general.backdrop_style,
            sort_order: self.config.general.sort_order,
            loop_folder: self.config.general.loop_folder,
        };

        // Keep dynamic wallpaper flowing smoothly even while popup menu is open!
        if self.is_dynamic_wallpaper_live() {
            self.modal_last_tick = Instant::now();
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_MODAL_ANIM_ID, 15, None);
            }
        }
        let cmd_opt = show_context_menu(self.hwnd, &st, kind, anchor);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_MODAL_ANIM_ID);
        }

        let Some(cmd) = cmd_opt else {
            return;
        };
        match cmd {
            CMD_OPEN_FILE => self.perform_action(Action::OpenFile),
            CMD_OPEN_FOLDER => self.perform_action(Action::OpenFolder),
            CMD_REOPEN_CURRENT => self.perform_action(Action::ReopenCurrent),
            CMD_CLOSE_MEDIA => self.perform_action(Action::CloseMedia),
            CMD_COPY_IMAGE => self.perform_action(Action::CopyImage),
            CMD_SET_WALLPAPER => self.perform_action(Action::SetWallpaper),
            CMD_PRINT_IMAGE => self.perform_action(Action::PrintImage),
            CMD_REVEAL_EXPLORER => self.perform_action(Action::RevealInExplorer),
            CMD_DELETE_FILE => self.perform_action(Action::DeleteFile),
            CMD_PREV_IMAGE => self.perform_action(Action::PrevImage),
            CMD_NEXT_IMAGE => self.perform_action(Action::NextImage),
            CMD_FIRST_IMAGE => self.perform_action(Action::FirstImage),
            CMD_LAST_IMAGE => self.perform_action(Action::LastImage),
            CMD_PLAY_PAUSE => self.perform_action(Action::PlayPause),
            CMD_PREV_FRAME => self.perform_action(Action::PrevFrame),
            CMD_NEXT_FRAME => self.perform_action(Action::NextFrame),
            CMD_SORT_NAME | CMD_SORT_TIME | CMD_SORT_SIZE => {
                let so = match cmd {
                    CMD_SORT_TIME => SortOrder::ModifiedTime,
                    CMD_SORT_SIZE => SortOrder::FileSize,
                    _ => SortOrder::NaturalName,
                };
                self.config.general.sort_order = so;
                self.config_dirty = true;
                if let Some(ref mut lib) = self.library {
                    lib.set_sort_order(so);
                    self.playlist_names = lib.all_display_names();
                    self.thumb_aspects = vec![1.33; self.playlist_names.len()];
                    self.renderer.clear_thumb_bitmaps();
                    self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
                    self.update_window_title();
                }
                self.redraw();
            }
            CMD_TOGGLE_LOOP => {
                self.config.general.loop_folder = !self.config.general.loop_folder;
                self.config_dirty = true;
                if let Some(ref lib) = self.library {
                    self.dock_scroll_pos = lib.current_index() as f32 + 0.5;
                    self.dock_scroll_target = None;
                    self.dock_scroll_vel = 0.0;
                    self.synced_thumb_state = (0, 0, isize::MIN, isize::MIN);
                }
                self.redraw();
            }
            CMD_ROTATE_0 => {
                if !self.is_fullscreen
                    && self.current_image.is_some()
                    && self.config.general.keep_window_size_on_switch
                {
                    let vp = self
                        .locked_viewport
                        .unwrap_or_else(|| self.current_vis_screen_bounds());
                    self.locked_viewport = Some(vp);
                }
                self.rotation_quarters = 0;
                self.flip_h = false;
                self.flip_v = false;
                self.upload_current_frame();
                self.refit_window_to_image();
                self.redraw();
            }
            CMD_ROTATE_CW => self.perform_action(Action::RotateCw),
            CMD_ROTATE_CCW => self.perform_action(Action::RotateCcw),
            CMD_FLIP_H => self.perform_action(Action::FlipHorizontal),
            CMD_FLIP_V => self.perform_action(Action::FlipVertical),
            CMD_BG_TRANSPARENT => {
                self.config.general.backdrop_style = BackdropStyle::Transparent;
                self.config_dirty = true;
                self.redraw();
            }
            CMD_BG_BLACK => {
                self.config.general.backdrop_style = BackdropStyle::PureBlack;
                self.config_dirty = true;
                self.redraw();
            }
            CMD_BG_CHECKER => {
                self.config.general.backdrop_style = BackdropStyle::Checkerboard;
                self.config_dirty = true;
                self.redraw();
            }
            CMD_BG_WHITE => {
                self.config.general.backdrop_style = BackdropStyle::PureWhite;
                self.config_dirty = true;
                self.redraw();
            }
            CMD_MINIMIZE => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            CMD_SCALE_50 => self.perform_action(Action::ZoomScale50),
            CMD_SCALE_100 => self.perform_action(Action::ZoomActual100),
            CMD_SCALE_200 => self.perform_action(Action::ZoomScale200),
            CMD_ZOOM_FIT => self.perform_action(Action::ZoomResetFit),
            CMD_CENTER_WIN => self.perform_action(Action::CenterWindow),
            CMD_FULLSCREEN => self.perform_action(Action::ToggleFullscreen),
            CMD_THEME_LIGHT_CARD => {
                self.config.general.ui_theme = UiTheme::LightCard;
                self.config_dirty = true;
                self.redraw();
            }
            CMD_THEME_LIQUID_GLASS => {
                self.config.general.ui_theme = UiTheme::LiquidGlass;
                self.config_dirty = true;
                self.redraw();
            }
            CMD_NEXT_WALLPAPER => {
                self.config.general.wallpaper_path.clear();
                match self.config.general.ui_theme {
                    UiTheme::LiquidGlass => {
                        let cur = dynamic_wallpaper_index(&self.config.general.dynamic_wallpaper);
                        let next = (cur + 1) % DYNAMIC_WALLPAPERS.len();
                        self.config.general.dynamic_wallpaper =
                            DYNAMIC_WALLPAPERS[next].0.to_string();
                    }
                    UiTheme::LightCard => {
                        let next =
                            ((self.config.general.card_bg_preset as usize) + 1) % CARD_BG_PRESETS.len();
                        self.config.general.card_bg_preset = next as u8;
                    }
                }
                self.config_dirty = true;
                self.redraw();
            }
            c if (CMD_DYN_WALLPAPER_BASE..CMD_DYN_WALLPAPER_BASE + DYNAMIC_WALLPAPERS.len() as u32)
                .contains(&c) =>
            {
                let idx = (c - CMD_DYN_WALLPAPER_BASE) as usize;
                self.config.general.ui_theme = UiTheme::LiquidGlass;
                self.config.general.dynamic_wallpaper = DYNAMIC_WALLPAPERS[idx].0.to_string();
                self.config.general.wallpaper_path.clear();
                self.config_dirty = true;
                self.redraw();
            }
            c if (CMD_CARD_BG_BASE..CMD_CARD_BG_BASE + CARD_BG_PRESETS.len() as u32).contains(&c) => {
                let idx = (c - CMD_CARD_BG_BASE) as u8;
                self.config.general.ui_theme = UiTheme::LightCard;
                self.config.general.card_bg_preset = idx;
                self.config.general.wallpaper_path.clear();
                self.config_dirty = true;
                self.redraw();
            }
            CMD_PICK_WALLPAPER => {
                let lang = self.ui_lang();
                let hwnd = self.hwnd;
                if let Some(picked) = self.with_suspended_topmost(|| open_image_file_dialog(hwnd, lang)) {
                    self.config.general.wallpaper_path = picked.to_string_lossy().to_string();
                    self.config_dirty = true;
                    let _ = self.config.save(&self.exe_dir);
                    self.redraw();
                }
            }
            CMD_CLEAR_WALLPAPER => {
                self.config.general.wallpaper_path.clear();
                self.config.general.card_bg_preset = 0;
                self.config.general.dynamic_wallpaper = DYNAMIC_WALLPAPERS[0].0.to_string();
                self.config_dirty = true;
                let _ = self.config.save(&self.exe_dir);
                self.redraw();
            }
            CMD_TOGGLE_OSD => self.perform_action(Action::ToggleOsd),
            CMD_ALWAYS_ON_TOP => self.perform_action(Action::ToggleAlwaysOnTop),
            CMD_OPEN_PREFS => self.perform_action(Action::OpenPreferences),
            CMD_TOGGLE_PLAYLIST => self.perform_action(Action::TogglePlaylist),
            CMD_OPEN_PROPERTIES | CMD_OPEN_ABOUT => self.perform_action(Action::OpenProperties),
            CMD_EXIT => self.perform_action(Action::Exit),
            _ => {}
        }
    }

    fn handle_osc_click(&mut self, hit: OscHit) -> bool {
        match hit {
            OscHit::None
            | OscHit::TopTitleDrag
            | OscHit::BottomBarBg
            | OscHit::ThumbDockBg
            | OscHit::PlaylistHeader
            | OscHit::PlaylistScrollbar(_) => false,
            OscHit::ThumbDockItem(idx) => {
                let info = self.library.as_ref().map(|l| (l.current_index(), l.len()));
                if let Some((cur_idx, len)) = info {
                    if idx != cur_idx && len > 0 {
                        let dock_cx = {
                            let osc = self.make_osc_view();
                            dock_metrics(&osc)
                                .map(|(_, _, _, _, _, _, _, _, cx)| cx)
                                .unwrap_or(self.hover_x)
                        };
                        let prefer_right = self.hover_x >= dock_cx;
                        let loop_f = self.config.general.loop_folder;
                        let old_u = self.dock_scroll_target.unwrap_or(self.dock_scroll_pos);
                        let new_u = cyclic_scroll_target(
                            self.dock_scroll_pos,
                            idx,
                            len,
                            loop_f,
                            prefer_right,
                        );
                        let wrap_dir = detect_wrap_seam_cross(old_u, new_u, len, loop_f);
                        if wrap_dir != 0.0 {
                            self.dock_wrap_shake_t = 0.0;
                            self.dock_wrap_shake_dir = wrap_dir;
                        }
                        self.dock_scroll_vel = 0.0;
                        self.dock_wheel_streak = 0;
                        self.dock_scroll_target = Some(new_u);
                        if !self.is_fullscreen {
                            let bottom_y = if self.is_stage_mode() {
                                self.stage_rect.top + self.visible_client_rect()[3].round() as i32
                            } else {
                                let mut wr = RECT::default();
                                unsafe {
                                    let _ = GetWindowRect(self.hwnd, &mut wr);
                                }
                                wr.bottom
                            };
                            self.dock_switch_anchor_bottom = Some(bottom_y);
                        }
                        let img_opt = self
                            .library
                            .as_mut()
                            .and_then(|lib| lib.switch_to_progressive(idx, if prefer_right { 1 } else { -1 }, false));
                        if let Some(img) = img_opt {
                            self.apply_loaded_image(img);
                        } else {
                            self.update_window_title();
                            self.needs_redraw = true;
                        }
                    }
                }
                true
            }
            OscHit::BtnClosePlaylist => {
                self.playlist_visible = false;
                self.playlist_spring.target = 0.0;
                self.redraw();
                true
            }
            OscHit::BtnMainMenu => {
                let mut wr = RECT::default();
                unsafe { let _ = GetWindowRect(self.hwnd, &mut wr); }
                let s = self.dpi_scale();
                let [vl, vt, _, _] = self.visible_client_rect();
                let ax = wr.left + vl as i32 + (14.0 * s).round() as i32;
                let ay = wr.top + vt as i32 + (54.0 * s).round() as i32;
                self.open_context_menu(MenuKind::AppDropdown, Some((ax, ay)));
                true
            }
            OscHit::BtnPin => {
                self.perform_action(Action::ToggleAlwaysOnTop);
                true
            }
            OscHit::BtnMinimize => {
                unsafe { let _ = ShowWindow(self.hwnd, SW_MINIMIZE); }
                true
            }
            OscHit::BtnFullscreen => {
                self.perform_action(Action::ToggleFullscreen);
                true
            }
            OscHit::BtnClose => {
                self.perform_action(Action::Exit);
                true
            }
            OscHit::ScrubBar(t) => {
                self.scrub_to(t);
                true
            }
            OscHit::BtnPlayPause => {
                self.perform_action(Action::PlayPause);
                true
            }
            OscHit::BtnPrev => {
                self.perform_action(Action::PrevImage);
                true
            }
            OscHit::BtnNext => {
                self.perform_action(Action::NextImage);
                true
            }
            OscHit::BtnOpen => {
                self.perform_action(Action::OpenFile);
                true
            }
            OscHit::BtnActual100 => {
                if (self.target_zoom - 1.0).abs() < 0.01 {
                    self.perform_action(Action::ZoomResetFit);
                } else {
                    self.perform_action(Action::ZoomActual100);
                }
                true
            }
            OscHit::BtnRotateCw => {
                self.perform_action(Action::RotateCw);
                true
            }
            OscHit::BtnDelete => {
                self.perform_action(Action::DeleteFile);
                true
            }
            OscHit::BtnOsd => {
                self.perform_action(Action::ToggleOsd);
                true
            }
            OscHit::BtnPreferences => {
                self.perform_action(Action::OpenPreferences);
                true
            }
            OscHit::BtnPlaylist => {
                self.perform_action(Action::TogglePlaylist);
                true
            }
            OscHit::PlaylistItem(idx) => {
                self.dock_scroll_vel = 0.0;
                self.dock_wheel_streak = 0;
                let dir = self
                    .library
                    .as_ref()
                    .map(|l| if idx >= l.current_index() { 1 } else { -1 })
                    .unwrap_or(1);
                if let Some(img) = self
                    .library
                    .as_mut()
                    .and_then(|lib| lib.switch_to_progressive(idx, dir, false))
                {
                    self.apply_loaded_image(img);
                } else {
                    self.update_window_title();
                    self.needs_redraw = true;
                }
                true
            }
            OscHit::WelcomeOpenFile => {
                self.perform_action(Action::OpenFile);
                true
            }
            OscHit::WelcomeOpenFolder => {
                self.perform_action(Action::OpenFolder);
                true
            }
            OscHit::WelcomeOpenPrefs => {
                self.perform_action(Action::OpenPreferences);
                true
            }
        }
    }

    fn copy_current_image_to_clipboard(&mut self) {
        self.ensure_full_res_sync();
        let Some(ref img) = self.current_image else {
            return;
        };
        let Some(frame) = img.frames.get(self.current_frame_idx) else {
            return;
        };
        let w = frame.width as usize;
        let h = frame.height as usize;
        let header_size = std::mem::size_of::<BITMAPINFOHEADER>();
        let pixel_bytes = w * h * 4;
        let total = header_size + pixel_bytes;

        unsafe {
            if OpenClipboard(self.hwnd).is_err() {
                return;
            }
            let _ = EmptyClipboard();
            if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, total) {
                let ptr = GlobalLock(hmem) as *mut u8;
                if !ptr.is_null() {
                    let bih = BITMAPINFOHEADER {
                        biSize: header_size as u32,
                        biWidth: frame.width as i32,
                        biHeight: -(frame.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        biSizeImage: pixel_bytes as u32,
                        ..Default::default()
                    };
                    std::ptr::copy_nonoverlapping(&bih as *const _ as *const u8, ptr, header_size);
                    let dst = std::slice::from_raw_parts_mut(ptr.add(header_size), pixel_bytes);
                    for i in 0..(w * h) {
                        dst[i * 4] = frame.rgba[i * 4 + 2];
                        dst[i * 4 + 1] = frame.rgba[i * 4 + 1];
                        dst[i * 4 + 2] = frame.rgba[i * 4];
                        dst[i * 4 + 3] = frame.rgba[i * 4 + 3];
                    }
                    let _ = GlobalUnlock(hmem);
                    let _ = SetClipboardData(CF_DIB.0 as u32, windows::Win32::Foundation::HANDLE(hmem.0));
                }
            }
            let _ = CloseClipboard();
        }
    }
}

pub fn run_viewer(
    initial_path: Option<PathBuf>,
    no_activate: bool,
    lang_override: Option<LanguagePref>,
) -> Result<(), String> {
    run_viewer_with_opts(initial_path, no_activate, None, lang_override)
}

pub fn run_viewer_with_opts(
    initial_path: Option<PathBuf>,
    no_activate: bool,
    initial_prefs: Option<(PrefsTab, Option<u32>)>,
    lang_override: Option<LanguagePref>,
) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinstance = GetModuleHandleW(None).map_err(|e| format!("{e}"))?;
        let class_name: Vec<u16> = "ZeroBorderlessViewerClass\0".encode_utf16().collect();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hIcon: LoadIconW(hinstance, PCWSTR(1 as *const u16)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let init_lang = lang_override
            .map(|p| p.resolve())
            .unwrap_or_else(detect_system_language);
        let title: Vec<u16> = format!("{}\0", strings(init_lang).app_title_blank)
            .encode_utf16()
            .collect();
        let style = WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU;

        let hwnd_dcomp = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            0,
            0,
            860,
            620,
            None,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW 失败: {e}"))?;

        let (hwnd, app) = match ViewerApp::open_path_initial(
            hwnd_dcomp,
            initial_path.as_deref(),
            no_activate,
            true,
            initial_prefs,
            lang_override,
        ) {
            Ok(app) => (hwnd_dcomp, app),
            Err(_) => {
                let _ = DestroyWindow(hwnd_dcomp);
                let hwnd_fb = CreateWindowExW(
                    WS_EX_ACCEPTFILES,
                    PCWSTR(class_name.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    style,
                    0,
                    0,
                    860,
                    620,
                    None,
                    None,
                    hinstance,
                    None,
                )
                .map_err(|e| format!("CreateWindowExW(Fallback) 失败: {e}"))?;
                let app = ViewerApp::open_path_initial(
                    hwnd_fb,
                    initial_path.as_deref(),
                    no_activate,
                    false,
                    initial_prefs,
                    lang_override,
                )?;
                (hwnd_fb, app)
            }
        };
        let app_ptr = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_ptr as isize);
        (*app_ptr).in_main_loop = true;
        // Start background ThumbPool/PreviewPool strictly AFTER ShowWindow() so cold start has ZERO contention!
        if let Some(ref mut lib) = (*app_ptr).library {
            lib.start_background_pools();
        }
        // Consume any Tier 3 full-res upgrade that already completed during window/D3D11 init!
        let _ = (*app_ptr).consume_ready_async_switch();

        // Dual-locked hardware VBlank pacing (60/120/144/165/180/240/360/540 Hz):
        // - DirectComposition `CreateSwapChainForComposition` returns asynchronously from `Present(1, 0)`,
        //   so we pace strictly 1:1 to physical VBlank via `DwmFlush()` + a Win11 high-resolution kernel
        //   waitable timer floor matched to the monitor's live `dmDisplayFrequency` (protecting against
        //   virtual display drivers / driver VSync overrides -> 0 runaway FPS, 0 coil whine, 0 quality loss).
        // - First frame waking from idle renders with 0.0 ms latency; when idle/minimized, blocks in
        //   `GetMessageW` at 0.00% CPU & 0.00% GPU.
        let hi_timer = create_high_res_timer();
        let mut msg = MSG::default();
        let mut last_tick = Instant::now();
        let mut last_present_at: Option<Instant> = None;
        let mut cached_mon_hz = query_monitor_refresh_hz(hwnd);
        let mut last_hz_check = Instant::now();
        let mut running = true;
        while running {
            {
                let cur_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ViewerApp;
                if !cur_ptr.is_null() {
                    if let Some(deadline) = (*cur_ptr).self_test_prefs_close_at {
                        if Instant::now() >= deadline {
                            (*cur_ptr).closing = true;
                            let _ = DestroyWindow(hwnd);
                            break;
                        }
                    }
                }
            }

            let animate = {
                let cur_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ViewerApp;
                !cur_ptr.is_null() && !IsIconic(hwnd).as_bool() && (*cur_ptr).is_animating()
            };

            if animate {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                        running = false;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if !running {
                    break;
                }

                let cur_hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize;
                if cur_hmon != cached_mon_hz.0 || last_hz_check.elapsed() >= Duration::from_secs(2) {
                    cached_mon_hz = query_monitor_refresh_hz(hwnd);
                    last_hz_check = Instant::now();
                }
                let vblank_ns: u64 = (1_000_000_000u64 / cached_mon_hz.1.max(30) as u64).max(1_000_000);

                if let Some(prev_p) = last_present_at {
                    let elapsed0 = prev_p.elapsed().as_nanos() as u64;
                    if elapsed0 < vblank_ns {
                        let (use_dcomp, wait_h) = {
                            let cur_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ViewerApp;
                            if !cur_ptr.is_null() && !IsIconic(hwnd).as_bool() {
                                (
                                    (*cur_ptr).renderer.has_dcomp(),
                                    (*cur_ptr).renderer.frame_wait_handle(),
                                )
                            } else {
                                (false, None)
                            }
                        };
                        if use_dcomp {
                            let _ = DwmFlush();
                        } else if let Some(wh) = wait_h {
                            let _ = WaitForSingleObject(
                                wh,
                                ((vblank_ns / 1_000_000) as u32 + 2).min(32),
                            );
                        }
                        // Early-return safety floor: guarantees FPS never exceeds 1.00x physical monitor Hz
                        // even with virtual display adapters (IDD) or driver VSync=Off overrides.
                        let elapsed1 = prev_p.elapsed().as_nanos() as u64;
                        if elapsed1 < (vblank_ns * 90) / 100 {
                            sleep_high_res_ns(hi_timer, vblank_ns.saturating_sub(elapsed1));
                        }

                        // Drain fresh input that arrived during VBlank sleep before computing this frame
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                                running = false;
                                break;
                            }
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        if !running {
                            break;
                        }
                    }
                }

                let cur_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ViewerApp;
                if !cur_ptr.is_null()
                    && !(*cur_ptr).closing
                    && !IsIconic(hwnd).as_bool()
                    && (*cur_ptr).is_animating()
                {
                    let now = Instant::now();
                    let dt = now.duration_since(last_tick).as_secs_f32().clamp(0.00005, 0.05);
                    last_tick = now;
                    (*cur_ptr).needs_redraw = false;
                    (*cur_ptr).step_animations(dt);
                    (*cur_ptr).redraw_with_sync_waitable(1, true);
                    last_present_at = Some(Instant::now());
                }
            } else {
                last_present_at = None;
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                last_tick = Instant::now();
            }
        }

        if let Some(h) = hi_timer {
            let _ = CloseHandle(h);
        }

        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ViewerApp;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
        Ok(())
    }
}

fn query_monitor_refresh_hz(hwnd: HWND) -> (isize, u32) {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi.monitorInfo as *mut MONITORINFO).as_bool() {
            let mut dm = DEVMODEW {
                dmSize: std::mem::size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            if EnumDisplaySettingsW(PCWSTR(mi.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm)
                .as_bool()
                && dm.dmDisplayFrequency > 1
            {
                return (hmon.0 as isize, dm.dmDisplayFrequency.clamp(30, 1000));
            }
        }
        (hmon.0 as isize, 60)
    }
}

unsafe fn create_high_res_timer() -> Option<HANDLE> {
    const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION_FLAG: u32 = 0x0000_0002;
    const TIMER_ALL_ACCESS_MASK: u32 = 0x001F_0003;
    let h = CreateWaitableTimerExW(
        None,
        PCWSTR::null(),
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION_FLAG,
        TIMER_ALL_ACCESS_MASK,
    )
    .or_else(|_| CreateWaitableTimerExW(None, PCWSTR::null(), 0, TIMER_ALL_ACCESS_MASK))
    .ok()?;
    if h.is_invalid() || h.0.is_null() {
        None
    } else {
        Some(h)
    }
}

unsafe fn sleep_high_res_ns(timer: Option<HANDLE>, wait_ns: u64) {
    if wait_ns < 200_000 {
        return;
    }
    if let Some(h) = timer {
        let due_100ns = -((wait_ns / 100).max(1) as i64);
        if SetWaitableTimer(h, &due_100ns, 0, None, None, false).is_ok() {
            let timeout_ms = ((wait_ns / 1_000_000) as u32 + 4).min(50);
            let _ = WaitForSingleObject(h, timeout_ms);
            return;
        }
    }
    std::thread::sleep(Duration::from_nanos(wait_ns));
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ViewerApp;

    match msg {
        WM_ERASEBKGND => {
            return LRESULT(1);
        }
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                return LRESULT(0);
            }
        }
        WM_NCHITTEST => {
            if !ptr.is_null() {
                let app = &*ptr;
                if app.is_stage_mode() {
                    return LRESULT(HTCLIENT as isize);
                }
                if !app.is_fullscreen {
                    let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let mut rc = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut rc);
                    let dpi = GetDpiForWindow(hwnd).max(96);
                    let border = ((5 * dpi) / 96).max(5) as i32;

                    let left = sx < rc.left + border;
                    let right = sx >= rc.right - border;
                    let top = sy < rc.top + border;
                    let bottom = sy >= rc.bottom - border;

                    if top && left { return LRESULT(HTTOPLEFT as isize); }
                    if top && right { return LRESULT(HTTOPRIGHT as isize); }
                    if bottom && left { return LRESULT(HTBOTTOMLEFT as isize); }
                    if bottom && right { return LRESULT(HTBOTTOMRIGHT as isize); }
                    if left { return LRESULT(HTLEFT as isize); }
                    if right { return LRESULT(HTRIGHT as isize); }
                    if top { return LRESULT(HTTOP as isize); }
                    if bottom { return LRESULT(HTBOTTOM as isize); }
                }
            }
            return LRESULT(HTCLIENT as isize);
        }
        WM_SETCURSOR => {
            if !ptr.is_null() && (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let app = &*ptr;
                if let Some(ref wp) = app.wallpaper_crop {
                    let cur_id = wp.desired_cursor(app.hover_x, app.hover_y);
                    if let Ok(hc) = LoadCursorW(None, cur_id) {
                        let _ = SetCursor(hc);
                        return LRESULT(1);
                    }
                }
                if app.is_stage_mode() {
                    let edge_opt = match app.drag.mode {
                        DragMode::EdgeResize(e) => Some(e),
                        _ => app.hit_virtual_resize_edge(app.hover_x, app.hover_y),
                    };
                    let cur_id = match edge_opt {
                        Some(ResizeEdge::TopLeft | ResizeEdge::BottomRight) => IDC_SIZENWSE,
                        Some(ResizeEdge::TopRight | ResizeEdge::BottomLeft) => IDC_SIZENESW,
                        Some(ResizeEdge::Left | ResizeEdge::Right) => IDC_SIZEWE,
                        Some(ResizeEdge::Top | ResizeEdge::Bottom) => IDC_SIZENS,
                        None => IDC_ARROW,
                    };
                    if let Ok(hc) = LoadCursorW(None, cur_id) {
                        let _ = SetCursor(hc);
                        return LRESULT(1);
                    }
                }
            }
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                app.renderer.refresh_display_hdr_info(hwnd);
                app.upload_current_frame();
                if app.is_stage_mode() {
                    let target = app.target_stage_rect_for_window();
                    app.ensure_stage_on_rect(target);
                    app.needs_redraw = true;
                }
            }
        }
        WM_SYSCOMMAND => {
            let cmd = (wparam.0 & 0xFFF0) as u32;
            if cmd == SC_MAXIMIZE {
                return LRESULT(0);
            }
            if cmd == SC_RESTORE && !ptr.is_null() {
                let res = DefWindowProcW(hwnd, msg, wparam, lparam);
                let app = &mut *ptr;
                if !IsIconic(hwnd).as_bool() {
                    if app.is_stage_mode() {
                        app.stage_rgn_applied = None;
                        app.sync_stage_hit_region();
                    }
                    app.schedule_topmost_heal_if_lost();
                    app.needs_redraw = true;
                }
                return res;
            }
        }
        WM_GETMINMAXINFO => {
            if !ptr.is_null() {
                let app = &*ptr;
                let s = app.dpi_scale();
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                // Unlock max window dimensions so manual zoom can smoothly exceed monitor dimensions up to 4096+!
                mmi.ptMaxTrackSize.x = 8192;
                mmi.ptMaxTrackSize.y = 8192;
                mmi.ptMaxSize.x = 8192;
                mmi.ptMaxSize.y = 8192;
                if app.current_image.is_none() {
                    mmi.ptMinTrackSize.x = (420.0 * s).round() as i32;
                    mmi.ptMinTrackSize.y = (300.0 * s).round() as i32;
                } else {
                    mmi.ptMinTrackSize.x = (120.0 * s).round() as i32;
                    mmi.ptMinTrackSize.y = (80.0 * s).round() as i32;
                }
                return LRESULT(0);
            }
        }
        WM_MOVING => {
            // Magnetic screen-edge snapping (hold Shift to bypass temporarily)
            if !ptr.is_null() {
                let app = &*ptr;
                if !app.is_fullscreen
                    && (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) == 0
                {
                    let rc = &mut *(lparam.0 as *mut RECT);
                    let work = get_window_monitor_work_rect(hwnd);
                    let mon = get_window_monitor_full_rect(hwnd);
                    let snap = (8.0 * app.dpi_scale()).round() as i32;
                    let snapped = snap_window_rect(
                        WinRect { left: rc.left, top: rc.top, right: rc.right, bottom: rc.bottom },
                        WinRect { left: work.left, top: work.top, right: work.right, bottom: work.bottom },
                        WinRect { left: mon.left, top: mon.top, right: mon.right, bottom: mon.bottom },
                        snap,
                    );
                    rc.left = snapped.left;
                    rc.top = snapped.top;
                    rc.right = snapped.right;
                    rc.bottom = snapped.bottom;
                    return LRESULT(1);
                }
            }
        }
        WM_SIZING => {
            // Magnetic screen-edge snapping + optional image aspect-ratio lock for welcome & fallback windows
            if !ptr.is_null() {
                let app = &mut *ptr;
                app.settle_zoom_envelope_now();
                app.win_zoom_anim = false;
                app.menu_anchor_rect = None;
                let s = app.dpi_scale() as f64;
                let rc = &mut *(lparam.0 as *mut RECT);
                let Some(snap_edge) = map_wmsz_edge(wparam.0 as u32) else {
                    return LRESULT(1);
                };
                let work = get_window_monitor_work_rect(hwnd);
                let mon = get_window_monitor_full_rect(hwnd);
                let work_r = WinRect {
                    left: work.left,
                    top: work.top,
                    right: work.right,
                    bottom: work.bottom,
                };
                let mon_r = WinRect {
                    left: mon.left,
                    top: mon.top,
                    right: mon.right,
                    bottom: mon.bottom,
                };
                let shift_held = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                let snap_px = if shift_held { 0.0 } else { 10.0 * s };
                let (aspect_opt, min_w, min_h) = if app.current_image.is_none() {
                    (None, (420.0 * s).round(), (300.0 * s).round())
                } else if app.config.general.lock_aspect_on_resize {
                    let (iw, ih) = app.effective_image_dims();
                    (
                        Some(iw.max(1) as f64 / ih.max(1) as f64),
                        (120.0 * s).round(),
                        (80.0 * s).round(),
                    )
                } else {
                    (None, (120.0 * s).round(), (80.0 * s).round())
                };
                let snapped = compute_snapped_resize_rect(
                    [rc.left as f64, rc.top as f64, rc.right as f64, rc.bottom as f64],
                    snap_edge,
                    0.0,
                    0.0,
                    work_r,
                    mon_r,
                    snap_px,
                    aspect_opt,
                    min_w,
                    min_h,
                    8192.0,
                    8192.0,
                );
                rc.left = snapped[0].round() as i32;
                rc.top = snapped[1].round() as i32;
                rc.right = snapped[2].round() as i32;
                rc.bottom = snapped[3].round() as i32;
                return LRESULT(1);
            }
        }
        WM_SIZE => {
            // Programmatic resizes (`set_window_pos_guarded`) already update `client_w/h`,
            // call `renderer.resize*`, and redraw right after `SetWindowPos` returns.
            // Returning early avoids re-entrant `&mut ViewerApp` aliasing and redundant double-presents!
            if IN_PROGRAMMATIC_RESIZE.load(Ordering::SeqCst) {
                return LRESULT(0);
            }
            if wparam.0 == SIZE_MINIMIZED as usize {
                return LRESULT(0);
            }
            if !ptr.is_null() {
                let app = &mut *ptr;
                let w = (lparam.0 & 0xFFFF) as i32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as i32;
                if w > 0 && h > 0 {
                    if app.is_stage_mode() {
                        // Restoring Stage Mode from minimize / Show Desktop MUST NEVER overwrite zoom
                        // with the monitor-sized Stage dimensions! Simply re-apply hit region & topmost.
                        if w != app.client_w || h != app.client_h {
                            app.client_w = w;
                            app.client_h = h;
                            let _ = app.renderer.resize(w as u32, h as u32);
                        }
                        app.stage_rgn_applied = None;
                        app.sync_stage_hit_region();
                        app.schedule_topmost_heal_if_lost();
                        app.needs_redraw = true;
                        return LRESULT(0);
                    }
                    app.client_w = w;
                    app.client_h = h;
                    // ONLY recalculate zoom during genuine manual user edge drag
                    if !app.is_fullscreen
                        && app.current_image.is_some()
                        && app.config.general.lock_aspect_on_resize
                    {
                        let (iw, ih) = app.effective_image_dims();
                        let fit_w = w as f64 / iw.max(1) as f64;
                        let fit_h = h as f64 / ih.max(1) as f64;
                        let new_z = fit_w.min(fit_h);
                        app.zoom = new_z;
                        app.target_zoom = new_z;
                        app.pan_x = 0.0;
                        app.pan_y = 0.0;
                        app.target_pan_x = 0.0;
                        app.target_pan_y = 0.0;
                    }
                    let _ = app.renderer.resize(w as u32, h as u32);
                    app.clamp_pan();
                    app.clamp_target_pan();
                    app.schedule_topmost_heal_if_lost();
                    app.redraw();
                }
            }
            return LRESULT(0);
        }
        WM_ACTIVATE => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let active = (wparam.0 & 0xFFFF) != 0;
                if active {
                    app.needs_redraw = true;
                    if !IsIconic(hwnd).as_bool() && app.is_stage_mode() {
                        app.stage_rgn_applied = None;
                        app.sync_stage_hit_region();
                    }
                }
                app.schedule_topmost_heal_if_lost();
            }
            return LRESULT(0);
        }
        WM_WINDOWPOSCHANGED => {
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            if !IN_PROGRAMMATIC_RESIZE.load(Ordering::SeqCst) && !ptr.is_null() {
                let app = &mut *ptr;
                app.schedule_topmost_heal_if_lost();
            }
            return res;
        }
        WM_ENTERSIZEMOVE => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                app.settle_zoom_envelope_now();
                app.in_sizemove = true;
                if app.is_dynamic_wallpaper_live() {
                    app.modal_last_tick = Instant::now();
                    let _ = SetTimer(hwnd, TIMER_MODAL_ANIM_ID, 15, None);
                }
            }
            return LRESULT(0);
        }
        WM_EXITSIZEMOVE => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                app.in_sizemove = false;
                let _ = KillTimer(hwnd, TIMER_MODAL_ANIM_ID);
                app.needs_redraw = true;
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let mut cx = (lparam.0 & 0xFFFF) as i16 as f32;
                let mut cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if app.wallpaper_crop.is_some() {
                    let (outcome, capturing) = {
                        let wp = app.wallpaper_crop.as_mut().unwrap();
                        let out = wp.on_lbutton_down(cx, cy);
                        (out, wp.is_capturing_pointer())
                    };
                    if capturing {
                        SetCapture(hwnd);
                    }
                    app.handle_wallpaper_outcome(outcome);
                    return LRESULT(0);
                }
                if app.prefs.is_some() {
                    let has_img = app.current_image.is_some();
                    let (outcome, capturing) = {
                        let p = app.prefs.as_mut().unwrap();
                        let out = p.on_lbutton_down(cx, cy, has_img);
                        (out, p.is_capturing_pointer())
                    };
                    if capturing {
                        SetCapture(hwnd);
                    }
                    app.handle_prefs_outcome(outcome);
                    return LRESULT(0);
                }
                if app.zoom_envelope_active {
                    let [vl, vt, vr, vb] = app.visible_client_rect();
                    let inside = cx >= vl && cx <= vr && cy >= vt && cy <= vb;
                    let mut old_wr = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut old_wr);
                    let sx = old_wr.left as f32 + cx;
                    let sy = old_wr.top as f32 + cy;
                    app.settle_zoom_envelope_now();
                    if !inside {
                        return LRESULT(0);
                    }
                    let mut new_wr = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut new_wr);
                    cx = sx - new_wr.left as f32;
                    cy = sy - new_wr.top as f32;
                }
                let hit = {
                    let osc = app.make_osc_view();
                    osc_hit_test(&osc, cx, cy)
                };

                if let OscHit::ScrubBar(t) = hit {
                    SetCapture(hwnd);
                    app.begin_scrub(t);
                    return LRESULT(0);
                }

                if matches!(hit, OscHit::ThumbDockItem(_) | OscHit::ThumbDockBg) {
                    let pressed_item = match hit {
                        OscHit::ThumbDockItem(idx) => Some(idx),
                        _ => None,
                    };
                    let start_sc = {
                        let osc = app.make_osc_view();
                        if let Some((_, _, _, _, _, lo, hi, is_cyc, _)) = dock_metrics(&osc) {
                            if is_cyc {
                                app.dock_scroll_pos
                            } else {
                                app.dock_scroll_pos.clamp(lo, hi)
                            }
                        } else {
                            app.dock_scroll_pos
                        }
                    };
                    app.drag.mode = DragMode::None;
                    app.reset_dock_tip(false);
                    app.dock_scroll_pos = start_sc;
                    app.dock_scroll_vel = 0.0;
                    app.dock_wheel_streak = 0;
                    app.dock_scroll_target = None;
                    app.dock_drag = Some(DockDragState {
                        start_cx: cx,
                        start_scroll: start_sc,
                        last_cx: cx,
                        last_t: Instant::now(),
                        vel_est: 0.0,
                        moved: false,
                        pressed_item,
                    });
                    if let Some(idx) = pressed_item {
                        app.pressed_hit = OscHit::ThumbDockItem(idx);
                    }
                    SetCapture(hwnd);
                    app.needs_redraw = true;
                    return LRESULT(0);
                }

                if let OscHit::PlaylistScrollbar(t) = hit {
                    app.playlist_dragging_scroll = true;
                    SetCapture(hwnd);
                    let osc = app.make_osc_view();
                    if let Some((_, _, max_sc)) = playlist_scrollbar_metrics(&osc) {
                        let target = (t * max_sc as f32).clamp(0.0, max_sc as f32);
                        app.playlist_scroll_spring.snap(target);
                        app.playlist_scroll = target.round() as i32;
                        app.redraw();
                    }
                    return LRESULT(0);
                }

                // Interactive OSC button: trigger immediate tactile liquid press-down squash; execute on WM_LBUTTONUP!
                if is_interactive_osc_button(hit) {
                    app.drag.mode = DragMode::None;
                    app.pressed_hit = hit;
                    app.hover_hit = hit;
                    app.sync_hit_spring_targets();
                    SetCapture(hwnd);
                    app.redraw();
                    return LRESULT(0);
                }

                if hit == OscHit::TopTitleDrag && !app.is_fullscreen {
                    app.begin_custom_window_drag(Some((cx, cy)));
                    return LRESULT(0);
                }

                if app.is_stage_mode() {
                    if let Some(edge) = app.hit_virtual_resize_edge(cx, cy) {
                        let sx = app.stage_rect.left + cx.round() as i32;
                        let sy = app.stage_rect.top + cy.round() as i32;
                        app.win_zoom_anim = false;
                        app.zoom_anim_union_bounds = None;
                        app.zoom = app.target_zoom;
                        app.win_zoom_center = app.target_win_zoom_center;
                        let start_b = app.virtual_image_screen_bounds(app.zoom, app.win_zoom_center);
                        app.menu_anchor_rect = None;
                        app.drag_start_menu_anchor = None;
                        app.drag = MouseDragState {
                            mode: DragMode::EdgeResize(edge),
                            start_screen_x: sx,
                            start_screen_y: sy,
                            start_win_x: app.stage_rect.left,
                            start_win_y: app.stage_rect.top,
                            start_pan_x: 0.0,
                            start_pan_y: 0.0,
                            start_center: app.win_zoom_center,
                            start_bounds: start_b,
                            start_locked_vp: app.locked_viewport,
                        };
                        app.last_lbtn_was_drag = true;
                        SetCapture(hwnd);
                        return LRESULT(0);
                    }
                }

                let mut wr = RECT::default();
                let _ = GetWindowRect(hwnd, &mut wr);
                let sx = wr.left + cx.round() as i32;
                let sy = wr.top + cy.round() as i32;
                app.drag = MouseDragState {
                    mode: DragMode::Pending,
                    start_screen_x: sx,
                    start_screen_y: sy,
                    start_win_x: wr.left,
                    start_win_y: wr.top,
                    start_pan_x: app.pan_x,
                    start_pan_y: app.pan_y,
                    start_center: app.win_zoom_center,
                    start_bounds: [0.0; 4],
                    start_locked_vp: app.locked_viewport,
                };
                SetCapture(hwnd);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let cx = (lparam.0 & 0xFFFF) as i16 as f32;
                let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                app.hover_x = cx;
                app.hover_y = cy;

                if !app.mouse_tracked {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme).is_ok() {
                        app.mouse_tracked = true;
                    }
                }

                if app.drag.mode != DragMode::None {
                    // Coalesce consecutive queued WM_MOUSEMOVE packets WITHOUT ever jumping over WM_LBUTTONUP / button events!
                    let mut latest_wp = wparam;
                    let mut latest_lp = lparam;
                    let mut next_m = MSG::default();
                    while PeekMessageW(&mut next_m, hwnd, WM_MOUSEMOVE, WM_LBUTTONDBLCLK, PM_NOREMOVE).as_bool() {
                        if next_m.message != WM_MOUSEMOVE {
                            break;
                        }
                        let _ = PeekMessageW(&mut next_m, hwnd, WM_MOUSEMOVE, WM_MOUSEMOVE, PM_REMOVE);
                        latest_wp = next_m.wParam;
                        latest_lp = next_m.lParam;
                    }

                    if (latest_wp.0 & MK_LBUTTON_MASK) == 0 {
                        app.drag.mode = DragMode::None;
                        let _ = ReleaseCapture();
                        return LRESULT(0);
                    }

                    let lcx = (latest_lp.0 & 0xFFFF) as i16 as i32;
                    let lcy = ((latest_lp.0 >> 16) & 0xFFFF) as i16 as i32;
                    let mut cur_wr0 = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut cur_wr0);
                    let sp = POINT {
                        x: cur_wr0.left + lcx,
                        y: cur_wr0.top + lcy,
                    };
                    let dx = sp.x - app.drag.start_screen_x;
                    let dy = sp.y - app.drag.start_screen_y;

                    if app.drag.mode == DragMode::Pending && (dx.abs() >= 2 || dy.abs() >= 2) {
                        app.last_lbtn_was_drag = true;
                        if app.is_fullscreen {
                            app.drag.mode = DragMode::CanvasPan;
                        } else {
                            app.settle_zoom_envelope_now();
                            app.win_zoom_anim = false;
                            app.zoom_anim_union_bounds = None;
                            app.zoom = app.target_zoom;
                            app.win_zoom_center = app.target_win_zoom_center;
                            app.drag.start_center = app.win_zoom_center;
                            app.drag.start_locked_vp = app.locked_viewport;
                            app.drag_start_menu_anchor = app.menu_anchor_rect;
                            app.drag.mode = DragMode::WindowDrag;
                        }
                    }

                    if let DragMode::EdgeResize(edge) = app.drag.mode {
                        let s = app.dpi_scale() as f64;
                        let min_w = 120.0 * s;
                        let min_h = 80.0 * s;
                        let (iw, ih) = app.effective_image_dims();
                        let iw_f = iw.max(1) as f64;
                        let ih_f = ih.max(1) as f64;
                        let ratio = iw_f / ih_f;

                        let work = get_monitor_work_rect_for_pt(sp.x, sp.y);
                        let mon = get_monitor_full_rect_for_pt(sp.x, sp.y);
                        let work_r = WinRect {
                            left: work.left,
                            top: work.top,
                            right: work.right,
                            bottom: work.bottom,
                        };
                        let mon_r = WinRect {
                            left: mon.left,
                            top: mon.top,
                            right: mon.right,
                            bottom: mon.bottom,
                        };
                        let shift_held = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                        let snap_px = if shift_held { 0.0 } else { 10.0 * s };
                        let [fl, ft, fr, fb] = compute_snapped_resize_rect(
                            app.drag.start_bounds,
                            map_resize_edge(edge),
                            dx as f64,
                            dy as f64,
                            work_r,
                            mon_r,
                            snap_px,
                            Some(ratio),
                            min_w,
                            min_h,
                            iw_f * 32.0,
                            ih_f * 32.0,
                        );
                        let fw = (fr - fl).max(1.0);
                        let fh = (fb - ft).max(1.0);
                        let new_zoom = (fw / iw_f).clamp(0.02, 32.0);
                        app.zoom = new_zoom;
                        app.target_zoom = new_zoom;
                        app.win_zoom_center = (fl + fw * 0.5, ft + fh * 0.5);
                        app.target_win_zoom_center = app.win_zoom_center;
                        app.menu_anchor_rect = None;
                        app.locked_viewport = if app.config.general.keep_window_size_on_switch {
                            Some([fl, ft, fr, fb])
                        } else {
                            None
                        };
                        app.maybe_schedule_svg_reraster();
                        app.needs_redraw = true;
                        return LRESULT(0);
                    }

                    if app.drag.mode == DragMode::CanvasPan {
                        app.pan_x = app.drag.start_pan_x + dx as f64;
                        app.pan_y = app.drag.start_pan_y + dy as f64;
                        app.clamp_pan();
                        app.target_pan_x = app.pan_x;
                        app.target_pan_y = app.pan_y;
                        app.maybe_schedule_svg_reraster();
                        app.needs_redraw = true;
                    } else if app.drag.mode == DragMode::WindowDrag && app.is_stage_mode() {
                        // Zero-SetWindowPos GPU window drag inside Stationary Stage Canvas!
                        let work = get_monitor_work_rect_for_pt(sp.x, sp.y);
                        let mon = get_monitor_full_rect_for_pt(sp.x, sp.y);
                        let stage_target = if app.always_on_top { mon } else { work };
                        app.ensure_stage_on_rect(stage_target);

                        let (iw, ih) = app.effective_image_dims();
                        let img_sw = (iw.max(1) as f64 * app.zoom).max(1.0);
                        let img_sh = (ih.max(1) as f64 * app.zoom).max(1.0);
                        let base_l = app.drag.start_center.0 - img_sw * 0.5;
                        let base_t = app.drag.start_center.1 - img_sh * 0.5;
                        let env_w = img_sw;
                        let env_h = img_sh;
                        let work_w = (work.right - work.left).max(128) as f64;
                        let work_h = (work.bottom - work.top).max(128) as f64;
                        let mon_w = (mon.right - mon.left).max(128) as f64;
                        let span_h = (work.bottom - mon.top).max(128) as f64;
                        let min_vx = 80.0_f64.min(env_w).min(mon_w);
                        let min_vy = 60.0_f64.min(env_h).min(span_h);

                        let mut raw_l = base_l + dx as f64;
                        let mut raw_t = base_t + dy as f64;

                        if env_w <= work_w
                            && env_h <= work_h
                            && (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) == 0
                        {
                            let snap = (8.0 * app.dpi_scale()).round() as i32;
                            let sw_i = env_w.round() as i32;
                            let sh_i = env_h.round() as i32;
                            let rl = raw_l.round() as i32;
                            let rt = raw_t.round() as i32;
                            let snapped = snap_window_rect(
                                WinRect { left: rl, top: rt, right: rl + sw_i, bottom: rt + sh_i },
                                WinRect { left: work.left, top: work.top, right: work.right, bottom: work.bottom },
                                WinRect { left: mon.left, top: mon.top, right: mon.right, bottom: mon.bottom },
                                snap,
                            );
                            raw_l = snapped.left as f64;
                            raw_t = snapped.top as f64;
                        }

                        let min_l = mon.left as f64 - env_w + min_vx;
                        let max_l = (mon.right as f64 - min_vx).max(min_l);
                        let min_t = mon.top as f64 - env_h + min_vy;
                        let bot_lim = if app.always_on_top { mon.bottom } else { work.bottom };
                        let max_t = (bot_lim as f64 - min_vy).max(min_t);
                        let fl = raw_l.clamp(min_l, max_l);
                        let ft = raw_t.clamp(min_t, max_t);

                        let applied_dx = fl - base_l;
                        let applied_dy = ft - base_t;
                        let new_center = (
                            app.drag.start_center.0 + applied_dx,
                            app.drag.start_center.1 + applied_dy,
                        );
                        if (new_center.0 - app.win_zoom_center.0).abs() > 0.05
                            || (new_center.1 - app.win_zoom_center.1).abs() > 0.05
                        {
                            app.win_zoom_center = new_center;
                            app.target_win_zoom_center = new_center;
                            if let Some([sl, st, sr, sb]) = app.drag.start_locked_vp {
                                app.locked_viewport = Some([
                                    sl + applied_dx,
                                    st + applied_dy,
                                    sr + applied_dx,
                                    sb + applied_dy,
                                ]);
                            }
                            if let Some([ml, mt, mr, mb]) = app.drag_start_menu_anchor {
                                app.menu_anchor_rect = Some([
                                    ml + applied_dx,
                                    mt + applied_dy,
                                    mr + applied_dx,
                                    mb + applied_dy,
                                ]);
                            }
                            if app.prefs.is_some() {
                                let vis = app.visible_client_rect();
                                if let Some(ref mut p) = app.prefs {
                                    p.set_anchor_rect(Some(vis));
                                }
                            }
                            if app.always_on_top
                                && (ft + env_h) > work.bottom as f64
                                && is_window_below_shell_tray(hwnd)
                            {
                                app.apply_topmost_zorder(true);
                            }
                            app.maybe_schedule_svg_reraster();
                            app.needs_redraw = true;
                        }
                    } else if app.drag.mode == DragMode::WindowDrag {
                        // Unified overflow-pan + unrestricted window translation:
                        // - Normal images <= 4096px: max_px = max_py = 0 -> 100% direct window move!
                        // - Ultra-long/giant images > 4096px: decomposes total screen-space image origin into
                        //   `(win_origin, pan)` via `decompose_oversized_axis` so top/bottom NEVER clip inside an offset window!
                        let (sw_f, sh_f, max_px, max_py) = if app.current_image.is_some()
                            && app.prefs.is_none()
                            && app.wallpaper_crop.is_none()
                        {
                            let (iw, ih) = app.effective_image_dims();
                            let sw = iw as f64 * app.zoom;
                            let sh = ih as f64 * app.zoom;
                            (
                                sw,
                                sh,
                                ((sw - app.client_w as f64) * 0.5).max(0.0),
                                ((sh - app.client_h as f64) * 0.5).max(0.0),
                            )
                        } else {
                            (app.client_w as f64, app.client_h as f64, 0.0, 0.0)
                        };

                        let work = get_monitor_work_rect_for_pt(sp.x, sp.y);
                        let mon = get_monitor_full_rect_for_pt(sp.x, sp.y);
                        let mon_w = (mon.right - mon.left).max(128);
                        let bot_lim = if app.always_on_top { mon.bottom } else { work.bottom };
                        let span_h = (bot_lim - mon.top).max(128);
                        let min_vx = 80.min(app.client_w).min(mon_w);
                        let min_vy = 60.min(app.client_h).min(span_h);
                        let min_win_x = mon.left - app.client_w + min_vx;
                        let max_win_x = (mon.right - min_vx).max(min_win_x);
                        let min_win_y = mon.top - app.client_h + min_vy;
                        let max_win_y = (bot_lim - min_vy).max(min_win_y);

                        let (raw_left, new_px) = if max_px > 0.5 {
                            let desired_img_l =
                                app.drag.start_win_x as f64 + (app.drag.start_pan_x - max_px) + dx as f64;
                            let pref_x = work.left + ((work.right - work.left) - app.client_w) / 2;
                            decompose_oversized_axis(
                                desired_img_l,
                                sw_f,
                                app.client_w,
                                pref_x,
                                min_win_x,
                                max_win_x,
                            )
                        } else {
                            (app.drag.start_win_x + dx, 0.0)
                        };

                        let (raw_top, new_py) = if max_py > 0.5 {
                            let desired_img_t =
                                app.drag.start_win_y as f64 + (app.drag.start_pan_y - max_py) + dy as f64;
                            let pref_y = work.top + ((work.bottom - work.top) - app.client_h) / 2;
                            decompose_oversized_axis(
                                desired_img_t,
                                sh_f,
                                app.client_h,
                                pref_y,
                                min_win_y,
                                max_win_y,
                            )
                        } else {
                            (app.drag.start_win_y + dy, 0.0)
                        };

                        let pan_changed = (new_px - app.pan_x).abs() > 0.05 || (new_py - app.pan_y).abs() > 0.05;
                        if pan_changed {
                            app.pan_x = new_px;
                            app.pan_y = new_py;
                            app.target_pan_x = new_px;
                            app.target_pan_y = new_py;
                            app.maybe_schedule_svg_reraster();
                        }

                        let mut target_rc = WinRect {
                            left: raw_left,
                            top: raw_top,
                            right: raw_left + app.client_w,
                            bottom: raw_top + app.client_h,
                        };
                        if max_px <= 0.5
                            && max_py <= 0.5
                            && (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) == 0
                        {
                            let snap = (8.0 * app.dpi_scale()).round() as i32;
                            target_rc = snap_window_rect(
                                target_rc,
                                WinRect { left: work.left, top: work.top, right: work.right, bottom: work.bottom },
                                WinRect { left: mon.left, top: mon.top, right: mon.right, bottom: mon.bottom },
                                snap,
                            );
                        }
                        let final_x = target_rc.left.clamp(min_win_x, max_win_x);
                        let final_y = target_rc.top.clamp(min_win_y, max_win_y);

                        let mut cur_wr = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut cur_wr);
                        let moved = final_x != cur_wr.left || final_y != cur_wr.top;
                        if moved {
                            app.set_window_pos_guarded(
                                None,
                                final_x,
                                final_y,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
                            );
                        }
                        let oversized_overlay = (app.client_w > (work.right - work.left)
                            || app.client_h > (work.bottom - work.top))
                            && (app.show_osd
                                || app.playlist_visible
                                || app.top_osc_spring.val > 0.005
                                || app.bot_osc_spring.val > 0.005);
                        if pan_changed || (moved && oversized_overlay) {
                            app.needs_redraw = true;
                        }
                    }
                    return LRESULT(0);
                }

                if app.wallpaper_crop.is_some() {
                    if app.wallpaper_crop.as_mut().unwrap().on_mouse_move(cx, cy) {
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }

                if app.prefs.is_some() {
                    let (changed, live_cfg) = {
                        let prefs = app.prefs.as_mut().unwrap();
                        let ch = prefs.on_mouse_move(cx, cy);
                        let cfg = if ch { prefs.take_live_preview() } else { None };
                        (ch, cfg)
                    };
                    if let Some(cfg) = live_cfg {
                        app.apply_config_live(cfg, false);
                    }
                    if changed {
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }

                if app.scrubbing {
                    // Coalesce consecutive WM_MOUSEMOVE events without jumping over WM_LBUTTONUP!
                    let mut latest_wp = wparam;
                    let mut latest_lp = lparam;
                    let mut next_m = MSG::default();
                    while PeekMessageW(&mut next_m, hwnd, WM_MOUSEMOVE, WM_LBUTTONDBLCLK, PM_NOREMOVE).as_bool() {
                        if next_m.message != WM_MOUSEMOVE {
                            break;
                        }
                        let _ = PeekMessageW(&mut next_m, hwnd, WM_MOUSEMOVE, WM_MOUSEMOVE, PM_REMOVE);
                        latest_wp = next_m.wParam;
                        latest_lp = next_m.lParam;
                    }
                    if (latest_wp.0 & MK_LBUTTON_MASK) == 0 {
                        app.finish_scrub();
                        let _ = ReleaseCapture();
                        return LRESULT(0);
                    }
                    let lcx = (latest_lp.0 & 0xFFFF) as i16 as f32;
                    let mut cur_wr = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut cur_wr);
                    let sx = cur_wr.left as f32 + lcx;
                    let t = if let Some(anc) = app.scrub_anchor {
                        let track_w = (anc.track_screen_r - anc.track_screen_l).max(1.0);
                        ((sx - anc.track_screen_l) / track_w).clamp(0.0, 1.0)
                    } else {
                        let (sl, sr) = {
                            let osc = app.make_osc_view();
                            scrub_track_bounds(&osc)
                        };
                        let track_w = (sr - sl).max(1.0);
                        ((lcx - sl) / track_w).clamp(0.0, 1.0)
                    };
                    app.hover_x = lcx;
                    app.hover_hit = OscHit::ScrubBar(t);
                    let prev_idx = app.library.as_ref().map(|l| l.current_index());
                    let prev_frame = app.current_frame_idx;
                    app.scrub_to(t);
                    let cur_idx = app.library.as_ref().map(|l| l.current_index());
                    if cur_idx == prev_idx && app.current_frame_idx == prev_frame {
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }

                if app.playlist_dragging_scroll {
                    let osc = app.make_osc_view();
                    if let Some((t_top, t_bot, max_sc)) = playlist_scrollbar_metrics(&osc) {
                        let t = ((cy - t_top) / (t_bot - t_top).max(1.0)).clamp(0.0, 1.0);
                        let target = (t * max_sc as f32).clamp(0.0, max_sc as f32);
                        app.playlist_scroll_spring.snap(target);
                        app.playlist_scroll = target.round() as i32;
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }

                if let Some(mut dd) = app.dock_drag {
                    if (wparam.0 & MK_LBUTTON_MASK) == 0 {
                        app.dock_drag = None;
                        app.pressed_hit = OscHit::None;
                        let _ = ReleaseCapture();
                        return LRESULT(0);
                    }
                    let s = app.dpi_scale();
                    if !dd.moved && (cx - dd.start_cx).abs() >= 6.0 * s {
                        dd.moved = true;
                        app.pressed_hit = OscHit::None;
                    }
                    if dd.moved {
                        let metrics = {
                            let osc = app.make_osc_view();
                            dock_metrics(&osc)
                        };
                        if let Some((_, _, _, _, base_slot, min_sc, max_sc, is_cyc, _)) = metrics {
                            let now = Instant::now();
                            let dt = now.duration_since(dd.last_t).as_secs_f32().max(0.001);
                            let step_u = -(cx - dd.last_cx) / base_slot.max(1.0);
                            dd.vel_est = dd.vel_est * 0.45 + (step_u / dt) * 0.55;
                            dd.last_cx = cx;
                            dd.last_t = now;
                            let raw_pos = dd.start_scroll - (cx - dd.start_cx) / base_slot.max(1.0);
                            app.dock_scroll_pos = if is_cyc {
                                raw_pos
                            } else {
                                raw_pos.clamp(min_sc, max_sc)
                            };
                            if let Some(ref lib) = app.library {
                                let n = lib.len().max(1) as isize;
                                let focus = (app.dock_scroll_pos.floor() as isize).rem_euclid(n) as usize;
                                lib.set_thumb_focus(focus);
                            }
                            let new_hit = {
                                let osc = app.make_osc_view();
                                osc_hit_test(&osc, cx, cy)
                            };
                            app.hover_hit = new_hit;
                            app.needs_redraw = true;
                        }
                    }
                    app.dock_drag = Some(dd);
                    return LRESULT(0);
                }

                // Independent Top / Bottom hover-zone update (ZERO hover-magnification wobble on Dock!)
                let osc_vis_changed = app.update_osc_hover_zones(cx, cy);
                let new_hit = {
                    let osc = app.make_osc_view();
                    osc_hit_test(&osc, cx, cy)
                };
                let hit_changed = new_hit != app.hover_hit || matches!(new_hit, OscHit::ScrubBar(_));
                app.hover_hit = new_hit;
                app.sync_dock_tip_hover(new_hit);
                if hit_changed {
                    app.sync_hit_spring_targets();
                }
                if app.top_osc_visible || app.bot_osc_visible {
                    app.reset_osc_hide_timer();
                }
                if osc_vis_changed || hit_changed {
                    app.needs_redraw = true;
                }
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                app.mouse_tracked = false;
                if let Some(ref mut prefs) = app.prefs {
                    prefs.on_mouse_leave();
                    app.needs_redraw = true;
                    return LRESULT(0);
                }
                app.hover_hit = OscHit::None;
                app.reset_dock_tip(false);
                app.sync_hit_spring_targets();
                if app.current_image.is_some() && !app.scrubbing && app.dock_drag.is_none() {
                    app.set_top_osc_visible(false);
                    app.set_bot_osc_visible(false);
                    let _ = KillTimer(hwnd, TIMER_OSC_HIDE_ID);
                }
                app.needs_redraw = true;
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                if matches!(app.drag.mode, DragMode::WindowDrag | DragMode::EdgeResize(_)) {
                    app.last_lbtn_was_drag = true;
                    app.drag.mode = DragMode::None;
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
                if app.wallpaper_crop.is_some() {
                    if app.wallpaper_crop.as_mut().unwrap().on_lbutton_up() {
                        let _ = ReleaseCapture();
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }
                if app.prefs.is_some() {
                    let cx = (lparam.0 & 0xFFFF) as i16 as f32;
                    let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    let (outcome, capturing) = {
                        let p = app.prefs.as_mut().unwrap();
                        let out = p.on_lbutton_up(cx, cy);
                        (out, p.is_capturing_pointer())
                    };
                    if !capturing {
                        let _ = ReleaseCapture();
                    }
                    app.handle_prefs_outcome(outcome);
                    return LRESULT(0);
                }
                if let Some(dd) = app.dock_drag.take() {
                    app.pressed_hit = OscHit::None;
                    let _ = ReleaseCapture();
                    if dd.moved {
                        let lib_len = app.library.as_ref().map(|l| l.len()).unwrap_or(0);
                        if dd.last_t.elapsed() < Duration::from_millis(90)
                            && dd.vel_est.abs() > 1.2
                            && lib_len > 1
                        {
                            let max_v = dock_max_safe_vel(lib_len);
                            app.dock_scroll_vel = dd.vel_est.clamp(-max_v, max_v);
                        } else if lib_len > 1 {
                            let len = lib_len;
                            let is_cyc = app.config.general.loop_folder;
                            let nearest_k = if is_cyc {
                                (app.dock_scroll_pos - 0.5).round() as isize
                            } else {
                                (app.dock_scroll_pos - 0.5).round().clamp(0.0, (len - 1) as f32) as isize
                            };
                            app.dock_scroll_vel = 0.0;
                            app.dock_scroll_target = Some(nearest_k as f32 + 0.5);
                            let idx = nearest_k.rem_euclid(len as isize) as usize;
                            if app.library.as_ref().map(|l| l.current_index() != idx).unwrap_or(false) {
                                let fast_img = app
                                    .library
                                    .as_mut()
                                    .and_then(|lib| lib.switch_to_progressive(idx, 0, false));
                                if let Some(img) = fast_img {
                                    app.apply_loaded_image(img);
                                } else {
                                    app.update_window_title();
                                }
                            }
                        }
                        app.needs_redraw = true;
                    } else if let Some(idx) = dd.pressed_item {
                        app.handle_osc_click(OscHit::ThumbDockItem(idx));
                    }
                    return LRESULT(0);
                }
                if app.scrubbing {
                    app.finish_scrub();
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
                if app.playlist_dragging_scroll {
                    app.playlist_dragging_scroll = false;
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
                if app.pressed_hit != OscHit::None {
                    let pressed = app.pressed_hit;
                    app.pressed_hit = OscHit::None;
                    app.sync_hit_spring_targets();
                    let _ = ReleaseCapture();
                    let cx = (lparam.0 & 0xFFFF) as i16 as f32;
                    let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    let cur_hit = {
                        let osc = app.make_osc_view();
                        osc_hit_test(&osc, cx, cy)
                    };
                    if cur_hit == pressed {
                        app.handle_osc_click(pressed);
                    } else {
                        app.redraw();
                    }
                    return LRESULT(0);
                }
                let was_pending = app.drag.mode == DragMode::Pending;
                let was_active_drag = matches!(app.drag.mode, DragMode::WindowDrag | DragMode::CanvasPan);
                app.drag.mode = DragMode::None;
                if was_active_drag {
                    app.last_lbtn_was_drag = true;
                } else if was_pending {
                    app.last_lbtn_was_drag = false;
                }
                let _ = ReleaseCapture();
                if was_pending {
                    // Clicking blank image area auto-dismisses open OSD info card and/or File List drawer!
                    if app.playlist_visible || app.show_osd {
                        app.playlist_visible = false;
                        app.playlist_spring.target = 0.0;
                        app.show_osd = false;
                        app.osd_spring.target = 0.0;
                        app.needs_redraw = true;
                        return LRESULT(0);
                    }
                    let act = app.config.mouse.left_click;
                    app.perform_action(act);
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                if app.wallpaper_crop.is_some() {
                    let cx = (lparam.0 & 0xFFFF) as i16 as f32;
                    let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    if app.wallpaper_crop.as_mut().unwrap().on_lbutton_dblclk(cx, cy) {
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }
                if app.prefs.is_some() {
                    return LRESULT(0);
                }
                let cx = (lparam.0 & 0xFFFF) as i16 as f32;
                let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let hit = {
                    let osc = app.make_osc_view();
                    osc_hit_test(&osc, cx, cy)
                };
                // Rapid double-click on repeatable OSC buttons (Prev/Next/Rotate/etc.) must NEVER drop the 2nd click!
                if matches!(
                    hit,
                    OscHit::BtnPrev
                        | OscHit::BtnNext
                        | OscHit::BtnRotateCw
                        | OscHit::BtnDelete
                        | OscHit::BtnPlayPause
                        | OscHit::BtnActual100
                        | OscHit::BtnOsd
                        | OscHit::BtnPlaylist
                        | OscHit::BtnPin
                ) {
                    app.pressed_hit = hit;
                    app.hover_hit = hit;
                    app.sync_hit_spring_targets();
                    SetCapture(hwnd);
                    app.redraw();
                    return LRESULT(0);
                }
                if !matches!(hit, OscHit::None | OscHit::TopTitleDrag) {
                    return LRESULT(0);
                }
                // Rapid multi-stroke flick-dragging from the same screen spot within Win32's double-click window
                // fires WM_LBUTTONDBLCLK after the first drag stroke; treat it as a fresh drag press, not double-click!
                if app.last_lbtn_was_drag {
                    app.last_lbtn_was_drag = false;
                    if hit == OscHit::TopTitleDrag && !app.is_fullscreen {
                        app.begin_custom_window_drag(Some((cx, cy)));
                        return LRESULT(0);
                    }
                    let mut wr = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut wr);
                    let sx = wr.left + cx.round() as i32;
                    let sy = wr.top + cy.round() as i32;
                    app.drag = MouseDragState {
                        mode: DragMode::Pending,
                        start_screen_x: sx,
                        start_screen_y: sy,
                        start_win_x: wr.left,
                        start_win_y: wr.top,
                        start_pan_x: app.pan_x,
                        start_pan_y: app.pan_y,
                        start_center: app.win_zoom_center,
                        start_bounds: [0.0; 4],
                        start_locked_vp: app.locked_viewport,
                    };
                    SetCapture(hwnd);
                    return LRESULT(0);
                }
                app.drag.mode = DragMode::None;
                let _ = ReleaseCapture();
                let act = app.config.mouse.left_double_click;
                app.perform_action(act);
            }
            return LRESULT(0);
        }
        WM_MBUTTONUP => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let act = app.config.mouse.middle_click;
                app.perform_action(act);
            }
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                if app.wallpaper_crop.is_some() {
                    app.close_wallpaper_crop();
                    return LRESULT(0);
                }
                if let Some(ref mut prefs) = app.prefs {
                    let cx = (lparam.0 & 0xFFFF) as i16 as f32;
                    let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    if prefs.on_rbutton_up(cx, cy) {
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }
                if app.zoom_envelope_active {
                    let cx = (lparam.0 & 0xFFFF) as i16 as f32;
                    let cy = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    let [vl, vt, vr, vb] = app.visible_client_rect();
                    let inside = cx >= vl && cx <= vr && cy >= vt && cy <= vb;
                    app.settle_zoom_envelope_now();
                    if !inside {
                        return LRESULT(0);
                    }
                }
                let act = app.config.mouse.right_click;
                app.perform_action(act);
            }
            return LRESULT(0);
        }
        WM_XBUTTONUP => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let btn = ((wparam.0 >> 16) & 0xFFFF) as u16;
                let act = if btn == XBUTTON2_ID {
                    app.config.resolve_side_up()
                } else if btn == XBUTTON1_ID {
                    app.config.resolve_side_down()
                } else {
                    Action::None
                };
                app.perform_action(act);
            }
            return LRESULT(1);
        }
        WM_MOUSEWHEEL => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut wr = RECT::default();
                let _ = GetWindowRect(hwnd, &mut wr);
                let cx = (sx - wr.left) as f32;
                let cy = (sy - wr.top) as f32;

                if let Some(ref mut wp) = app.wallpaper_crop {
                    if wp.on_mouse_wheel(cx, cy, delta) {
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }

                if let Some(ref mut prefs) = app.prefs {
                    if prefs.on_mouse_wheel(cx, cy, delta) {
                        app.needs_redraw = true;
                    }
                    return LRESULT(0);
                }

                // Scroll inside F6 playlist drawer if hovering it (with smooth spring scroll!)
                if app.playlist_visible {
                    let osc = app.make_osc_view();
                    if matches!(
                        osc_hit_test(&osc, cx, cy),
                        OscHit::PlaylistHeader
                            | OscHit::BtnClosePlaylist
                            | OscHit::PlaylistItem(_)
                            | OscHit::PlaylistScrollbar(_)
                    ) {
                        let max_scroll = playlist_scrollbar_metrics(&osc)
                            .map(|(_, _, m)| m as f32)
                            .unwrap_or_else(|| app.playlist_names.len().saturating_sub(4) as f32);
                        let step_rows = -(delta as f32 / 120.0) * 3.0;
                        app.playlist_scroll_spring.target =
                            (app.playlist_scroll_spring.target + step_rows).clamp(0.0, max_scroll);
                        app.playlist_scroll = app.playlist_scroll_spring.target.round() as i32;
                        app.redraw();
                        return LRESULT(0);
                    }
                }

                // Hovering the macOS Thumbnail Dock + scrolling mouse wheel automatically switches photos!
                if app.current_image.is_some() && app.bot_osc_spring.val > 0.05 {
                    let over_dock = {
                        let osc = app.make_osc_view();
                        is_in_thumb_dock_hover_band(&osc, cx, cy)
                            || matches!(
                                osc_hit_test(&osc, cx, cy),
                                OscHit::ThumbDockItem(_) | OscHit::ThumbDockBg
                            )
                    };
                    if over_dock {
                        app.step_dock_wheel_photo(delta, false);
                        return LRESULT(0);
                    }
                }

                // Windows 11 Precision Touchpad native two-finger pinch-to-zoom sends fractional WM_MOUSEWHEEL with MK_CONTROL!
                let ctrl_held = (wparam.0 & MK_CONTROL_MASK) != 0;
                if ctrl_held && app.current_image.is_some() {
                    let factor = 1.003_f64.powf(delta as f64);
                    app.zoom_by_factor_at_screen_pt(factor, sx, sy);
                    return LRESULT(0);
                }

                let act = if delta > 0 {
                    app.config.mouse.wheel_up
                } else {
                    app.config.mouse.wheel_down
                };
                let step = app.config.general.zoom_step.clamp(1.05, 1.5);
                let notches = (delta as f64 / 120.0).abs().clamp(0.15, 4.0);
                match act {
                    Action::ZoomIn => app.zoom_by_factor_at_screen_pt(step.powf(notches), sx, sy),
                    Action::ZoomOut => app.zoom_by_factor_at_screen_pt(step.powf(-notches), sx, sy),
                    other => app.perform_action(other),
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEHWHEEL => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                if app.prefs.is_none() && app.current_image.is_some() && app.bot_osc_spring.val > 0.05 {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                    let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let mut wr = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut wr);
                    let cx = (sx - wr.left) as f32;
                    let cy = (sy - wr.top) as f32;
                    let over_dock = {
                        let osc = app.make_osc_view();
                        is_in_thumb_dock_hover_band(&osc, cx, cy)
                            || matches!(
                                osc_hit_test(&osc, cx, cy),
                                OscHit::ThumbDockItem(_) | OscHit::ThumbDockBg
                            )
                    };
                    if over_dock {
                        app.step_dock_wheel_photo(delta, true);
                        return LRESULT(0);
                    }
                }
            }
            return LRESULT(0);
        }
        WM_POINTERDOWN | WM_POINTERUPDATE => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let pid = (wparam.0 & 0xFFFF) as u32;
                let mut info = POINTER_INFO::default();
                if GetPointerInfo(pid, &mut info).is_ok() && info.pointerType == PT_TOUCH {
                    if app.current_image.is_some() && app.prefs.is_none() && app.wallpaper_crop.is_none() {
                        let pt = (
                            info.ptPixelLocation.x as f64,
                            info.ptPixelLocation.y as f64,
                        );
                        app.touch_points.insert(pid, pt);
                        if app.touch_points.len() == 2 {
                            let mut vals = app.touch_points.values();
                            if let (Some(&p1), Some(&p2)) = (vals.next(), vals.next()) {
                                let dist = ((p2.0 - p1.0).hypot(p2.1 - p1.1)).max(8.0);
                                let mx = (p1.0 + p2.0) * 0.5;
                                let my = (p1.1 + p2.1) * 0.5;
                                if let Some((prev_d, prev_mx, prev_my)) = app.touch_pinch_prev {
                                    let ratio = (dist / prev_d.max(8.0)).clamp(0.75, 1.35);
                                    let dx = mx - prev_mx;
                                    let dy = my - prev_my;
                                    if (ratio - 1.0).abs() > 0.002 {
                                        app.zoom_by_factor_at_screen_pt(
                                            ratio,
                                            mx.round() as i32,
                                            my.round() as i32,
                                        );
                                    }
                                    if dx.hypot(dy) > 0.5 {
                                        if app.is_stage_mode() {
                                            app.win_zoom_center.0 += dx;
                                            app.win_zoom_center.1 += dy;
                                            app.target_win_zoom_center.0 += dx;
                                            app.target_win_zoom_center.1 += dy;
                                        } else {
                                            app.pan_x += dx;
                                            app.pan_y += dy;
                                            app.target_pan_x += dx;
                                            app.target_pan_y += dy;
                                        }
                                        app.needs_redraw = true;
                                    }
                                }
                                app.touch_pinch_prev = Some((dist, mx, my));
                            }
                            return LRESULT(0);
                        } else {
                            app.touch_pinch_prev = None;
                        }
                    }
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_POINTERUP | WM_POINTERCAPTURECHANGED => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let pid = (wparam.0 & 0xFFFF) as u32;
                app.touch_points.remove(&pid);
                if app.touch_points.len() < 2 {
                    app.touch_pinch_prev = None;
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_APP_ASYNC_READY => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                if app
                    .prefs
                    .as_ref()
                    .map(|p| p.take_update_exit_ready())
                    .unwrap_or(false)
                {
                    app.handle_prefs_outcome(PrefsOutcome::StartUpdateAndExit);
                    return LRESULT(0);
                }
                let _ = app.consume_ready_async_switch();
                let _ = app.consume_ready_svg_patch();
                if app.prefs.is_some() || app.bot_osc_spring.val > 0.004 || app.needs_redraw {
                    app.needs_redraw = true;
                }
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let vk = (wparam.0 & 0xFFFF) as u16;
                if app.wallpaper_crop.is_some() {
                    let outcome = app.wallpaper_crop.as_mut().unwrap().on_key_down(vk);
                    app.handle_wallpaper_outcome(outcome);
                    return LRESULT(0);
                }
                if app.prefs.is_some() {
                    let outcome = app.prefs.as_mut().unwrap().on_key_down(vk);
                    app.handle_prefs_outcome(outcome);
                    return LRESULT(0);
                }
                // Smart Esc: dismiss open overlays (OSD / File List) before exiting Zero!
                if vk == VK_ESCAPE.0 && (app.show_osd || app.playlist_visible) {
                    app.show_osd = false;
                    app.osd_spring.target = 0.0;
                    app.playlist_visible = false;
                    app.playlist_spring.target = 0.0;
                    app.needs_redraw = true;
                    return LRESULT(0);
                }
                let act = resolve_keyboard_action(&app.config, vk);
                app.perform_action(act);
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                if wparam.0 == TIMER_ANIM_ID {
                    app.stop_anim_timer();
                    app.step_anim_frame(1);
                    app.schedule_anim_timer();
                } else if wparam.0 == TIMER_OSC_HIDE_ID {
                    let _ = KillTimer(hwnd, TIMER_OSC_HIDE_ID);
                    if app.current_image.is_some() && app.hover_hit == OscHit::None && app.pressed_hit == OscHit::None {
                        app.set_top_osc_visible(false);
                        app.set_bot_osc_visible(false);
                        app.reset_dock_tip(false);
                        app.needs_redraw = true;
                    }
                } else if wparam.0 == TIMER_DOCK_TIP_ID {
                    let _ = KillTimer(hwnd, TIMER_DOCK_TIP_ID);
                    if app.current_image.is_some()
                        && app.bot_osc_visible
                        && app.dock_drag.is_none()
                        && !app.scrubbing
                        && app.prefs.is_none()
                        && app.wallpaper_crop.is_none()
                    {
                        if let (OscHit::ThumbDockItem(idx), Some(hidx)) =
                            (app.hover_hit, app.dock_tip_hover_idx)
                        {
                            if idx == hidx {
                                app.dock_tip_shown_idx = Some(idx);
                                app.dock_tip_target = 1.0;
                                app.needs_redraw = true;
                            }
                        }
                    }
                } else if wparam.0 == TIMER_MODAL_ANIM_ID {
                    // Keeps dynamic wallpaper flowing continuously during DWM window move & right-click menu!
                    if app.is_dynamic_wallpaper_live() && !IsIconic(hwnd).as_bool() {
                        let now = Instant::now();
                        let dt = now.duration_since(app.modal_last_tick).as_secs_f32().clamp(0.001, 0.05);
                        app.modal_last_tick = now;
                        app.ambient_phase += dt;
                        app.redraw_with_sync(0);
                    }
                } else if wparam.0 == TIMER_ZOOM_SETTLE_ID {
                    if app.win_zoom_anim {
                        let _ = SetTimer(hwnd, TIMER_ZOOM_SETTLE_ID, 120, None);
                    } else if !app.closing && !app.in_sizemove {
                        app.settle_zoom_envelope_now();
                    } else {
                        app.cancel_zoom_settle_timer();
                    }
                } else if wparam.0 == TIMER_SELFTEST_CLOSE_ID {
                    let _ = KillTimer(hwnd, TIMER_SELFTEST_CLOSE_ID);
                    app.closing = true;
                    let _ = DestroyWindow(hwnd);
                } else if wparam.0 == TIMER_TOPMOST_HEAL_ID {
                    let _ = KillTimer(hwnd, TIMER_TOPMOST_HEAL_ID);
                    if app.always_on_top
                        && !TOPMOST_SUSPENDED.load(Ordering::SeqCst)
                        && !IsIconic(hwnd).as_bool()
                    {
                        let has_tm =
                            (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize) != 0;
                        if !has_tm {
                            app.apply_topmost_zorder(true);
                        }
                    }
                }
            }
            return LRESULT(0);
        }
        WM_DROPFILES => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                let hdrop = HDROP(wparam.0 as *mut _);
                let len = DragQueryFileW(hdrop, 0, None);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, 0, Some(&mut buf));
                    let path = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
                    app.open_new_file(&path);
                }
                DragFinish(hdrop);
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                if let Some(ref mut wp) = app.wallpaper_crop {
                    let _ = wp.on_lbutton_up();
                }
                app.drag.mode = DragMode::None;
                app.dock_drag = None;
                if app.scrubbing {
                    app.finish_scrub();
                }
                app.playlist_dragging_scroll = false;
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            if !ptr.is_null() {
                let app = &mut *ptr;
                app.closing = true;
                app.save_window_memory_if_needed();
            }
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            set_window_non_rude(hwnd, false);
            if !ptr.is_null() {
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Disable Windows 11 DWM drop shadows and system rounded-corner clipping for pure pixel-exact rendering.
unsafe fn apply_shadowless_win11_style(hwnd: HWND) {
    let policy = DWMNCRP_DISABLED.0;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_NCRENDERING_POLICY,
        &policy as *const _ as *const _,
        std::mem::size_of::<i32>() as u32,
    );
    let corner = DWMWCP_DONOTROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const _ as *const _,
        std::mem::size_of_val(&corner) as u32,
    );
    let dark: i32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark as *const _ as *const _,
        std::mem::size_of::<i32>() as u32,
    );
}

unsafe fn apply_window_opacity(hwnd: HWND, opacity_pct: u8) {
    let pct = opacity_pct.clamp(30, 100);
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if pct >= 100 {
        if (ex & WS_EX_LAYERED.0 as isize) != 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
        }
    } else {
        if (ex & WS_EX_LAYERED.0 as isize) == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        }
        let alpha = ((pct as u32 * 255) / 100).clamp(60, 255) as u8;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
    }
}

fn get_dpi_scale_for_pt(x: i32, y: i32, fallback_hwnd: HWND) -> f32 {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut dx = 0u32;
        let mut dy = 0u32;
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 96 {
            (dx as f32 / 96.0).clamp(1.0, 2.5)
        } else {
            (GetDpiForWindow(fallback_hwnd).max(96) as f32 / 96.0).clamp(1.0, 2.5)
        }
    }
}

fn get_monitor_work_rect_for_pt(x: i32, y: i32) -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            get_cursor_monitor_work_rect()
        }
    }
}

fn get_monitor_full_rect_for_pt(x: i32, y: i32) -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            get_cursor_monitor_work_rect()
        }
    }
}

fn get_cursor_monitor_work_rect() -> RECT {
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        }
    }
}

fn get_window_monitor_work_rect(hwnd: HWND) -> RECT {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            get_cursor_monitor_work_rect()
        }
    }
}

fn get_window_monitor_full_rect(hwnd: HWND) -> RECT {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            get_cursor_monitor_work_rect()
        }
    }
}

pub fn copy_text_to_clipboard_pub(hwnd: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, windows::Win32::Foundation::HANDLE(hmem.0));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Temporarily suspend `WS_EX_TOPMOST` on `hwnd` across any Win32 modal dialog
/// (`GetOpenFileNameW`, `GetSaveFileNameW`, `IFileOpenDialog`, `ChooseColorW`) so the
/// dialog neither inherits topmost onto Explorer/COM hosts nor gets buried behind Zero.
pub(crate) fn with_hwnd_topmost_suspended<T>(hwnd: HWND, f: impl FnOnce() -> T) -> T {
    if TOPMOST_SUSPENDED.swap(true, Ordering::SeqCst) {
        return f();
    }
    let was_topmost = unsafe {
        !hwnd.0.is_null()
            && (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & (WS_EX_TOPMOST.0 as isize)) != 0
    };
    if was_topmost {
        IN_PROGRAMMATIC_RESIZE.store(true, Ordering::SeqCst);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        IN_PROGRAMMATIC_RESIZE.store(false, Ordering::SeqCst);
    }
    let out = f();
    TOPMOST_SUSPENDED.store(false, Ordering::SeqCst);
    if was_topmost {
        IN_PROGRAMMATIC_RESIZE.store(true, Ordering::SeqCst);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        IN_PROGRAMMATIC_RESIZE.store(false, Ordering::SeqCst);
    }
    out
}

pub fn open_image_file_dialog(hwnd: HWND, lang: UiLang) -> Option<PathBuf> {
    with_hwnd_topmost_suspended(hwnd, || open_file_dialog(hwnd, lang))
}

pub fn open_config_file_dialog(hwnd: HWND, lang: UiLang) -> Option<PathBuf> {
    with_hwnd_topmost_suspended(hwnd, || {
        let loc = strings(lang);
        let filter: Vec<u16> = format!(
            "{}\0*.toml\0{}\0*.*\0\0",
            loc.dlg_filter_config, loc.dlg_filter_all
        )
        .encode_utf16()
        .collect();
        let title: Vec<u16> = format!("{}\0", loc.dlg_import_title).encode_utf16().collect();
        let mut file_buf = vec![0u16; 32768];
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
            ..Default::default()
        };
        unsafe {
            if GetOpenFileNameW(&mut ofn).as_bool() {
                let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
                Some(PathBuf::from(OsString::from_wide(&file_buf[..end])))
            } else {
                None
            }
        }
    })
}

pub fn save_config_file_dialog(hwnd: HWND, lang: UiLang) -> Option<PathBuf> {
    with_hwnd_topmost_suspended(hwnd, || {
        let loc = strings(lang);
        let filter: Vec<u16> = format!(
            "{}\0*.toml\0{}\0*.*\0\0",
            loc.dlg_filter_config, loc.dlg_filter_all
        )
        .encode_utf16()
        .collect();
        let title: Vec<u16> = format!("{}\0", loc.dlg_export_title).encode_utf16().collect();
        let def_ext: Vec<u16> = "toml\0".encode_utf16().collect();
        let mut file_buf = vec![0u16; 32768];
        let default_name: Vec<u16> = "zero-config.toml".encode_utf16().collect();
        file_buf[..default_name.len()].copy_from_slice(&default_name);
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
            ..Default::default()
        };
        unsafe {
            if GetSaveFileNameW(&mut ofn).as_bool() {
                let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
                Some(PathBuf::from(OsString::from_wide(&file_buf[..end])))
            } else {
                None
            }
        }
    })
}

fn open_file_dialog(hwnd: HWND, lang: UiLang) -> Option<PathBuf> {
    let loc = strings(lang);
    let mut pattern = String::with_capacity(512);
    for (i, ext) in SUPPORTED_IMAGE_EXTS
        .iter()
        .chain(SUPPORTED_ARCHIVE_EXTS.iter())
        .enumerate()
    {
        if i > 0 {
            pattern.push(';');
        }
        pattern.push_str("*.");
        pattern.push_str(ext);
    }
    let filter: Vec<u16> = format!(
        "{}\0{}\0{}\0*.*\0\0",
        loc.dlg_filter_images, pattern, loc.dlg_filter_all
    )
    .encode_utf16()
    .collect();
    let mut file_buf = vec![0u16; 32768];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe {
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            Some(PathBuf::from(OsString::from_wide(&file_buf[..end])))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_locked_scrub_keeps_x_width_and_bottom_constant_across_mixed_images() {
        let work = WinRect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1392,
        };
        let locked_x = 480;
        let locked_w = 1280;
        let locked_bottom = 1140;

        let cases = [
            (1920u32, 1080u32), // 16:9 landscape
            (800, 600),         // 4:3 smaller image
            (1800, 200),        // ultra-wide banner (clamps to min_h >= 232)
            (480, 3200),        // tall portrait (clamps to eff_bottom - work.top)
            (1000, 1000),       // 1:1 square
        ];

        for (iw, ih) in cases {
            let (nx, ny, nw, nh, zoom) = compute_width_locked_scrub_rect(
                iw,
                ih,
                locked_x,
                locked_w,
                locked_bottom,
                work,
                1.0,
            );
            assert_eq!(nx, locked_x, "left shifted for {iw}x{ih}");
            assert_eq!(nw, locked_w, "width shifted for {iw}x{ih}");
            assert_eq!(ny + nh, locked_bottom, "bottom shifted for {iw}x{ih}");
            assert!(nh >= 232, "height {nh} fell below scrub-bar minimum for {iw}x{ih}");
            assert!(ny >= work.top, "top {ny} went above work.top for {iw}x{ih}");
            assert!(zoom > 0.0 && (iw as f64 * zoom) <= nw as f64 + 1.0 && (ih as f64 * zoom) <= nh as f64 + 1.0);
        }
    }

    #[test]
    fn dock_wheel_step_switches_photos_accurately_and_handles_edges() {
        let mut accum = 0;
        let mut boost = 1.0;

        // Vertical wheel down (-120) -> next photo (+1); wheel up (+120) -> prev photo (-1)
        assert_eq!(
            compute_dock_wheel_step(0, 52, &mut accum, -120, false, false, &mut boost, true),
            Some((1, 1))
        );
        assert_eq!(
            compute_dock_wheel_step(1, 52, &mut accum, -120, false, false, &mut boost, true),
            Some((2, 1))
        );
        assert_eq!(
            compute_dock_wheel_step(2, 52, &mut accum, 120, false, false, &mut boost, true),
            Some((1, -1))
        );

        // Precision touchpad sub-notch accumulation (-60 + -60 => +1)
        assert_eq!(
            compute_dock_wheel_step(1, 52, &mut accum, -60, false, false, &mut boost, true),
            None
        );
        assert_eq!(
            compute_dock_wheel_step(1, 52, &mut accum, -60, false, false, &mut boost, true),
            Some((2, 1))
        );

        // Horizontal wheel (invert = true): +120 -> next, -120 -> prev
        assert_eq!(
            compute_dock_wheel_step(2, 52, &mut accum, 120, true, false, &mut boost, true),
            Some((3, 1))
        );
        assert_eq!(
            compute_dock_wheel_step(3, 52, &mut accum, -120, true, false, &mut boost, true),
            Some((2, -1))
        );

        // Infinite cyclic wrap when loop_folder = true; strict clamp when loop_folder = false
        assert_eq!(
            compute_dock_wheel_step(0, 52, &mut accum, 120, false, false, &mut boost, true),
            Some((51, -1))
        );
        assert_eq!(
            compute_dock_wheel_step(51, 52, &mut accum, -120, false, false, &mut boost, true),
            Some((0, 1))
        );
        assert_eq!(
            compute_dock_wheel_step(0, 52, &mut accum, 120, false, false, &mut boost, false),
            None
        );
        assert_eq!(
            compute_dock_wheel_step(51, 52, &mut accum, -120, false, false, &mut boost, false),
            None
        );

        // Multi-step spin wraps seamlessly in loop mode, clamps when loop_folder = false
        assert_eq!(
            compute_dock_wheel_step(50, 52, &mut accum, -360, false, false, &mut boost, true),
            Some((1, 3))
        );
        assert_eq!(
            compute_dock_wheel_step(50, 52, &mut accum, -360, false, false, &mut boost, false),
            Some((51, 1))
        );
    }

    #[test]
    fn cyclic_scroll_target_takes_shortest_path_across_wrap_seam() {
        // From #0 (0.5) clicking #51 (displayed left of center) glides -1.0 to -0.5, NOT +51!
        assert!((cyclic_scroll_target(0.5, 51, 52, true, false) - (-0.5)).abs() < 1e-4);
        // From #51 (51.5) clicking #0 (displayed right of center) glides +1.0 to 52.5, NOT -51!
        assert!((cyclic_scroll_target(51.5, 0, 52, true, true) - 52.5).abs() < 1e-4);
        // Non-cyclic mode glides straight to absolute target slot
        assert!((cyclic_scroll_target(0.5, 51, 52, false, false) - 51.5).abs() < 1e-4);
        // Directional stepping across len=2 glides forward +1 continuously
        assert!((step_cyclic_scroll_target(0.5, 1, 1, 2, true) - 1.5).abs() < 1e-4);
        assert!((step_cyclic_scroll_target(1.5, 0, 1, 2, true) - 2.5).abs() < 1e-4);
        assert!((step_cyclic_scroll_target(1.5, 0, -1, 2, true) - 0.5).abs() < 1e-4);

        // Wrap-seam micro-shake triggers ONLY when crossing #N <-> #1 in loop_folder=true
        assert_eq!(detect_wrap_seam_cross(51.5, 52.5, 52, true), 1.0);
        assert_eq!(detect_wrap_seam_cross(0.5, -0.5, 52, true), -1.0);
        assert_eq!(detect_wrap_seam_cross(50.5, 53.5, 52, true), 1.0);
        assert_eq!(detect_wrap_seam_cross(10.5, 11.5, 52, true), 0.0);
        assert_eq!(detect_wrap_seam_cross(51.5, 52.5, 52, false), 0.0);
        assert_eq!(compute_dock_wrap_shake_px(0.0, 1.0, 1.0), 0.0);
        assert!(compute_dock_wrap_shake_px(0.044, 1.0, 1.0) > 8.0);
        assert!(compute_dock_wrap_shake_px(0.132, 1.0, 1.0) < -8.0);
        assert!(compute_dock_wrap_shake_px(0.220, 1.0, 1.0) > 4.0);
        assert!(compute_dock_wrap_shake_px(0.308, 1.0, 1.0) < -1.5);
        assert_eq!(compute_dock_wrap_shake_px(DOCK_WRAP_SHAKE_DUR, 1.0, 1.0), 0.0);
    }

    #[test]
    fn dock_wheel_inertial_momentum_scales_with_folder_size_and_lands_smoothly() {
        // 1. Single deliberate step via critically-damped spring: smooth launch, zero overshoot, exact lock
        let mut pos = 0.5f32;
        let mut vel = 3.0f32;
        let target = 1.5f32;
        let mut settled = false;
        for _ in 0..120 {
            let (np, nv, s) = step_dock_target_spring(pos, vel, target, 1.0 / 120.0);
            assert!(np <= target + 0.002, "single click must not overshoot! pos={np}");
            pos = np;
            vel = nv;
            if s {
                settled = true;
                break;
            }
        }
        assert!(settled && (pos - target).abs() < 1e-4);

        // 2. Speed amplification & folder-size scaling within strict non-skipping ceiling (<= 15.0/s)
        let v_slow_spin = compute_dock_wheel_momentum(3.0, 1, 220.0, 2, 52);
        let v_fast_spin = compute_dock_wheel_momentum(3.0, 1, 50.0, 2, 52);
        assert!(v_fast_spin > v_slow_spin * 1.4, "faster wheel spin must accelerate smoothly: slow={v_slow_spin} fast={v_fast_spin}");
        assert!(v_slow_spin <= 8.0, "gentle 2-click roll should stay calm and never skip: {v_slow_spin}");

        let v_small = compute_dock_wheel_momentum(3.0, 1, 70.0, 3, 6);
        let v_med = compute_dock_wheel_momentum(3.0, 1, 70.0, 3, 52);
        let v_large = compute_dock_wheel_momentum(3.0, 1, 70.0, 3, 250);
        assert!(v_large > v_med && v_med > v_small && v_small > 5.0);
        let v_cap_huge = compute_dock_wheel_momentum(15.0, 3, 20.0, 8, 2000);
        assert!(v_cap_huge <= DOCK_MAX_SAFE_VEL + 1e-4, "peak velocity must stay in non-skipping range: {v_cap_huge}");

        // 3. Guaranteed zero-slot-skip traversal across 60Hz, 180Hz, and even severe 50ms frame stalls!
        let sim_coast = |dt: f32| -> (f32, bool, isize) {
            let mut p = 10.5f32;
            let mut v = compute_dock_wheel_momentum(14.0, 1, 45.0, 5, 52);
            let mut tgt: Option<f32> = None;
            let mut prev_k = (p - 0.5).round() as isize;
            let mut max_slot_jump = 0isize;
            let max_steps = ((5.0 / dt).ceil() as usize).max(120);
            for _ in 0..max_steps {
                if let Some(t) = tgt {
                    let (np, nv, s) = step_dock_target_spring(p, v, t, dt);
                    let nk = (np - 0.5).round() as isize;
                    max_slot_jump = max_slot_jump.max((nk - prev_k).abs());
                    prev_k = nk;
                    p = np;
                    v = nv;
                    if s {
                        return (p, true, max_slot_jump);
                    }
                } else {
                    let (np, nv, handoff) = step_dock_inertial_coast(p, v, dt, 0.5, 51.5, true, 52);
                    let nk = (np - 0.5).round() as isize;
                    max_slot_jump = max_slot_jump.max((nk - prev_k).abs());
                    prev_k = nk;
                    p = np;
                    v = nv;
                    tgt = handoff;
                }
            }
            (p, false, max_slot_jump)
        };
        let (end_60, ok_60, jump_60) = sim_coast(1.0 / 60.0);
        let (end_180, ok_180, jump_180) = sim_coast(1.0 / 180.0);
        let (_, ok_stall, jump_stall) = sim_coast(0.05);
        assert!(ok_60 && ok_180 && ok_stall, "inertial coast must cleanly settle into center-lock");
        assert!(jump_60 <= 1 && jump_180 <= 1 && jump_stall <= 1, "zero-skip invariant violated: jumps=({jump_60},{jump_180},{jump_stall})");
        let dist = end_60 - 10.5;
        assert!(dist >= 4.0 && dist <= 9.0, "capped 52-photo flick should coast 4..9 slots smoothly, got {dist}");
        assert!((end_60 - end_180).abs() <= 1.001, "60Hz vs 180Hz coast mismatch: {end_60} vs {end_180}");
        assert!(((end_180 - 0.5) - (end_180 - 0.5).round()).abs() < 1e-4, "must land dead-center on k+0.5");

        // 4. Forward-only guard prevents notch-1->notch-2 backward bounce & handles circular wrap seam
        assert!(!is_forward_dock_slot(11, 10, 1, 52));
        assert!(is_forward_dock_slot(11, 12, 1, 52));
        assert!(is_forward_dock_slot(51, 0, 1, 52));
        assert!(is_forward_dock_slot(0, 51, -1, 52));
        assert!(!is_forward_dock_slot(0, 1, -1, 52));

        // 5. Non-cyclic boundary clamp
        let (bp, bv, bt) = step_dock_inertial_coast(51.35, 15.0, 1.0 / 60.0, 0.5, 51.5, false, 52);
        assert_eq!(bp, 51.5);
        assert_eq!(bv, 0.0);
        assert_eq!(bt, Some(51.5));
    }

    #[test]
    fn zoom_animation_keeps_cursor_texel_pinned_with_zero_parabolic_wobble() {
        let work = WinRect { left: 0, top: 0, right: 2560, bottom: 1392 };
        let (iw, ih) = (1600u32, 1000u32);
        let mut z = 1.0_f64;
        let mut c = (1280.0_f64, 696.0_f64);
        // Put cursor on the far LEFT upper quadrant (x=540, y=300)
        let (mx, my) = (540.0_f64, 300.0_f64);
        let tex_u = (mx - (c.0 - iw as f64 * 0.5 * z)) / z;
        let tex_v = (my - (c.1 - ih as f64 * 0.5 * z)) / z;

        // 1. Animate zoom IN 1.0 -> 3.0 in log-space with linear-in-z anchor progress -> ZERO wobble!
        let (tgt_c, tgt_z) = compute_cursor_anchored_zoom_f64(iw, ih, z, 3.0, c, mx, my, work);
        let a = 1.0 - (-22.0_f64 / 120.0).exp();
        for _ in 0..80 {
            let next_z = (z.ln() + (tgt_z.ln() - z.ln()) * a).exp();
            let f = zoom_anchor_progress(z, next_z, tgt_z, a);
            c.0 += (tgt_c.0 - c.0) * f;
            c.1 += (tgt_c.1 - c.1) * f;
            z = next_z;
            let sx = (c.0 - iw as f64 * 0.5 * z) + tex_u * z;
            let sy = (c.1 - ih as f64 * 0.5 * z) + tex_v * z;
            assert!((sx - mx).abs() < 1e-6, "zoom-in mid-frame parabolic wobble X: {sx} vs {mx}");
            assert!((sy - my).abs() < 1e-6, "zoom-in mid-frame parabolic wobble Y: {sy} vs {my}");
        }

        // 2. Animate zoom OUT 3.0 -> 0.45 right at the SAME far-left cursor -> ZERO wobble, shrinks toward cursor!
        let (tgt_c2, tgt_z2) = compute_cursor_anchored_zoom_f64(iw, ih, z, 0.45, c, mx, my, work);
        for _ in 0..80 {
            let next_z = (z.ln() + (tgt_z2.ln() - z.ln()) * a).exp();
            let f = zoom_anchor_progress(z, next_z, tgt_z2, a);
            c.0 += (tgt_c2.0 - c.0) * f;
            c.1 += (tgt_c2.1 - c.1) * f;
            z = next_z;
            let sx = (c.0 - iw as f64 * 0.5 * z) + tex_u * z;
            let sy = (c.1 - ih as f64 * 0.5 * z) + tex_v * z;
            assert!((sx - mx).abs() < 1e-6, "left zoom-out mid-frame wobble X: {sx} vs {mx}");
            assert!((sy - my).abs() < 1e-6, "left zoom-out mid-frame wobble Y: {sy} vs {my}");
        }
        assert!(c.0 < 950.0, "left zoom-out must pull image smoothly toward left cursor, got cx={}", c.0);
    }

    #[test]
    fn fullscreen_cover_zoom_fills_entire_screen_without_black_bars() {
        // 4:3 photo on 16:9 monitor (2560x1440): must scale by width (2560/1600 = 1.6), not height (1.2)
        let z1 = compute_fullscreen_cover_zoom(1600, 1200, 2560, 1440);
        assert!((1600.0 * z1 - 2560.0).abs() < 1e-6);
        assert!(1200.0 * z1 >= 1440.0 - 1e-6);

        // Ultrawide 21:9 photo on 16:9 monitor: must scale by height (1440/1080 = 1.333), filling top-to-bottom
        let z2 = compute_fullscreen_cover_zoom(2520, 1080, 2560, 1440);
        assert!((1080.0 * z2 - 1440.0).abs() < 1e-6);
        assert!(2520.0 * z2 >= 2560.0 - 1e-6);

        // Portrait 9:16 photo on 16:9 monitor: fills full width with zero side pillars
        let z3 = compute_fullscreen_cover_zoom(1080, 1920, 2560, 1440);
        assert!((1080.0 * z3 - 2560.0).abs() < 1e-6);
        assert!(1920.0 * z3 >= 1440.0 - 1e-6);
    }

    #[test]
    fn fullscreen_menus_anchor_to_visible_image_rect_not_outer_window() {
        // Auto-fill cover: image >= screen -> clamped visible rect equals [0, 0, 2560, 1440]
        let cover_z = compute_fullscreen_cover_zoom(1600, 1200, 2560, 1440);
        let r_cover = compute_fullscreen_image_vis_rect(1600, 1200, cover_z, 0.0, 0.0, 2560.0, 1440.0);
        assert_eq!(r_cover, [0.0, 0.0, 2560.0, 1440.0]);

        // Zoomed out to 50% (800x600 centered in 2560x1440): menus follow exact image bounds!
        let r_small = compute_fullscreen_image_vis_rect(1600, 1200, 0.5, 0.0, 0.0, 2560.0, 1440.0);
        assert_eq!(r_small, [880.0, 420.0, 1680.0, 1020.0]);

        // Zoomed out horizontally-only (tall portrait image 900x1600 on 2560x1440): menus follow image left/right!
        let r_tall = compute_fullscreen_image_vis_rect(900, 1600, 1.0, 0.0, 0.0, 2560.0, 1440.0);
        assert_eq!(r_tall, [830.0, 0.0, 1730.0, 1440.0]);
    }
}
