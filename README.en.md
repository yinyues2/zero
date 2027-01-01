<div align="center">

# Zero

**Ultra-Fast Native Borderless Image Viewer for Windows 11**

[![Release](https://img.shields.io/badge/Release-v1.2.15-eb457d?style=flat-square)](https://github.com/yinyues2/zero/releases/latest)
[![Platform](https://img.shields.io/badge/Windows%2011-x64-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/yinyues2/zero/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Rust-Direct3D%2011%20%2B%20DComp-dea584?style=flat-square&logo=rust&logoColor=white)](./Cargo.toml)
[![Formats](https://img.shields.io/badge/Formats-55%2B%20Native%20%2B%20Shell%20Thumbs-16a34a?style=flat-square)](#supported-formats-55-formats--explorer-thumbnails)
[![Languages](https://img.shields.io/badge/i18n-7%20Languages-6366f1?style=flat-square)](#7-languages-with-os-auto-detection)
[![License: MIT](https://img.shields.io/badge/License-MIT-334155?style=flat-square)](./LICENSE)

[简体中文](./README.md) · **English**

[⬇️ Download v1.2.15 Portable](https://github.com/yinyues2/zero/releases/latest) · [✨ Screenshots](#screenshots) · [🌐 Languages](#7-languages-with-os-auto-detection) · [⌨️ Controls](#default-mouse--keyboard-controls) · [🛠️ Build from Source](#build-from-source)

<br/>

<img src="./docs/screenshots/viewer_dock_hud_en.jpg" alt="Zero borderless image viewer with compact uncropped thumbnail strip, non-squeezing F6 file list, and Tab HUD" width="100%" />

<sub>Real Windows 11 capture: 100% pixel-exact borderless view · Compact uncropped thumbnail strip (silky center-locked wheel glide, smooth left/right edge fade-in & fade-out, topmost 1s delayed fade info pill, crisp wrap micro-shake) · Non-squeezing F6 File List bounded strictly between top and bottom bars · Tab EXIF/metadata HUD</sub>

</div>

---

## Why Zero?

Zero is engineered from scratch in **Rust + DirectComposition + Direct3D 11 + Direct2D** for Windows 11 users who want **instant launch, true pixel fidelity, zero bloat, and zero file locks**. No Electron, no WebView, no background daemon, no forced filters or editing clutter — just pure, commercial-grade image viewing.

| Metric | Measured Behavior |
| :--- | :--- |
| **Launch & Exit** | Instant cold start, zero tray/background process; middle-click or `Esc` frees all RAM/VRAM and exits in **`~17–20 ms`** |
| **Footprint** | `~45–53 MB` baseline RAM; drops to blocking `GetMessageW` when idle (**`0.00%` CPU / `0.00%` GPU**) |
| **Zero File Lock** | Reads files in milliseconds with `FILE_SHARE_READ \| WRITE \| DELETE` and closes OS handles immediately — **delete, rename, or move images and parent folders while viewing** |
| **Flicker-Free & Silent VSync** | Persistent DirectComposition transparent stage + dual-locked `DwmFlush()` & Win11 high-res physical VBlank pacing (`60–540 Hz`), eliminating zoom flicker, taskbar flash, and GPU coil whine |
| **Pixel-Exact Pipeline** | Bit-exact `1:1` path, branchless Horner Mitchell-Netravali 4×4 HLSL resampling, live background SVG re-rasterization at any zoom, automatic `>8192px` GPU tiling, ICC color management, and full EXIF orientation |
| **Portable & Seamless Updates** | Single portable binary, zero telemetry, zero default registry writes; built-in `F5 → About` one-click updater via native `WinHTTP` never overwrites `zero.toml` and losslessly migrates older configs |

---

## Screenshots

### True Borderless Floating Window × 50 FPS Silky Wheel Switching

<div align="center">
  <img src="./docs/screenshots/demo_wheel_switch.gif" alt="Zero borderless image viewer floating over Windows 11 desktop with 50 FPS wheel switching, smooth edge fade-in/out, wrap micro-shake, and 1s hover filename pill" width="92%" />
  <br/>
  <sub><strong>Real Windows 11 Desktop Capture (50 FPS)</strong>: Zero titlebar, zero frame, zero shadow directly over your desktop · Hover bottom edge for shadowless uncropped thumbnail strip · Rapid bidirectional wheel glide with smooth left/right edge fade-in/out · Damped wrap-seam micro-shake · Topmost 1s delayed filename tooltip</sub>
</div>

### Dual Visual Engines: Light Card × Liquid Glass

Two crafted visual themes with automatic BT.709 luminance polarity adaptation and full-bleed `cover` custom wallpapers:

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/hero_lightcard_en.png" alt="Light Card welcome page" width="100%" />
      <br/><sub><strong>Light Card (Default)</strong>: 6 curated studio gradients + 8 accent presets & native color picker</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/hero_liquidglass_en.png" alt="Liquid Glass welcome page" width="100%" />
      <br/><sub><strong>Liquid Glass</strong>: 16 real-time HLSL shader wallpapers + optical refractive glass (Refract / Disperse / Frost / Tint sliders)</sub>
    </td>
  </tr>
</table>

### Minimal Frameless "Set as Desktop Wallpaper"

Right-click any image and choose **"Set as Wallpaper..."** to frame directly over the live photo — zero modal box, zero menu backdrop. Only a crisp aspect-locked crop box and one floating translucent capsule (`Screen`, `16:9`, `16:10`, `21:9`, `4:3`, `9:16` + **Set Wallpaper**), rendered losslessly via Lanczos3 / native SVG rasterization and applied through Windows 11's `IDesktopWallpaper`:

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/wallpaper_crop_en.png" alt="Minimal frameless Set as Desktop Wallpaper cropper (English)" width="100%" />
      <br/><sub><strong>Frameless Direct Framing · English</strong>: Drag to pan, drag corners or scroll to resize, one-click Set Wallpaper</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/wallpaper_crop_zh.png" alt="Minimal frameless Set as Desktop Wallpaper cropper (Chinese)" width="100%" />
      <br/><sub><strong>极简原图选框 · 简体中文</strong>: Zero card clutter, floating capsule right below the photo</sub>
    </td>
  </tr>
</table>

### True Desktop Alpha Transparency × Windows 11 Explorer 55+ Format Thumbnails

<table>
  <tr>
    <td width="42%" align="center">
      <img src="./docs/screenshots/viewer_transparent.png" alt="Transparent PNG floating directly over desktop" width="100%" />
      <br/><sub><strong>True Alpha Over Desktop</strong>: PNG / WebP / SVG / ICO float cleanly over your desktop without black/white boxes (switchable to Checkerboard / Dark / Black / White)</sub>
    </td>
    <td width="58%" align="center">
      <img src="./docs/screenshots/explorer_thumbnails.png" alt="Windows 11 File Explorer rendering 55+ format thumbnails" width="100%" />
      <br/><sub><strong>Explorer Thumbnails for 55+ Formats</strong>: Built-in native COM <code>IThumbnailProvider</code> pairs with Windows built-in thumbnails to fill every missing format (APNG, JXL, SVG/SVGZ, PSD/PSB, CUR, TGA, DDS, EXR, HDR, QOI, PNM, FF, HDP, CBZ & extended RAW)</sub>
    </td>
  </tr>
</table>

---

## 7 Languages with OS Auto-Detection

On first launch, Zero automatically detects your Windows UI language (`GetUserDefaultUILanguage()`) and selects the matching locale (defaulting to English for unlisted locales). Switch languages anytime with live hot-reload inside **`F5 → Settings → General`** — no restart needed.

- **Native Typography & Zero Tofu (`□□□`)**: Bundled zero-lock **HarmonyOS Sans SC** for `zh-CN / en / es / fr / ru`, native Windows 11 **Yu Gothic UI** (`ja-JP`) for Japanese, **Malgun Gothic** (`ko-KR`) for Korean, plus a custom DirectWrite `IDWriteFontFallback` chain so multilingual filenames and native language names (`한국어`, `日本語`, `Русский`) render razor-sharp in every locale.

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/settings_liquidglass_en.png" alt="English Settings in Liquid Glass mode" width="100%" />
      <br/><sub><strong>Settings (English · Liquid Glass)</strong>: Live optical sliders + top-right Language selector</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/settings_i18n_dropdown_zh.png" alt="Language selector dropdown showing all 7 languages" width="100%" />
      <br/><sub><strong>Instant Live Language Switcher</strong>: Auto-detects Windows UI language or pick from 7 native locales</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td width="33.3%" align="center">
      <img src="./docs/screenshots/i18n_ja.png" alt="Japanese UI" width="100%" />
      <br/><sub><strong>日本語</strong> (Yu Gothic UI)</sub>
    </td>
    <td width="33.3%" align="center">
      <img src="./docs/screenshots/i18n_ko.png" alt="Korean UI" width="100%" />
      <br/><sub><strong>한국어</strong> (Malgun Gothic)</sub>
    </td>
    <td width="33.3%" align="center">
      <img src="./docs/screenshots/i18n_ru.png" alt="Russian UI" width="100%" />
      <br/><sub><strong>Русский</strong> (Adaptive Cyrillic layout)</sub>
    </td>
  </tr>
</table>

| Language | `zero.toml` Value | Auto-Detect Primary LANGID | Typography |
| :--- | :--- | :--- | :--- |
| **Auto (Default)** | `auto` | Matches Windows UI display language (fallback `en`) | Matches resolved locale |
| **Simplified Chinese** | `zh_cn` | Chinese (`0x04`) | HarmonyOS Sans SC (bundled, zero-lock) |
| **English** | `en` | English (`0x09`) & default fallback | HarmonyOS Sans SC |
| **Japanese** | `ja` | Japanese (`0x11`) | Yu Gothic UI (`ja-JP`) |
| **Korean** | `ko` | Korean (`0x12`) | Malgun Gothic (`ko-KR`) |
| **Spanish** | `es` | Spanish (`0x0A`) | HarmonyOS Sans SC |
| **French** | `fr` | French (`0x0C`) | HarmonyOS Sans SC |
| **Russian** | `ru` | Russian (`0x19`) | HarmonyOS Sans SC |

---

## Highlights

- **Compact Center-Locked Thumbnail Strip (Inertial Momentum Glide · Smooth Edge Fade · Topmost 1s Pill)**:
  - Move into the comfortable lower-edge trigger zone (`118dp`, aligned with the 2nd-tallest thumbnail height) to reveal the centered control capsule and borderless, shadowless thumbnail strip.
  - **Windows 11 Native Thumbnail Cache Integration + Zero-Skip Flywheel + Parallel Cold-Start**:
    - Queries Windows 11's built-in `thumbcache_256.db` & `thumbcache_1280.db` directly via `IShellItemImageFactory` (`SIIGBF_INCACHEONLY`, **`0.2–0.5 ms`**, zero file locks — seamlessly sharing cached thumbnails for both native formats and all 30+ extra formats provided by embedded `ZeroThumb.dll` with zero duplicate disk database!), falling back cleanly to zero-copy `IWICStream` + WIC DCT/Fant scaling on misses.
    - **Parallel Zero-Contention Cold Start + Unobstructed 22/s Zero-Skip & Zero-Rebound Scrubbing**: First-image preview decode, sibling directory scan, and D3D11/DirectComposition initialization execute in parallel while deferring background warmers until after `ShowWindow()`. High-speed Dock wheel scrubbing runs completely unobstructed (zero decode-brake mud) while capping peak velocity cleanly inside **`<= 22 photos/sec`** backed by a **3-worker parallel preview pool** (`+20` forward lookahead), `< 0.85` slot/frame step guard, strictly monotonic zero-rebound settling onto the final card, and instant interruptibility via reverse scroll, click, or hotkeys (`96 MB` Preview / `160 MB` Full / `128 MB` GPU texture ring cache).
  - **Deep Windows 11 Native Integration (True HDR · Pinch-to-Zoom · Native Print · Cloud Guard)**:
    - **True 16-bit Float `scRGB` HDR Pipeline**: Detects Windows 11 HDR monitors via `IDXGIOutput6` and calibrates to the exact OS `SDRWhiteLevel` slider — automatically promoting `.exr`, `.hdr`, and floating-point WIC HDR images to `R16G16B16A16_FLOAT` scRGB with calibrated sRGB→scRGB UI compositing (zero overhead on SDR displays).
    - **Precision Touchpad & Touchscreen Two-Finger Pinch Zoom**: Smooth continuous pinch-to-zoom for Windows 11 Precision Touchpads (`MK_CONTROL` fractional wheel) and native `WM_POINTER` (`PT_TOUCH`) touchscreens with midpoint-anchored zoom & two-finger pan.
    - **Native Windows 11 Print Pictures Wizard (`Ctrl+P`)**: Invokes `photowiz.dll` directly via COM (`CLSID_PrintPhotosDropTarget`), supporting all 55+ formats and rotated views seamlessly.
    - **OneDrive / iCloud Cloud Placeholder Guard**: Automatically detects `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` so background thumbnail/preview warmers never trigger surprise cloud downloads.
  - **Tight Natural Spacing + 100% Uncropped Aspect + Smooth Edge Fade-In & Fade-Out**: Adjacent landscape and portrait photos flow naturally with tight uniform spacing, 4–6× faster Dock thumbnail loading via WIC scaled decode, and smooth opacity + subtle scale edge dissolve on entering/exiting cards.
  - **Calm Hover & Topmost 1-Second Fade Pill**: The active photo stays locked dead-center as the largest thumbnail with the white indicator dot fixed beneath it. Gliding across thumbnails never wobbles sizes or flashes text; resting on any card for **1.0 second** smoothly fades in its index & filename pill strictly above the tallest thumbnail (topmost Z-layer, zero occlusion), and moving away or scrolling smoothly fades it out (`0.00%` idle CPU while waiting).
  - **Seamless Loop Mode**: Enabled by default (toggle in Context Menu → Browse or `F5 → Browse`). Wraps seamlessly with zero duplicate clones on small folders and plays a clear damped micro-shake strictly on the thumbnail strip when crossing `#last ↔ #first` (main photo stays rock-still); when disabled, the first and last photos stay centered with a clean empty outer half.
- **Non-Squeezing F6 File List & Smart Menu Re-Adaptation**:
  - **Vertical Partitioning Without Squeezing**: The `F6` File List strictly occupies the height between the Top Bar and Bottom Control Bar / Thumbnail Strip — opening or closing it shifts centered bottom menus by `0 px` with zero overlap.
  - **Re-Measure on Dismiss & Re-Trigger**: While interacting with open controls, switching across mixed-aspect images keeps menus steady; once dismissed, re-triggering re-measures strictly from the **current photo's actual bounds** across 4 responsive tiers so menus never float outside small or narrow images.
- **Auto-Fill Fullscreen Cover, Minimal Frameless Wallpaper Crop & Bulletproof Always-on-Top**:
  - Fullscreen defaults to edge-to-edge Cover fill with image-anchored menus; right-click **Set as Wallpaper...** opens a zero-backdrop crop overlay right on the live photo (`Screen`, `16:9`, `16:10`, `21:9`, `4:3`, `9:16`); Always-on-Top (`Ctrl+T`) covers the taskbar without flicker, never leaks topmost to other apps, and self-recovers after Windows "Show Desktop".
- **Magnetic Snapping for Both Window Drag & Border/Corner Resize**:
  - Dragging the window OR dragging any of the 4 edges / 4 corners to resize magnetically snaps flush to monitor and taskbar boundaries (hold `Shift` to bypass). `10px` antialiased corners on the welcome card, sharp `0px` corners when viewing images; unrestricted top-edge zooming for ultra-long strips (e.g. `960×9600`).
- **One-Click Safe Recycle Bin Delete (`Delete`), Auto-Update & Lossless Config Compatibility**:
  - **Trash Can Button in Bottom Bar & Context Menu**: Click the crisp vector trash icon in the bottom control capsule (subtle crimson highlight on hover) or press `Delete` to safely move unwanted photos to the Windows Recycle Bin (`SHFileOperationW` + `FOF_ALLOWUNDO`, always recoverable, zero modal interruptions) and immediately advance to the next photo — while shifting decoded caches, thumbnail strip slots, and F6 File List indices in-place for zero flicker and zero overflow (automatically returning to the welcome card when the last photo is removed, and hidden inside `.cbz`/`.zip` archives).
  - `F5 → About` includes direct **GitHub** repo access and an asynchronous native `WinHTTP` **Check Updates / Update Now** flow (opt-in — checks first, lets you choose whether to update, verifies and swaps silently, and relaunches). Existing `zero.toml` files are **never overwritten**, and a key-by-key tolerant parser seamlessly migrates older or partial configs across versions.

<p align="center">
  <img src="./docs/screenshots/settings_about_en.png" alt="F5 About tab with GitHub link and built-in one-click updater" width="76%" />
</p>

---

## Supported Formats (55+ Formats + Explorer Thumbnails)

| Category | Extensions | Decoding & Explorer Thumbnails |
| :--- | :--- | :--- |
| **Standard & Next-Gen Web** | `jpg` `jpeg` `jfif` `jpe` `jfi` `png` `apng` `webp` (static/anim) `gif` `jxl` `avif` `avifs` `heic` `heif` `hif` | Native decoders + Win11 WIC in-memory stream; preserves native Windows thumbnails and adds `apng`/`jxl` via ZeroThumb |
| **Vector & Design** | `svg` `svgz` `psd` `psb` | Infinite-sharpness viewport SVG re-rasterization on zoom; pure-Rust PSD/PSB composite decoder + Explorer thumbnails |
| **Icons, Print & HDR** | `bmp` `dib` `rle` `ico` `cur` `tif` `tiff` `tga` `dds` (BC1–3 / Uncompressed / DX10) `exr` `hdr` `rgbe` `qoi` `pnm` `pam` `pbm` `pgm` `ppm` `ff` `jxr` `wdp` `hdp` | Linear float-to-sRGB HDR & 16-bit support; fills all missing Explorer thumbnails |
| **Camera RAW (24+)** | `cr2` `cr3` `crw` `nef` `nrw` `arw` `srf` `sr2` `dng` `raf` `orf` `rw2` `rwl` `pef` `srw` `3fr` `fff` `iiq` `mef` `mos` `erf` `kdc` `dcr` `mrw` `x3f` | Segment-aware embedded JPEG preview extractor + full EXIF rotation (incl. Olympus `ORF` & Panasonic `RW2`) + WIC fallback |
| **Zero-Extract Archives** | `cbz` `zip` | Reads archive straight into RAM with zero temp extraction, zero file lock, plus `.cbz` cover thumbnails |

---

## Quick Start

1. Download `Zero-v1.2.15-win11-x64.zip` from [GitHub Releases](https://github.com/yinyues2/zero/releases/latest) (portable, no installer, no background service).
2. Extract anywhere and launch `Zero.exe`, or drag & drop any image, folder, or `.cbz`/`.zip` archive onto the window. Future updates can be installed in one click via **`F5 → About → Check Updates`** while preserving your `zero.toml`.
3. Press `F5 → System` to toggle **"Open with Zero"** in Explorer's context menu, Windows Default App registration, or missing-format Explorer thumbnails (`HKCU`-only, no admin required, cleanly removed when turned off).

---

## Default Mouse & Keyboard Controls

Every mouse button and hotkey is customizable via dropdowns in **`F5 → Controls`** (right-click any item to clear/disable):

| Input | Default Action |
| :--- | :--- |
| **Wheel Up / Down** | On image: map-style 64-bit cursor-pinned whole-window zoom in / out (zero parabolic wobble, follows cursor accurately on all sides); over thumbnail strip: exact single-notch step when slow, speed-amplified flywheel coasting when flicked fast |
| **Touchpad / Touch Pinch** | Continuous Windows 11 Precision Touchpad pinch zoom, plus native `WM_POINTER` touchscreen two-finger midpoint pinch zoom & pan |
| **Middle Click** | Exit immediately and release all resources |
| **Side Button Up / Down** | Next / Previous image (swappable in Settings) |
| **Left Hold + Drag** | Borderless window drag & edge/corner resize (magnetic 4-edge snapping, hold `Shift` to bypass), or pan when zoomed past screen |
| **Left Click** | Dismiss open overlay / file list; otherwise unassigned (customizable) |
| **Left Double-Click** | Toggle Fullscreen (auto-fill cover, image-anchored menus) |
| **Right Click** | Context Menu (incl. Set as Wallpaper, Always on Top, Copy, View, Settings; rebindable) |
| **`F5` / `F6` / `Ctrl+F1`** | Settings / File List / Image Properties |
| **`F2` / `F3` / `F4`** | Open Folder / Open Image / Close Image |
| **`1` / `2` / `3` / `4` / `0`** | 50% / Actual Size (100%) / 150% / 200% / Fit to Screen |
| **`R` / `L` / `H` / `V`** | Rotate 90° CW / CCW / Flip Horizontal / Flip Vertical (view-only) |
| **`Tab`** | Toggle top-left grouped Image Info HUD |
| **`Space` / `,` / `.`** | Play/Pause / Previous Frame / Next Frame (animated images) |
| **`Esc`** | Close active panel/overlay, or exit immediately |
| **`Ctrl+T` / `Ctrl+C` / `Ctrl+Shift+C` / `Ctrl+E` / `Ctrl+P` / `Delete`** | Always on Top / Copy Image / Copy Path / Reveal in Explorer / Win11 Native Print / Move to Recycle Bin (also via bottom-bar trash icon) |

---

## Build from Source

Requires Windows 11 SDK (`fxc.exe` and `rc.exe`), Visual Studio Build Tools (MSVC), and Rust `stable-x86_64-pc-windows-msvc`:

```powershell
# 1. Build ZeroThumb.dll and embed it into portable dist\Zero.exe
.\scripts\build_dist.ps1

# 2. Run unit/integration tests, GPU 1:1 bit-exact & giant-tile self-tests, zero-lock & thumbnail verification
.\scripts\verify_all.ps1
```

Artifacts are written to `dist\Zero.exe`, `dist\fonts\HarmonyOS_Sans_SC_*.ttf`, and `dist\zero.example.toml`.

---

## License

Licensed under the [MIT License](./LICENSE) with zero GPL/LGPL/AGPL dependencies. Bundled **HarmonyOS Sans SC** font is governed by the HarmonyOS Sans Open Font License (see [LICENSE-HarmonyOS-Sans.txt](./assets/fonts/LICENSE-HarmonyOS-Sans.txt)).
