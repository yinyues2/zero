#![allow(non_snake_case)]

use std::ffi::{c_void, OsString};
use std::mem::offset_of;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use windows::core::{GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_NOINTERFACE,
    E_POINTER, HANDLE, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::Com::{CoTaskMemFree, IStream, STATFLAG, STATSTG, STREAM_SEEK_SET};
use windows_core::Interface;

use zero_core::{decode_shell_thumbnail_bytes, read_bytes_unlocked};

/// Dedicated COM CLSID for Zero's Windows Shell Thumbnail Provider:
/// `{8F4E29C1-5B73-4D6A-9E18-3A2C7B0F5D41}`
pub const CLSID_ZERO_THUMB_PROVIDER: GUID = GUID::from_u128(0x8f4e29c1_5b73_4d6a_9e18_3a2c7b0f5d41);

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_ICLASS_FACTORY: GUID = GUID::from_u128(0x00000001_0000_0000_c000_000000000046);
const IID_ITHUMBNAIL_PROVIDER: GUID = GUID::from_u128(0xe357fccd_a995_4576_b01f_234630154e96);
const IID_IINITIALIZE_WITH_STREAM: GUID = GUID::from_u128(0xb824b49d_22ac_4161_ac8a_9916e8fa3f7f);
const IID_IINITIALIZE_WITH_FILE: GUID = GUID::from_u128(0xb7d14566_0509_4cce_a71f_0a554233bd9b);

const HRESULT_ALREADY_INITIALIZED: HRESULT = HRESULT(0x8007_04DFu32 as i32);
const WTSAT_ARGB: u32 = 2;
const MAX_STREAM_BYTES: usize = 256 * 1024 * 1024;

static DLL_REF_COUNT: AtomicU32 = AtomicU32::new(0);

#[inline]
fn dll_add_ref() {
    DLL_REF_COUNT.fetch_add(1, Ordering::Relaxed);
}

#[inline]
fn dll_release() {
    DLL_REF_COUNT.fetch_sub(1, Ordering::Release);
}

// ============================= COM VTABLES =============================

#[repr(C)]
struct IClassFactoryVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    create_instance:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    lock_server: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}

#[repr(C)]
struct IThumbnailProviderVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_thumbnail: unsafe extern "system" fn(*mut c_void, u32, *mut HBITMAP, *mut u32) -> HRESULT,
}

#[repr(C)]
struct IInitializeWithStreamVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    initialize: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> HRESULT,
}

#[repr(C)]
struct IInitializeWithFileVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    initialize: unsafe extern "system" fn(*mut c_void, PCWSTR, u32) -> HRESULT,
}

// ============================= CLASS FACTORY =============================

#[repr(C)]
struct ZeroThumbClassFactory {
    vtbl: *const IClassFactoryVtbl,
    ref_count: AtomicU32,
}

static CLASS_FACTORY_VTBL: IClassFactoryVtbl = IClassFactoryVtbl {
    query_interface: cf_query_interface,
    add_ref: cf_add_ref,
    release: cf_release,
    create_instance: cf_create_instance,
    lock_server: cf_lock_server,
};

impl ZeroThumbClassFactory {
    fn new_raw() -> *mut ZeroThumbClassFactory {
        dll_add_ref();
        Box::into_raw(Box::new(Self {
            vtbl: &CLASS_FACTORY_VTBL,
            ref_count: AtomicU32::new(1),
        }))
    }
}

