#![windows_subsystem = "windows"]

mod glass;
mod input;
mod integration;
mod loader;
mod menu;
mod osc;
mod popup_menu;
mod prefs_window;
mod renderer;
mod typography;
mod updater;
mod wallpaper;
mod window;

use std::path::PathBuf;

use zero_core::{
    decode_file_unlocked, detach_working_directory, DecodedFrame, LanguagePref, ZeroConfig,
};

fn main() {
    // 1. Parse CLI arguments and canonicalize path BEFORE detaching CWD
    let mut raw_args: Vec<String> = std::env::args().skip(1).collect();
    let mut no_activate = false;
    let mut self_test_gpu = false;
    let mut self_test_prefs_ms: Option<u32> = None;
    let mut lang_override: Option<LanguagePref> = None;
    let mut export_cfg_path: Option<PathBuf> = None;
    let mut import_cfg_path: Option<PathBuf> = None;
    let mut reg_ctx: Option<bool> = None;
    let mut reg_thumbs: Option<bool> = None;
    let mut apply_update: Option<(u32, PathBuf)> = None;
    let mut reopen_arg: Option<PathBuf> = None;
    let mut cleanup_dir_arg: Option<PathBuf> = None;
    let mut file_arg: Option<PathBuf> = None;

    let mut it = raw_args.drain(..).peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--no-activate" => no_activate = true,
            "--self-test-gpu" => self_test_gpu = true,
            "--apply-update" => {
                if let (Some(pid_s), Some(dir_s)) = (it.next(), it.next()) {
                    let pid = pid_s.parse::<u32>().unwrap_or(0);
                    apply_update = Some((pid, PathBuf::from(dir_s)));
                }
            }
            "--reopen" => {
                if let Some(p_str) = it.next() {
                    reopen_arg = Some(PathBuf::from(p_str));
                }
            }
            "--cleanup-dir" => {
                if let Some(p_str) = it.next() {
                    cleanup_dir_arg = Some(PathBuf::from(p_str));
                }
            }
            "--self-test-prefs" => {
                let parsed = it.peek().and_then(|s| s.parse::<u32>().ok());
                if parsed.is_some() {
                    let _ = it.next();
                }
                self_test_prefs_ms = Some(parsed.unwrap_or(350));
            }
            "--lang" => {
                if let Some(code) = it.next() {
                    lang_override = LanguagePref::from_cli_str(&code);
                }
            }
            "--export-config" => {
                if let Some(p_str) = it.next() {
                    let p = PathBuf::from(&p_str);
                    let abs = if p.is_relative() {
                        std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
                    } else {
                        p
                    };
                    export_cfg_path = Some(abs);
                }
            }
            "--import-config" => {
                if let Some(p_str) = it.next() {
                    let p = PathBuf::from(&p_str);
                    let abs = std::fs::canonicalize(&p).unwrap_or_else(|_| {
                        if p.is_relative() {
                            std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
                        } else {
                            p
                        }
                    });
                    import_cfg_path = Some(abs);
                }
            }
            "--enable-context-menu" => reg_ctx = Some(true),
            "--disable-context-menu" => reg_ctx = Some(false),
            "--enable-thumbnails" => reg_thumbs = Some(true),
            "--disable-thumbnails" => reg_thumbs = Some(false),
            _ => {
                if file_arg.is_none() {
                    let p = PathBuf::from(&arg);
                    file_arg = Some(std::fs::canonicalize(&p).unwrap_or(p));
                }
            }
        }
    }

    // 2. IMMEDIATELY detach working directory so Explorer NEVER reports "folder in use"
    detach_working_directory();

    if let Some((parent_pid, target_dir)) = apply_update {
        let code = updater::run_apply_update_cli(parent_pid, &target_dir, reopen_arg.as_deref());
        std::process::exit(code);
    }

    // Clean up any leftover Zero.exe.old or finished temp update staging directory
    let startup_exe_dir = integration::get_current_exe_dir();
    updater::cleanup_update_leftovers(&startup_exe_dir, cleanup_dir_arg.as_deref());

    // Self-heal any stale mojibake Windows Shell MuiCache entry for Zero.exe
    integration::heal_shell_mui_cache_for_current_exe();

    if let Some(enable) = reg_thumbs {
        let code = if integration::set_shell_thumbnails_enabled(enable).is_ok() {
            0
        } else {
            1
        };
        std::process::exit(code);
    }

    if let Some(dest) = export_cfg_path {
        let exe_dir = integration::get_current_exe_dir();
        let cfg = ZeroConfig::load_or_default(&exe_dir);
        let code = if cfg.export_to_file(&dest).is_ok() { 0 } else { 1 };
        std::process::exit(code);
    }
    if let Some(src) = import_cfg_path {
        let exe_dir = integration::get_current_exe_dir();
        let code = match ZeroConfig::import_from_file(&src, &exe_dir) {
            Ok((cfg, _)) => {
                if cfg.save(&exe_dir).is_ok() {
                    0
                } else {
                    1
                }
            }
            Err(_) => 1,
        };
        std::process::exit(code);
    }

    if let Some(enable) = reg_ctx {
        if let Ok(exe) = std::env::current_exe() {
            let exe_dir = integration::get_current_exe_dir();
            let cfg = ZeroConfig::load_or_default(&exe_dir);
            let lang = lang_override
                .map(|p| p.resolve())
                .unwrap_or_else(|| cfg.general.effective_language());
            let code = if integration::set_context_menu_enabled_for_lang(enable, &exe, lang).is_ok()
            {
                0
            } else {
                1
            };
            std::process::exit(code);
        }
    }

    if self_test_gpu {
        let code = run_gpu_self_test(file_arg.as_deref());
        std::process::exit(code);
    }

    if let Some(ms) = self_test_prefs_ms {
        let code = if window::run_viewer_with_opts(
            None,
            true,
            Some((prefs_window::PrefsTab::General, Some(ms))),
            lang_override,
        )
        .is_ok()
        {
            0
        } else {
            1
        };
        std::process::exit(code);
    }

    // Automatically deploy/update missing-format Windows Explorer thumbnail handler when already integrated
    integration::auto_sync_shell_thumbnails_if_associated();

    if window::run_viewer(file_arg, no_activate, lang_override).is_err() {
        std::process::exit(1);
    }
}

