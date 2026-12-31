use std::ffi::c_void;
use std::io::{Cursor, Read};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL};

pub const GITHUB_REPO_URL: &str = "https://github.com/yinyues2/zero";
pub const GITHUB_RELEASES_API: &str = "https://api.github.com/repos/yinyues2/zero/releases/latest";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub html_url: String,
    pub download_url: String,
    pub asset_name: String,
    pub published_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate { current: String },
    Available(ReleaseInfo),
    Downloading { version: String, pct: u8 },
    Applying { version: String },
    Error(String),
}

pub struct UpdateManager {
    state: Arc<Mutex<UpdateState>>,
    ready_to_exit: Arc<AtomicBool>,
    hwnd_val: usize,
    notify_msg: u32,
}

impl UpdateManager {
    pub fn new(hwnd: HWND, notify_msg: u32) -> Self {
        Self {
            state: Arc::new(Mutex::new(UpdateState::Idle)),
            ready_to_exit: Arc::new(AtomicBool::new(false)),
            hwnd_val: hwnd.0 as usize,
            notify_msg,
        }
    }

    pub fn state(&self) -> UpdateState {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(UpdateState::Idle)
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.state(),
            UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Applying { .. }
        )
    }

    pub fn take_ready_to_exit(&self) -> bool {
        self.ready_to_exit.swap(false, Ordering::AcqRel)
    }

    fn post_notify(hwnd_val: usize, msg: u32) {
        if hwnd_val != 0 && msg != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd_val as *mut _), msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn check_for_updates(&self, current_version: &str) {
        if self.is_busy() {
            return;
        }
        if let Ok(mut g) = self.state.lock() {
            *g = UpdateState::Checking;
        }
        let state_w = Arc::clone(&self.state);
        let cur = current_version.trim().trim_start_matches(['v', 'V']).to_string();
        let hwnd_val = self.hwnd_val;
        let notify_msg = self.notify_msg;
        Self::post_notify(hwnd_val, notify_msg);

        std::thread::spawn(move || {
            let outcome = match winhttp_get_bytes(GITHUB_RELEASES_API, &cur, false, None) {
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(body) => match parse_github_release_json(&body) {
                        Ok(info) => {
                            if is_newer_version(&cur, &info.version) {
                                UpdateState::Available(info)
                            } else {
                                UpdateState::UpToDate { current: cur }
                            }
                        }
                        Err(e) => UpdateState::Error(e),
                    },
                    Err(_) => UpdateState::Error("Invalid UTF-8 response".into()),
                },
                Err(e) => UpdateState::Error(e),
            };
            if let Ok(mut g) = state_w.lock() {
                *g = outcome;
            }
            Self::post_notify(hwnd_val, notify_msg);
        });
    }

    pub fn start_download_and_apply(
        &self,
        info: ReleaseInfo,
        exe_dir: PathBuf,
        reopen_file: Option<PathBuf>,
    ) {
        if self.is_busy() {
            return;
        }
        if let Ok(mut g) = self.state.lock() {
            *g = UpdateState::Downloading {
                version: info.version.clone(),
                pct: 0,
            };
        }
        let state_w = Arc::clone(&self.state);
        let exit_w = Arc::clone(&self.ready_to_exit);
        let hwnd_val = self.hwnd_val;
        let notify_msg = self.notify_msg;
        Self::post_notify(hwnd_val, notify_msg);

        std::thread::spawn(move || {
            let cur_ver = env!("CARGO_PKG_VERSION");
            let state_prog = Arc::clone(&state_w);
            let ver_prog = info.version.clone();
            let mut last_pct = 0u8;
            let mut on_progress = |pct: u8| {
                if pct != last_pct {
                    last_pct = pct;
                    if let Ok(mut g) = state_prog.lock() {
                        *g = UpdateState::Downloading {
                            version: ver_prog.clone(),
                            pct,
                        };
                    }
                    Self::post_notify(hwnd_val, notify_msg);
                }
            };

            let dl_res = winhttp_get_bytes(
                &info.download_url,
                cur_ver,
                true,
                Some(&mut on_progress),
            );
            let zip_bytes = match dl_res {
                Ok(b) => b,
                Err(e) => {
                    if let Ok(mut g) = state_w.lock() {
                        *g = UpdateState::Error(e);
                    }
                    Self::post_notify(hwnd_val, notify_msg);
                    return;
                }
            };

            let pid = std::process::id();
            let safe_ver: String = info
                .version
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
                .collect();
            let stage_dir = std::env::temp_dir().join(format!("zero_update_{safe_ver}_{pid}"));
            let _ = std::fs::remove_dir_all(&stage_dir);

            if let Err(e) = extract_release_zip_safely(&zip_bytes, &stage_dir) {
                let _ = std::fs::remove_dir_all(&stage_dir);
                if let Ok(mut g) = state_w.lock() {
                    *g = UpdateState::Error(e);
                }
                Self::post_notify(hwnd_val, notify_msg);
                return;
            }

            let staged_exe = stage_dir.join("Zero.exe");
            if let Err(e) = validate_pe_binary(&staged_exe) {
                let _ = std::fs::remove_dir_all(&stage_dir);
                if let Ok(mut g) = state_w.lock() {
                    *g = UpdateState::Error(e);
                }
                Self::post_notify(hwnd_val, notify_msg);
                return;
            }

            if let Ok(mut g) = state_w.lock() {
                *g = UpdateState::Applying {
                    version: info.version.clone(),
                };
            }
            Self::post_notify(hwnd_val, notify_msg);

            let mut cmd = Command::new(&staged_exe);
            cmd.arg("--apply-update")
                .arg(pid.to_string())
                .arg(&exe_dir)
                .creation_flags(CREATE_NO_WINDOW);
            if let Some(ref f) = reopen_file {
                cmd.arg("--reopen").arg(f);
            }
            match cmd.spawn() {
                Ok(_) => {
                    exit_w.store(true, Ordering::Release);
                    Self::post_notify(hwnd_val, notify_msg);
                }
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&stage_dir);
                    if let Ok(mut g) = state_w.lock() {
                        *g = UpdateState::Error(format!("Launch updater failed: {e}"));
                    }
                    Self::post_notify(hwnd_val, notify_msg);
                }
            }
        });
    }
}

