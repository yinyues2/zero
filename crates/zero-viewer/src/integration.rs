use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegEnumValueW,
    RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CLASSES_ROOT,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, SHChangeNotify, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
    SHCNE_ASSOCCHANGED, SHCNF_FLUSH, SHCNF_IDLIST, SIGDN_FILESYSPATH,
};

use zero_core::{detect_system_language, parse_hex_color, strings, UiLang, ACCENT_PRESETS, SUPPORTED_IMAGE_EXTS};

/// Dedicated COM CLSID for `ZeroThumb.dll` (`IThumbnailProvider` + `IInitializeWithStream`).
pub const ZERO_THUMB_CLSID: &str = "{8F4E29C1-5B73-4D6A-9E18-3A2C7B0F5D41}";
const SHELLEX_THUMB_IID: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
const SHELL_THUMB_REV: &str = "1.2.11";

/// `ZeroThumb.dll` embedded at release build time so `dist\` remains a single-EXE portable package.
const EMBEDDED_THUMB_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ZeroThumb.dll"));

/// Formats natively thumbnailed by Windows 11 built-in codecs (never overridden by ZeroThumb).
const WIN_BUILTIN_THUMB_EXTS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "jfi", "png", "webp", "gif", "bmp", "dib", "rle", "ico", "tif",
    "tiff", "jxr", "wdp",
];

/// Formats where Windows 11 lacks a working built-in thumbnailer (or ships a broken stub such as `.jxl` / DX10 `.dds`).
const ZERO_ALWAYS_THUMB_EXTS: &[&str] = &[
    "apng", "jxl", "svg", "svgz", "psd", "psb", "cur", "tga", "dds", "exr", "hdr", "rgbe", "qoi",
    "pnm", "pam", "pbm", "pgm", "ppm", "ff", "hdp", "cbz",
];

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn reg_key_exists_root(root: HKEY, subkey: &str) -> bool {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    let ok = unsafe { RegOpenKeyExW(root, PCWSTR(w.as_ptr()), 0, KEY_READ, &mut hkey).is_ok() };
    if ok {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
    }
    ok
}

fn reg_key_exists(subkey: &str) -> bool {
    reg_key_exists_root(HKEY_CURRENT_USER, subkey)
}

fn reg_get_sz_root(root: HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(root, PCWSTR(w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let vname = value_name.map(to_wide);
        let vptr = vname
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let mut rtype = REG_VALUE_TYPE(0);
        let mut len = 0u32;
        let q1 = RegQueryValueExW(hkey, vptr, None, Some(&mut rtype), None, Some(&mut len));
        if q1.is_err() || rtype != REG_SZ || len < 2 {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let q2 = RegQueryValueExW(
            hkey,
            vptr,
            None,
            Some(&mut rtype),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        );
        let _ = RegCloseKey(hkey);
        if q2.is_err() {
            return None;
        }
        let u16_n = (len as usize) / 2;
        let mut wide = Vec::with_capacity(u16_n);
        for ch in buf[..u16_n * 2].chunks_exact(2) {
            let v = u16::from_le_bytes([ch[0], ch[1]]);
            if v == 0 {
                break;
            }
            wide.push(v);
        }
        Some(String::from_utf16_lossy(&wide))
    }
}

fn reg_set_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("创建注册表键失败 ({subkey}): {e}"))?;

        let vname = value_name.map(to_wide);
        let vptr = vname
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let wdata = to_wide(data);
        let bytes = std::slice::from_raw_parts(wdata.as_ptr() as *const u8, wdata.len() * 2);
        let res = RegSetValueExW(hkey, vptr, 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        res.ok()
            .map_err(|e| format!("写入注册表值失败 ({subkey}): {e}"))
    }
}

fn reg_set_dword(subkey: &str, value_name: &str, val: u32) -> Result<(), String> {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("创建注册表键失败 ({subkey}): {e}"))?;

        let vname = to_wide(value_name);
        let bytes = val.to_le_bytes();
        let res = RegSetValueExW(hkey, PCWSTR(vname.as_ptr()), 0, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(hkey);
        res.ok()
            .map_err(|e| format!("写入注册表值失败 ({subkey}): {e}"))
    }
}

