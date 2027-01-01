use std::fs;
use std::io::{Cursor, Write};
use std::path::PathBuf;

use image::{ImageFormat, Rgba, RgbaImage};
use zero_core::{
    compute_autofit_window_size, decode_bytes, decode_file_unlocked, detach_working_directory,
    natural_cmp, snap_window_rect, Action, AutoHideMode, BackdropStyle, MemoryArchive, UiTheme,
    WinRect, ZeroConfig,
};

fn make_test_rgba(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.put_pixel(
                x,
                y,
                Rgba([
                    ((x * 7) & 0xFF) as u8,
                    ((y * 11) & 0xFF) as u8,
                    (((x + y) * 5) & 0xFF) as u8,
                    255,
                ]),
            );
        }
    }
    img
}

/// Build a valid Photoshop PSD (v1, RGB 8-bit, PackBits RLE composite) in memory.
fn build_synthetic_rle_psd(w: u32, h: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"8BPS");
    out.extend_from_slice(&1u16.to_be_bytes()); // version 1
    out.extend_from_slice(&[0u8; 6]); // reserved
    out.extend_from_slice(&3u16.to_be_bytes()); // 3 channels (RGB)
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes()); // 8-bit depth
    out.extend_from_slice(&3u16.to_be_bytes()); // RGB mode

    // Color mode data (0) + Image resources (0) + Layer/Mask info (0)
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());

    // Compression = 1 (PackBits RLE)
    out.extend_from_slice(&1u16.to_be_bytes());

    // Encode each row of `w` identical bytes as a single PackBits repeat run (assuming w <= 128)
    let repeat_header = (-(w as i32 - 1)) as i8 as u8;
    let total_rows = 3 * h as usize;
    for _ in 0..total_rows {
        out.extend_from_slice(&2u16.to_be_bytes()); // each row is 2 RLE bytes
    }
    for ch_val in [r, g, b] {
        for _ in 0..h {
            out.push(repeat_header);
            out.push(ch_val);
        }
    }
    out
}

#[test]
fn test_autofit_window_sizing_rules() {
    // Small image: exact 1:1 original pixels
    let (w, h, scale) = compute_autofit_window_size(800, 600, 2560, 1400);
    assert_eq!((w, h), (800, 600));
    assert!((scale - 1.0).abs() < 1e-9);

    // Giant image: inscribed to fill at most screen work area, never overflowing
    let (w2, h2, scale2) = compute_autofit_window_size(8000, 6000, 2560, 1400);
    assert_eq!((w2, h2), (1867, 1400));
    assert!(w2 <= 2560 && h2 <= 1400);
    assert!((scale2 - (1400.0 / 6000.0)).abs() < 1e-6);

    // Ultra-wide giant image
    let (w3, h3, _) = compute_autofit_window_size(10000, 2000, 2560, 1400);
    assert_eq!((w3, h3), (2560, 512));
    assert!(w3 <= 2560 && h3 <= 1400);

    // Ultra-tall narrow long screenshot: zero artificial 64px black bars
    let (w4, h4, _) = compute_autofit_window_size(360, 12000, 2560, 1400);
    assert_eq!((w4, h4), (42, 1400));
}

