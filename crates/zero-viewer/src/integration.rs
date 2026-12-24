use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumValueW, RegOpenKeyExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, SHChangeNotify, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS,
    SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SIGDN_FILESYSPATH,
};

use zero_core::{parse_hex_color, ACCENT_PRESETS, SUPPORTED_IMAGE_EXTS};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn reg_key_exists(subkey: &str) -> bool {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    let ok = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), 0, KEY_READ, &mut hkey).is_ok() };
    if ok {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
    }
    ok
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

pub fn notify_shell() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

pub fn is_context_menu_enabled() -> bool {
    reg_key_exists(r"Software\Classes\SystemFileAssociations\image\shell\ZeroViewer")
}

pub fn is_default_app_registered() -> bool {
    reg_key_exists(r"Software\Zero\Capabilities")
}

pub fn set_context_menu_enabled(enabled: bool, exe_path: &Path) -> Result<(), String> {
    let exe_str = exe_path.to_string_lossy();
    let cmd = format!("\"{exe_str}\" \"%1\"");
    let icon = format!("\"{exe_str}\",0");

    if enabled {
        let base = r"Software\Classes\SystemFileAssociations\image\shell\ZeroViewer";
        reg_set_sz(base, None, "在 Zero 中打开")?;
        reg_set_sz(base, Some("MUIVerb"), "在 Zero 中打开")?;
        reg_set_sz(base, Some("Icon"), &icon)?;
        reg_set_sz(&format!(r"{base}\command"), None, &cmd)?;

        for ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            let sk = format!(r"Software\Classes\SystemFileAssociations\.{ext}\shell\ZeroViewer");
            reg_set_sz(&sk, None, "在 Zero 中打开")?;
            reg_set_sz(&sk, Some("MUIVerb"), "在 Zero 中打开")?;
            reg_set_sz(&sk, Some("Icon"), &icon)?;
            reg_set_sz(&format!(r"{sk}\command"), None, &cmd)?;
        }

        set_default_app_registered(true, exe_path)?;
    } else {
        reg_delete_tree(r"Software\Classes\SystemFileAssociations\image\shell\ZeroViewer");
        for ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            reg_delete_tree(&format!(
                r"Software\Classes\SystemFileAssociations\.{ext}\shell\ZeroViewer"
            ));
        }
        set_default_app_registered(false, exe_path)?;
    }

    notify_shell();
    heal_shell_mui_cache_for_current_exe();
    Ok(())
}

pub fn set_default_app_registered(enabled: bool, exe_path: &Path) -> Result<(), String> {
    let exe_str = exe_path.to_string_lossy();
    let cmd = format!("\"{exe_str}\" \"%1\"");
    let icon = format!("\"{exe_str}\",0");

    if enabled {
        reg_set_sz(r"Software\Classes\Zero.ImageFile", None, "Zero (零) 图片")?;
        reg_set_sz(r"Software\Classes\Zero.ImageFile\DefaultIcon", None, &icon)?;
        reg_set_sz(r"Software\Classes\Zero.ImageFile\shell\open", Some("FriendlyAppName"), "Zero (零)")?;
        reg_set_sz(r"Software\Classes\Zero.ImageFile\shell\open\command", None, &cmd)?;

        reg_set_sz(
            r"Software\Classes\Applications\Zero.exe",
            Some("FriendlyAppName"),
            "Zero (零)",
        )?;
        reg_set_sz(r"Software\Classes\Applications\Zero.exe\DefaultIcon", None, &icon)?;
        reg_set_sz(
            r"Software\Classes\Applications\Zero.exe\shell\open",
            Some("FriendlyAppName"),
            "Zero (零)",
        )?;
        reg_set_sz(
            r"Software\Classes\Applications\Zero.exe\shell\open\command",
            None,
            &cmd,
        )?;

        reg_set_sz(r"Software\Zero\Capabilities", Some("ApplicationName"), "Zero (零)")?;
        reg_set_sz(
            r"Software\Zero\Capabilities",
            Some("ApplicationDescription"),
            "Zero (零) — 极速无边框图片查看器",
        )?;
        for ext in SUPPORTED_IMAGE_EXTS.iter().chain(["cbz"].iter()) {
            reg_set_sz(
                r"Software\Zero\Capabilities\FileAssociations",
                Some(&format!(".{ext}")),
                "Zero.ImageFile",
            )?;
        }
        reg_set_sz(
            r"Software\RegisteredApplications",
            Some("ZeroViewer"),
            r"Software\Zero\Capabilities",
        )?;
    } else {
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
