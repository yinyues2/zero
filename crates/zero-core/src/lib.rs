pub mod archive;
pub mod codecs;
pub mod color_exif;
pub mod config;
pub mod fs_unlock;
pub mod i18n;
pub mod shell_cache;

pub use archive::MemoryArchive;
pub use codecs::{
    compute_preview_dims, decode_bytes, decode_bytes_with_opts, decode_file_unlocked,
    decode_file_unlocked_with_opts, decode_preview_bytes, decode_preview_file_unlocked,
    decode_shell_thumbnail_bytes, decode_thumbnail_bytes, decode_thumbnail_file_unlocked,
    detect_rgba_has_alpha, f32_to_f16_bits, rasterize_svg_region, DecodeOptions, DecodedFrame,
    DecodedImage, DecodedThumb,
};
pub use color_exif::ExifSummary;
pub use config::{
    clamp_window_zoom, compute_autofit_window_size, compute_cursor_anchored_zoom_f64,
    compute_restored_window_pos, compute_snapped_resize_rect, compute_window_zoom_rect,
    decompose_oversized_axis, dynamic_wallpaper_index, estimate_rgba_luminance,
    normalize_window_rect_for_memory, parse_hex_color, resolve_accent_rgb_f32, snap_window_rect,
    Action, AutoHideMode, BackdropStyle, GlassOptics, ResizeSnapEdge, SortOrder, ThemeTone,
    UiTheme, WinRect, ZeroConfig, ACCENT_PRESETS, CARD_BG_PRESETS, DYNAMIC_WALLPAPERS,
    MAX_WINDOW_ZOOM_DIM,
};
pub use fs_unlock::{
    detach_working_directory, is_camera_raw_ext, is_cloud_placeholder_file,
    is_supported_archive_ext, is_supported_image_ext, launch_win11_print_pictures,
    list_folder_images_sorted, list_sibling_images, list_sibling_images_sorted,
    move_to_recycle_bin, natural_cmp, normalize_shell_path, read_bytes_unlocked, CAMERA_RAW_EXTS,
    SUPPORTED_ARCHIVE_EXTS, SUPPORTED_IMAGE_EXTS,
};
pub use i18n::{
    action_display, detect_system_language, lang_from_win32_langid, strings, LanguagePref,
    Strings, UiLang,
};
pub use shell_cache::{query_shell_preview_cache, query_shell_thumb_cache};