fn reg_delete_tree(subkey: &str) {
    let w = to_wide(subkey);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()));
    }
}

fn reg_delete_value(subkey: &str, value_name: &str) {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), 0, KEY_WRITE, &mut hkey).is_ok() {
            let v = to_wide(value_name);
            let _ = RegDeleteValueW(hkey, PCWSTR(v.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn reg_delete_key_if_empty(subkey: &str) {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    let is_empty = unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return;
        }
        let mut subkeys = 1u32;
        let mut values = 1u32;
        let ok = RegQueryInfoKeyW(
            hkey,
            PWSTR::null(),
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && subkeys == 0 && values == 0
    };
    if is_empty {
        unsafe {
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()));
        }
    }
}

pub fn notify_shell() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

pub fn notify_shell_flush() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST | SHCNF_FLUSH, None, None);
    }
}

fn hklm_has_thumbnail_handler(ext: &str) -> bool {
    let k1 = format!(r"Software\Classes\.{ext}\ShellEx\{SHELLEX_THUMB_IID}");
    let k2 = format!(r"Software\Classes\SystemFileAssociations\.{ext}\ShellEx\{SHELLEX_THUMB_IID}");
    reg_get_sz_root(HKEY_LOCAL_MACHINE, &k1, None)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
        || reg_get_sz_root(HKEY_LOCAL_MACHINE, &k2, None)
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
}

fn should_register_zero_thumb(ext: &str) -> bool {
    if WIN_BUILTIN_THUMB_EXTS.contains(&ext) {
        return false;
    }
    if ZERO_ALWAYS_THUMB_EXTS.contains(&ext) {
        return true;
    }
    !hklm_has_thumbnail_handler(ext)
}

fn shell_thumb_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let trimmed = local.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("Zero");
        }
    }
    std::env::temp_dir().join("ZeroThumb")
}

fn shell_thumb_dll_path() -> PathBuf {
    shell_thumb_dir().join("ZeroThumb.dll")
}

fn load_thumb_dll_payload() -> Result<Vec<u8>, String> {
    if !EMBEDDED_THUMB_DLL.is_empty() {
        return Ok(EMBEDDED_THUMB_DLL.to_vec());
    }
    // Dev / cargo-test fallback: look for sibling ZeroThumb.dll next to current_exe()
    let sib = get_current_exe_dir().join("ZeroThumb.dll");
    if sib.is_file() {
        return std::fs::read(&sib).map_err(|e| format!("读取缩略图模块失败: {e}"));
    }
    Err("当前构建未内嵌缩略图模块 ZeroThumb.dll（请使用 build_dist.ps1 构建）".to_string())
}

fn deploy_shell_thumb_dll() -> Result<PathBuf, String> {
    let payload = load_thumb_dll_payload()?;
    let dir = shell_thumb_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建缩略图模块目录失败: {e}"))?;

    // Opportunistically clean any stale old copies left from hot-upgrade while DllHost was active
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if name.starts_with("ZeroThumb.old.") && name.ends_with(".dll") {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }

    let dst = shell_thumb_dll_path();
    if let Ok(existing) = std::fs::read(&dst) {
        if existing.len() == payload.len() && existing == payload {
            return Ok(dst);
        }
    }

    if std::fs::write(&dst, &payload).is_ok() {
        return Ok(dst);
    }

    // If DllHost.exe currently holds ZeroThumb.dll mapped, NTFS allows atomic rename of the loaded DLL
    let backup = dir.join(format!("ZeroThumb.old.{}.dll", std::process::id()));
    let _ = std::fs::remove_file(&backup);
    if std::fs::rename(&dst, &backup).is_ok() {
        std::fs::write(&dst, &payload).map_err(|e| format!("写入 ZeroThumb.dll 失败: {e}"))?;
        let _ = std::fs::remove_file(&backup);
        return Ok(dst);
    }

    Err("更新 ZeroThumb.dll 失败（模块正被系统占用，请稍后重试）".to_string())
}

pub fn is_shell_thumbnails_enabled() -> bool {
    let inproc_key = format!(r"Software\Classes\CLSID\{ZERO_THUMB_CLSID}\InProcServer32");
    if let Some(dll_str) = reg_get_sz_root(HKEY_CURRENT_USER, &inproc_key, None) {
        let p = PathBuf::from(dll_str.trim());
        p.is_file()
    } else {
        false
    }
}

