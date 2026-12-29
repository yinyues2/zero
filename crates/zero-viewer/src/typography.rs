use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteFactory2, IDWriteFactory5, IDWriteFontCollection, IDWriteFontFallback,
    IDWriteInMemoryFontFileLoader, IDWriteTextFormat, IDWriteTextFormat1,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_TEXT_ALIGNMENT, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_UNICODE_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use zero_core::{read_bytes_unlocked, UiLang};

use crate::integration::get_current_exe_dir;

struct HarmonyFontCache {
    _buffers: Vec<Box<[u8]>>,
    _loader: IDWriteInMemoryFontFileLoader,
    collection: IDWriteFontCollection,
}

thread_local! {
    static HARMONY_CACHE: RefCell<Option<Option<HarmonyFontCache>>> = const { RefCell::new(None) };
    static FALLBACK_CACHE: RefCell<HashMap<UiLang, Option<IDWriteFontFallback>>> = RefCell::new(HashMap::new());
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

unsafe fn build_lang_fallback(dw: &IDWriteFactory, lang: UiLang) -> Option<IDWriteFontFallback> {
    let dw2: IDWriteFactory2 = dw.cast().ok()?;
    let builder = dw2.CreateFontFallbackBuilder().ok()?;

    // 1. Always map Korean Hangul blocks to Windows 11 native "Malgun Gothic" so Hangul
    //    (including "한국어" in the language selector when UI is Chinese/English) NEVER renders tofu!
    let malgun: Vec<u16> = "Malgun Gothic\0".encode_utf16().collect();
    let malgun_ptrs = [malgun.as_ptr()];
    let hangul_ranges = [
        DWRITE_UNICODE_RANGE { first: 0x1100, last: 0x11FF }, // Hangul Jamo
        DWRITE_UNICODE_RANGE { first: 0x3130, last: 0x318F }, // Hangul Compatibility Jamo
        DWRITE_UNICODE_RANGE { first: 0xA960, last: 0xA97F }, // Hangul Jamo Extended-A
        DWRITE_UNICODE_RANGE { first: 0xAC00, last: 0xD7AF }, // Hangul Syllables
        DWRITE_UNICODE_RANGE { first: 0xD7B0, last: 0xD7FF }, // Hangul Jamo Extended-B
    ];
    let _ = builder.AddMapping(
        &hangul_ranges,
        &malgun_ptrs,
        None,
        PCWSTR::null(),
        PCWSTR::null(),
        1.0,
    );

    // 2. For Japanese UI, prefer native Windows 11 "Yu Gothic UI" for Kana & CJK ideographs.
    if lang == UiLang::Ja {
        let yu: Vec<u16> = "Yu Gothic UI\0".encode_utf16().collect();
        let yu_ptrs = [yu.as_ptr()];
        let jp_ranges = [
            DWRITE_UNICODE_RANGE { first: 0x3000, last: 0x30FF }, // CJK Punctuation + Hiragana + Katakana
            DWRITE_UNICODE_RANGE { first: 0x31F0, last: 0x31FF }, // Katakana Phonetic Extensions
            DWRITE_UNICODE_RANGE { first: 0x4E00, last: 0x9FFF }, // CJK Unified Ideographs
            DWRITE_UNICODE_RANGE { first: 0xFF00, last: 0xFFEF }, // Halfwidth/Fullwidth Forms
        ];
        let _ = builder.AddMapping(
            &jp_ranges,
            &yu_ptrs,
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            1.0,
        );
    }

    // 3. Chain Windows system font fallback for complete Unicode coverage (symbols, arrows, emoji, etc.)
    if let Ok(sys_fb) = dw2.GetSystemFontFallback() {
        let _ = builder.AddMappings(&sys_fb);
    }

    builder.CreateFontFallback().ok()
}

fn get_lang_fallback(dw: &IDWriteFactory, lang: UiLang) -> Option<IDWriteFontFallback> {
    FALLBACK_CACHE.with(|cell| {
        let mut map = cell.borrow_mut();
        map.entry(lang)
            .or_insert_with(|| unsafe { build_lang_fallback(dw, lang) })
            .clone()
    })
}

/// Create a DirectWrite text format tailored to `lang`:
/// - `zh-CN / en / es / fr / ru`: uses Zero's bundled zero-lock open-source `HarmonyOS Sans SC`.
/// - `ja`: uses native Windows 11 `Yu Gothic UI` with proper `ja-JP` glyph shaping.
/// - `ko`: uses native Windows 11 `Malgun Gothic` with proper `ko-KR` Hangul metrics.
/// - Every format attaches a custom `IDWriteFontFallback` (Hangul -> `Malgun Gothic` + system fallback)
///   so multilingual filenames and the language switcher never display tofu `□□□` boxes.
pub unsafe fn create_text_format_for_lang(
    dw: &IDWriteFactory,
    lang: UiLang,
    size_px: f32,
    weight: DWRITE_FONT_WEIGHT,
    text_align: DWRITE_TEXT_ALIGNMENT,
    para_align: DWRITE_PARAGRAPH_ALIGNMENT,
    single_line_ellipsis: bool,
) -> Option<IDWriteTextFormat> {
    let locale: Vec<u16> = format!("{}\0", lang.bcp47()).encode_utf16().collect();
    let harmony_name: Vec<u16> = "HarmonyOS Sans SC\0".encode_utf16().collect();
    let native_fallback_str = match lang {
        UiLang::Ja => "Yu Gothic UI\0",
        UiLang::Ko => "Malgun Gothic\0",
        UiLang::ZhCn => "Microsoft YaHei UI\0",
        _ => "Segoe UI\0",
    };
    let native_name: Vec<u16> = native_fallback_str.encode_utf16().collect();

    let fmt = match lang {
        UiLang::Ja | UiLang::Ko => dw
            .CreateTextFormat(
                PCWSTR(native_name.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size_px,
                PCWSTR(locale.as_ptr()),
            )
            .ok()
            .or_else(|| {
                get_harmony_collection(dw).and_then(|coll| {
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
                })
            }),
        _ => get_harmony_collection(dw)
            .and_then(|coll| {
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
            })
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
                    PCWSTR(native_name.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size_px,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()
            }),
    }?;

    let _ = fmt.SetTextAlignment(text_align);
    let _ = fmt.SetParagraphAlignment(para_align);

    if let Some(fb) = get_lang_fallback(dw, lang) {
        if let Ok(fmt1) = fmt.cast::<IDWriteTextFormat1>() {
            let _ = fmt1.SetFontFallback(&fb);
        }
    }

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

/// Backward-compatible wrapper defaulting to Simplified Chinese.
#[allow(dead_code)]
pub unsafe fn create_text_format(
    dw: &IDWriteFactory,
    size_px: f32,
    weight: DWRITE_FONT_WEIGHT,
    text_align: DWRITE_TEXT_ALIGNMENT,
    para_align: DWRITE_PARAGRAPH_ALIGNMENT,
    single_line_ellipsis: bool,
) -> Option<IDWriteTextFormat> {
    create_text_format_for_lang(
        dw,
        UiLang::ZhCn,
        size_px,
        weight,
        text_align,
        para_align,
        single_line_ellipsis,
    )
}