pub fn open_url_in_browser(url: &str) {
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Clean up leftover `Zero.exe.old` and any finished `%TEMP%\zero_update_*` staging folder.
pub fn cleanup_update_leftovers(exe_dir: &Path, cleanup_dir: Option<&Path>) {
    let old_exe = exe_dir.join("Zero.exe.old");
    if old_exe.is_file() {
        let _ = std::fs::remove_file(&old_exe);
    }
    if let Some(dir) = cleanup_dir {
        let temp_root = std::env::temp_dir();
        let is_safe_temp_dir = dir
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with("zero_update_"))
            .unwrap_or(false)
            && dir.starts_with(&temp_root);
        if is_safe_temp_dir {
            let owned = dir.to_path_buf();
            std::thread::spawn(move || {
                for _ in 0..8 {
                    std::thread::sleep(Duration::from_millis(350));
                    if !owned.exists() || std::fs::remove_dir_all(&owned).is_ok() {
                        break;
                    }
                }
            });
        }
    }
}

/// Executed by the staged `Zero.exe --apply-update <parent_pid> <target_dir> [--reopen <file>]`.
/// Waits for the old process to exit, atomically swaps binaries & bundled assets WITHOUT ever touching
/// `zero.toml`, and relaunches the newly installed `Zero.exe`.
pub fn run_apply_update_cli(
    parent_pid: u32,
    target_dir: &Path,
    reopen_file: Option<&Path>,
) -> i32 {
    if parent_pid != 0 {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) {
                if !h.is_invalid() && !h.0.is_null() {
                    let _ = WaitForSingleObject(h, 12_000);
                    let _ = CloseHandle(h);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    let Ok(staged_exe) = std::env::current_exe() else {
        return 2;
    };
    let Some(staged_dir) = staged_exe.parent() else {
        return 2;
    };

    if apply_staged_update_dir(staged_dir, target_dir).is_err() {
        return 3;
    }

    let new_exe = target_dir.join("Zero.exe");
    let mut cmd = Command::new(&new_exe);
    cmd.arg("--cleanup-dir").arg(staged_dir);
    if let Some(f) = reopen_file {
        if f.exists() {
            cmd.arg(f);
        }
    }
    let _ = cmd.spawn();
    0
}

fn is_protected_user_config(rel: &Path) -> bool {
    rel.file_name()
        .and_then(|n| n.to_str())
        .map(|n| {
            n.eq_ignore_ascii_case("zero.toml")
                || n.eq_ignore_ascii_case("zero.toml.tmp")
                || n.eq_ignore_ascii_case("Zero.exe.old")
        })
        .unwrap_or(false)
}

/// Apply all staged release files into `target_dir`, NEVER touching user's `zero.toml`,
/// with atomic swap + rollback protection for `Zero.exe`.
pub fn apply_staged_update_dir(staged_dir: &Path, target_dir: &Path) -> Result<(), String> {
    let staged_exe = staged_dir.join("Zero.exe");
    validate_pe_binary(&staged_exe)?;
    std::fs::create_dir_all(target_dir)
        .map_err(|e| format!("Cannot access target directory: {e}"))?;

    // 1. Copy supporting files first (fonts, zero.example.toml, etc.), strictly skipping zero.toml
    copy_support_files_recursive(staged_dir, staged_dir, target_dir)?;

    // 2. Atomically replace Zero.exe with retry loop + rollback on failure
    let dst_exe = target_dir.join("Zero.exe");
    let bak_exe = target_dir.join("Zero.exe.old");
    if bak_exe.exists() {
        let _ = std::fs::remove_file(&bak_exe);
    }

    let mut had_backup = false;
    if dst_exe.exists() {
        let mut renamed = false;
        for _ in 0..24 {
            if std::fs::rename(&dst_exe, &bak_exe).is_ok() {
                renamed = true;
                had_backup = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        if !renamed {
            return Err("Target Zero.exe is still locked or read-only".into());
        }
    }

    if let Err(e) = std::fs::copy(&staged_exe, &dst_exe) {
        if had_backup {
            let _ = std::fs::rename(&bak_exe, &dst_exe);
        }
        return Err(format!("Failed writing updated Zero.exe: {e}"));
    }

    if had_backup {
        let _ = std::fs::remove_file(&bak_exe);
    }
    Ok(())
}

fn copy_support_files_recursive(
    root: &Path,
    cur: &Path,
    target_root: &Path,
) -> Result<(), String> {
    let entries = std::fs::read_dir(cur).map_err(|e| format!("Read staged dir failed: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        if is_protected_user_config(rel) {
            continue;
        }
        if rel.components().count() == 1
            && rel
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case("Zero.exe"))
                .unwrap_or(false)
        {
            continue;
        }
        let dst = target_root.join(rel);
        if path.is_dir() {
            let _ = std::fs::create_dir_all(&dst);
            copy_support_files_recursive(root, &path, target_root)?;
        } else if path.is_file() {
            if let Some(p) = dst.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let _ = std::fs::copy(&path, &dst);
        }
    }
    Ok(())
}

fn validate_pe_binary(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|_| "Release package missing Zero.exe".to_string())?;
    if meta.len() < 100_000 {
        return Err("Downloaded Zero.exe appears truncated".into());
    }
    let mut f = std::fs::File::open(path).map_err(|e| format!("Open staged exe failed: {e}"))?;
    let mut sig = [0u8; 2];
    f.read_exact(&mut sig)
        .map_err(|_| "Invalid executable header".to_string())?;
    if &sig != b"MZ" {
        return Err("Downloaded Zero.exe failed PE header check".into());
    }
    Ok(())
}

/// Safely extract a portable release ZIP into `dest_dir`:
/// - Handles both flat ZIPs and single top-level wrapper folders (`Zero-vX.Y.Z/...`).
/// - Rejects path traversal (`..` / rooted / drive-prefixed entries).
/// - NEVER extracts `zero.toml` or `zero.toml.tmp`.
pub fn extract_release_zip_safely(zip_bytes: &[u8], dest_dir: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))
        .map_err(|e| format!("Invalid ZIP archive: {e}"))?;

    // Detect optional single top-level folder containing Zero.exe
    let mut strip_prefix: Option<String> = None;
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            let name = entry.name().replace('\\', "/");
            if let Some(rest) = name.strip_suffix("/Zero.exe") {
                if !rest.contains('/') && !rest.is_empty() {
                    strip_prefix = Some(format!("{rest}/"));
                    break;
                }
            }
        }
    }

    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Cannot create staging directory: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Read ZIP entry failed: {e}"))?;
        let raw_name = entry.name().replace('\\', "/");
        let rel_str = if let Some(ref pfx) = strip_prefix {
            raw_name.strip_prefix(pfx).unwrap_or(&raw_name)
        } else {
            &raw_name
        };
        let rel_str = rel_str.trim_start_matches('/');
        if rel_str.is_empty() {
            continue;
        }
        let rel_path = Path::new(rel_str);
        if rel_path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            return Err("Unsafe path detected in ZIP archive".into());
        }
        if is_protected_user_config(rel_path) {
            continue;
        }

        let out_path = dest_dir.join(rel_path);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("Create dir failed: {e}"))?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Create parent dir failed: {e}"))?;
            }
            let mut out = std::fs::File::create(&out_path)
                .map_err(|e| format!("Create file failed: {e}"))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Extract file failed: {e}"))?;
        }
    }
    Ok(())
}