pub fn set_shell_thumb_opt_out(opt_out: bool) {
    if opt_out {
        if reg_key_exists(r"Software\Zero") {
            let _ = reg_set_sz(r"Software\Zero", Some("ShellThumbOptOut"), "1");
        }
    } else {
        reg_delete_value(r"Software\Zero", "ShellThumbOptOut");
    }
}

fn is_shell_thumb_opt_out() -> bool {
    reg_get_sz_root(HKEY_CURRENT_USER, r"Software\Zero", Some("ShellThumbOptOut"))
        .as_deref()
        == Some("1")
}

pub fn set_shell_thumbnails_enabled(enabled: bool) -> Result<usize, String> {
    let clsid_key = format!(r"Software\Classes\CLSID\{ZERO_THUMB_CLSID}");
    let inproc_key = format!(r"{clsid_key}\InProcServer32");
    const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Approved";

    if enabled {
        let dll_path = deploy_shell_thumb_dll()?;
        let dll_str = dll_path.to_string_lossy();

        reg_set_sz(&clsid_key, None, "Zero Thumbnail Provider")?;
        reg_set_sz(&inproc_key, None, &dll_str)?;
        reg_set_sz(&inproc_key, Some("ThreadingModel"), "Both")?;
        reg_set_sz(APPROVED_KEY, Some(ZERO_THUMB_CLSID), "Zero Thumbnail Provider")?;

        let mut count = 0usize;
        for &ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            if !should_register_zero_thumb(ext) {
                continue;
            }
            let ext_key = format!(r"Software\Classes\.{ext}");
            let ext_sh = format!(r"{ext_key}\ShellEx\{SHELLEX_THUMB_IID}");
            reg_set_sz(&ext_sh, None, ZERO_THUMB_CLSID)?;

            // Ensure Windows Explorer recognizes the extension as an image when missing PerceivedType
            let hkcr_ext = format!(r".{ext}");
            if reg_get_sz_root(HKEY_CLASSES_ROOT, &hkcr_ext, Some("PerceivedType"))
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
            {
                let _ = reg_set_sz(&ext_key, Some("PerceivedType"), "image");
                let _ = reg_set_sz(&ext_key, Some("ZeroThumbPT"), "1");
            }

            let sfa_key = format!(r"Software\Classes\SystemFileAssociations\.{ext}");
            let sfa_sh = format!(r"{sfa_key}\ShellEx\{SHELLEX_THUMB_IID}");
            reg_set_sz(&sfa_sh, None, ZERO_THUMB_CLSID)?;
            // Native Windows photo thumbnail treatment (no ugly corner app-icon badge)
            let _ = reg_set_dword(&sfa_key, "Treatment", 2);
            let _ = reg_set_sz(&sfa_key, Some("TypeOverlay"), "");
            count += 1;
        }

        if reg_key_exists(r"Software\Zero") {
            reg_delete_value(r"Software\Zero", "ShellThumbOptOut");
            let _ = reg_set_sz(r"Software\Zero", Some("ShellThumbRev"), SHELL_THUMB_REV);
        }
        notify_shell();
        Ok(count)
    } else {
        for &ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            let ext_key = format!(r"Software\Classes\.{ext}");
            let ext_shex = format!(r"{ext_key}\ShellEx");
            let ext_sh = format!(r"{ext_shex}\{SHELLEX_THUMB_IID}");
            if reg_get_sz_root(HKEY_CURRENT_USER, &ext_sh, None).as_deref() == Some(ZERO_THUMB_CLSID) {
                reg_delete_tree(&ext_sh);
                reg_delete_key_if_empty(&ext_shex);
            }
            if reg_get_sz_root(HKEY_CURRENT_USER, &ext_key, Some("ZeroThumbPT")).as_deref() == Some("1") {
                reg_delete_value(&ext_key, "PerceivedType");
                reg_delete_value(&ext_key, "ZeroThumbPT");
            }
            reg_delete_key_if_empty(&ext_key);

            let sfa_key = format!(r"Software\Classes\SystemFileAssociations\.{ext}");
            let sfa_shex = format!(r"{sfa_key}\ShellEx");
            let sfa_sh = format!(r"{sfa_shex}\{SHELLEX_THUMB_IID}");
            if reg_get_sz_root(HKEY_CURRENT_USER, &sfa_sh, None).as_deref() == Some(ZERO_THUMB_CLSID) {
                reg_delete_tree(&sfa_sh);
                reg_delete_key_if_empty(&sfa_shex);
                reg_delete_value(&sfa_key, "Treatment");
                reg_delete_value(&sfa_key, "TypeOverlay");
            }
            reg_delete_key_if_empty(&sfa_key);
        }

        reg_delete_tree(&clsid_key);
        reg_delete_value(APPROVED_KEY, ZERO_THUMB_CLSID);
        reg_delete_value(r"Software\Zero", "ShellThumbRev");

        let dir = shell_thumb_dir();
        let dll = shell_thumb_dll_path();
        if dll.exists() && std::fs::remove_file(&dll).is_err() {
            // If DllHost.exe hasn't finished idle unload yet, move out of %LOCALAPPDATA%\Zero into %TEMP%
            let tmp = std::env::temp_dir().join(format!("ZeroThumb_unloaded_{}.tmp", std::process::id()));
            let _ = std::fs::rename(&dll, &tmp);
        }
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.starts_with("ZeroThumb.old.") {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
        let _ = std::fs::remove_dir(&dir);

        notify_shell();
        Ok(0)
    }
}