unsafe extern "system" fn cf_query_interface(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = null_mut();
    if this.is_null() || riid.is_null() {
        return E_INVALIDARG;
    }
    let iid = *riid;
    if iid == IID_IUNKNOWN || iid == IID_ICLASS_FACTORY {
        *ppv = this;
        cf_add_ref(this);
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "system" fn cf_add_ref(this: *mut c_void) -> u32 {
    let cf = &*(this as *const ZeroThumbClassFactory);
    cf.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn cf_release(this: *mut c_void) -> u32 {
    let cf = this as *mut ZeroThumbClassFactory;
    let prev = (*cf).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(cf));
        dll_release();
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn cf_create_instance(
    _this: *mut c_void,
    punk_outer: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = null_mut();
    if !punk_outer.is_null() {
        return CLASS_E_NOAGGREGATION;
    }
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let obj = ZeroThumbProvider::new_raw();
    let hr = provider_qi(obj, riid, ppv);
    provider_release_base(obj);
    hr
}

unsafe extern "system" fn cf_lock_server(_this: *mut c_void, flock: i32) -> HRESULT {
    if flock != 0 {
        dll_add_ref();
    } else {
        dll_release();
    }
    S_OK
}

// ============================= THUMBNAIL PROVIDER =============================

struct LoadedPayload {
    bytes: Vec<u8>,
    ext_hint: Option<String>,
}

#[repr(C)]
struct ZeroThumbProvider {
    vtbl_thumb: *const IThumbnailProviderVtbl,
    vtbl_stream: *const IInitializeWithStreamVtbl,
    vtbl_file: *const IInitializeWithFileVtbl,
    ref_count: AtomicU32,
    payload: Mutex<Option<LoadedPayload>>,
}

static THUMB_VTBL: IThumbnailProviderVtbl = IThumbnailProviderVtbl {
    query_interface: thumb_qi,
    add_ref: thumb_add_ref,
    release: thumb_release,
    get_thumbnail: thumb_get_thumbnail,
};

static STREAM_VTBL: IInitializeWithStreamVtbl = IInitializeWithStreamVtbl {
    query_interface: stream_qi,
    add_ref: stream_add_ref,
    release: stream_release,
    initialize: stream_initialize,
};

static FILE_VTBL: IInitializeWithFileVtbl = IInitializeWithFileVtbl {
    query_interface: file_qi,
    add_ref: file_add_ref,
    release: file_release,
    initialize: file_initialize,
};

impl ZeroThumbProvider {
    fn new_raw() -> *mut ZeroThumbProvider {
        dll_add_ref();
        Box::into_raw(Box::new(Self {
            vtbl_thumb: &THUMB_VTBL,
            vtbl_stream: &STREAM_VTBL,
            vtbl_file: &FILE_VTBL,
            ref_count: AtomicU32::new(1),
            payload: Mutex::new(None),
        }))
    }
}

#[inline]
unsafe fn provider_add_ref_base(base: *mut ZeroThumbProvider) -> u32 {
    (*base).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

#[inline]
unsafe fn provider_release_base(base: *mut ZeroThumbProvider) -> u32 {
    let prev = (*base).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        drop(Box::from_raw(base));
        dll_release();
        0
    } else {
        prev - 1
    }
}

unsafe fn provider_qi(
    base: *mut ZeroThumbProvider,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = null_mut();
    if base.is_null() || riid.is_null() {
        return E_INVALIDARG;
    }
    let iid = *riid;
    if iid == IID_IUNKNOWN || iid == IID_ITHUMBNAIL_PROVIDER {
        *ppv = std::ptr::addr_of_mut!((*base).vtbl_thumb) as *mut c_void;
        provider_add_ref_base(base);
        S_OK
    } else if iid == IID_IINITIALIZE_WITH_STREAM {
        *ppv = std::ptr::addr_of_mut!((*base).vtbl_stream) as *mut c_void;
        provider_add_ref_base(base);
        S_OK
    } else if iid == IID_IINITIALIZE_WITH_FILE {
        *ppv = std::ptr::addr_of_mut!((*base).vtbl_file) as *mut c_void;
        provider_add_ref_base(base);
        S_OK
    } else {
        E_NOINTERFACE
    }
}

#[inline]
unsafe fn from_stream_ptr(this: *mut c_void) -> *mut ZeroThumbProvider {
    (this as *mut u8).sub(offset_of!(ZeroThumbProvider, vtbl_stream)) as *mut ZeroThumbProvider
}

#[inline]
unsafe fn from_file_ptr(this: *mut c_void) -> *mut ZeroThumbProvider {
    (this as *mut u8).sub(offset_of!(ZeroThumbProvider, vtbl_file)) as *mut ZeroThumbProvider
}

// --- IThumbnailProvider interface thunks ---

unsafe extern "system" fn thumb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    provider_qi(this as *mut ZeroThumbProvider, riid, ppv)
}

unsafe extern "system" fn thumb_add_ref(this: *mut c_void) -> u32 {
    provider_add_ref_base(this as *mut ZeroThumbProvider)
}

unsafe extern "system" fn thumb_release(this: *mut c_void) -> u32 {
    provider_release_base(this as *mut ZeroThumbProvider)
}

unsafe extern "system" fn thumb_get_thumbnail(
    this: *mut c_void,
    cx: u32,
    phbmp: *mut HBITMAP,
    pdw_alpha: *mut u32,
) -> HRESULT {
    if phbmp.is_null() || pdw_alpha.is_null() {
        return E_POINTER;
    }
    *phbmp = HBITMAP::default();
    *pdw_alpha = 0;
    if this.is_null() {
        return E_INVALIDARG;
    }

    let base = &*(this as *const ZeroThumbProvider);
    let Ok(guard) = base.payload.lock() else {
        return E_FAIL;
    };
    let Some(ref payload) = *guard else {
        return E_FAIL;
    };

    let target_cx = cx.clamp(16, 1024);
    let Ok(thumb) = decode_shell_thumbnail_bytes(
        &payload.bytes,
        payload.ext_hint.as_deref(),
        target_cx,
    ) else {
        return E_FAIL;
    };
    if thumb.width == 0 || thumb.height == 0 {
        return E_FAIL;
    }
    let expected_len = match (thumb.width as usize)
        .checked_mul(thumb.height as usize)
        .and_then(|px| px.checked_mul(4))
    {
        Some(n) if n == thumb.bgra_premul.len() => n,
        _ => return E_FAIL,
    };

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: thumb.width as i32,
            // Negative height creates a top-down 32-bit DIBSection (row 0 = top)
            biHeight: -(thumb.height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: expected_len as u32,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut c_void = null_mut();
    let Ok(hbmp) = CreateDIBSection(
        HDC::default(),
        &bmi,
        DIB_RGB_COLORS,
        &mut bits_ptr,
        HANDLE::default(),
        0,
    ) else {
        return E_FAIL;
    };
    if hbmp.is_invalid() || bits_ptr.is_null() {
        return E_FAIL;
    }

    std::ptr::copy_nonoverlapping(thumb.bgra_premul.as_ptr(), bits_ptr as *mut u8, expected_len);
    *phbmp = hbmp;
    *pdw_alpha = WTSAT_ARGB;
    S_OK
}

// --- IInitializeWithStream interface thunks ---

unsafe extern "system" fn stream_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    provider_qi(from_stream_ptr(this), riid, ppv)
}

unsafe extern "system" fn stream_add_ref(this: *mut c_void) -> u32 {
    provider_add_ref_base(from_stream_ptr(this))
}

unsafe extern "system" fn stream_release(this: *mut c_void) -> u32 {
    provider_release_base(from_stream_ptr(this))
}

unsafe extern "system" fn stream_initialize(
    this: *mut c_void,
    pstream: *mut c_void,
    _grf_mode: u32,
) -> HRESULT {
    if this.is_null() || pstream.is_null() {
        return E_INVALIDARG;
    }
    let base = &*from_stream_ptr(this);
    let Ok(mut guard) = base.payload.lock() else {
        return E_FAIL;
    };
    if guard.is_some() {
        return HRESULT_ALREADY_INITIALIZED;
    }

    let Some(stream) = IStream::from_raw_borrowed(&pstream) else {
        return E_INVALIDARG;
    };

    // Extract optional filename extension hint & size from STATSTG (STATFLAG_DEFAULT = 0)
    let mut ext_hint: Option<String> = None;
    let mut initial_cap: usize = 64 * 1024;
    let mut stat = STATSTG::default();
    if stream.Stat(&mut stat, STATFLAG(0)).is_ok() {
        if !stat.pwcsName.0.is_null() {
            let mut len = 0usize;
            while *stat.pwcsName.0.add(len) != 0 && len < 4096 {
                len += 1;
            }
            let name_slice = std::slice::from_raw_parts(stat.pwcsName.0, len);
            let os_name = OsString::from_wide(name_slice);
            ext_hint = Path::new(&os_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase());
            CoTaskMemFree(Some(stat.pwcsName.0 as *const c_void));
        }
        if stat.cbSize > MAX_STREAM_BYTES as u64 {
            return E_FAIL;
        }
        if stat.cbSize > 0 {
            initial_cap = (stat.cbSize as usize).min(16 * 1024 * 1024);
        }
    }

    let _ = stream.Seek(0, STREAM_SEEK_SET, None);
    let mut bytes = Vec::with_capacity(initial_cap);
    let mut chunk = [0u8; 65536];
    loop {
        let mut read_n = 0u32;
        let hr = stream.Read(
            chunk.as_mut_ptr() as *mut c_void,
            chunk.len() as u32,
            Some(&mut read_n),
        );
        if hr.is_err() {
            return E_FAIL;
        }
        if read_n == 0 {
            break;
        }
        if bytes.len().saturating_add(read_n as usize) > MAX_STREAM_BYTES {
            return E_FAIL;
        }
        bytes.extend_from_slice(&chunk[..read_n as usize]);
        if hr == S_FALSE {
            break;
        }
    }
    if bytes.is_empty() {
        return E_FAIL;
    }

    *guard = Some(LoadedPayload { bytes, ext_hint });
    S_OK
}

// --- IInitializeWithFile unlocked fallback thunks ---

unsafe extern "system" fn file_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    provider_qi(from_file_ptr(this), riid, ppv)
}

unsafe extern "system" fn file_add_ref(this: *mut c_void) -> u32 {
    provider_add_ref_base(from_file_ptr(this))
}

unsafe extern "system" fn file_release(this: *mut c_void) -> u32 {
    provider_release_base(from_file_ptr(this))
}

unsafe extern "system" fn file_initialize(
    this: *mut c_void,
    psz_file_path: PCWSTR,
    _grf_mode: u32,
) -> HRESULT {
    if this.is_null() || psz_file_path.0.is_null() {
        return E_INVALIDARG;
    }
    let base = &*from_file_ptr(this);
    let Ok(mut guard) = base.payload.lock() else {
        return E_FAIL;
    };
    if guard.is_some() {
        return HRESULT_ALREADY_INITIALIZED;
    }

    let mut len = 0usize;
    while *psz_file_path.0.add(len) != 0 && len < 32768 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(psz_file_path.0, len);
    let os_path = OsString::from_wide(slice);
    let path = Path::new(&os_path);

    let Ok(bytes) = read_bytes_unlocked(path) else {
        return E_FAIL;
    };
    if bytes.is_empty() || bytes.len() > MAX_STREAM_BYTES {
        return E_FAIL;
    }
    let ext_hint = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    *guard = Some(LoadedPayload { bytes, ext_hint });
    S_OK
}

// ============================= COM DLL EXPORTS =============================

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = null_mut();
    if rclsid.is_null() || riid.is_null() {
        return E_INVALIDARG;
    }
    if *rclsid != CLSID_ZERO_THUMB_PROVIDER {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let cf = ZeroThumbClassFactory::new_raw();
    let hr = cf_query_interface(cf as *mut c_void, riid, ppv);
    cf_release(cf as *mut c_void);
    hr
}

#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    if DLL_REF_COUNT.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