/// Compare two semantic version strings (`1.2.3` vs `v1.2.4`). Returns `true` iff `remote > current`.
pub fn is_newer_version(current: &str, remote: &str) -> bool {
    let parse = |s: &str| -> (u32, u32, u32) {
        let clean = s
            .trim()
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or("");
        let mut parts = clean.split('.');
        let maj = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
        let min = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
        let pat = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
        (maj, min, pat)
    };
    parse(remote) > parse(current)
}

/// Lightweight, dependency-free GitHub Releases latest JSON parser.
pub fn parse_github_release_json(json: &str) -> Result<ReleaseInfo, String> {
    let tag = extract_json_string(json, "tag_name")
        .ok_or_else(|| "Release tag not found in GitHub response".to_string())?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    if version.is_empty() {
        return Err("Empty release version".into());
    }
    let html_url = extract_json_string(json, "html_url")
        .unwrap_or_else(|| format!("{GITHUB_REPO_URL}/releases/tag/{tag}"));
    let published_date = extract_json_string(json, "published_at")
        .map(|s| s.chars().take(10).collect::<String>())
        .unwrap_or_default();

    let all_urls = extract_all_json_strings(json, "browser_download_url");
    let download_url = all_urls
        .iter()
        .find(|u| {
            let low = u.to_ascii_lowercase();
            low.ends_with(".zip") && (low.contains("win11") || low.contains("x64"))
        })
        .or_else(|| {
            all_urls
                .iter()
                .find(|u| u.to_ascii_lowercase().ends_with(".zip"))
        })
        .cloned()
        .ok_or_else(|| "No Windows portable .zip asset found in latest release".to_string())?;

    let asset_name = download_url
        .rsplit('/')
        .next()
        .unwrap_or("Zero-win11-x64.zip")
        .to_string();

    Ok(ReleaseInfo {
        tag,
        version,
        html_url,
        download_url,
        asset_name,
        published_date,
    })
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    extract_all_json_strings(json, key).into_iter().next()
}