pub fn refresh_shell_thumbnails() -> Result<usize, String> {
    let n = if is_shell_thumbnails_enabled() {
        set_shell_thumbnails_enabled(true)?
    } else {
        0
    };
    notify_shell_flush();
    Ok(n)
}

/// Automatically deploy/upgrade `ZeroThumb.dll` & 60+ format associations when the user has already
/// opted into Zero's system default-app integration (unless they manually toggled shell thumbnails off).
pub fn auto_sync_shell_thumbnails_if_associated() {
    if !is_default_app_registered() || is_shell_thumb_opt_out() {
        return;
    }
    let rev = reg_get_sz_root(HKEY_CURRENT_USER, r"Software\Zero", Some("ShellThumbRev"));
    if rev.as_deref() != Some(SHELL_THUMB_REV) || !is_shell_thumbnails_enabled() {
        // Refresh Capabilities\FileAssociations for any newly added formats too
        if let Ok(exe) = std::env::current_exe() {
            let _ = set_default_app_registered(true, &exe);
        } else {
            let _ = set_shell_thumbnails_enabled(true);
        }
    }
}

pub fn is_context_menu_enabled() -> bool {
    reg_key_exists(r"Software\Classes\SystemFileAssociations\image\shell\ZeroViewer")
}

pub fn is_default_app_registered() -> bool {
    reg_key_exists(r"Software\Zero\Capabilities")
}

#[allow(dead_code)]
pub fn set_context_menu_enabled(enabled: bool, exe_path: &Path) -> Result<(), String> {
    set_context_menu_enabled_for_lang(enabled, exe_path, detect_system_language())
}

pub fn set_context_menu_enabled_for_lang(
    enabled: bool,
    exe_path: &Path,
    lang: UiLang,
) -> Result<(), String> {
    let loc = strings(lang);
    let exe_str = exe_path.to_string_lossy();
    let cmd = format!("\"{exe_str}\" \"%1\"");
    let icon = format!("\"{exe_str}\",0");

    if enabled {
        let base = r"Software\Classes\SystemFileAssociations\image\shell\ZeroViewer";
        reg_set_sz(base, None, loc.shell_ctx_verb)?;
        reg_set_sz(base, Some("MUIVerb"), loc.shell_ctx_verb)?;
        reg_set_sz(base, Some("Icon"), &icon)?;
        reg_set_sz(&format!(r"{base}\command"), None, &cmd)?;

        for ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            let sk = format!(r"Software\Classes\SystemFileAssociations\.{ext}\shell\ZeroViewer");
            reg_set_sz(&sk, None, loc.shell_ctx_verb)?;
            reg_set_sz(&sk, Some("MUIVerb"), loc.shell_ctx_verb)?;
            reg_set_sz(&sk, Some("Icon"), &icon)?;
            reg_set_sz(&format!(r"{sk}\command"), None, &cmd)?;
        }

        set_default_app_registered_for_lang(true, exe_path, lang)?;
    } else {
        reg_delete_tree(r"Software\Classes\SystemFileAssociations\image\shell\ZeroViewer");
        for ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            let sfa_ext = format!(r"Software\Classes\SystemFileAssociations\.{ext}");
            let sfa_shell = format!(r"{sfa_ext}\shell");
            reg_delete_tree(&format!(r"{sfa_shell}\ZeroViewer"));
            reg_delete_key_if_empty(&sfa_shell);
            reg_delete_key_if_empty(&sfa_ext);
        }
        set_default_app_registered_for_lang(false, exe_path, lang)?;
    }

    notify_shell();
    heal_shell_mui_cache_for_current_exe();
    Ok(())
}

