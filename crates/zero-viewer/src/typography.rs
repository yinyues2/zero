use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteFactory5, IDWriteFontCollection, IDWriteInMemoryFontFileLoader,
    IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_TEXT_ALIGNMENT, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use zero_core::read_bytes_unlocked;

use crate::integration::get_current_exe_dir;

struct HarmonyFontCache {
    _buffers: Vec<Box<[u8]>>,
    _loader: IDWriteInMemoryFontFileLoader,
    collection: IDWriteFontCollection,
}

thread_local! {
    static HARMONY_CACHE: RefCell<Option<Option<HarmonyFontCache>>> = const { RefCell::new(None) };
}

fn find_font_dir() -> Option<PathBuf> {
    let exe_dir = get_current_exe_dir();
    let candidates = [
        exe_dir.join("fonts"),
        exe_dir.join("assets").join("fonts"),
        exe_dir.join("..").join("assets").join("fonts"),
        exe_dir.join("..").join("..").join("assets").join("fonts"),
    ];
    for dir in candidates {
        if dir.join("HarmonyOS_Sans_SC_Regular.ttf").exists() {
            return Some(dir);
        }
    }
    None
}

unsafe fn build_harmony_collection(dw: &IDWriteFactory) -> Option<HarmonyFontCache> {
    let dir = find_font_dir()?;
    let mut buffers: Vec<Box<[u8]>> = Vec::with_capacity(2);
    for fname in ["HarmonyOS_Sans_SC_Regular.ttf", "HarmonyOS_Sans_SC_Bold.ttf"] {
        let path = dir.join(fname);
        if let Ok(bytes) = read_bytes_unlocked(&path) {
            if !bytes.is_empty() {
                buffers.push(bytes.into_boxed_slice());
            }
        }
    }
    if buffers.is_empty() {
        return None;
    }

    let dw5: IDWriteFactory5 = dw.cast().ok()?;
    let loader: IDWriteInMemoryFontFileLoader = dw5.CreateInMemoryFontFileLoader().ok()?;
    if dw5.RegisterFontFileLoader(&loader).is_err() {
        return None;
    }
    let builder = dw5.CreateFontSetBuilder().ok()?;
    let mut added = 0usize;
    for buf in &buffers {
        if let Ok(font_file) = loader.CreateInMemoryFontFileReference(
            &dw5,
            buf.as_ptr() as *const c_void,
            buf.len() as u32,
            None,
        ) {
            if builder.AddFontFile(&font_file).is_ok() {
                added += 1;
            }
        }
    }
    if added == 0 {
        return None;
    }
    let font_set = builder.CreateFontSet().ok()?;
    let coll1 = dw5.CreateFontCollectionFromFontSet(&font_set).ok()?;
    let collection: IDWriteFontCollection = coll1.cast().ok()?;
    Some(HarmonyFontCache {
        _buffers: buffers,
        _loader: loader,
        collection,
    })
}

fn get_harmony_collection(dw: &IDWriteFactory) -> Option<IDWriteFontCollection> {
    HARMONY_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            let built = unsafe { build_harmony_collection(dw) };
            *guard = Some(built);
        }
        guard
            .as_ref()
            .and_then(|opt| opt.as_ref().map(|c| c.collection.clone()))
    })
}

/// Create a DirectWrite text format using Zero's bundled zero-lock open-source `HarmonyOS Sans SC` font,
/// with optional single-line character ellipsis trimming (`…`) so titles and list rows never wrap/clip.
pub unsafe fn create_text_format(
    dw: &IDWriteFactory,
    size_px: f32,
    weight: DWRITE_FONT_WEIGHT,
    text_align: DWRITE_TEXT_ALIGNMENT,
    para_align: DWRITE_PARAGRAPH_ALIGNMENT,
    single_line_ellipsis: bool,
) -> Option<IDWriteTextFormat> {
    let locale: Vec<u16> = "zh-CN\0".encode_utf16().collect();
    let harmony_name: Vec<u16> = "HarmonyOS Sans SC\0".encode_utf16().collect();
    let fallback_name: Vec<u16> = "Microsoft YaHei UI\0".encode_utf16().collect();

    let fmt = if let Some(coll) = get_harmony_collection(dw) {
        dw.CreateTextFormat(
            PCWSTR(harmony_name.as_ptr()),
            &coll,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size_px,
            PCWSTR(locale.as_ptr()),
        )
        .ok()
    } else {
        None
    }
    .or_else(|| {
        dw.CreateTextFormat(
            PCWSTR(harmony_name.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size_px,
            PCWSTR(locale.as_ptr()),
        )
        .ok()
    })
    .or_else(|| {
        dw.CreateTextFormat(
            PCWSTR(fallback_name.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size_px,
            PCWSTR(locale.as_ptr()),
        )
        .ok()
    })?;

    let _ = fmt.SetTextAlignment(text_align);
    let _ = fmt.SetParagraphAlignment(para_align);

    if single_line_ellipsis {
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if let Ok(sign) = dw.CreateEllipsisTrimmingSign(&fmt) {
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = fmt.SetTrimming(&trim, &sign);
        }
    }

    Some(fmt)
}