fn extract_all_json_strings(json: &str, key: &str) -> Vec<String> {
    let mut results = Vec::new();
    let bytes = json.as_bytes();
    let needle = format!("\"{key}\"");
    let mut pos = 0usize;
    while let Some(rel) = json[pos..].find(&needle) {
        let mut i = pos + rel + needle.len();
        pos = i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'"' {
            continue;
        }
        i += 1;
        let mut out = String::new();
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' {
                i += 1;
                pos = i;
                results.push(out);
                break;
            }
            if b == b'\\' && i + 1 < bytes.len() {
                i += 1;
                match bytes[i] {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' if i + 4 < bytes.len() => {
                        if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 5]) {
                            if let Ok(code) = u32::from_str_radix(hex_str, 16) {
                                if let Some(ch) = char::from_u32(code) {
                                    out.push(ch);
                                }
                            }
                        }
                        i += 4;
                    }
                    other => out.push(other as char),
                }
                i += 1;
            } else {
                let ch = json[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    results
}

struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse_https_url(url: &str) -> Result<ParsedUrl, String> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("Unsupported URL scheme".into());
    };
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            let port_num = p.parse::<u16>().unwrap_or(if https { 443 } else { 80 });
            (h.to_string(), port_num)
        }
        _ => (authority.to_string(), if https { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err("Empty host in URL".into());
    }
    Ok(ParsedUrl {
        https,
        host,
        port,
        path_and_query,
    })
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn winhttp_get_bytes(
    url: &str,
    version: &str,
    is_download: bool,
    mut on_progress: Option<&mut dyn FnMut(u8)>,
) -> Result<Vec<u8>, String> {
    let parsed = parse_https_url(url)?;
    let ua_w = to_wide_null(&format!("Zero-Image-Viewer/{version}"));
    let host_w = to_wide_null(&parsed.host);
    let path_w = to_wide_null(&parsed.path_and_query);
    let headers_w = if is_download {
        to_wide_null("Accept: application/octet-stream\r\n")
    } else {
        to_wide_null("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n")
    };

    unsafe {
        let mut h_sess = WinHttpOpen(
            PCWSTR(ua_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_sess.is_null() {
            h_sess = WinHttpOpen(
                PCWSTR(ua_w.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        if h_sess.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _sess = WinHttpHandle(h_sess);

        let recv_timeout = if is_download { 60_000 } else { 20_000 };
        let _ = WinHttpSetTimeouts(h_sess, 8_000, 10_000, 15_000, recv_timeout);

        let redir_policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(
            Some(h_sess),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(std::slice::from_raw_parts(
                &redir_policy as *const u32 as *const u8,
                std::mem::size_of::<u32>(),
            )),
        );

        let h_conn = WinHttpConnect(h_sess, PCWSTR(host_w.as_ptr()), parsed.port, 0);
        if h_conn.is_null() {
            return Err("Network connection failed".into());
        }
        let _conn = WinHttpHandle(h_conn);

        let flags = if parsed.https { WINHTTP_FLAG_SECURE } else { Default::default() };
        let h_req = WinHttpOpenRequest(
            h_conn,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_req.is_null() {
            return Err("WinHttpOpenRequest failed".into());
        }
        let _req = WinHttpHandle(h_req);

        WinHttpSendRequest(
            h_req,
            Some(&headers_w[..headers_w.len() - 1]),
            None,
            0,
            0,
            0,
        )
        .map_err(|e| format!("HTTP request failed ({})", e.code()))?;

        WinHttpReceiveResponse(h_req, std::ptr::null_mut())
            .map_err(|e| format!("HTTP response failed ({})", e.code()))?;

        let mut status_code = 0u32;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("HTTP status query failed ({})", e.code()))?;

        if status_code < 200 || status_code >= 300 {
            return Err(format!("HTTP {status_code}"));
        }

        let mut content_len = 0u32;
        let mut cl_size = std::mem::size_of::<u32>() as u32;
        let total_expected = if WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut content_len as *mut u32 as *mut c_void),
            &mut cl_size,
            std::ptr::null_mut(),
        )
        .is_ok()
            && content_len > 0
        {
            Some(content_len as usize)
        } else {
            None
        };

        let mut out = Vec::with_capacity(total_expected.unwrap_or(16_384).min(64 * 1024 * 1024));
        let mut buf = [0u8; 32 * 1024];
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(h_req, &mut avail)
                .map_err(|e| format!("Read stream failed ({})", e.code()))?;
            if avail == 0 {
                break;
            }
            let want = (avail as usize).min(buf.len()) as u32;
            let mut read = 0u32;
            WinHttpReadData(h_req, buf.as_mut_ptr() as *mut c_void, want, &mut read)
                .map_err(|e| format!("Download interrupted ({})", e.code()))?;
            if read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() > 256 * 1024 * 1024 {
                return Err("Download exceeds 256 MB safety limit".into());
            }
            if let (Some(cb), Some(tot)) = (on_progress.as_deref_mut(), total_expected) {
                let pct = ((out.len() as u64 * 100) / (tot as u64).max(1)).min(99) as u8;
                cb(pct);
            }
        }
        if let Some(cb) = on_progress {
            cb(100);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn semver_comparison_handles_tags_and_multidigit_versions() {
        assert!(is_newer_version("1.2.2", "v1.2.3"));
        assert!(is_newer_version("1.2.9", "v1.2.10"));
        assert!(is_newer_version("1.2.3", "v1.3.0"));
        assert!(is_newer_version("1.9.9", "2.0.0"));
        assert!(!is_newer_version("1.2.3", "v1.2.3"));
        assert!(!is_newer_version("1.2.3", "v1.2.2"));
        assert!(!is_newer_version("1.10.0", "v1.2.9"));
    }

    #[test]
    fn parses_real_github_release_json_payload() {
        let sample = r#"{
          "tag_name": "v1.3.0",
          "html_url": "https://github.com/yinyues2/zero/releases/tag/v1.3.0",
          "published_at": "2026-12-31T14:22:00Z",
          "assets": [
            {
              "name": "SHA256SUMS.txt",
              "browser_download_url": "https://github.com/yinyues2/zero/releases/download/v1.3.0/SHA256SUMS.txt"
            },
            {
              "name": "Zero-v1.3.0-win11-x64.zip",
              "browser_download_url": "https://github.com/yinyues2/zero/releases/download/v1.3.0/Zero-v1.3.0-win11-x64.zip"
            }
          ]
        }"#;
        let info = parse_github_release_json(sample).expect("must parse");
        assert_eq!(info.tag, "v1.3.0");
        assert_eq!(info.version, "1.3.0");
        assert_eq!(info.published_date, "2026-12-31");
        assert_eq!(info.asset_name, "Zero-v1.3.0-win11-x64.zip");
        assert!(info.download_url.ends_with("Zero-v1.3.0-win11-x64.zip"));
    }

    #[test]
    fn zip_extraction_and_staged_update_never_overwrite_user_zero_toml() {
        let base = std::env::temp_dir().join(format!("zero_upd_test_{}", std::process::id()));
        let stage = base.join("stage");
        let target = base.join("target");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&target).unwrap();

        // Existing user installation with personal zero.toml
        let user_cfg = "# My custom config\n[general]\nzoom_step = 1.25\n";
        std::fs::write(target.join("zero.toml"), user_cfg).unwrap();
        let mut old_exe = vec![0u8; 120_000];
        old_exe[0] = b'M';
        old_exe[1] = b'Z';
        old_exe[2] = 1;
        std::fs::write(target.join("Zero.exe"), &old_exe).unwrap();

        // Build mock release ZIP that even tries to include a zero.toml + new Zero.exe + font
        let mut new_exe = vec![0u8; 130_000];
        new_exe[0] = b'M';
        new_exe[1] = b'Z';
        new_exe[2] = 9;
        let mut zip_buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut zip_buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("Zero-v1.3.0/Zero.exe", opts).unwrap();
            zw.write_all(&new_exe).unwrap();
            zw.start_file("Zero-v1.3.0/zero.toml", opts).unwrap();
            zw.write_all(b"OVERWRITE_ATTEMPT").unwrap();
            zw.start_file("Zero-v1.3.0/zero.example.toml", opts).unwrap();
            zw.write_all(b"# v1.3.0 example").unwrap();
            zw.start_file("Zero-v1.3.0/fonts/test.ttf", opts).unwrap();
            zw.write_all(b"FONT_DATA").unwrap();
            zw.finish().unwrap();
        }

        extract_release_zip_safely(&zip_buf.into_inner(), &stage).unwrap();
        assert!(!stage.join("zero.toml").exists(), "zero.toml must never be extracted");
        assert!(stage.join("Zero.exe").is_file());

        apply_staged_update_dir(&stage, &target).unwrap();
        // Verify user's zero.toml is 100% untouched byte-for-byte!
        assert_eq!(std::fs::read_to_string(target.join("zero.toml")).unwrap(), user_cfg);
        // Verify Zero.exe & support files updated cleanly
        let installed_exe = std::fs::read(target.join("Zero.exe")).unwrap();
        assert_eq!(installed_exe.len(), 130_000);
        assert_eq!(installed_exe[2], 9);
        assert_eq!(std::fs::read_to_string(target.join("zero.example.toml")).unwrap(), "# v1.3.0 example");
        assert_eq!(std::fs::read(target.join("fonts/test.ttf")).unwrap(), b"FONT_DATA");

        let _ = std::fs::remove_dir_all(&base);
    }
}