#[allow(dead_code)]
pub fn set_default_app_registered(enabled: bool, exe_path: &Path) -> Result<(), String> {
    set_default_app_registered_for_lang(enabled, exe_path, detect_system_language())
}

pub fn set_default_app_registered_for_lang(
    enabled: bool,
    exe_path: &Path,
    lang: UiLang,
) -> Result<(), String> {
    let loc = strings(lang);
    let exe_str = exe_path.to_string_lossy();
    let cmd = format!("\"{exe_str}\" \"%1\"");
    let icon = format!("\"{exe_str}\",0");

    if enabled {
        reg_set_sz(r"Software\Classes\Zero.ImageFile", None, loc.shell_file_type)?;
        reg_set_sz(r"Software\Classes\Zero.ImageFile\DefaultIcon", None, &icon)?;
        reg_set_sz(r"Software\Classes\Zero.ImageFile\shell\open", Some("FriendlyAppName"), loc.app_title_blank)?;
        reg_set_sz(r"Software\Classes\Zero.ImageFile\shell\open\command", None, &cmd)?;

        reg_set_sz(
            r"Software\Classes\Applications\Zero.exe",
            Some("FriendlyAppName"),
            loc.app_title_blank,
        )?;
        reg_set_sz(r"Software\Classes\Applications\Zero.exe\DefaultIcon", None, &icon)?;
        reg_set_sz(
            r"Software\Classes\Applications\Zero.exe\shell\open",
            Some("FriendlyAppName"),
            loc.app_title_blank,
        )?;
        reg_set_sz(
            r"Software\Classes\Applications\Zero.exe\shell\open\command",
            None,
            &cmd,
        )?;

        reg_set_sz(r"Software\Zero\Capabilities", Some("ApplicationName"), loc.app_title_blank)?;
        reg_set_sz(
            r"Software\Zero\Capabilities",
            Some("ApplicationDescription"),
            loc.shell_app_desc,
        )?;
        for ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            reg_set_sz(
                r"Software\Zero\Capabilities\FileAssociations",
                Some(&format!(".{ext}")),
                "Zero.ImageFile",
            )?;
            let owp = format!(r"Software\Classes\.{ext}\OpenWithProgids");
            let _ = reg_set_sz(&owp, Some("Zero.ImageFile"), "");
        }
        reg_set_sz(
            r"Software\RegisteredApplications",
            Some("ZeroViewer"),
            r"Software\Zero\Capabilities",
        )?;
        // Pair Windows built-in thumbnails with ZeroThumb for all missing formats (unless user opted out)
        if !is_shell_thumb_opt_out() {
            let _ = set_shell_thumbnails_enabled(true);
        }
    } else {
        let _ = set_shell_thumbnails_enabled(false);
        for ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            let ext_key = format!(r"Software\Classes\.{ext}");
            let owp = format!(r"{ext_key}\OpenWithProgids");
            reg_delete_value(&owp, "Zero.ImageFile");
            reg_delete_key_if_empty(&owp);
            reg_delete_key_if_empty(&ext_key);
        }
        reg_delete_tree(r"Software\Classes\Zero.ImageFile");
        reg_delete_tree(r"Software\Classes\Applications\Zero.exe");
        reg_delete_tree(r"Software\Zero");
        reg_delete_value(r"Software\RegisteredApplications", "ZeroViewer");
    }
    notify_shell();
    heal_shell_mui_cache_for_current_exe();
    Ok(())
}

