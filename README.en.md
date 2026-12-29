<div align="center">

# Zero

**Ultra-Fast Native Borderless Image Viewer for Windows 11**

[![Release](https://img.shields.io/badge/Release-v1.2.0-eb457d?style=flat-square)](https://github.com/yinyues2/zero/releases/latest)
[![Platform](https://img.shields.io/badge/Windows%2011-x64-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/yinyues2/zero/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Rust-Direct3D%2011%20%2B%20DComp-dea584?style=flat-square&logo=rust&logoColor=white)](./Cargo.toml)
[![Formats](https://img.shields.io/badge/Formats-55%2B%20Native%20%2B%20Shell%20Thumbs-16a34a?style=flat-square)](#supported-formats-55-formats--explorer-thumbnails)
[![Languages](https://img.shields.io/badge/i18n-7%20Languages-6366f1?style=flat-square)](#7-languages-with-os-auto-detection)
[![License: MIT](https://img.shields.io/badge/License-MIT-334155?style=flat-square)](./LICENSE)

[简体中文](./README.md) · **English**

[⬇️ Download v1.2.0 Portable](https://github.com/yinyues2/zero/releases/latest) · [✨ Screenshots](#screenshots) · [🌐 Languages](#7-languages-with-os-auto-detection) · [⌨️ Controls](#default-mouse--keyboard-controls) · [🛠️ Build from Source](#build-from-source)

<br/>

<img src="./docs/screenshots/viewer_dock_hud_en.jpg" alt="Zero borderless image viewer with uncropped macOS-style thumbnail Dock, F6 file list, and Tab HUD" width="100%" />

<sub>Real Windows 11 capture: 100% pixel-exact borderless view · Uncropped macOS-style thumbnail Dock with wheel-to-switch · Non-overlapping F6 File List · Tab EXIF/metadata HUD</sub>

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
| **Portable & Private** | Single portable binary, zero network telemetry, zero registry writes by default; optional `HKCU`-only shell integration cleans up with zero residue when disabled |

---

## Screenshots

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

### Interactive "Set as Desktop Wallpaper": Aspect-Locked Custom Framing

Right-click any image and choose **"Set as Wallpaper..."** to lock to your display's aspect ratio (or `16:9` / `16:10` / `21:9` / `4:3` / `9:16`), drag to pan, drag any corner/edge or scroll to resize, inspect live source-crop & output pixel dimensions, and apply losslessly via Windows 11's native `IDesktopWallpaper` API to one or all monitors:

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/wallpaper_crop_en.png" alt="Interactive Set as Desktop Wallpaper framing dialog in Liquid Glass" width="100%" />
      <br/><sub><strong>Liquid Glass · English</strong>: Aspect-locked framing, live crop/output readout, multi-monitor & native SVG rasterization</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/wallpaper_crop_zh.png" alt="Interactive Set as Desktop Wallpaper framing dialog in Light Card" width="100%" />
      <br/><sub><strong>Light Card · 简体中文</strong>: Live Apply preview, Reset Fill, Center, and full 7-language localization</sub>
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

- **Borderless macOS-Style Uncropped Thumbnail Dock**: Hover the bottom edge to reveal the compact control capsule with an uncropped, borderless thumbnail Dock right above it. Features smooth cosine-bell magnification, **scroll-wheel / trackpad photo switching right over the Dock** backed by a latest-wins async decoder, zero edge slicing, and automatic split layout alongside the `F6` File List and `Tab` HUD.
- **Auto-Fill Fullscreen Cover & Image-Anchored Menus**: Entering fullscreen automatically fills BOTH monitor width and height edge-to-edge (zero black bars) for effortless wallpaper presentation, while top/bottom bars, Dock, and file list track the actual visible image rectangle whenever you zoom out.
- **Bulletproof Always-on-Top**: Pinning (`Ctrl+T`) lets Zero float smoothly over the Windows 11 taskbar without taskbar flicker, never leaks `WS_EX_TOPMOST` to other apps or modal dialogs, and self-recovers cleanly after Windows "Show Desktop" (`Win+D` / bottom-right corner).
- **Interactive Set as Wallpaper**: Right-click any image → **Set as Wallpaper...** for aspect-locked pan/resize framing with Lanczos3 lossless PNG export and per-monitor / all-monitor `IDesktopWallpaper` application.
- **Stable Window Size on Image Switch**: Switching photos or rotating keeps your window geometry and overlay positions steady for rapid clicking (press `0` to refit, or toggle in `F5 → Browse`).
- **Context-Aware Corners & Edge Snapping**: `10px` antialiased rounded corners on the welcome card, sharp `0px` corners when viewing images; `8px` magnetic screen-edge snapping while dragging (hold `Shift` to bypass); unrestricted top-edge zooming for ultra-long strips (e.g. `960×9600`).
- **Single-Window Embedded Settings & Portable Config Migration**: Clean `860×620` 5-tab settings panel with one-click `zero.toml` Export/Import (plus CLI `--export-config` / `--import-config`).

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

1. Download `Zero-v1.2.0-win11-x64.zip` from [GitHub Releases](https://github.com/yinyues2/zero/releases/latest) (portable, no installer, no background service).
2. Extract anywhere and launch `Zero.exe`, or drag & drop any image, folder, or `.cbz`/`.zip` archive onto the window.
3. Press `F5 → System` to toggle **"Open with Zero"** in Explorer's context menu, Windows Default App registration, or missing-format Explorer thumbnails (`HKCU`-only, no admin required, cleanly removed when turned off).

---

## Default Mouse & Keyboard Controls

Every mouse button and hotkey is customizable via dropdowns in **`F5 → Controls`** (right-click any item to clear/disable):

| Input | Default Action |
| :--- | :--- |
| **Wheel Up / Down** | On image: whole-window zoom in / out with centered `%` HUD; hovering over Dock: switch previous / next photo |
| **Middle Click** | Exit immediately and release all resources |
| **Side Button Up / Down** | Next / Previous image (swappable in Settings) |
| **Left Hold + Drag** | Smooth borderless window drag (`8px` snap, `Shift` bypass) or pan when zoomed past screen |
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
| **`Ctrl+T` / `Ctrl+C` / `Ctrl+Shift+C` / `Ctrl+E`** | Always on Top / Copy Image / Copy Path / Reveal in Explorer |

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