#[test]
fn test_default_mouse_and_custom_config_roundtrip() {
    let cfg = ZeroConfig::default();
    assert_eq!(cfg.mouse.middle_click, Action::Exit);
    assert_eq!(cfg.mouse.wheel_up, Action::ZoomIn);
    assert_eq!(cfg.mouse.wheel_down, Action::ZoomOut);
    assert_eq!(cfg.mouse.side_up, Action::NextImage);
    assert_eq!(cfg.mouse.side_down, Action::PrevImage);
    assert_eq!(cfg.mouse.left_click, Action::None);
    assert_eq!(cfg.mouse.left_double_click, Action::ToggleFullscreen);
    assert_eq!(cfg.mouse.right_click, Action::ContextMenu);

    assert_eq!(cfg.general.ui_theme, UiTheme::LightCard);
    assert_eq!(cfg.general.backdrop_style, BackdropStyle::Transparent);
    assert_eq!(cfg.general.auto_hide_osc, AutoHideMode::EdgeOnly);
    assert!(cfg.general.wallpaper_path.is_empty());

    // Verify backward-compatible serde aliases ("telegram_k" & "classic_dark" -> LightCard)
    let legacy_cfg: ZeroConfig = toml::from_str("[general]\nui_theme = \"telegram_k\"\n").unwrap();
    assert_eq!(legacy_cfg.general.ui_theme, UiTheme::LightCard);

    let tmp_dir = std::env::temp_dir().join(format!("zero_cfg_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let mut custom = cfg.clone();
    custom.general.ui_theme = UiTheme::LiquidGlass;
    custom.general.wallpaper_path = "D:\\Wallpapers\\demo.png".to_string();
    custom.general.swap_side_buttons = true;
    custom.mouse.left_click = Action::ToggleOsd;
    custom.clear_key_for_action(Action::RotateCw);
    assert_eq!(custom.key_for_action(Action::RotateCw), None);
    custom.save(&tmp_dir).expect("save config");

    let reloaded = ZeroConfig::load_or_default(&tmp_dir);
    assert_eq!(reloaded.general.ui_theme, UiTheme::LiquidGlass);
    assert_eq!(reloaded.general.wallpaper_path, "D:\\Wallpapers\\demo.png");
    assert_eq!(reloaded.resolve_side_up(), Action::PrevImage);
    assert_eq!(reloaded.resolve_side_down(), Action::NextImage);
    assert_eq!(reloaded.mouse.left_click, Action::ToggleOsd);
    assert_eq!(reloaded.key_for_action(Action::RotateCw), None);
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_theme_presets_accent_luminance_and_window_memory() {
    use zero_core::{
        dynamic_wallpaper_index, estimate_rgba_luminance, parse_hex_color, resolve_accent_rgb_f32,
        ThemeTone, ACCENT_PRESETS, CARD_BG_PRESETS, DYNAMIC_WALLPAPERS,
    };

    assert_eq!(DYNAMIC_WALLPAPERS.len(), 16);
    assert_eq!(CARD_BG_PRESETS.len(), 6);
    assert_eq!(ACCENT_PRESETS.len(), 8);
    assert_eq!(dynamic_wallpaper_index("warp_default"), 0);
    assert_eq!(dynamic_wallpaper_index("swirl_candy"), 15);
    assert_eq!(dynamic_wallpaper_index("nonexistent"), 0);

    assert_eq!(parse_hex_color("#2563EB"), Some([0x25, 0x63, 0xEB]));
    assert_eq!(parse_hex_color("invalid"), None);
    let (rgb_yellow, dark_fg) = resolve_accent_rgb_f32("#FDE047", false);
    assert!(rgb_yellow[0] > 0.9 && dark_fg);
    let (_, dark_fg_rose) = resolve_accent_rgb_f32("#EB457D", false);
    assert!(!dark_fg_rose);

    let white = vec![255u8; 32 * 32 * 4];
    let black: Vec<u8> = (0..32 * 32).flat_map(|_| [0u8, 0, 0, 255]).collect();
    assert!(estimate_rgba_luminance(&white, 32, 32) > 0.98);
    assert!(estimate_rgba_luminance(&black, 32, 32) < 0.02);

    let mut cfg = ZeroConfig::default();
    cfg.general.theme_tone = ThemeTone::Dark;
    cfg.general.dynamic_wallpaper = "godrays_aurora".into();
    cfg.general.card_bg_preset = 5;
    cfg.general.accent_hex = "#2563EB".into();
    cfg.general.last_win_x = Some(180);
    cfg.general.last_win_y = Some(140);
    cfg.general.last_welcome_w = Some(920);
    cfg.general.last_welcome_h = Some(650);

    let s = toml::to_string_pretty(&cfg).unwrap();
    let parsed: ZeroConfig = toml::from_str(&s).unwrap();
    assert_eq!(parsed.general.theme_tone, ThemeTone::Dark);
    assert_eq!(parsed.general.dynamic_wallpaper, "godrays_aurora");
    assert_eq!(parsed.general.card_bg_preset, 5);
    assert_eq!(parsed.general.accent_hex, "#2563EB");
    assert_eq!(parsed.general.last_win_x, Some(180));
    assert_eq!(parsed.general.last_welcome_w, Some(920));

    // Window position memory zero-offset tests
    use zero_core::{compute_restored_window_pos, normalize_window_rect_for_memory};
    let work = WinRect { left: 0, top: 0, right: 2560, bottom: 1392 };
    let mon = WinRect { left: 0, top: 0, right: 2560, bottom: 1440 };

    // 1. Same-size image (1920x1080 at 412,188) restores bit-exact (0px shift)
    let (rx1, ry1) = compute_restored_window_pos(412, 188, Some(1920), Some(1080), 1920, 1080, work, mon);
    assert_eq!((rx1, ry1), (412, 188));

    // 2. Multi-step mixed sizes (1920x1080 -> 800x600 -> 860x620 welcome -> 1920x1080): zero cumulative drift!
    let (bx, by) = compute_restored_window_pos(412, 188, Some(1920), Some(1080), 800, 600, work, mon);
    assert_eq!((bx, by), (972, 428));
    let (wx, wy) = compute_restored_window_pos(bx, by, Some(800), Some(600), 860, 620, work, mon);
    assert_eq!((wx, wy), (942, 418));
    let (back_x, back_y) = compute_restored_window_pos(wx, wy, Some(860), Some(620), 1920, 1080, work, mon);
    assert_eq!((back_x, back_y), (412, 188));

    // 3. Edge-snapped small window (400x300 at right edge 2160..2560) followed by 1920x1080 stays flush inside work!
    let (ex, ey) = compute_restored_window_pos(2160, 500, Some(400), Some(300), 1920, 1080, work, mon);
    assert_eq!((ex, ey), (640, 110));
    assert_eq!(ex + 1920, 2560);

    // 4. Intentionally partially off-edge window (1000x800 at -120, 150) keeps exact -120, 150 on reopen
    let (ox, oy) = compute_restored_window_pos(-120, 150, Some(1000), Some(800), 1000, 800, work, mon);
    assert_eq!((ox, oy), (-120, 150));

    // 5. Oversized zoomed long image (960x4096 at 800, -2704) normalizes to visible slice [800, 0, 1760, 1392]
    let norm = normalize_window_rect_for_memory(
        WinRect { left: 800, top: -2704, right: 1760, bottom: 1392 },
        work,
        mon,
    );
    assert_eq!((norm.left, norm.top, norm.right, norm.bottom), (800, 0, 1760, 1392));
}

#[test]
fn test_config_export_import_portability_and_glass_optics() {
    use zero_core::GlassOptics;

    let def = ZeroConfig::default();
    assert_eq!(
        def.general.glass_optics(),
        GlassOptics {
            refraction_pct: 68,
            dispersion_pct: 65,
            frost_pct: 0,
            tint_pct: 12,
        }
    );

    let tmp_dir = std::env::temp_dir().join(format!("zero_export_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).unwrap();
    let export_path = tmp_dir.join("backup_pc1.toml");

    let mut cfg = ZeroConfig::default();
    cfg.general.ui_theme = UiTheme::LiquidGlass;
    cfg.general.dynamic_wallpaper = "panels_prism".into();
    cfg.general.glass_refraction = 84;
    cfg.general.glass_dispersion = 92;
    cfg.general.glass_frost = 15;
    cfg.general.glass_tint = 22;
    cfg.general.accent_hex = "#2563EB".into();
    cfg.general.wallpaper_path = "Q:\\NonExistentDevice\\missing_bg.png".into();
    cfg.mouse.left_click = Action::ToggleOsd;
    cfg.set_key_for_action(Action::RotateCw, "Ctrl+R".into());

    cfg.export_to_file(&export_path).expect("export_to_file");
    assert!(export_path.exists());

    // Ensure BOM + roundtrip + cross-device fallback work cleanly without locking the file
    let raw = fs::read_to_string(&export_path).unwrap();
    fs::write(&export_path, format!("\u{feff}{raw}")).unwrap();

    let (imported, msg) =
        ZeroConfig::import_from_file(&export_path, &tmp_dir).expect("import_from_file");
    assert_eq!(imported.general.ui_theme, UiTheme::LiquidGlass);
    assert_eq!(imported.general.dynamic_wallpaper, "panels_prism");
    assert_eq!(
        imported.general.glass_optics(),
        GlassOptics {
            refraction_pct: 84,
            dispersion_pct: 92,
            frost_pct: 15,
            tint_pct: 22,
        }
    );
    assert_eq!(imported.mouse.left_click, Action::ToggleOsd);
    assert_eq!(imported.key_for_action(Action::RotateCw).as_deref(), Some("Ctrl+R"));
    // Non-existent cross-PC wallpaper must safely fall back
    assert!(imported.general.wallpaper_path.is_empty());
    assert!(msg.contains("已自动回退"));

    // Legacy configs containing an obsolete [cache] table must still deserialize cleanly
    let legacy_with_cache: ZeroConfig = toml::from_str(
        "[general]\nui_theme = \"liquid_glass\"\n[cache]\nmode = \"dynamic\"\nmax_cache_mb = 2048\n",
    )
    .expect("legacy [cache] section must be ignored cleanly");
    assert_eq!(legacy_with_cache.general.ui_theme, UiTheme::LiquidGlass);

    // Source file must remain completely unlocked
    fs::remove_file(&export_path).expect("exported toml must not be locked");
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_magnetic_screen_edge_snapping() {
    let work = WinRect { left: 0, top: 0, right: 2560, bottom: 1392 };
    let mon = WinRect { left: 0, top: 0, right: 2560, bottom: 1440 };

    // Near top-left corner -> snaps flush to (0, 0)
    let r1 = snap_window_rect(WinRect { left: 10, top: 12, right: 810, bottom: 612 }, work, mon, 14);
    assert_eq!((r1.left, r1.top, r1.width(), r1.height()), (0, 0, 800, 600));

    // Near bottom-right work-area corner -> snaps flush to taskbar top & right edge
    let r2 = snap_window_rect(WinRect { left: 1749, top: 780, right: 2549, bottom: 1380 }, work, mon, 14);
    assert_eq!((r2.right, r2.bottom, r2.width(), r2.height()), (2560, 1392, 800, 600));

    // Outside threshold -> untouched
    let r3 = snap_window_rect(WinRect { left: 200, top: 200, right: 1000, bottom: 800 }, work, mon, 14);
    assert_eq!((r3.left, r3.top, r3.right, r3.bottom), (200, 200, 1000, 800));
}

#[test]
fn test_zero_file_and_folder_lock() {
    detach_working_directory();
    let dir = std::env::temp_dir().join(format!("zero_lock_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let img_path = dir.join("sample.png");
    make_test_rgba(64, 48).save(&img_path).unwrap();

    // Decode into memory (keep DecodedImage alive!)
    let decoded = decode_file_unlocked(&img_path).expect("decode png");
    assert_eq!((decoded.width, decoded.height), (64, 48));

    // Delete BOTH file and parent folder while decoded image is alive in memory
    fs::remove_file(&img_path).expect("file must NOT be locked");
    fs::remove_dir(&dir).expect("parent dir must NOT be locked");
    assert_eq!(decoded.frames[0].rgba.len(), 64 * 48 * 4);
}

#[test]
fn test_multiformat_decode_and_fidelity() {
    let base = make_test_rgba(40, 30);
    let base_rgb = image::DynamicImage::ImageRgba8(base.clone()).to_rgb8();

    // PNG, JPEG, WebP, GIF, BMP, ICO, TGA, QOI, TIFF
    for (ext, fmt) in [
        ("png", ImageFormat::Png),
        ("jpg", ImageFormat::Jpeg),
        ("webp", ImageFormat::WebP),
        ("gif", ImageFormat::Gif),
        ("bmp", ImageFormat::Bmp),
        ("ico", ImageFormat::Ico),
        ("tga", ImageFormat::Tga),
        ("qoi", ImageFormat::Qoi),
        ("tiff", ImageFormat::Tiff),
    ] {
        let mut buf = Cursor::new(Vec::new());
        if fmt == ImageFormat::Jpeg {
            base_rgb.write_to(&mut buf, fmt).expect(ext);
        } else {
            base.write_to(&mut buf, fmt).expect(ext);
        }
        let decoded = decode_bytes(&buf.into_inner(), Some(ext), None)
            .unwrap_or_else(|e| panic!("failed {ext}: {e}"));
        assert_eq!((decoded.width, decoded.height), (40, 30), "dims for {ext}");
        // Lossless formats must match bit-exact!
        if matches!(ext, "png" | "bmp" | "tga" | "qoi" | "tiff") {
            assert_eq!(decoded.frames[0].rgba, base.as_raw().as_slice(), "bit-exact {ext}");
        }
    }

    // SVG vector render
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="#22aa44"/></svg>"##;
    let svg_dec = decode_bytes(svg, Some("svg"), Some(200)).expect("decode svg");
    assert_eq!((svg_dec.width, svg_dec.height), (200, 100));
    assert_eq!(&svg_dec.frames[0].rgba[0..4], &[0x22, 0xaa, 0x44, 0xff]);

    // PSD RLE composite layer
    let psd = build_synthetic_rle_psd(32, 24, 12, 180, 240);
    let psd_dec = decode_bytes(&psd, Some("psd"), None).expect("decode psd");
    assert_eq!((psd_dec.width, psd_dec.height), (32, 24));
    assert_eq!(&psd_dec.frames[0].rgba[0..4], &[12, 180, 240, 255]);

    // Uncompressed 32-bit RGBA DDS & DX10 RGBA8 DDS
    let dds_w = 16u32;
    let dds_h = 12u32;
    let dds_pixels = make_test_rgba(dds_w, dds_h);
    let mut dds_classic = Vec::with_capacity(128 + dds_pixels.as_raw().len());
    dds_classic.extend_from_slice(b"DDS ");
    dds_classic.extend_from_slice(&124u32.to_le_bytes());
    dds_classic.extend_from_slice(&(0x1u32 | 0x2 | 0x4 | 0x8 | 0x1000).to_le_bytes());
    dds_classic.extend_from_slice(&dds_h.to_le_bytes());
    dds_classic.extend_from_slice(&dds_w.to_le_bytes());
    dds_classic.extend_from_slice(&(dds_w * 4).to_le_bytes());
    dds_classic.extend_from_slice(&0u32.to_le_bytes());
    dds_classic.extend_from_slice(&1u32.to_le_bytes());
    dds_classic.extend_from_slice(&[0u8; 44]);
    // DDPF_RGB | DDPF_ALPHAPIXELS (32-bit RGBA)
    dds_classic.extend_from_slice(&32u32.to_le_bytes());
    dds_classic.extend_from_slice(&0x41u32.to_le_bytes());
    dds_classic.extend_from_slice(&0u32.to_le_bytes());
    dds_classic.extend_from_slice(&32u32.to_le_bytes());
    dds_classic.extend_from_slice(&0x0000_00FFu32.to_le_bytes());
    dds_classic.extend_from_slice(&0x0000_FF00u32.to_le_bytes());
    dds_classic.extend_from_slice(&0x00FF_0000u32.to_le_bytes());
    dds_classic.extend_from_slice(&0xFF00_0000u32.to_le_bytes());
    dds_classic.extend_from_slice(&0x1000u32.to_le_bytes());
    dds_classic.extend_from_slice(&[0u8; 16]);
    dds_classic.extend_from_slice(dds_pixels.as_raw());
    let dds_dec = decode_bytes(&dds_classic, Some("dds"), None).expect("decode classic RGBA DDS");
    assert_eq!((dds_dec.width, dds_dec.height), (dds_w, dds_h));
    assert_eq!(dds_dec.frames[0].rgba, dds_pixels.as_raw().as_slice());

    let mut dds_dx10 = Vec::with_capacity(148 + dds_pixels.as_raw().len());
    dds_dx10.extend_from_slice(&dds_classic[..76]);
    dds_dx10.extend_from_slice(&32u32.to_le_bytes());
    dds_dx10.extend_from_slice(&0x4u32.to_le_bytes());
    dds_dx10.extend_from_slice(b"DX10");
    dds_dx10.extend_from_slice(&[0u8; 20]);
    dds_dx10.extend_from_slice(&0x1000u32.to_le_bytes());
    dds_dx10.extend_from_slice(&[0u8; 16]);
    dds_dx10.extend_from_slice(&28u32.to_le_bytes()); // DXGI_FORMAT_R8G8B8A8_UNORM
    dds_dx10.extend_from_slice(&3u32.to_le_bytes());
    dds_dx10.extend_from_slice(&0u32.to_le_bytes());
    dds_dx10.extend_from_slice(&1u32.to_le_bytes());
    dds_dx10.extend_from_slice(&0u32.to_le_bytes());
    dds_dx10.extend_from_slice(dds_pixels.as_raw());
    let dx10_dec = decode_bytes(&dds_dx10, Some("dds"), None).expect("decode DX10 RGBA DDS");
    assert_eq!((dx10_dec.width, dx10_dec.height), (dds_w, dds_h));
    assert_eq!(dx10_dec.frames[0].rgba, dds_pixels.as_raw().as_slice());

    // Delta-cropped APNG (frame 0 = 16x16, frame 1 = 6x4 subframe at offset 4,5) must NEVER panic!
    fn png_crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in chunk_type.iter().chain(data.iter()) {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if (crc & 1) != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn push_png_chunk(out: &mut Vec<u8>, ctype: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(ctype);
        out.extend_from_slice(data);
        out.extend_from_slice(&png_crc32(ctype, data).to_be_bytes());
    }
    fn extract_idat(png_bytes: &[u8]) -> Vec<u8> {
        let mut pos = 8usize;
        let mut out = Vec::new();
        while pos + 12 <= png_bytes.len() {
            let len = u32::from_be_bytes(png_bytes[pos..pos + 4].try_into().unwrap()) as usize;
            let ct = &png_bytes[pos + 4..pos + 8];
            if ct == b"IDAT" {
                out.extend_from_slice(&png_bytes[pos + 8..pos + 8 + len]);
            }
            pos += 12 + len;
        }
        out
    }
    let mut f0_png = Cursor::new(Vec::new());
    make_test_rgba(16, 16).write_to(&mut f0_png, ImageFormat::Png).unwrap();
    let mut f1_img = RgbaImage::from_pixel(6, 4, Rgba([250, 20, 40, 255]));
    f1_img.put_pixel(0, 0, Rgba([10, 240, 20, 255]));
    let mut f1_png = Cursor::new(Vec::new());
    f1_img.write_to(&mut f1_png, ImageFormat::Png).unwrap();
    let idat0 = extract_idat(f0_png.get_ref());
    let idat1 = extract_idat(f1_png.get_ref());

    let mut apng = Vec::new();
    apng.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let ihdr0_len = u32::from_be_bytes(f0_png.get_ref()[8..12].try_into().unwrap()) as usize;
    apng.extend_from_slice(&f0_png.get_ref()[8..8 + 12 + ihdr0_len]);
    let mut actl = Vec::new();
    actl.extend_from_slice(&2u32.to_be_bytes()); // num_frames = 2
    actl.extend_from_slice(&0u32.to_be_bytes()); // num_plays = infinite
    push_png_chunk(&mut apng, b"acTL", &actl);
    let mut fctl0 = Vec::new();
    fctl0.extend_from_slice(&0u32.to_be_bytes()); // seq 0
    fctl0.extend_from_slice(&16u32.to_be_bytes());
    fctl0.extend_from_slice(&16u32.to_be_bytes());
    fctl0.extend_from_slice(&0u32.to_be_bytes());
    fctl0.extend_from_slice(&0u32.to_be_bytes());
    fctl0.extend_from_slice(&1u16.to_be_bytes());
    fctl0.extend_from_slice(&10u16.to_be_bytes());
    fctl0.push(0); // dispose none
    fctl0.push(0); // blend source
    push_png_chunk(&mut apng, b"fcTL", &fctl0);
    push_png_chunk(&mut apng, b"IDAT", &idat0);
    let mut fctl1 = Vec::new();
    fctl1.extend_from_slice(&1u32.to_be_bytes()); // seq 1
    fctl1.extend_from_slice(&6u32.to_be_bytes()); // cropped width 6
    fctl1.extend_from_slice(&4u32.to_be_bytes()); // cropped height 4
    fctl1.extend_from_slice(&4u32.to_be_bytes()); // x_offset 4
    fctl1.extend_from_slice(&5u32.to_be_bytes()); // y_offset 5
    fctl1.extend_from_slice(&1u16.to_be_bytes());
    fctl1.extend_from_slice(&10u16.to_be_bytes());
    fctl1.push(0);
    fctl1.push(0);
    push_png_chunk(&mut apng, b"fcTL", &fctl1);
    let mut fdat1 = Vec::with_capacity(4 + idat1.len());
    fdat1.extend_from_slice(&2u32.to_be_bytes()); // seq 2
    fdat1.extend_from_slice(&idat1);
    push_png_chunk(&mut apng, b"fdAT", &fdat1);
    push_png_chunk(&mut apng, b"IEND", &[]);

    let apng_dec = decode_bytes(&apng, Some("apng"), None).expect("decode delta-cropped APNG");
    assert_eq!((apng_dec.width, apng_dec.height), (16, 16));
    assert_eq!(apng_dec.frames.len(), 2);
    let off = ((5 * 16 + 4) * 4) as usize;
    assert_eq!(&apng_dec.frames[1].rgba[off..off + 4], &[10, 240, 20, 255]);

    // CBZ / ZIP memory archive zero-lock
    let mut png_bytes = Cursor::new(Vec::new());
    base.write_to(&mut png_bytes, ImageFormat::Png).unwrap();
    let mut zip_buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut zip_buf);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("page_10.png", opts).unwrap();
        zw.write_all(png_bytes.get_ref()).unwrap();
        zw.start_file("page_2.png", opts).unwrap();
        zw.write_all(png_bytes.get_ref()).unwrap();
        zw.finish().unwrap();
    }
    let arc = MemoryArchive::from_bytes(zip_buf.into_inner()).expect("cbz");
    assert_eq!(arc.entry_names(), &["page_2.png", "page_10.png"]);
    let (_, entry_bytes) = arc.read_entry(0).unwrap();
    let cbz_img = decode_bytes(&entry_bytes, Some("png"), None).unwrap();
    assert_eq!((cbz_img.width, cbz_img.height), (40, 30));

    // Natural sort check
    let mut names = vec!["img_10.png", "img_2.png", "img_1.png"];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(names, vec!["img_1.png", "img_2.png", "img_10.png"]);
}

#[test]
fn test_exif_orientation_transform() {
    // 2x1 image: pixel(0,0)=Red, pixel(1,0)=Blue -> Orientation 6 (90 CW) => 1x2: top=Red, bottom=Blue
    let rgba = vec![255, 0, 0, 255, 0, 0, 255, 255];
    let (out, nw, nh) = zero_core::color_exif::apply_orientation(rgba, 2, 1, 6);
    assert_eq!((nw, nh), (1, 2));
    assert_eq!(&out[0..4], &[255, 0, 0, 255]);
    assert_eq!(&out[4..8], &[0, 0, 255, 255]);
}

#[test]
fn test_whole_window_zoom_no_frame() {
    use zero_core::{compute_window_zoom_rect, WinRect};

    let work = WinRect {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1400,
    };
    let old_win = WinRect {
        left: 880,
        top: 400,
        right: 1680,
        bottom: 1000,
    }; // 800x600 at 100%

    // 1. Zoom OUT to 50%: entire window shrinks tightly to 400x300 (ZERO black bars/frame!)
    let cursor_x = 1280;
    let cursor_y = 700;
    let (r_out, z_out, px_out, py_out) =
        compute_window_zoom_rect(800, 600, 1.0, 0.5, old_win, 0.0, 0.0, cursor_x, cursor_y, work);
    assert_eq!((r_out.width(), r_out.height()), (400, 300));
    assert!((z_out - 0.5).abs() < 1e-6);
    assert_eq!((px_out, py_out), (0.0, 0.0));
    // Texel (400, 300) originally under (1280, 700) remains within 1px of cursor!
    assert!(((r_out.left as f64 + 400.0 * z_out) - cursor_x as f64).abs() <= 1.0);
    assert!(((r_out.top as f64 + 300.0 * z_out) - cursor_y as f64).abs() <= 1.0);

    // 2. Zoom IN to 150%: entire window grows tightly to 1200x900 (ZERO frame!)
    let (r_in, z_in, px_in, py_in) =
        compute_window_zoom_rect(800, 600, 1.0, 1.5, old_win, 0.0, 0.0, cursor_x, cursor_y, work);
    assert_eq!((r_in.width(), r_in.height()), (1200, 900));
    assert!((z_in - 1.5).abs() < 1e-6);
    assert_eq!((px_in, py_in), (0.0, 0.0));

    // 3. Zoom IN to 300% (2400x1800): allowed to exceed screen height cleanly with exact 4:3 aspect & ZERO black bars!
    let (r_big, z_big, px_big, py_big) =
        compute_window_zoom_rect(800, 600, 1.0, 3.0, old_win, 0.0, 0.0, cursor_x, cursor_y, work);
    assert_eq!((r_big.width(), r_big.height()), (2400, 1800));
    assert!((z_big - 3.0).abs() < 1e-6);
    assert_eq!((px_big, py_big), (0.0, 0.0));

    // 4. Map-style cursor-anchored zoom on far LEFT and far RIGHT (zoom IN and zoom OUT):
    //    the exact image pixel under the mouse cursor stays pinned to <= 1px (and 0.0001px in f64 stage mode)!
    {
        use zero_core::compute_cursor_anchored_zoom_f64;

        // Left-side zoom IN then zoom OUT right on the left side -> image shrinks TOWARD left cursor!
        let left_mx = 905.0_f64; // 25px inside left edge of 880..1680
        let left_my = 460.0_f64; // 60px below top edge of 400..1000
        let mut c = (1280.0_f64, 700.0_f64);
        let mut z = 1.0_f64;
        let orig_u = (left_mx - (c.0 - 400.0 * z)) / z;
        let orig_v = (left_my - (c.1 - 300.0 * z)) / z;

        // Zoom IN 6 steps at left cursor
        for _ in 0..6 {
            let (nc, nz) = compute_cursor_anchored_zoom_f64(800, 600, z, z * 1.15, c, left_mx, left_my, work);
            let cur_sx = (nc.0 - 400.0 * nz) + orig_u * nz;
            let cur_sy = (nc.1 - 300.0 * nz) + orig_v * nz;
            assert!((cur_sx - left_mx).abs() < 1e-6, "left zoom-in drifted X: {cur_sx} vs {left_mx}");
            assert!((cur_sy - left_my).abs() < 1e-6, "left zoom-in drifted Y: {cur_sy} vs {left_my}");
            c = nc;
            z = nz;
        }
        // Now zoom OUT 10 steps at the exact same left cursor (all the way down below 100%!)
        for _ in 0..10 {
            let (nc, nz) = compute_cursor_anchored_zoom_f64(800, 600, z, z / 1.15, c, left_mx, left_my, work);
            let cur_sx = (nc.0 - 400.0 * nz) + orig_u * nz;
            let cur_sy = (nc.1 - 300.0 * nz) + orig_v * nz;
            assert!((cur_sx - left_mx).abs() < 1e-6, "left zoom-out must follow left cursor X: {cur_sx} vs {left_mx}");
            assert!((cur_sy - left_my).abs() < 1e-6, "left zoom-out must follow left cursor Y: {cur_sy} vs {left_my}");
            c = nc;
            z = nz;
        }
        // Image center must have moved LEFT toward left_mx (well left of original 1280!)
        assert!(c.0 < 1150.0, "zooming out at left cursor should pull window toward left cursor, got cx={}", c.0);

        // Also verify integer compute_window_zoom_rect follows left/right cursor accurately!
        let (r_l, z_l, _, _) =
            compute_window_zoom_rect(800, 600, 1.0, 0.5, old_win, 0.0, 0.0, old_win.left + 25, 700, work);
        let pinned_x = r_l.left as f64 + 25.0 * z_l;
        assert!((pinned_x - (old_win.left + 25) as f64).abs() <= 1.0, "integer left zoom-out drifted: {pinned_x}");
        let (r_r, z_r, _, _) =
            compute_window_zoom_rect(800, 600, 1.0, 1.5, old_win, 0.0, 0.0, old_win.right - 25, 700, work);
        let pinned_xr = r_r.left as f64 + (800.0 - 25.0) * z_r;
        assert!((pinned_xr - (old_win.right - 25) as f64).abs() <= 1.0, "integer right zoom-in drifted: {pinned_xr}");
    }
}

#[test]
fn test_zoom_out_floor_never_becomes_tiny_square() {
    use zero_core::{compute_window_zoom_rect, WinRect};

    let work = WinRect {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1400,
    };
    let cur = WinRect {
        left: 880,
        top: 400,
        right: 1680,
        bottom: 1000,
    };

    // Extreme zoom-out on 800x600 stops cleanly at 120x90 (Tier 0 Close-only micro window, never 1px dot!)
    let (r_min, z_min, _, _) =
        compute_window_zoom_rect(800, 600, 1.0, 0.01, cur, 0.0, 0.0, 1280, 700, work);
    assert_eq!((r_min.width(), r_min.height()), (120, 90));
    assert!((z_min - 0.15).abs() < 1e-6);

    // Extreme zoom-out on giant 4000x3000 stays >= 120x90
    let (r_giant_min, _, _, _) =
        compute_window_zoom_rect(4000, 3000, 0.4, 0.005, work, 0.0, 0.0, 1280, 700, work);
    assert!(
        r_giant_min.width() >= 120 && r_giant_min.height() >= 90,
        "got {}x{}",
        r_giant_min.width(),
        r_giant_min.height()
    );

    // Ultra-deep zoom past 4096px caps each axis independently at 4096px (4096x4096 for 2400x3600 at 2.0) and zooms out monotonically
    let (r_over, z_over, px_o, py_o) =
        compute_window_zoom_rect(2400, 3600, 0.5, 2.0, work, 0.0, 0.0, 1280, 700, work);
    assert_eq!((r_over.width(), r_over.height()), (4096, 4096));
    let (_, z_step1, _, _) =
        compute_window_zoom_rect(2400, 3600, z_over, z_over / 1.15, r_over, px_o, py_o, 1280, 700, work);
    assert!(z_step1 < z_over && z_step1 > 1.5);
}

#[test]
fn test_long_image_zoom_width_and_unrestricted_top() {
    use zero_core::{compute_window_zoom_rect, snap_window_rect, WinRect};

    let work = WinRect {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1400,
    };
    let mon = WinRect {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1440,
    };

    // Ultra-long 1080x12000 screenshot zoomed to 100% keeps FULL 1080px width (1080x4096) and allows negative top
    let init_long = WinRect {
        left: 1217,
        top: 0,
        right: 1343,
        bottom: 1400,
    };
    let (r_long, z_long, _, _) =
        compute_window_zoom_rect(1080, 12000, 1400.0 / 12000.0, 1.0, init_long, 0.0, 0.0, 1280, 700, work);
    assert_eq!((r_long.width(), r_long.height()), (1080, 4096));
    assert!((z_long - 1.0).abs() < 1e-6);
    assert!(r_long.top < 0, "tall zoomed window must extend above top: {:?}", r_long);

    // Medium-long 800x3200 zoomed to 100% yields 800x3200 and dragging far above top (-1800) is NOT clamped back to 0
    let (r_med, _, _, _) =
        compute_window_zoom_rect(800, 3200, 1400.0 / 3200.0, 1.0, init_long, 0.0, 0.0, 1280, 700, work);
    assert_eq!((r_med.width(), r_med.height()), (800, 3200));
    let dragged = WinRect {
        left: 880,
        top: -1800,
        right: 1680,
        bottom: 1400,
    };
    let snapped = snap_window_rect(dragged, work, mon, 8);
    assert_eq!((snapped.top, snapped.bottom), (-1800, 1400));
}

#[allow(dead_code)]
fn _keep(_: PathBuf) {}