/// Self-heal any stale or mojibake `Zero.exe.FriendlyAppName` entry in Windows Shell MuiCache
/// so Windows 11's "Open With" dialog immediately displays clean `Zero (零)`.
pub fn heal_shell_mui_cache_for_current_exe() {
    const MUI_SUBKEY: &str =
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
    const CLEAN_NAME: &str = "Zero (零)";

    let sub_w = to_wide(MUI_SUBKEY);
    let mut hkey = HKEY::default();
    let open_ok = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ | KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
    };
    if !open_ok {
        return;
    }

    let mut to_fix: Vec<Vec<u16>> = Vec::new();
    let mut idx = 0u32;
    let mut name_buf = vec![0u16; 1024];
    let mut data_buf = vec![0u8; 2048];
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut reg_type = 0u32;
        let res = unsafe {
            RegEnumValueW(
                hkey,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut reg_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if res.is_err() {
            break;
        }
        idx += 1;

        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(r"\zero.exe.friendlyappname") || lower == "zero.exe.friendlyappname" {
            let cur_val = if reg_type == REG_SZ.0 && data_len >= 2 {
                let u16_count = (data_len as usize) / 2;
                let mut wide = Vec::with_capacity(u16_count);
                for chunk in data_buf[..u16_count * 2].chunks_exact(2) {
                    let v = u16::from_le_bytes([chunk[0], chunk[1]]);
                    if v == 0 {
                        break;
                    }
                    wide.push(v);
                }
                String::from_utf16_lossy(&wide)
            } else {
                String::new()
            };
            if cur_val != CLEAN_NAME {
                let mut vn = name_buf[..name_len as usize].to_vec();
                vn.push(0);
                to_fix.push(vn);
            }
        }
    }

    let clean_w = to_wide(CLEAN_NAME);
    let clean_bytes = unsafe {
        std::slice::from_raw_parts(clean_w.as_ptr() as *const u8, clean_w.len() * 2)
    };
    for vn in to_fix {
        unsafe {
            let _ = RegSetValueExW(hkey, PCWSTR(vn.as_ptr()), 0, REG_SZ, Some(clean_bytes));
        }
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }
}

/// Native Windows 11 modern folder picker dialog (`IFileOpenDialog` with `FOS_PICKFOLDERS`).
pub fn pick_folder_dialog(owner: HWND, title: &str) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        let _ = dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        let wtitle = to_wide(title);
        let _ = dialog.SetTitle(PCWSTR(wtitle.as_ptr()));
        if dialog.Show(owner).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        if pwstr.0.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *pwstr.0.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(pwstr.0, len);
        let path = PathBuf::from(OsString::from_wide(slice));
        CoTaskMemFree(Some(pwstr.0 as *const _));
        Some(path)
    }
}

/// Native Windows 11 color picker (`ChooseColorW`) pre-populated with Zero's 8 studio accent swatches.
pub fn pick_accent_color_dialog(owner: HWND, initial_hex: &str) -> Option<String> {
    let init = parse_hex_color(initial_hex).unwrap_or([235, 69, 125]);
    let mut cust = [COLORREF(0x00F1_F5F9); 16];
    for (i, &(_, hex)) in ACCENT_PRESETS.iter().enumerate() {
        if i < 16 {
            if let Some([r, g, b]) = parse_hex_color(hex) {
                cust[i] = COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16));
            }
        }
    }
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: COLORREF((init[0] as u32) | ((init[1] as u32) << 8) | ((init[2] as u32) << 16)),
        lpCustColors: cust.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    unsafe {
        if ChooseColorW(&mut cc).as_bool() {
            let v = cc.rgbResult.0;
            let r = (v & 0xFF) as u8;
            let g = ((v >> 8) & 0xFF) as u8;
            let b = ((v >> 16) & 0xFF) as u8;
            Some(format!("#{r:02X}{g:02X}{b:02X}"))
        } else {
            None
        }
    }
}

pub fn get_current_exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}