fn run_gpu_self_test(optional_image: Option<&std::path::Path>) -> i32 {
    let Ok(mut r) = renderer::Renderer::new_headless() else {
        return 10;
    };

    // Test A: 1:1 Bit-Exact Original Fidelity on known RGBA test pattern (0 RGB error)
    let w = 64u32;
    let h = 64u32;
    let mut src_rgba = vec![255u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            src_rgba[i] = ((x * 4) & 0xFF) as u8;
            src_rgba[i + 1] = ((y * 4) & 0xFF) as u8;
            src_rgba[i + 2] = (((x + y) * 2) & 0xFF) as u8;
            src_rgba[i + 3] = 255;
        }
    }
    let frame = DecodedFrame {
        width: w,
        height: h,
        rgba: src_rgba.clone(),
        delay_ms: 0,
        has_alpha: false,
        hdr_rgba16f: None,
    };
    let Ok(readback) = r.render_offscreen_1to1(&frame) else {
        return 11;
    };
    for i in 0..(w * h) as usize {
        if readback[i * 4] != src_rgba[i * 4]
            || readback[i * 4 + 1] != src_rgba[i * 4 + 1]
            || readback[i * 4 + 2] != src_rgba[i * 4 + 2]
        {
            return 12;
        }
    }

    // Test B: Giant >16384px long-strip image (2048 x 20000) auto-tiling GPU upload
    let gw = 2048u32;
    let gh = 20000u32;
    let giant = DecodedFrame {
        width: gw,
        height: gh,
        rgba: vec![128u8; (gw as usize) * (gh as usize) * 4],
        delay_ms: 0,
        has_alpha: false,
        hdr_rgba16f: None,
    };
    if r.upload_frame(&giant, 0, false, false).is_err() {
        return 13;
    }
    let tile_count = r.current_grid.as_ref().map(|g| g.tiles.len()).unwrap_or(0);
    if tile_count < 5 {
        return 14;
    }

    // Test C: Optical Liquid Glass HLSL pipeline + Windows 11 scRGB HDR 16-bit float pipeline
    if r.self_test_glass_shader().is_err() {
        return 17;
    }
    if r.self_test_hdr_shader().is_err() {
        return 18;
    }

    if let Some(path) = optional_image {
        let Ok(img) = decode_file_unlocked(path) else {
            return 15;
        };
        if let Some(f) = img.frames.first() {
            if r.upload_frame(f, 0, false, false).is_err() {
                return 16;
            }
        }
    }

    0
}
