use std::collections::{HashMap, VecDeque};
use std::mem::size_of;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use windows::core::Interface;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1RenderTarget, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    D3D_SRV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC_ALPHA, D3D11_BLEND_SRC_COLOR, D3D11_BLEND_ZERO,
    D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_READ,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_FILTER_MIN_MAG_MIP_POINT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_RESOURCE_MISC_GENERATE_MIPS,
    D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_SHADER_RESOURCE_VIEW_DESC,
    D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING,
    D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709,
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIDevice1, IDXGIFactory2, IDXGIFactory5, IDXGIOutput6, IDXGISurface,
    IDXGISwapChain1, IDXGISwapChain2, IDXGISwapChain3, DXGI_FEATURE_PRESENT_ALLOW_TEARING,
    DXGI_PRESENT, DXGI_PRESENT_ALLOW_TEARING, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_DISCARD,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::WaitForSingleObject;

use zero_core::{f32_to_f16_bits, DecodedFrame, ThemeTone, UiLang, UiTheme};

use crate::glass::{draw_glass_text, GlassPipeline, GlassQuad, SceneBackdropKey};
use crate::osc::{
    collect_glass_quads_with_layout, draw_osc_with_layout, hud_safe_bounds_with_layout,
    top_safe_offset_with_layout, ImageHudData, OscFonts, OscLayout, OscViewData,
};
use crate::prefs_window::EmbeddedPrefs;
use crate::wallpaper::EmbeddedWallpaperCrop;

const DXGI_STATUS_OCCLUDED_HR: i32 = 0x087A_0001;

/// Extended per-frame styling & overlay metadata for `Renderer::render_with_sync`.
pub struct FrameStyle<'a> {
    pub wallpaper_path: &'a str,
    pub dyn_wallpaper_id: &'a str,
    pub card_bg_preset: u8,
    pub backdrop_is_light: bool,
    pub card_is_dark: bool,
    pub accent_rgb: [f32; 3],
    pub accent_fg_dark: bool,
    pub quad_center_override: Option<(f64, f64)>,
    pub is_stage_mode: bool,
    pub is_zoom_animating: bool,
    pub zoom_toast: Option<(u32, f32)>,
    pub status_toast: Option<(&'a str, f32)>,
    pub corner_radius_px: f32,
    pub window_opacity: f32,
    pub sync_interval: u32,
    pub wait_consumed: bool,
}

const QUAD_VS_CSO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/quad_vs.cso"));
const IMAGE_PS_CSO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/image_ps.cso"));
const CORNER_MASK_PS_CSO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/corner_mask_ps.cso"));

/// Threshold above which images are automatically split into 4096x4096 GPU tiles
/// to cleanly support giant/long screenshots (>16384px) without hitting D3D11 limits.
const SINGLE_TEX_MAX: u32 = 8192;
const TILE_SIZE: u32 = 4096;

static NEXT_RESOURCE_ID: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
#[derive(Clone, Copy)]
struct ViewCB {
    viewport_size: [f32; 4],
    quad_rect: [f32; 4],
    uv_rect: [f32; 4],
    tex_params: [f32; 4],
    bg_color: [f32; 4],
    uv_clamp: [f32; 4],
}

pub struct GpuTile {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub tex_w: u32,
    pub tex_h: u32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub has_alpha: bool,
    pub _tex: ID3D11Texture2D,
    pub srv: ID3D11ShaderResourceView,
}

/// Bounded GPU texture ring cache ceiling (128 MB VRAM / 10 entries max) for 0.05ms back-and-forth scrubbing.
const GPU_TEX_CACHE_MAX_ENTRIES: usize = 10;
const GPU_TEX_CACHE_MAX_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GpuTexKey {
    pub lib_id: u64,
    pub img_idx: usize,
    pub frame_idx: usize,
    pub is_preview: bool,
    pub is_hdr: bool,
    pub rot: u8,
    pub flip_h: bool,
    pub flip_v: bool,
}

pub struct TileGrid {
    pub grid_id: u64,
    /// True oriented logical width in original image pixels (matches `img.width/height` even for Tier 2 previews!).
    pub logical_w: u32,
    /// True oriented logical height in original image pixels.
    pub logical_h: u32,
    /// Backing GPU texture pixel width (equals `logical_w` for Tier 3 full-res, smaller for Tier 2 preview).
    pub img_w: u32,
    /// Backing GPU texture pixel height.
    pub img_h: u32,
    pub is_preview: bool,
    pub is_hdr: bool,
    pub has_mips: bool,
    pub approx_vram_bytes: usize,
    pub tiles: Vec<GpuTile>,
}

/// Dynamically re-rasterized vector GPU patch for `.svg` / `.svgz` infinite-sharpness zoom.
pub struct VectorGpuPatch {
    pub patch_id: u64,
    pub raster_zoom: f64,
    /// Oriented normalized image sub-rectangle `[u0, v0, u1, v1]` in `[0.0 .. 1.0]`.
    pub norm_rect: [f64; 4],
    pub tile: GpuTile,
}

/// Keeps the previously displayed DirectComposition swapchain and waitable handle alive
/// until DWM finishes latching the replacement swapchain via `DwmFlush()`.
pub struct StagedOldSwapChain {
    _sc: Option<IDXGISwapChain1>,
    old_wait_handle: Option<HANDLE>,
}

impl Drop for StagedOldSwapChain {
    fn drop(&mut self) {
        unsafe {
            if let Some(h) = self.old_wait_handle.take() {
                if !h.is_invalid() && !h.0.is_null() {
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

pub struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    dxgi_factory: Option<IDXGIFactory2>,
    swap_chain: Option<IDXGISwapChain1>,
    swap_chain_flags: u32,
    allow_tearing: bool,
    frame_wait_handle: Option<HANDLE>,
    rtv: Option<ID3D11RenderTargetView>,
    dcomp_device: Option<IDCompositionDevice>,
    _dcomp_target: Option<IDCompositionTarget>,
    dcomp_visual: Option<IDCompositionVisual>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    corner_mask_ps: ID3D11PixelShader,
    blend_multiply: ID3D11BlendState,
    blend_alpha_over: ID3D11BlendState,
    cb: ID3D11Buffer,
    samp_point: ID3D11SamplerState,
    samp_linear: ID3D11SamplerState,
    d2d_factory: Option<ID2D1Factory1>,
    d2d_ctx: Option<ID2D1DeviceContext>,
    d2d_target_bmp: Option<ID2D1Bitmap1>,
    dwrite_factory: Option<IDWriteFactory>,
    cached_osc_fonts: Option<OscFonts>,
    thumb_lib_id: u64,
    thumb_bitmaps: HashMap<(u64, usize), (ID2D1Bitmap, f32)>,
    gpu_tex_order: VecDeque<GpuTexKey>,
    gpu_tex_map: HashMap<GpuTexKey, Arc<TileGrid>>,
    gpu_tex_bytes: usize,
    hwnd: HWND,
    monitor_hdr_enabled: bool,
    hdr_sdr_scale: f32,
    hdr_swapchain_active: bool,
    hdr_ui_tex: Option<ID3D11Texture2D>,
    hdr_ui_srv: Option<ID3D11ShaderResourceView>,
    hdr_ui_d2d_bmp: Option<ID2D1Bitmap1>,
    glass: GlassPipeline,
    width: u32,
    height: u32,
    pub current_grid: Option<Arc<TileGrid>>,
    pub vector_patch: Option<VectorGpuPatch>,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if let Some(ref dc) = self.d2d_ctx {
                dc.SetTarget(None);
            }
            self.d2d_target_bmp = None;
            self.hdr_ui_d2d_bmp = None;
            self.hdr_ui_srv = None;
            self.hdr_ui_tex = None;
            if let Some(h) = self.frame_wait_handle.take() {
                if !h.is_invalid() && !h.0.is_null() {
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

impl Renderer {
    pub fn new(hwnd: HWND, width: u32, height: u32, use_dcomp: bool) -> Result<Self, String> {
        let mut r = Self::create_core_device()?;
        r.attach_hwnd(hwnd, width.max(1), height.max(1), use_dcomp)?;
        Ok(r)
    }

    /// Headless D3D11 device constructor for GPU fidelity self-tests (works even in Session 0).
    pub fn new_headless() -> Result<Self, String> {
        Self::create_core_device()
    }

    fn create_core_device() -> Result<Self, String> {
        unsafe {
            let feature_levels = [D3D_FEATURE_LEVEL_11_0];
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| format!("D3D11CreateDevice 失败: {e}"))?;

            let device = device.ok_or("D3D11 Device 为空")?;
            let context = context.ok_or("D3D11 Context 为空")?;

            let mut vs = None;
            device
                .CreateVertexShader(QUAD_VS_CSO, None, Some(&mut vs))
                .map_err(|e| format!("CreateVertexShader 失败: {e}"))?;
            let vs = vs.ok_or("VS 为空")?;

            let mut ps = None;
            device
                .CreatePixelShader(IMAGE_PS_CSO, None, Some(&mut ps))
                .map_err(|e| format!("CreatePixelShader 失败: {e}"))?;
            let ps = ps.ok_or("PS 为空")?;

            let mut corner_mask_ps = None;
            device
                .CreatePixelShader(CORNER_MASK_PS_CSO, None, Some(&mut corner_mask_ps))
                .map_err(|e| format!("CreatePixelShader(corner_mask) 失败: {e}"))?;
            let corner_mask_ps = corner_mask_ps.ok_or("CornerMask PS 为空")?;

            // Multiplicative blend state: out = dst * src (zero-copy premultiplied corner alpha mask)
            let mut mult_desc = D3D11_BLEND_DESC::default();
            mult_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ZERO,
                DestBlend: D3D11_BLEND_SRC_COLOR,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ZERO,
                DestBlendAlpha: D3D11_BLEND_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend_multiply = None;
            device
                .CreateBlendState(&mult_desc, Some(&mut blend_multiply))
                .map_err(|e| format!("CreateBlendState(multiply) 失败: {e}"))?;
            let blend_multiply = blend_multiply.ok_or("Multiply BlendState 为空")?;

            // Premultiplied alpha-over blend state for compositing Direct2D UI onto scRGB HDR backbuffers
            let mut over_desc = D3D11_BLEND_DESC::default();
            over_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend_alpha_over = None;
            device
                .CreateBlendState(&over_desc, Some(&mut blend_alpha_over))
                .map_err(|e| format!("CreateBlendState(alpha_over) 失败: {e}"))?;
            let blend_alpha_over = blend_alpha_over.ok_or("AlphaOver BlendState 为空")?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<ViewCB>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cb = None;
            device
                .CreateBuffer(&cb_desc, None, Some(&mut cb))
                .map_err(|e| format!("CreateBuffer 失败: {e}"))?;
            let cb = cb.ok_or("CB 为空")?;

            let point_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut samp_point = None;
            device
                .CreateSamplerState(&point_desc, Some(&mut samp_point))
                .map_err(|e| format!("CreateSamplerState(Point) 失败: {e}"))?;
            let samp_point = samp_point.ok_or("Point sampler 为空")?;

            let linear_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut samp_linear = None;
            device
                .CreateSamplerState(&linear_desc, Some(&mut samp_linear))
                .map_err(|e| format!("CreateSamplerState(Linear) 失败: {e}"))?;
            let samp_linear = samp_linear.ok_or("Linear sampler 为空")?;

            let d2d_factory: Option<ID2D1Factory1> =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok();
            let d2d_ctx: Option<ID2D1DeviceContext> = d2d_factory.as_ref().and_then(|fac| {
                let dxgi_dev: IDXGIDevice = device.cast().ok()?;
                let d2d_dev = fac.CreateDevice(&dxgi_dev).ok()?;
                let dc = d2d_dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok()?;
                dc.SetDpi(96.0, 96.0);
                Some(dc)
            });
            let dwrite_factory: Option<IDWriteFactory> =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok();

            let glass = GlassPipeline::new(&device)?;

            Ok(Self {
                device,
                context,
                dxgi_factory: None,
                swap_chain: None,
                swap_chain_flags: 0,
                allow_tearing: false,
                frame_wait_handle: None,
                rtv: None,
                dcomp_device: None,
                _dcomp_target: None,
                dcomp_visual: None,
                vs,
                ps,
                corner_mask_ps,
                blend_multiply,
                blend_alpha_over,
                cb,
                samp_point,
                samp_linear,
                d2d_factory,
                d2d_ctx,
                d2d_target_bmp: None,
                dwrite_factory,
                cached_osc_fonts: None,
                thumb_lib_id: 0,
                thumb_bitmaps: HashMap::new(),
                gpu_tex_order: VecDeque::new(),
                gpu_tex_map: HashMap::new(),
                gpu_tex_bytes: 0,
                hwnd: HWND::default(),
                monitor_hdr_enabled: false,
                hdr_sdr_scale: 1.0,
                hdr_swapchain_active: false,
                hdr_ui_tex: None,
                hdr_ui_srv: None,
                hdr_ui_d2d_bmp: None,
                glass,
                width: 1,
                height: 1,
                current_grid: None,
                vector_patch: None,
            })
        }
    }

    fn create_dcomp_swapchain(
        &self,
        width: u32,
        height: u32,
        use_hdr_scrgb: bool,
    ) -> Result<(IDXGISwapChain1, u32, Option<HANDLE>, bool), String> {
        let factory = self
            .dxgi_factory
            .as_ref()
            .ok_or_else(|| "IDXGIFactory2 未初始化".to_string())?;
        let fmt = if use_hdr_scrgb {
            DXGI_FORMAT_R16G16B16A16_FLOAT
        } else {
            DXGI_FORMAT_B8G8R8A8_UNORM
        };
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: fmt,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let waitable_flag = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32;
        let mut desc_waitable = desc;
        desc_waitable.Flags = waitable_flag;
        unsafe {
            let mut used_flags = 0u32;
            let swap_chain = match factory.CreateSwapChainForComposition(&self.device, &desc_waitable, None) {
                Ok(sc) => {
                    used_flags = waitable_flag;
                    sc
                }
                Err(_) => factory
                    .CreateSwapChainForComposition(&self.device, &desc, None)
                    .map_err(|e| format!("CreateSwapChainForComposition 失败: {e}"))?,
            };
            let mut hdr_ok = false;
            if use_hdr_scrgb {
                if let Ok(sc3) = swap_chain.cast::<IDXGISwapChain3>() {
                    if sc3
                        .SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709)
                        .is_ok()
                    {
                        hdr_ok = true;
                    }
                }
            }
            let mut wait_h = None;
            if used_flags != 0 {
                if let Ok(sc2) = swap_chain.cast::<IDXGISwapChain2>() {
                    let _ = sc2.SetMaximumFrameLatency(1);
                    let h = sc2.GetFrameLatencyWaitableObject();
                    if !h.is_invalid() && !h.0.is_null() {
                        wait_h = Some(h);
                    }
                }
            }
            Ok((swap_chain, used_flags, wait_h, hdr_ok))
        }
    }

    /// Detect whether the monitor hosting `hwnd` currently has Windows 11 HDR enabled (`IDXGIOutput6`)
    /// and query its exact Windows 11 SDR Content Brightness Slider (`sdr_white_nits / 80.0`).
    pub fn refresh_display_hdr_info(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        let mut hdr_on = false;
        let mut sdr_scale = 2.5f32;

        unsafe {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if let Some(ref factory) = self.dxgi_factory {
                let mut ai = 0u32;
                'outer: while let Ok(adapter) = factory.EnumAdapters1(ai) {
                    let mut oi = 0u32;
                    while let Ok(output) = adapter.EnumOutputs(oi) {
                        if let Ok(out6) = output.cast::<IDXGIOutput6>() {
                            if let Ok(desc1) = out6.GetDesc1() {
                                if desc1.Monitor == hmon {
                                    hdr_on = desc1.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                                    break 'outer;
                                }
                            }
                        }
                        oi += 1;
                    }
                    ai += 1;
                }
            }

            if hdr_on {
                let mut mi = MONITORINFOEXW::default();
                mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
                if GetMonitorInfoW(hmon, &mut mi.monitorInfo as *mut _).as_bool() {
                    let mut path_count = 0u32;
                    let mut mode_count = 0u32;
                    if GetDisplayConfigBufferSizes(
                        QDC_ONLY_ACTIVE_PATHS,
                        &mut path_count,
                        &mut mode_count,
                    )
                    .0 == 0
                    {
                        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
                        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
                        if QueryDisplayConfig(
                            QDC_ONLY_ACTIVE_PATHS,
                            &mut path_count,
                            paths.as_mut_ptr(),
                            &mut mode_count,
                            modes.as_mut_ptr(),
                            None,
                        )
                        .0 == 0
                        {
                            for p in &paths[..path_count as usize] {
                                let mut src_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                                src_name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                                src_name.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
                                src_name.header.adapterId = p.sourceInfo.adapterId;
                                src_name.header.id = p.sourceInfo.id;
                                if DisplayConfigGetDeviceInfo(&mut src_name.header) == 0
                                    && src_name.viewGdiDeviceName == mi.szDevice
                                {
                                    let mut sdr = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
                                    sdr.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
                                    sdr.header.size = size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32;
                                    sdr.header.adapterId = p.targetInfo.adapterId;
                                    sdr.header.id = p.targetInfo.id;
                                    if DisplayConfigGetDeviceInfo(&mut sdr.header) == 0
                                        && sdr.SDRWhiteLevel > 0
                                    {
                                        sdr_scale = (sdr.SDRWhiteLevel as f32 / 1000.0).clamp(1.0, 6.0);
                                    }
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        self.monitor_hdr_enabled = hdr_on;
        self.hdr_sdr_scale = sdr_scale;
    }

    /// Seamlessly promote/demote the DirectComposition SwapChain between lean 8-bit SDR (`B8G8R8A8_UNORM`)
    /// and 16-bit floating-point scRGB HDR (`R16G16B16A16_FLOAT`) strictly when displaying true HDR images
    /// on a Windows 11 HDR monitor (zero overhead on SDR monitors or normal 8-bit photos!).
    fn sync_hdr_swapchain(&mut self, want_hdr: bool) {
        let target_hdr = want_hdr && self.monitor_hdr_enabled && self.has_dcomp();
        if target_hdr == self.hdr_swapchain_active {
            return;
        }
        let w = self.width.max(1);
        let h = self.height.max(1);
        if let Ok((new_sc, used_flags, new_wait_h, hdr_ok)) =
            self.create_dcomp_swapchain(w, h, target_hdr)
        {
            if target_hdr && !hdr_ok {
                return;
            }
            unsafe {
                if let Some(ref dc) = self.d2d_ctx {
                    dc.SetTarget(None);
                }
                self.d2d_target_bmp = None;
                self.hdr_ui_d2d_bmp = None;
                self.hdr_ui_srv = None;
                self.hdr_ui_tex = None;
                self.context.OMSetRenderTargets(None, None);
                self.rtv = None;
                if let Some(old_h) = self.frame_wait_handle.take() {
                    if !old_h.is_invalid() && !old_h.0.is_null() {
                        let _ = CloseHandle(old_h);
                    }
                }
            }
            self.swap_chain = Some(new_sc);
            self.swap_chain_flags = used_flags;
            self.frame_wait_handle = new_wait_h;
            self.hdr_swapchain_active = target_hdr;
            if self.rebuild_rtv().is_ok() {
                if let (Some(ref visual), Some(ref sc), Some(ref dcomp)) =
                    (&self.dcomp_visual, &self.swap_chain, &self.dcomp_device)
                {
                    unsafe {
                        let _ = visual.SetContent(sc);
                        let _ = dcomp.Commit();
                    }
                }
            }
        }
    }

    fn ensure_hdr_ui_surface(&mut self) -> Result<(), String> {
        let w = self.width.max(1);
        let h = self.height.max(1);
        let need_new = match &self.hdr_ui_tex {
            Some(tex) => unsafe {
                let mut d = D3D11_TEXTURE2D_DESC::default();
                tex.GetDesc(&mut d);
                d.Width != w || d.Height != h
            },
            None => true,
        };
        if !need_new && self.hdr_ui_srv.is_some() && self.hdr_ui_d2d_bmp.is_some() {
            return Ok(());
        }
        unsafe {
            if let Some(ref dc) = self.d2d_ctx {
                dc.SetTarget(None);
            }
            self.hdr_ui_d2d_bmp = None;
            self.hdr_ui_srv = None;
            self.hdr_ui_tex = None;

            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("HDR UI tex 失败: {e}"))?;
            let tex = tex.ok_or("HDR UI tex 为空")?;
            let mut srv = None;
            self.device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))
                .map_err(|e| format!("HDR UI SRV 失败: {e}"))?;
            let surface: IDXGISurface = tex.cast().map_err(|e| format!("HDR UI surface 失败: {e}"))?;
            if let Some(ref dc) = self.d2d_ctx {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                };
                if let Ok(bmp) = dc.CreateBitmapFromDxgiSurface(&surface, Some(&props)) {
                    self.hdr_ui_d2d_bmp = Some(bmp);
                }
            }
            self.hdr_ui_tex = Some(tex);
            self.hdr_ui_srv = srv;
        }
        Ok(())
    }

    fn composite_hdr_ui_overlay(&self, rtv: &ID3D11RenderTargetView) {
        let Some(ref ui_srv) = self.hdr_ui_srv else {
            return;
        };
        let vp_w = self.width.max(1) as f32;
        let vp_h = self.height.max(1) as f32;
        let cb_data = ViewCB {
            viewport_size: [vp_w, vp_h, 0.0, self.hdr_sdr_scale],
            quad_rect: [0.0, 0.0, vp_w, vp_h],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            tex_params: [vp_w, vp_h, 1.0, 1.0],
            bg_color: [0.0, 0.0, 0.0, 3.0],
            uv_clamp: [0.0, 0.0, 1.0, 1.0],
        };
        unsafe {
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: vp_w,
                Height: vp_h,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.context.RSSetViewports(Some(&[vp]));
            self.context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context.OMSetBlendState(&self.blend_alpha_over, None, 0xFFFF_FFFF);
            self.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            self.context.IASetInputLayout(None);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.context.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.context.PSSetSamplers(
                0,
                Some(&[Some(self.samp_point.clone()), Some(self.samp_linear.clone())]),
            );
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(
                    &cb_data as *const ViewCB as *const u8,
                    mapped.pData as *mut u8,
                    size_of::<ViewCB>(),
                );
                self.context.Unmap(&self.cb, 0);
            }
            self.context.PSSetShaderResources(0, Some(&[Some(ui_srv.clone())]));
            self.context.Draw(4, 0);
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetBlendState(None, None, 0xFFFF_FFFF);
            self.context.OMSetRenderTargets(None, None);
        }
    }

    fn attach_hwnd(&mut self, hwnd: HWND, width: u32, height: u32, use_dcomp: bool) -> Result<(), String> {
        unsafe {
            let dxgi_device: IDXGIDevice = self
                .device
                .cast()
                .map_err(|e| format!("获取 IDXGIDevice 失败: {e}"))?;
            if let Ok(dev1) = dxgi_device.cast::<IDXGIDevice1>() {
                let _ = dev1.SetMaximumFrameLatency(1);
            }
            let adapter = dxgi_device
                .GetAdapter()
                .map_err(|e| format!("获取 IDXGIAdapter 失败: {e}"))?;
            let factory: IDXGIFactory2 = adapter
                .GetParent()
                .map_err(|e| format!("获取 IDXGIFactory2 失败: {e}"))?;
            self.dxgi_factory = Some(factory.clone());
            self.refresh_display_hdr_info(hwnd);

            if use_dcomp {
                let (swap_chain, used_flags, wait_h, _) = self.create_dcomp_swapchain(width, height, false)?;

                let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)
                    .map_err(|e| format!("DCompositionCreateDevice 失败: {e}"))?;
                let target = dcomp_device
                    .CreateTargetForHwnd(hwnd, true)
                    .map_err(|e| format!("CreateTargetForHwnd 失败: {e}"))?;
                let visual = dcomp_device
                    .CreateVisual()
                    .map_err(|e| format!("CreateVisual 失败: {e}"))?;
                visual
                    .SetContent(&swap_chain)
                    .map_err(|e| format!("Visual.SetContent 失败: {e}"))?;
                target
                    .SetRoot(&visual)
                    .map_err(|e| format!("Target.SetRoot 失败: {e}"))?;
                dcomp_device
                    .Commit()
                    .map_err(|e| format!("DComp Commit 失败: {e}"))?;

                self.swap_chain = Some(swap_chain);
                self.swap_chain_flags = used_flags;
                self.frame_wait_handle = wait_h;
                self.dcomp_device = Some(dcomp_device);
                self._dcomp_target = Some(target);
                self.dcomp_visual = Some(visual);
            } else {
                // Fallback for RDP / Windows Sandbox / Session 0 without DComp
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: width.max(1),
                    Height: height.max(1),
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    Stereo: false.into(),
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    Flags: 0,
                };
                let waitable_flag = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32;
                let mut tearing_supported = false;
                if let Ok(f5) = factory.cast::<IDXGIFactory5>() {
                    let mut allow: i32 = 0;
                    if f5
                        .CheckFeatureSupport(
                            DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                            &mut allow as *mut _ as *mut _,
                            size_of::<i32>() as u32,
                        )
                        .is_ok()
                        && allow != 0
                    {
                        tearing_supported = true;
                    }
                }
                let tearing_flag = if tearing_supported {
                    DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32
                } else {
                    0
                };
                let mut desc_waitable = desc;
                desc_waitable.Flags = waitable_flag | tearing_flag;
                let mut used_flags = 0u32;

                let swap_chain = match factory.CreateSwapChainForHwnd(&self.device, hwnd, &desc_waitable, None, None) {
                    Ok(sc) => {
                        used_flags = waitable_flag | tearing_flag;
                        self.allow_tearing = tearing_supported;
                        sc
                    }
                    Err(_) => {
                        let mut desc_w_only = desc;
                        desc_w_only.Flags = waitable_flag;
                        match factory.CreateSwapChainForHwnd(&self.device, hwnd, &desc_w_only, None, None) {
                            Ok(sc) => {
                                used_flags = waitable_flag;
                                self.allow_tearing = false;
                                sc
                            }
                            Err(_) => match factory.CreateSwapChainForHwnd(&self.device, hwnd, &desc, None, None) {
                                Ok(sc) => {
                                    self.allow_tearing = false;
                                    sc
                                }
                                Err(_) => {
                                    let mut legacy = desc;
                                    legacy.BufferCount = 2;
                                    legacy.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
                                    legacy.AlphaMode = windows::Win32::Graphics::Dxgi::Common::DXGI_ALPHA_MODE_UNSPECIFIED;
                                    self.allow_tearing = false;
                                    factory
                                        .CreateSwapChainForHwnd(&self.device, hwnd, &legacy, None, None)
                                        .map_err(|e| format!("CreateSwapChainForHwnd(Legacy) 失败: {e}"))?
                                }
                            },
                        }
                    }
                };
                self.swap_chain = Some(swap_chain);
                self.swap_chain_flags = used_flags;
                self.dcomp_device = None;
                self._dcomp_target = None;
                self.dcomp_visual = None;
                if used_flags != 0 {
                    if let Some(ref sc) = self.swap_chain {
                        if let Ok(sc2) = sc.cast::<IDXGISwapChain2>() {
                            let _ = sc2.SetMaximumFrameLatency(1);
                            let h = sc2.GetFrameLatencyWaitableObject();
                            if !h.is_invalid() && !h.0.is_null() {
                                self.frame_wait_handle = Some(h);
                            }
                        }
                    }
                }
            }

            self.width = width.max(1);
            self.height = height.max(1);
            self.rebuild_rtv()?;
            Ok(())
        }
    }

    pub fn frame_wait_handle(&self) -> Option<HANDLE> {
        self.frame_wait_handle
    }

    fn rebuild_rtv(&mut self) -> Result<(), String> {
        unsafe {
            if let Some(ref dc) = self.d2d_ctx {
                dc.SetTarget(None);
            }
            self.d2d_target_bmp = None;
            self.hdr_ui_d2d_bmp = None;
            self.hdr_ui_srv = None;
            self.hdr_ui_tex = None;
            self.rtv = None;
            let Some(ref sc) = self.swap_chain else {
                return Ok(());
            };
            let backbuffer: ID3D11Texture2D = sc
                .GetBuffer(0)
                .map_err(|e| format!("SwapChain GetBuffer 失败: {e}"))?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&backbuffer, None, Some(&mut rtv))
                .map_err(|e| format!("CreateRenderTargetView 失败: {e}"))?;
            self.rtv = rtv;
            Ok(())
        }
    }

    pub fn has_dcomp(&self) -> bool {
        self.dcomp_device.is_some()
    }

    pub fn ensure_wallpaper_loaded(&mut self, path: &str) {
        self.glass
            .ensure_wallpaper_loaded(&self.device, &self.context, path);
    }

    pub fn resolve_theme_polarity(
        &self,
        ui_theme: UiTheme,
        tone: ThemeTone,
        wallpaper_path: &str,
        dyn_wallpaper_id: &str,
        card_bg_preset: u8,
    ) -> (bool, bool) {
        self.glass.resolve_theme_polarity(
            ui_theme,
            tone,
            wallpaper_path,
            dyn_wallpaper_id,
            card_bg_preset,
        )
    }

    pub fn stage_new_dcomp_swapchain(&mut self, width: u32, height: u32) -> Result<StagedOldSwapChain, String> {
        let w = width.max(1);
        let h = height.max(1);
        if !self.has_dcomp() {
            self.resize_streaming(w, h, true)?;
            return Ok(StagedOldSwapChain {
                _sc: None,
                old_wait_handle: None,
            });
        }
        if w == self.width && h == self.height {
            return Ok(StagedOldSwapChain {
                _sc: None,
                old_wait_handle: None,
            });
        }
        let (new_sc, used_flags, new_wait_h, _) =
            self.create_dcomp_swapchain(w, h, self.hdr_swapchain_active)?;
        unsafe {
            if let Some(ref dc) = self.d2d_ctx {
                dc.SetTarget(None);
            }
            self.d2d_target_bmp = None;
            self.hdr_ui_d2d_bmp = None;
            self.hdr_ui_srv = None;
            self.hdr_ui_tex = None;
            self.context.OMSetRenderTargets(None, None);
            self.rtv = None;
        }
        let old_sc = self.swap_chain.replace(new_sc);
        let old_wait_handle = std::mem::replace(&mut self.frame_wait_handle, new_wait_h);
        self.swap_chain_flags = used_flags;
        self.width = w;
        self.height = h;
        self.rebuild_rtv()?;
        Ok(StagedOldSwapChain {
            _sc: old_sc,
            old_wait_handle,
        })
    }

    pub fn commit_staged_dcomp_visual(&self, offset_x: f32, offset_y: f32) {
        if let (Some(ref visual), Some(ref sc), Some(ref dcomp)) =
            (&self.dcomp_visual, &self.swap_chain, &self.dcomp_device)
        {
            unsafe {
                let _ = visual.SetContent(sc);
                let _ = visual.SetOffsetX2(offset_x);
                let _ = visual.SetOffsetY2(offset_y);
                self.context.Flush();
                let _ = dcomp.Commit();
                let _ = DwmFlush();
            }
        }
    }

    pub fn reset_dcomp_offset_and_commit(&self) {
        if let (Some(ref visual), Some(ref dcomp)) = (&self.dcomp_visual, &self.dcomp_device) {
            unsafe {
                let _ = visual.SetOffsetX2(0.0);
                let _ = visual.SetOffsetY2(0.0);
                let _ = dcomp.Commit();
            }
        }
    }

    pub fn release_unused_glass_targets(&mut self) {
        self.glass.drop_targets_if_resized(self.width, self.height);
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        self.resize_streaming(width, height, false)
    }

    pub fn resize_streaming(&mut self, width: u32, height: u32, streaming: bool) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height {
            if !streaming {
                self.glass.drop_targets_if_resized(w, h);
            }
            return Ok(());
        }
        unsafe {
            if let Some(ref dc) = self.d2d_ctx {
                dc.SetTarget(None);
            }
            self.d2d_target_bmp = None;
            self.context.OMSetRenderTargets(None, None);
            self.rtv = None;
            if let Some(ref sc) = self.swap_chain {
                sc.ResizeBuffers(
                    2,
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG(self.swap_chain_flags as i32),
                )
                .map_err(|e| format!("ResizeBuffers({w}x{h}) 失败: {e}"))?;
            }
            self.width = w;
            self.height = h;
            if !streaming {
                self.glass.drop_targets_if_resized(w, h);
            }
            self.rebuild_rtv()?;
            Ok(())
        }
    }

    /// Upload straight-alpha RGBA8 pixels to D3D11 with view-only rotation/flip and automatic 4096px tiling.
    pub fn upload_frame(
        &mut self,
        frame: &DecodedFrame,
        rotation_quarters: u8,
        flip_h: bool,
        flip_v: bool,
    ) -> Result<(), String> {
        self.upload_frame_cached(
            None,
            frame.width,
            frame.height,
            frame,
            rotation_quarters,
            flip_h,
            flip_v,
            false,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_frame_cached(
        &mut self,
        cache_key: Option<GpuTexKey>,
        logical_orig_w: u32,
        logical_orig_h: u32,
        frame: &DecodedFrame,
        rotation_quarters: u8,
        flip_h: bool,
        flip_v: bool,
        is_preview: bool,
        with_mips: bool,
    ) -> Result<(), String> {
        let rot = rotation_quarters % 4;
        let (logical_w, logical_h) = if rot % 2 == 1 {
            (logical_orig_h.max(1), logical_orig_w.max(1))
        } else {
            (logical_orig_w.max(1), logical_orig_h.max(1))
        };

        let use_hdr_tex = self.monitor_hdr_enabled
            && !is_preview
            && frame.hdr_rgba16f.is_some()
            && frame.width <= SINGLE_TEX_MAX
            && frame.height <= SINGLE_TEX_MAX
            && rot == 0
            && !flip_h
            && !flip_v;
        let cache_key = cache_key.map(|mut k| {
            k.is_hdr = use_hdr_tex;
            k
        });

        if let Some(k) = cache_key {
            let full_k = GpuTexKey {
                is_preview: false,
                ..k
            };
            if let Some(cached_full) = self.gpu_tex_map.get(&full_k).cloned() {
                if !with_mips || cached_full.has_mips {
                    self.touch_gpu_cache_key(full_k);
                    self.current_grid = Some(cached_full);
                    self.vector_patch = None;
                    return Ok(());
                }
            }
            if k.is_preview {
                if let Some(cached_prev) = self.gpu_tex_map.get(&k).cloned() {
                    if !with_mips || cached_prev.has_mips {
                        self.touch_gpu_cache_key(k);
                        self.current_grid = Some(cached_prev);
                        self.vector_patch = None;
                        return Ok(());
                    }
                }
            }
        }

        let grid = if use_hdr_tex {
            let h16 = frame.hdr_rgba16f.as_deref().unwrap();
            let tile = self.create_tile_texture_hdr16f(h16, frame.width, frame.height, with_mips, frame.has_alpha)?;
            let base_bytes = (frame.width as usize)
                .saturating_mul(frame.height as usize)
                .saturating_mul(8);
            let approx_vram_bytes = if with_mips {
                base_bytes.saturating_add(base_bytes / 3)
            } else {
                base_bytes
            };
            Arc::new(TileGrid {
                grid_id: NEXT_RESOURCE_ID.fetch_add(1, Ordering::Relaxed),
                logical_w,
                logical_h,
                img_w: frame.width,
                img_h: frame.height,
                is_preview: false,
                is_hdr: true,
                has_mips: with_mips,
                approx_vram_bytes,
                tiles: vec![tile],
            })
        } else {
            let (rgba_owned, img_w, img_h) = if rot == 0 && !flip_h && !flip_v {
                (None, frame.width, frame.height)
            } else {
                let (rot_buf, nw, nh) =
                    transform_rgba(&frame.rgba, frame.width, frame.height, rot, flip_h, flip_v);
                (Some(rot_buf), nw, nh)
            };
            let src = rgba_owned.as_deref().unwrap_or(&frame.rgba);
            Arc::new(self.build_tile_grid_ex(
                src,
                img_w,
                img_h,
                logical_w,
                logical_h,
                frame.has_alpha,
                is_preview,
                with_mips,
            )?)
        };
        if let Some(k) = cache_key {
            // Drop stale preview texture for the same slot once full-res lands!
            if !k.is_preview {
                let prev_k = GpuTexKey {
                    is_preview: true,
                    ..k
                };
                self.remove_gpu_cache_key(&prev_k);
            }
            self.insert_gpu_cache(k, Arc::clone(&grid));
        }
        self.current_grid = Some(grid);
        self.vector_patch = None;
        Ok(())
    }

    pub fn current_grid_needs_mips(&self) -> bool {
        self.current_grid
            .as_ref()
            .map(|g| !g.has_mips && !g.is_preview)
            .unwrap_or(false)
    }

    fn touch_gpu_cache_key(&mut self, key: GpuTexKey) {
        if let Some(pos) = self.gpu_tex_order.iter().position(|&x| x == key) {
            self.gpu_tex_order.remove(pos);
        }
        self.gpu_tex_order.push_back(key);
    }

    fn remove_gpu_cache_key(&mut self, key: &GpuTexKey) {
        if let Some(old) = self.gpu_tex_map.remove(key) {
            self.gpu_tex_bytes = self.gpu_tex_bytes.saturating_sub(old.approx_vram_bytes);
            if let Some(pos) = self.gpu_tex_order.iter().position(|x| x == key) {
                self.gpu_tex_order.remove(pos);
            }
        }
    }

    fn insert_gpu_cache(&mut self, key: GpuTexKey, grid: Arc<TileGrid>) {
        // Never cache giant tiled textures (> 48MB single entry) so VRAM stays lean & crisp
        if grid.approx_vram_bytes > 48 * 1024 * 1024 {
            return;
        }
        self.remove_gpu_cache_key(&key);
        let add_bytes = grid.approx_vram_bytes;
        while self.gpu_tex_order.len() >= GPU_TEX_CACHE_MAX_ENTRIES
            || (self.gpu_tex_order.len() >= 2
                && self.gpu_tex_bytes.saturating_add(add_bytes) > GPU_TEX_CACHE_MAX_BYTES)
        {
            if let Some(old_k) = self.gpu_tex_order.pop_front() {
                if let Some(old_g) = self.gpu_tex_map.remove(&old_k) {
                    self.gpu_tex_bytes = self.gpu_tex_bytes.saturating_sub(old_g.approx_vram_bytes);
                }
            } else {
                break;
            }
        }
        self.gpu_tex_bytes = self.gpu_tex_bytes.saturating_add(add_bytes);
        self.gpu_tex_order.push_back(key);
        self.gpu_tex_map.insert(key, grid);
    }

    pub fn clear_gpu_tex_cache(&mut self) {
        self.gpu_tex_map.clear();
        self.gpu_tex_order.clear();
        self.gpu_tex_bytes = 0;
    }

    /// Upload a dynamically re-rasterized vector patch for `.svg` / `.svgz` zoom sharpness.
    pub fn upload_vector_patch(
        &mut self,
        frame: &DecodedFrame,
        rotation_quarters: u8,
        flip_h: bool,
        flip_v: bool,
        raster_zoom: f64,
        oriented_norm_rect: [f64; 4],
    ) -> Result<(), String> {
        let (rgba_owned, img_w, img_h) = if rotation_quarters % 4 == 0 && !flip_h && !flip_v {
            (None, frame.width, frame.height)
        } else {
            let (rot, nw, nh) = transform_rgba(
                &frame.rgba,
                frame.width,
                frame.height,
                rotation_quarters % 4,
                flip_h,
                flip_v,
            );
            (Some(rot), nw, nh)
        };
        let src = rgba_owned.as_deref().unwrap_or(&frame.rgba);
        let tile = self.create_tile_texture(src, img_w, img_h, 0, 0, img_w, img_h, false, false, frame.has_alpha)?;
        self.vector_patch = Some(VectorGpuPatch {
            patch_id: NEXT_RESOURCE_ID.fetch_add(1, Ordering::Relaxed),
            raster_zoom,
            norm_rect: oriented_norm_rect,
            tile,
        });
        Ok(())
    }

    pub fn clear_vector_patch(&mut self) {
        self.vector_patch = None;
    }

    pub fn clear_thumb_bitmaps(&mut self) {
        self.thumb_bitmaps.clear();
        self.thumb_lib_id = 0;
        self.clear_gpu_tex_cache();
    }

    /// Upload newly decoded in-memory uncropped thumbnails for visible Dock indices (including cyclic wrap!)
    /// onto Direct2D GPU bitmaps and record their exact aspect ratios (`width / height`) for variable-width layout.
    pub fn sync_visible_thumb_bitmaps(
        &mut self,
        lib: &crate::loader::ImageLibrary,
        indices: &[usize],
        focus_idx: usize,
        thumb_aspects: &mut [f32],
    ) {
        let lib_id = lib.library_id();
        if self.thumb_lib_id != lib_id {
            self.thumb_bitmaps.clear();
            self.clear_gpu_tex_cache();
            self.thumb_lib_id = lib_id;
        }
        let Some(ref dc) = self.d2d_ctx else {
            return;
        };
        let total = lib.len().max(1);
        if self.thumb_bitmaps.len() > 384 {
            let mut keys: Vec<(u64, usize)> = self.thumb_bitmaps.keys().copied().collect();
            keys.sort_by_key(|&(_, idx)| {
                let lin = idx.abs_diff(focus_idx);
                std::cmp::Reverse(lin.min(total.saturating_sub(lin)))
            });
            for k in keys.into_iter().take(64) {
                self.thumb_bitmaps.remove(&k);
            }
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        for &idx in indices {
            if let Some(&(_, aspect)) = self.thumb_bitmaps.get(&(lib_id, idx)) {
                if let Some(slot) = thumb_aspects.get_mut(idx) {
                    *slot = aspect;
                }
                continue;
            }
            if let Some(thumb) = lib.get_thumb(idx) {
                let w = thumb.width;
                let h = thumb.height;
                let pitch = w * 4;
                if w > 0 && h > 0 && thumb.bgra_premul.len() >= (pitch as usize) * (h as usize) {
                    let aspect = w as f32 / h as f32;
                    if let Some(slot) = thumb_aspects.get_mut(idx) {
                        *slot = aspect;
                    }
                    unsafe {
                        if let Ok(bmp1) = dc.CreateBitmap(
                            D2D_SIZE_U { width: w, height: h },
                            Some(thumb.bgra_premul.as_ptr() as *const _),
                            pitch,
                            &props,
                        ) {
                            if let Ok(bmp) = bmp1.cast::<ID2D1Bitmap>() {
                                self.thumb_bitmaps.insert((lib_id, idx), (bmp, aspect));
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_tile_grid_ex(
        &self,
        rgba: &[u8],
        img_w: u32,
        img_h: u32,
        logical_w: u32,
        logical_h: u32,
        frame_has_alpha: bool,
        is_preview: bool,
        with_mips: bool,
    ) -> Result<TileGrid, String> {
        if img_w == 0 || img_h == 0 {
            return Err("空图片尺寸".into());
        }
        let base_bytes = (img_w as usize)
            .saturating_mul(img_h as usize)
            .saturating_mul(4);
        let approx_vram_bytes = if with_mips {
            base_bytes.saturating_add(base_bytes / 3)
        } else {
            base_bytes
        };
        if img_w <= SINGLE_TEX_MAX && img_h <= SINGLE_TEX_MAX {
            let tile = self.create_tile_texture(
                rgba,
                img_w,
                img_h,
                0,
                0,
                img_w,
                img_h,
                false,
                with_mips,
                frame_has_alpha,
            )?;
            return Ok(TileGrid {
                grid_id: NEXT_RESOURCE_ID.fetch_add(1, Ordering::Relaxed),
                logical_w: logical_w.max(1),
                logical_h: logical_h.max(1),
                img_w,
                img_h,
                is_preview,
                is_hdr: false,
                has_mips: with_mips,
                approx_vram_bytes,
                tiles: vec![tile],
            });
        }

        let mut tiles = Vec::new();
        let mut y = 0u32;
        while y < img_h {
            let th = TILE_SIZE.min(img_h - y);
            let mut x = 0u32;
            while x < img_w {
                let tw = TILE_SIZE.min(img_w - x);
                let tile = self.create_tile_texture(
                    rgba,
                    img_w,
                    img_h,
                    x,
                    y,
                    tw,
                    th,
                    true,
                    with_mips,
                    frame_has_alpha,
                )?;
                tiles.push(tile);
                x += tw;
            }
            y += th;
        }

        Ok(TileGrid {
            grid_id: NEXT_RESOURCE_ID.fetch_add(1, Ordering::Relaxed),
            logical_w: logical_w.max(1),
            logical_h: logical_h.max(1),
            img_w,
            img_h,
            is_preview,
            is_hdr: false,
            has_mips: with_mips,
            approx_vram_bytes,
            tiles,
        })
    }

    fn create_tile_texture_hdr16f(
        &self,
        hdr_rgba16f: &[u16],
        tex_w: u32,
        tex_h: u32,
        with_mips: bool,
        has_alpha: bool,
    ) -> Result<GpuTile, String> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: tex_w,
                Height: tex_h,
                MipLevels: if with_mips { 0 } else { 1 },
                ArraySize: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: if with_mips {
                    (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32
                } else {
                    D3D11_BIND_SHADER_RESOURCE.0 as u32
                },
                CPUAccessFlags: 0,
                MiscFlags: if with_mips {
                    D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32
                } else {
                    0
                },
            };
            let mut tex = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("CreateTexture2D(HDR16F {tex_w}x{tex_h}) 失败: {e}"))?;
            let tex = tex.ok_or("HDR16F Texture2D 为空")?;
            self.context.UpdateSubresource(
                &tex,
                0,
                None,
                hdr_rgba16f.as_ptr() as *const _,
                tex_w * 8,
                0,
            );
            let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV {
                        MostDetailedMip: 0,
                        MipLevels: if with_mips { u32::MAX } else { 1 },
                    },
                },
            };
            let mut srv = None;
            self.device
                .CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))
                .map_err(|e| format!("CreateShaderResourceView(HDR16F) 失败: {e}"))?;
            let srv = srv.ok_or("HDR16F SRV 为空")?;
            if with_mips {
                self.context.GenerateMips(&srv);
            }
            Ok(GpuTile {
                x: 0,
                y: 0,
                w: tex_w,
                h: tex_h,
                tex_w,
                tex_h,
                u0: 0.0,
                v0: 0.0,
                u1: 1.0,
                v1: 1.0,
                has_alpha,
                _tex: tex,
                srv,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn create_tile_texture(
        &self,
        full_rgba: &[u8],
        full_w: u32,
        full_h: u32,
        tx: u32,
        ty: u32,
        tw: u32,
        th: u32,
        pad_edges: bool,
        with_mips: bool,
        frame_has_alpha: bool,
    ) -> Result<GpuTile, String> {
        let (pad_l, pad_t, pad_r, pad_b) = if pad_edges { (1u32, 1u32, 1u32, 1u32) } else { (0, 0, 0, 0) };
        let tex_w = tw + pad_l + pad_r;
        let tex_h = th + pad_t + pad_b;

        let tile_buf: Vec<u8> = if !pad_edges && tx == 0 && ty == 0 && tw == full_w && th == full_h {
            Vec::new()
        } else {
            let mut buf = vec![0u8; (tex_w as usize) * (tex_h as usize) * 4];
            for py in 0..tex_h {
                let sy = (ty as i64 + py as i64 - pad_t as i64).clamp(0, full_h as i64 - 1) as u32;
                let dst_row = (py as usize) * (tex_w as usize) * 4;
                if pad_l == 0 && pad_r == 0 {
                    let src_off = ((sy * full_w + tx) as usize) * 4;
                    let row_len = (tw as usize) * 4;
                    buf[dst_row..dst_row + row_len].copy_from_slice(&full_rgba[src_off..src_off + row_len]);
                } else {
                    for px in 0..tex_w {
                        let sx = (tx as i64 + px as i64 - pad_l as i64).clamp(0, full_w as i64 - 1) as u32;
                        let si = ((sy * full_w + sx) as usize) * 4;
                        let di = dst_row + (px as usize) * 4;
                        buf[di..di + 4].copy_from_slice(&full_rgba[si..si + 4]);
                    }
                }
            }
            buf
        };

        let upload_slice = if tile_buf.is_empty() { full_rgba } else { &tile_buf };
        // Zero UI-thread alpha scan! Pre-computed on background decode thread (`DecodedFrame::has_alpha`).
        let has_alpha = if !frame_has_alpha {
            false
        } else if !pad_edges {
            true
        } else {
            upload_slice.chunks_exact(4).any(|p| p[3] != 255)
        };

        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: tex_w,
                Height: tex_h,
                MipLevels: if with_mips { 0 } else { 1 },
                ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: if with_mips {
                    (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32
                } else {
                    D3D11_BIND_SHADER_RESOURCE.0 as u32
                },
                CPUAccessFlags: 0,
                MiscFlags: if with_mips {
                    D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32
                } else {
                    0
                },
            };

            let mut tex = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("CreateTexture2D({tex_w}x{tex_h}) 失败: {e}"))?;
            let tex = tex.ok_or("Texture2D 为空")?;

            self.context.UpdateSubresource(
                &tex,
                0,
                None,
                upload_slice.as_ptr() as *const _,
                tex_w * 4,
                0,
            );

            let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_SRV {
                        MostDetailedMip: 0,
                        MipLevels: if with_mips { u32::MAX } else { 1 },
                    },
                },
            };
            let mut srv = None;
            self.device
                .CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))
                .map_err(|e| format!("CreateShaderResourceView 失败: {e}"))?;
            let srv = srv.ok_or("SRV 为空")?;
            if with_mips {
                self.context.GenerateMips(&srv);
            }

            let u0 = pad_l as f32 / tex_w as f32;
            let v0 = pad_t as f32 / tex_h as f32;
            let u1 = (pad_l + tw) as f32 / tex_w as f32;
            let v1 = (pad_t + th) as f32 / tex_h as f32;

            Ok(GpuTile {
                x: tx,
                y: ty,
                w: tw,
                h: th,
                tex_w,
                tex_h,
                u0,
                v0,
                u1,
                v1,
                has_alpha,
                _tex: tex,
                srv,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_with_sync(
        &mut self,
        zoom: f64,
        pan_x: f64,
        pan_y: f64,
        bg_rgba_mode: [f32; 4],
        hud: Option<&ImageHudData>,
        osc: Option<&OscViewData<'_>>,
        ambient_phase: f32,
        style: &FrameStyle<'_>,
        mut prefs: Option<&mut EmbeddedPrefs>,
        mut wallpaper_crop: Option<&mut EmbeddedWallpaperCrop>,
    ) -> Result<(), String> {
        let ui_theme = osc.map(|o| o.ui_theme).unwrap_or(UiTheme::LightCard);
        let is_glass = ui_theme == UiTheme::LiquidGlass;
        let dpr = osc.map(|o| o.dpi_scale.clamp(1.0, 2.5)).unwrap_or(1.0);
        let has_image = self.current_grid.is_some();
        let has_modal = prefs.is_some() || wallpaper_crop.is_some();
        let want_hdr_sc = has_image
            && !has_modal
            && self.current_grid.as_ref().map(|g| g.is_hdr).unwrap_or(false);
        self.sync_hdr_swapchain(want_hdr_sc);
        let Some(rtv) = self.rtv.clone() else {
            return Ok(());
        };

        let osc_layout = osc.map(OscLayout::compute);
        let osd_anim = osc.map(|o| o.osd_anim).unwrap_or(1.0);
        let osd_rect = if has_modal {
            None
        } else {
            hud.filter(|_| osd_anim > 0.005)
                .and_then(|h| self.compute_hud_rect(h, osc, osc_layout.as_ref()))
        };

        let glass_quads = if let Some(ref mut p) = prefs {
            p.prepare_layout(
                self.width as f32,
                self.height as f32,
                dpr,
                is_glass,
                style.backdrop_is_light,
                has_image,
            )
        } else if wallpaper_crop.is_some() {
            // Minimal in-place wallpaper crop overlay draws directly over the live image with ZERO card backdrop!
            Vec::new()
        } else {
            match (osc, osc_layout.as_ref()) {
                (Some(o), Some(lay)) => collect_glass_quads_with_layout(lay, o, osd_rect),
                _ => Vec::new(),
            }
        };

        // Only Settings (`prefs`) renders a full modal theme panel; wallpaper cropper stays 100% frameless over the photo!
        let modal_panel = prefs.as_ref().map(|p| p.panel_rect()).map(|pr| {
            [
                pr.left,
                pr.top,
                (pr.right - pr.left).max(1.0),
                (pr.bottom - pr.top).max(1.0),
            ]
        });

        if !has_image && !is_glass {
            // LightCard Blank Welcome / Embedded Prefs: feather-light direct studio / custom cover wallpaper
            self.glass.set_cached_scene_key(None);
            self.glass.render_tg_wallpaper(
                &self.device,
                &self.context,
                &rtv,
                self.width,
                self.height,
                dpr,
                style.wallpaper_path,
                style.card_bg_preset,
            );
        } else if has_image && modal_panel.is_some() && !is_glass {
            // LightCard Settings / Wallpaper Framing opened over an image: keep image behind while rendering the EXACT
            // standalone theme backdrop (studio preset or custom cover wallpaper) inside modal_panel!
            self.glass.set_cached_scene_key(None);
            self.render_into_rtv(
                &rtv,
                self.width,
                self.height,
                zoom,
                pan_x,
                pan_y,
                bg_rgba_mode,
                style.quad_center_override,
                style.is_stage_mode,
                style.is_zoom_animating,
            );
            let pr = modal_panel.unwrap();
            let panel_rad = (10.0 * dpr).round();
            self.glass.render_tg_wallpaper_in_rect(
                &self.device,
                &self.context,
                &rtv,
                self.width,
                self.height,
                dpr,
                style.wallpaper_path,
                style.card_bg_preset,
                Some(pr),
                panel_rad,
            );
        } else if has_image && modal_panel.is_some() && is_glass {
            // LiquidGlass Settings / Wallpaper Framing opened over an image: render the EXACT LiquidGlass dynamic/custom
            // wallpaper backdrop inside modal_panel, composite rounded panel over the opened image, then refract optical glass quads!
            self.glass.ensure_targets(&self.device, self.width, self.height)?;
            self.glass.set_cached_scene_key(None);
            let pr = modal_panel.unwrap();
            let panel_rad = (10.0 * dpr).round();
            let pad = (48.0 * dpr).ceil();
            let pl = (pr[0] - pad).max(0.0);
            let pt = (pr[1] - pad).max(0.0);
            let pr_r = (pr[0] + pr[2] + pad).min(self.width as f32);
            let pr_b = (pr[1] + pr[3] + pad).min(self.height as f32);
            let padded = [pl, pt, (pr_r - pl).max(1.0), (pr_b - pt).max(1.0)];

            if let Some(sc_rtv) = self.glass.scene_rtv().cloned() {
                self.glass.render_glass_backdrop_in_rect(
                    &self.device,
                    &self.context,
                    &sc_rtv,
                    self.width,
                    self.height,
                    dpr,
                    ambient_phase,
                    style.dyn_wallpaper_id,
                    style.wallpaper_path,
                    Some(padded),
                    Some(pr),
                    0.0,
                );
            }
            self.glass.generate_mips(&self.context);

            self.render_into_rtv(
                &rtv,
                self.width,
                self.height,
                zoom,
                pan_x,
                pan_y,
                bg_rgba_mode,
                style.quad_center_override,
                style.is_stage_mode,
                style.is_zoom_animating,
            );
            self.glass.render_glass_backdrop_in_rect(
                &self.device,
                &self.context,
                &rtv,
                self.width,
                self.height,
                dpr,
                ambient_phase,
                style.dyn_wallpaper_id,
                style.wallpaper_path,
                Some(pr),
                Some(pr),
                panel_rad,
            );
            if let Some(ref sc) = self.swap_chain {
                unsafe {
                    if let Ok(bb) = sc.GetBuffer::<ID3D11Texture2D>(0) {
                        if !glass_quads.is_empty() {
                            self.glass.draw_glass_quads(
                                &self.context,
                                &bb,
                                &rtv,
                                self.width,
                                self.height,
                                dpr,
                                &glass_quads,
                            );
                        }
                    }
                }
            }
        } else if !self.hdr_swapchain_active && ((!has_image && is_glass) || !glass_quads.is_empty()) {
            // Frosted blur / optical Liquid Glass pass with stationary backdrop mip-pyramid caching!
            self.glass.ensure_targets(&self.device, self.width, self.height)?;
            if has_image {
                let key = SceneBackdropKey {
                    grid_id: self.current_grid.as_ref().map(|g| g.grid_id).unwrap_or(0),
                    patch_id: self.vector_patch.as_ref().map(|p| p.patch_id).unwrap_or(0),
                    width: self.width,
                    height: self.height,
                    zoom_bits: zoom.to_bits(),
                    pan_x_bits: pan_x.to_bits(),
                    pan_y_bits: pan_y.to_bits(),
                    qcx_bits: style.quad_center_override.map(|p| p.0.to_bits()).unwrap_or(0),
                    qcy_bits: style.quad_center_override.map(|p| p.1.to_bits()).unwrap_or(0),
                    has_qcenter: style.quad_center_override.is_some(),
                    bg_bits: [
                        bg_rgba_mode[0].to_bits(),
                        bg_rgba_mode[1].to_bits(),
                        bg_rgba_mode[2].to_bits(),
                        bg_rgba_mode[3].to_bits(),
                    ],
                    is_stage_mode: style.is_stage_mode,
                    is_zoom_animating: style.is_zoom_animating,
                };
                if self.glass.cached_scene_key() != Some(key) {
                    if let Some(sc_rtv) = self.glass.scene_rtv().cloned() {
                        self.render_into_rtv(
                            &sc_rtv,
                            self.width,
                            self.height,
                            zoom,
                            pan_x,
                            pan_y,
                            bg_rgba_mode,
                            style.quad_center_override,
                            style.is_stage_mode,
                            style.is_zoom_animating,
                        );
                    }
                    self.glass.generate_mips(&self.context);
                    self.glass.set_cached_scene_key(Some(key));
                }
            } else {
                self.glass.set_cached_scene_key(None);
                if let Some(sc_rtv) = self.glass.scene_rtv().cloned() {
                    self.glass.render_glass_backdrop(
                        &self.device,
                        &self.context,
                        &sc_rtv,
                        self.width,
                        self.height,
                        dpr,
                        ambient_phase,
                        style.dyn_wallpaper_id,
                        style.wallpaper_path,
                    );
                }
                self.glass.generate_mips(&self.context);
            }
            if let Some(ref sc) = self.swap_chain {
                unsafe {
                    if let Ok(bb) = sc.GetBuffer::<ID3D11Texture2D>(0) {
                        self.glass.copy_scene_to(&self.context, &bb);
                        if !glass_quads.is_empty() {
                            self.glass.draw_glass_quads(
                                &self.context,
                                &bb,
                                &rtv,
                                self.width,
                                self.height,
                                dpr,
                                &glass_quads,
                            );
                        }
                    }
                }
            }
        } else {
            // Fast path: 0 extra passes, 100% bit-exact original image directly to backbuffer
            self.render_into_rtv(
                &rtv,
                self.width,
                self.height,
                zoom,
                pan_x,
                pan_y,
                bg_rgba_mode,
                style.quad_center_override,
                style.is_stage_mode,
                style.is_zoom_animating,
            );
        }

        if let Some(sc) = self.swap_chain.clone() {
            let need_osc = !has_modal
                && osc
                    .map(|o| {
                        o.top_alpha > 0.004
                            || o.bot_alpha > 0.004
                            || o.playlist_anim > 0.005
                            || !o.has_image
                    })
                    .unwrap_or(false);
            if has_modal
                || need_osc
                || osd_rect.is_some()
                || style.zoom_toast.is_some()
                || style.status_toast.is_some()
            {
                let _ = self.draw_d2d_overlay(
                    &sc,
                    hud,
                    osd_rect,
                    osc,
                    osc_layout.as_ref(),
                    style,
                    prefs.as_deref_mut(),
                    wallpaper_crop.as_deref_mut(),
                );
            }
            if self.dcomp_device.is_some()
                && (style.corner_radius_px > 0.5 || style.window_opacity < 0.999)
            {
                self.apply_corner_mask(&rtv, style.corner_radius_px, style.window_opacity);
            }
            unsafe {
                let eff_sync = if self.dcomp_device.is_some() || self.frame_wait_handle.is_some() {
                    style.sync_interval.max(1)
                } else {
                    style.sync_interval
                };
                if eff_sync > 0 && !style.wait_consumed && self.dcomp_device.is_none() {
                    if let Some(h) = self.frame_wait_handle {
                        let _ = WaitForSingleObject(h, 16);
                    }
                }
                let present_flags = if eff_sync == 0
                    && self.allow_tearing
                    && self.dcomp_device.is_none()
                {
                    DXGI_PRESENT_ALLOW_TEARING
                } else {
                    DXGI_PRESENT(0)
                };
                // Per Microsoft DirectComposition specification, once `SetContent(&swap_chain)` is committed,
                // `IDXGISwapChain1::Present()` directly updates DWM without redundant per-frame `dcomp.Commit()` syscalls!
                let hr = sc.Present(eff_sync, present_flags);
                if hr.0 == DXGI_STATUS_OCCLUDED_HR {
                    std::thread::sleep(std::time::Duration::from_millis(4));
                }
            }
        }
        Ok(())
    }

    fn apply_corner_mask(&self, rtv: &ID3D11RenderTargetView, corner_radius_px: f32, window_opacity: f32) {
        unsafe {
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.width as f32,
                Height: self.height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.context.RSSetViewports(Some(&[vp]));
            self.context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context.OMSetBlendState(&self.blend_multiply, None, 0xFFFF_FFFF);
            self.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            self.context.IASetInputLayout(None);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.corner_mask_ps, None);
            self.context.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.context.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));

            let cb_data = ViewCB {
                viewport_size: [
                    self.width as f32,
                    self.height as f32,
                    corner_radius_px,
                    window_opacity.clamp(0.1, 1.0),
                ],
                quad_rect: [0.0, 0.0, self.width as f32, self.height as f32],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                tex_params: [0.0; 4],
                bg_color: [0.0; 4],
                uv_clamp: [0.0, 0.0, 1.0, 1.0],
            };
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(
                    &cb_data as *const ViewCB as *const u8,
                    mapped.pData as *mut u8,
                    size_of::<ViewCB>(),
                );
                self.context.Unmap(&self.cb, 0);
            }
            self.context.Draw(4, 0);
            self.context.OMSetBlendState(None, None, 0xFFFF_FFFF);
            self.context.OMSetRenderTargets(None, None);
        }
    }

    fn compute_hud_rect(
        &self,
        hud: &ImageHudData,
        osc: Option<&OscViewData<'_>>,
        osc_layout: Option<&OscLayout>,
    ) -> Option<[f32; 4]> {
        let s = osc.map(|o| o.dpi_scale.clamp(1.0, 2.5)).unwrap_or(1.0);
        let [sl, st, sr, sb] = if let (Some(o), Some(lay)) = (osc, osc_layout) {
            hud_safe_bounds_with_layout(lay, o)?
        } else {
            let l = 14.0 * s;
            let t = match (osc, osc_layout) {
                (Some(o), Some(lay)) => top_safe_offset_with_layout(lay, o),
                _ => 14.0 * s,
            };
            let r = (self.width as f32 - 14.0 * s).max(l + 160.0 * s);
            let b = (self.height as f32 - 14.0 * s).max(t + 68.0 * s);
            [l, t, r, b]
        };
        let avail_w = (sr - sl).max(1.0);
        let avail_h = (sb - st).max(1.0);
        if avail_w < 160.0 * s || avail_h < 64.0 * s {
            return None;
        }
        let osd_anim = osc.map(|o| o.osd_anim).unwrap_or(1.0);
        let slide_y = -(1.0 - osd_anim) * 10.0 * s;
        let max_val_chars = hud.rows.iter().map(|(_, v)| v.chars().count()).max().unwrap_or(18) as f32;
        let desired_w = (120.0 * s + max_val_chars * 7.6 * s).clamp(270.0 * s, 404.0 * s);
        let box_w = desired_w.min(avail_w);
        let hdr_h = 38.0 * s;
        let row_h = 23.0 * s;
        let box_h = (hdr_h + 12.0 * s + hud.rows.len().max(1) as f32 * row_h + 10.0 * s).min(avail_h);
        Some([sl, st + slide_y, box_w, box_h])
    }

    #[allow(clippy::too_many_arguments)]
    fn render_into_rtv(
        &self,
        rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        zoom: f64,
        pan_x: f64,
        pan_y: f64,
        bg_rgba_mode: [f32; 4],
        quad_center_override: Option<(f64, f64)>,
        is_stage_mode: bool,
        is_zoom_animating: bool,
    ) {
        unsafe {
            let clear = if is_stage_mode || quad_center_override.is_some() {
                // Stationary DirectComposition Stage Canvas: outer margin is 100% invisible & click-through (0 alpha)!
                [0.0f32, 0.0f32, 0.0f32, 0.0f32]
            } else if bg_rgba_mode[3] > 1.5 {
                // Premultiplied transparent canvas (alpha = 1/255 prevents click-through while invisible)
                [0.0f32, 0.0f32, 0.0f32, 1.0f32 / 255.0f32]
            } else {
                [bg_rgba_mode[0], bg_rgba_mode[1], bg_rgba_mode[2], 1.0f32]
            };

            let Some(ref grid) = self.current_grid else {
                self.context.ClearRenderTargetView(rtv, &clear);
                return;
            };

            let scaled_w = grid.logical_w as f64 * zoom;
            let scaled_h = grid.logical_h as f64 * zoom;
            let sx = grid.logical_w as f64 / grid.img_w.max(1) as f64;
            let sy = grid.logical_h as f64 / grid.img_h.max(1) as f64;
            let draw_zoom = zoom * ((sx + sy) * 0.5);
            let exact_1to1 = !grid.is_preview && (zoom - 1.0).abs() < 1e-4 && !is_zoom_animating;
            let tight_fit_single = !is_stage_mode
                && quad_center_override.is_none()
                && !exact_1to1
                && grid.tiles.len() == 1
                && pan_x.abs() < 0.5
                && pan_y.abs() < 0.5
                && (scaled_w - vp_w as f64).abs() <= 1.5
                && (scaled_h - vp_h as f64).abs() <= 1.5;

            let (mut origin_x, mut origin_y) = if let Some((qcx, qcy)) = quad_center_override {
                (qcx - scaled_w * 0.5 + pan_x, qcy - scaled_h * 0.5 + pan_y)
            } else {
                ((vp_w as f64 - scaled_w) * 0.5 + pan_x, (vp_h as f64 - scaled_h) * 0.5 + pan_y)
            };
            // Snap strictly at exact 1:1 (100% bit-exact mode); keep smooth sub-pixel floats at all other
            // zoom scales to eliminate the 0.5px micro-snap twitch when zoom animation settles!
            if exact_1to1 {
                origin_x = origin_x.round();
                origin_y = origin_y.round();
            }

            // Lossless clear skip: when a single opaque image covers 100% of [0, 0, vp_w, vp_h],
            // every pixel is overwritten by opaque output, saving full-screen RT clear bandwidth!
            let skip_clear = grid.tiles.len() == 1
                && !grid.tiles[0].has_alpha
                && (tight_fit_single
                    || (origin_x <= 0.0
                        && origin_y <= 0.0
                        && origin_x + scaled_w >= vp_w as f64
                        && origin_y + scaled_h >= vp_h as f64));
            if !skip_clear {
                self.context.ClearRenderTargetView(rtv, &clear);
            }

            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: vp_w as f32,
                Height: vp_h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.context.OMSetBlendState(None, None, 0xFFFF_FFFF);
            self.context.RSSetViewports(Some(&[vp]));
            self.context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            self.context.IASetInputLayout(None);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.context.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.context.PSSetSamplers(
                0,
                Some(&[Some(self.samp_point.clone()), Some(self.samp_linear.clone())]),
            );

            let full_patch_cover = zoom > 1.02
                && self
                    .vector_patch
                    .as_ref()
                    .map(|p| {
                        p.norm_rect[0] <= 1e-4
                            && p.norm_rect[1] <= 1e-4
                            && p.norm_rect[2] >= 1.0 - 1e-4
                            && p.norm_rect[3] >= 1.0 - 1e-4
                    })
                    .unwrap_or(false);

            if !full_patch_cover {
                for tile in &grid.tiles {
                    let (qx, qy, qw, qh) = if tight_fit_single {
                        (0.0, 0.0, vp_w as f64, vp_h as f64)
                    } else {
                        (
                            origin_x + tile.x as f64 * sx * zoom,
                            origin_y + tile.y as f64 * sy * zoom,
                            tile.w as f64 * sx * zoom,
                            tile.h as f64 * sy * zoom,
                        )
                    };

                    // 64-bit f64 screen-viewport sub-quad clipping: eliminates oversized guard-band
                    // triangles & preserves full sub-texel precision even at 32x zoom!
                    let cl_l = qx.max(0.0);
                    let cl_t = qy.max(0.0);
                    let cl_r = (qx + qw).min(vp_w as f64);
                    let cl_b = (qy + qh).min(vp_h as f64);
                    if cl_r <= cl_l || cl_b <= cl_t {
                        continue;
                    }
                    let inv_qw = 1.0 / qw.max(1e-9);
                    let inv_qh = 1.0 / qh.max(1e-9);
                    let du = tile.u1 as f64 - tile.u0 as f64;
                    let dv = tile.v1 as f64 - tile.v0 as f64;
                    let vu0 = tile.u0 as f64 + (cl_l - qx) * inv_qw * du;
                    let vv0 = tile.v0 as f64 + (cl_t - qy) * inv_qh * dv;
                    let vu1 = tile.u0 as f64 + (cl_r - qx) * inv_qw * du;
                    let vv1 = tile.v0 as f64 + (cl_b - qy) * inv_qh * dv;

                    let (mip_level, mip_w, mip_h, eff_scale, mode) = if exact_1to1 {
                        (0.0f32, tile.tex_w as f32, tile.tex_h as f32, 1.0f32, 1.0f32)
                    } else if !grid.has_mips {
                        if draw_zoom < 0.50 {
                            (0.0f32, tile.tex_w as f32, tile.tex_h as f32, draw_zoom as f32, -1.0f32)
                        } else {
                            let md = if tile.has_alpha { 0.0f32 } else { 2.0f32 };
                            (0.0f32, tile.tex_w as f32, tile.tex_h as f32, draw_zoom as f32, md)
                        }
                    } else if draw_zoom < 0.35 {
                        (0.0f32, tile.tex_w as f32, tile.tex_h as f32, draw_zoom as f32, -1.0f32)
                    } else {
                        let mip = if draw_zoom < 0.70 {
                            ((1.0 / draw_zoom.max(1e-4)).log2() - 0.45).floor().clamp(0.0, 8.0) as u32
                        } else {
                            0u32
                        };
                        let mw = (tile.tex_w >> mip).max(1) as f32;
                        let mh = (tile.tex_h >> mip).max(1) as f32;
                        let sc = (draw_zoom * (1u32 << mip) as f64) as f32;
                        let md = if tile.has_alpha { 0.0f32 } else { 2.0f32 };
                        (mip as f32, mw, mh, sc, md)
                    };

                    let hdr_mode_w = if self.hdr_swapchain_active {
                        if grid.is_hdr {
                            -self.hdr_sdr_scale
                        } else {
                            self.hdr_sdr_scale
                        }
                    } else {
                        0.0
                    };
                    let cb_data = ViewCB {
                        viewport_size: [vp_w as f32, vp_h as f32, mip_level, hdr_mode_w],
                        quad_rect: [
                            cl_l as f32,
                            cl_t as f32,
                            (cl_r - cl_l) as f32,
                            (cl_b - cl_t) as f32,
                        ],
                        uv_rect: [vu0 as f32, vv0 as f32, vu1 as f32, vv1 as f32],
                        tex_params: [mip_w, mip_h, eff_scale, mode],
                        bg_color: bg_rgba_mode,
                        uv_clamp: [tile.u0, tile.v0, tile.u1, tile.v1],
                    };

                    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                    if self
                        .context
                        .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                        .is_ok()
                    {
                        std::ptr::copy_nonoverlapping(
                            &cb_data as *const ViewCB as *const u8,
                            mapped.pData as *mut u8,
                            size_of::<ViewCB>(),
                        );
                        self.context.Unmap(&self.cb, 0);
                    }

                    self.context.PSSetShaderResources(0, Some(&[Some(tile.srv.clone())]));
                    self.context.Draw(4, 0);
                }
            }

            // Overlay dynamically re-rasterized high-DPI vector SVG patch for razor-sharp zoom
            if zoom > 1.02 {
                if let Some(ref patch) = self.vector_patch {
                    let mut pqx = origin_x + patch.norm_rect[0] * scaled_w;
                    let mut pqy = origin_y + patch.norm_rect[1] * scaled_h;
                    let pqw = (patch.norm_rect[2] - patch.norm_rect[0]) * scaled_w;
                    let pqh = (patch.norm_rect[3] - patch.norm_rect[1]) * scaled_h;
                    let patch_scale = (zoom / patch.raster_zoom.max(1e-4)) as f32;
                    let patch_1to1 = (patch_scale - 1.0).abs() < 2e-3 && !is_zoom_animating;
                    if patch_1to1 {
                        pqx = pqx.round();
                        pqy = pqy.round();
                    }
                    let cl_l = pqx.max(0.0);
                    let cl_t = pqy.max(0.0);
                    let cl_r = (pqx + pqw).min(vp_w as f64);
                    let cl_b = (pqy + pqh).min(vp_h as f64);
                    if cl_r > cl_l && cl_b > cl_t {
                        let inv_qw = 1.0 / pqw.max(1e-9);
                        let inv_qh = 1.0 / pqh.max(1e-9);
                        let du = patch.tile.u1 as f64 - patch.tile.u0 as f64;
                        let dv = patch.tile.v1 as f64 - patch.tile.v0 as f64;
                        let vu0 = patch.tile.u0 as f64 + (cl_l - pqx) * inv_qw * du;
                        let vv0 = patch.tile.v0 as f64 + (cl_t - pqy) * inv_qh * dv;
                        let vu1 = patch.tile.u0 as f64 + (cl_r - pqx) * inv_qw * du;
                        let vv1 = patch.tile.v0 as f64 + (cl_b - pqy) * inv_qh * dv;
                        let pmode = if patch_1to1 {
                            1.0
                        } else if patch.tile.has_alpha {
                            0.0
                        } else {
                            2.0
                        };
                        let cb_data = ViewCB {
                            viewport_size: [vp_w as f32, vp_h as f32, 0.0, 0.0],
                            quad_rect: [
                                cl_l as f32,
                                cl_t as f32,
                                (cl_r - cl_l) as f32,
                                (cl_b - cl_t) as f32,
                            ],
                            uv_rect: [vu0 as f32, vv0 as f32, vu1 as f32, vv1 as f32],
                            tex_params: [
                                patch.tile.tex_w as f32,
                                patch.tile.tex_h as f32,
                                patch_scale,
                                pmode,
                            ],
                            bg_color: bg_rgba_mode,
                            uv_clamp: [patch.tile.u0, patch.tile.v0, patch.tile.u1, patch.tile.v1],
                        };
                        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                        if self
                            .context
                            .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                            .is_ok()
                        {
                            std::ptr::copy_nonoverlapping(
                                &cb_data as *const ViewCB as *const u8,
                                mapped.pData as *mut u8,
                                size_of::<ViewCB>(),
                            );
                            self.context.Unmap(&self.cb, 0);
                        }
                        self.context
                            .PSSetShaderResources(0, Some(&[Some(patch.tile.srv.clone())]));
                        self.context.Draw(4, 0);
                    }
                }
            }

            // Unbind SRV/RTV cleanly
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_d2d_overlay(
        &mut self,
        sc: &IDXGISwapChain1,
        hud: Option<&ImageHudData>,
        osd_rect: Option<[f32; 4]>,
        osc: Option<&OscViewData<'_>>,
        osc_layout: Option<&OscLayout>,
        style: &FrameStyle<'_>,
        mut prefs: Option<&mut EmbeddedPrefs>,
        mut wallpaper_crop: Option<&mut EmbeddedWallpaperCrop>,
    ) -> Result<(), String> {
        let s = osc.map(|o| o.dpi_scale.clamp(1.0, 2.5)).unwrap_or(1.0);
        let ui_theme = osc.map(|o| o.ui_theme).unwrap_or(UiTheme::LightCard);
        let is_glass = ui_theme == UiTheme::LiquidGlass;
        let has_image = self.current_grid.is_some();
        let vp_w = self.width as f32;
        let vp_h = self.height as f32;

        // Cache OscFonts per (DPI, UiLang) so zero DirectWrite CreateTextFormat calls happen per frame,
        // and hot-switching languages updates typography & fallback instantaneously!
        if osc.is_some() || hud.is_some() || style.zoom_toast.is_some() || style.status_toast.is_some() {
            let need_key = OscFonts::dpi_key_for(s);
            let need_lang = osc.map(|o| o.lang).unwrap_or(UiLang::ZhCn);
            let refresh = self
                .cached_osc_fonts
                .as_ref()
                .map(|f| f.dpi_key != need_key || f.lang != need_lang)
                .unwrap_or(true);
            if refresh {
                if let Some(ref dw) = self.dwrite_factory {
                    self.cached_osc_fonts = OscFonts::create(dw, s, need_lang);
                }
            }
        }

        if self.hdr_swapchain_active {
            let _ = self.ensure_hdr_ui_surface();
        }

        unsafe {
            // Ensure cached Direct2D target bitmap exists (reused across frames; cleared before ResizeBuffers!)
            if !self.hdr_swapchain_active && self.d2d_ctx.is_some() && self.d2d_target_bmp.is_none() {
                if let (Some(ref dc), Ok(surface)) = (&self.d2d_ctx, sc.GetBuffer::<IDXGISurface>(0)) {
                    let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                        ..Default::default()
                    };
                    if let Ok(bmp) = dc.CreateBitmapFromDxgiSurface(&surface, Some(&bmp_props)) {
                        self.d2d_target_bmp = Some(bmp);
                    }
                }
            }
            let cached_fonts = &self.cached_osc_fonts;
            let dwrite_ref = self.dwrite_factory.as_ref();
            let thumb_bitmaps_ref = &self.thumb_bitmaps;

            let mut draw_content = |rt: &ID2D1RenderTarget| {
                if let Some(ref mut wp) = wallpaper_crop {
                    if let Some(dw) = dwrite_ref {
                        wp.draw_d2d(rt, dw, style.accent_rgb, style.accent_fg_dark);
                    }
                    return;
                }
                let modal_pr = prefs.as_ref().map(|p| p.panel_rect());
                if let Some(pr) = modal_pr {
                    if has_image {
                        // Subtle dimmed backdrop scrim ONLY outside modal panel_rect within image bounds
                        let [sl, st, sr, sb] = if style.is_stage_mode {
                            osc.map(|o| {
                                [
                                    o.vis_rect[0].clamp(0.0, vp_w),
                                    o.vis_rect[1].clamp(0.0, vp_h),
                                    o.vis_rect[2].clamp(0.0, vp_w),
                                    o.vis_rect[3].clamp(0.0, vp_h),
                                ]
                            })
                            .unwrap_or([0.0, 0.0, vp_w, vp_h])
                        } else {
                            [0.0, 0.0, vp_w, vp_h]
                        };
                        if sr > sl && sb > st {
                            if let Ok(scrim) = rt.CreateSolidColorBrush(
                                &D2D1_COLOR_F { r: 0.03, g: 0.04, b: 0.07, a: 0.44 },
                                None,
                            ) {
                                let pr_l = pr.left.clamp(sl, sr);
                                let pr_t = pr.top.clamp(st, sb);
                                let pr_r = pr.right.clamp(sl, sr);
                                let pr_b = pr.bottom.clamp(st, sb);
                                let strips = [
                                    D2D_RECT_F { left: sl, top: st, right: sr, bottom: pr_t },
                                    D2D_RECT_F { left: sl, top: pr_b, right: sr, bottom: sb },
                                    D2D_RECT_F { left: sl, top: pr_t, right: pr_l, bottom: pr_b },
                                    D2D_RECT_F { left: pr_r, top: pr_t, right: sr, bottom: pr_b },
                                ];
                                for strip in &strips {
                                    if strip.right > strip.left && strip.bottom > strip.top {
                                        rt.FillRectangle(strip, &scrim);
                                    }
                                }
                            }
                        }
                        // Crisp hairline border on the rounded floating panel (zero outer drop shadow)
                        let border_col = if style.backdrop_is_light {
                            D2D1_COLOR_F { r: 0.06, g: 0.09, b: 0.16, a: 0.16 }
                        } else {
                            D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.22 }
                        };
                        if let Ok(bdr) = rt.CreateSolidColorBrush(&border_col, None) {
                            let rad = (10.0 * s).round();
                            let br = D2D_RECT_F {
                                left: pr.left + 0.5,
                                top: pr.top + 0.5,
                                right: pr.right - 0.5,
                                bottom: pr.bottom - 0.5,
                            };
                            rt.DrawRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: br, radiusX: rad, radiusY: rad },
                                &bdr,
                                1.0,
                                None,
                            );
                        }
                    }
                    if let Some(dw) = dwrite_ref {
                        if let Some(ref mut p) = prefs {
                            p.draw_d2d(
                                rt,
                                dw,
                                is_glass,
                                style.backdrop_is_light,
                                style.card_is_dark,
                                style.accent_rgb,
                                style.accent_fg_dark,
                                has_image,
                            );
                        }
                    }
                    return;
                }

                let osd_a = osc.map(|o| o.osd_anim.clamp(0.0, 1.0)).unwrap_or(1.0);
                if let (Some(hud_data), Some([ox, oy, ow, oh]), Some(ref fonts)) =
                    (hud, osd_rect, cached_fonts)
                {
                    if let (Ok(fg), Ok(muted), Ok(div), Ok(badge_bg)) = (
                        rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.97, g: 0.98, b: 1.0, a: 0.98 * osd_a }, None),
                        rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.85, g: 0.88, b: 0.92, a: 0.72 * osd_a }, None),
                        rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.14 * osd_a }, None),
                        rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.16 * osd_a }, None),
                    ) {
                        let sh_a = 0.46 * osd_a;
                        let pad_x = 14.0 * s;
                        let hdr_h = 36.0 * s;
                        let badge_w = if hud_data.format_badge.is_empty() {
                            0.0
                        } else {
                            ((hud_data.format_badge.chars().count() as f32) * 7.2 * s + 16.0 * s).clamp(42.0 * s, 82.0 * s)
                        };
                        let title_r = D2D_RECT_F {
                            left: ox + pad_x,
                            top: oy + 6.0 * s,
                            right: ox + ow - pad_x - if badge_w > 0.0 { badge_w + 8.0 * s } else { 0.0 },
                            bottom: oy + hdr_h,
                        };
                        let hdr_title = if hud_data.index_badge.is_empty() {
                            hud_data.title.clone()
                        } else {
                            format!("{}  {}", hud_data.title, hud_data.index_badge)
                        };
                        draw_glass_text(rt, &hdr_title, &fonts.ui_12_bold_left, &title_r, &fg, sh_a, s);

                        if badge_w > 0.0 {
                            let br = D2D_RECT_F {
                                left: ox + ow - pad_x - badge_w,
                                top: oy + 10.0 * s,
                                right: ox + ow - pad_x,
                                bottom: oy + hdr_h - 4.0 * s,
                            };
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: br, radiusX: 6.0 * s, radiusY: 6.0 * s },
                                &badge_bg,
                            );
                            draw_glass_text(rt, &hud_data.format_badge, &fonts.ui_11_center, &br, &fg, 0.30 * osd_a, s);
                        }

                        let div_y = oy + hdr_h + 2.0 * s;
                        rt.DrawLine(
                            D2D_POINT_2F { x: ox + pad_x, y: div_y },
                            D2D_POINT_2F { x: ox + ow - pad_x, y: div_y },
                            &div,
                            0.9,
                            None,
                        );

                        let key_w = 84.0 * s;
                        let row_h = 23.0 * s;
                        let mut ry = div_y + 7.0 * s;
                        for (k, v) in &hud_data.rows {
                            if ry + row_h > oy + oh - 4.0 * s {
                                break;
                            }
                            let kr = D2D_RECT_F {
                                left: ox + pad_x,
                                top: ry,
                                right: ox + pad_x + key_w,
                                bottom: ry + row_h,
                            };
                            let vr = D2D_RECT_F {
                                left: ox + pad_x + key_w + 4.0 * s,
                                top: ry,
                                right: ox + ow - pad_x,
                                bottom: ry + row_h,
                            };
                            draw_glass_text(rt, k, &fonts.ui_12_ellipsis, &kr, &muted, sh_a * 0.75, s);
                            draw_glass_text(rt, v, &fonts.ui_12_ellipsis, &vr, &fg, sh_a, s);
                            ry += row_h;
                        }
                    }
                }

                if let (Some(osc_data), Some(lay), Some(ref fonts)) =
                    (osc, osc_layout, cached_fonts)
                {
                    draw_osc_with_layout(rt, fonts, lay, osc_data, Some(thumb_bitmaps_ref));
                }

                // Centered Zoom Percentage / Status Feedback Toast Pill
                if let (Some((msg, alpha, is_zoom)), Some(ref fonts)) = (
                    style
                        .zoom_toast
                        .map(|(pct, a)| (format!("{pct}%"), a, true))
                        .or_else(|| style.status_toast.map(|(t, a)| (t.to_string(), a, false))),
                    cached_fonts,
                ) {
                    let a = alpha.clamp(0.0, 1.0);
                    if a > 0.02 {
                        let (cx, cy) = if let Some(o) = osc {
                            ((o.vis_rect[0] + o.vis_rect[2]) * 0.5, (o.vis_rect[1] + o.vis_rect[3]) * 0.5)
                        } else if let Some((qcx, qcy)) = style.quad_center_override {
                            (
                                (qcx as f32).clamp(60.0 * s, (vp_w - 60.0 * s).max(60.0 * s)),
                                (qcy as f32).clamp(40.0 * s, (vp_h - 40.0 * s).max(40.0 * s)),
                            )
                        } else {
                            (vp_w * 0.5, vp_h * 0.5)
                        };
                        let char_w = if is_zoom { 11.0 * s } else { 11.5 * s };
                        let pw = if is_zoom {
                            (86.0 * s).max((msg.chars().count() as f32) * char_w + 34.0 * s)
                        } else {
                            ((msg.chars().count() as f32) * char_w + 42.0 * s).clamp(140.0 * s, (vp_w - 40.0 * s).max(160.0 * s))
                        };
                        let ph = 40.0 * s;
                        let tr = D2D_RECT_F {
                            left: cx - pw * 0.5,
                            top: cy - ph * 0.5,
                            right: cx + pw * 0.5,
                            bottom: cy + ph * 0.5,
                        };
                        let rr = D2D1_ROUNDED_RECT { rect: tr, radiusX: ph * 0.5, radiusY: ph * 0.5 };
                        if let (Ok(bg), Ok(bd), Ok(fg)) = (
                            rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.07, g: 0.09, b: 0.13, a: 0.84 * a }, None),
                            rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.24 * a }, None),
                            rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.98 * a }, None),
                        ) {
                            rt.FillRoundedRectangle(&rr, &bg);
                            rt.DrawRoundedRectangle(&rr, &bd, 1.0, None);
                            let fmt = if is_zoom { &fonts.ui_16_bold_center } else { &fonts.ui_12_bold };
                            draw_glass_text(rt, &msg, fmt, &tr, &fg, 0.36 * a, s);
                        }
                    }
                }
            };

            if self.hdr_swapchain_active {
                if let (Some(ref dc), Some(ref hdr_bmp)) = (&self.d2d_ctx, &self.hdr_ui_d2d_bmp) {
                    dc.SetTarget(hdr_bmp);
                    dc.BeginDraw();
                    dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                    let rt_ref: ID2D1RenderTarget = dc.cast().unwrap();
                    draw_content(&rt_ref);
                    let _ = dc.EndDraw(None, None);
                    dc.SetTarget(None);
                }
                if let Some(ref rtv) = self.rtv {
                    self.composite_hdr_ui_overlay(rtv);
                }
                return Ok(());
            }

            if let (Some(ref dc), Some(ref bmp)) = (&self.d2d_ctx, &self.d2d_target_bmp) {
                dc.SetTarget(bmp);
                dc.BeginDraw();
                let rt_ref: ID2D1RenderTarget = dc.cast().unwrap();
                draw_content(&rt_ref);
                let _ = dc.EndDraw(None, None);
                dc.SetTarget(None);
                return Ok(());
            }

            let Some(ref d2d) = self.d2d_factory else {
                return Ok(());
            };
            let surface: IDXGISurface = sc.GetBuffer(0).map_err(|e| format!("{e}"))?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = d2d
                .CreateDxgiSurfaceRenderTarget(&surface, &props)
                .map_err(|e| format!("{e}"))?;
            rt.BeginDraw();
            draw_content(&rt);
            let _ = rt.EndDraw(None, None);
            Ok(())
        }
    }

    /// Headless GPU self-test verifying 16-bit floating-point scRGB HDR pipeline preserves uncapped >1.0 radiance!
    pub fn self_test_hdr_shader(&self) -> Result<(), String> {
        let w = 16u32;
        let h = 16u32;
        let mut hdr_px = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            hdr_px.push(f32_to_f16_bits(2.5));
            hdr_px.push(f32_to_f16_bits(0.5));
            hdr_px.push(f32_to_f16_bits(0.0));
            hdr_px.push(f32_to_f16_bits(1.0));
        }
        let tile = self.create_tile_texture_hdr16f(&hdr_px, w, h, false, false)?;
        unsafe {
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut rt_tex = None;
            self.device
                .CreateTexture2D(&rt_desc, None, Some(&mut rt_tex))
                .map_err(|e| format!("HDR self-test RT 失败: {e}"))?;
            let rt_tex = rt_tex.ok_or("HDR self-test RT 为空")?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))
                .map_err(|e| format!("HDR self-test RTV 失败: {e}"))?;
            let rtv = rtv.ok_or("HDR self-test RTV 为空")?;

            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            let cb_data = ViewCB {
                viewport_size: [w as f32, h as f32, 0.0, -2.5],
                quad_rect: [0.0, 0.0, w as f32, h as f32],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                tex_params: [w as f32, h as f32, 1.0, 2.0],
                bg_color: [0.0, 0.0, 0.0, 0.0],
                uv_clamp: [0.0, 0.0, 1.0, 1.0],
            };
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .map_err(|e| format!("HDR CB Map 失败: {e}"))?;
            std::ptr::copy_nonoverlapping(
                &cb_data as *const ViewCB as *const u8,
                mapped.pData as *mut u8,
                size_of::<ViewCB>(),
            );
            self.context.Unmap(&self.cb, 0);

            self.context.OMSetBlendState(None, None, 0xFFFF_FFFF);
            self.context.RSSetViewports(Some(&[vp]));
            self.context.OMSetRenderTargets(Some(&[Some(rtv)]), None);
            self.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            self.context.IASetInputLayout(None);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.context.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            self.context.PSSetSamplers(
                0,
                Some(&[Some(self.samp_point.clone()), Some(self.samp_linear.clone())]),
            );
            self.context.PSSetShaderResources(0, Some(&[Some(tile.srv)]));
            self.context.Draw(4, 0);
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);

            let stg_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..rt_desc
            };
            let mut stg = None;
            self.device
                .CreateTexture2D(&stg_desc, None, Some(&mut stg))
                .map_err(|e| format!("HDR staging 失败: {e}"))?;
            let stg = stg.ok_or("HDR staging 为空")?;
            self.context.CopyResource(&stg, &rt_tex);

            let mut rm = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut rm))
                .map_err(|e| format!("HDR readback 失败: {e}"))?;
            let row_ptr = (rm.pData as *const u8).add((rm.RowPitch as usize) * 8) as *const u16;
            let r_bits = *row_ptr.add(8 * 4);
            self.context.Unmap(&stg, 0);

            if r_bits <= 0x4400 {
                return Err(format!("HDR scRGB 输出被错误截断: r_f16=0x{r_bits:04X}"));
            }
        }
        Ok(())
    }

    /// Headless GPU self-test verifying Liquid Silk + Mipmap Pyramid + optical Liquid Glass HLSL execute cleanly.
    pub fn self_test_glass_shader(&mut self) -> Result<(), String> {
        let w = 128u32;
        let h = 128u32;
        self.glass
            .render_silk_into_scene(&self.device, &self.context, w, h, 1.0, 0.4, 0.0)?;

        unsafe {
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut rt_tex = None;
            self.device
                .CreateTexture2D(&rt_desc, None, Some(&mut rt_tex))
                .map_err(|e| format!("Glass self-test RT 失败: {e}"))?;
            let rt_tex = rt_tex.ok_or("Glass self-test RT 为空")?;

            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))
                .map_err(|e| format!("Glass self-test RTV 失败: {e}"))?;
            let rtv = rtv.ok_or("Glass self-test RTV 为空")?;

            self.glass.copy_scene_to(&self.context, &rt_tex);
            let quads = [
                GlassQuad::v2_clear_card(16.0, 16.0, 96.0, 96.0, 24.0, 1.0),
                GlassQuad::v2_active_lens(28.0, 48.0, 72.0, 32.0, 0.5, 0.22, 1.0),
            ];
            self.glass
                .draw_glass_quads(&self.context, &rt_tex, &rtv, w, h, 1.0, &quads);

            let stg_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..rt_desc
            };
            let mut stg_tex = None;
            self.device
                .CreateTexture2D(&stg_desc, None, Some(&mut stg_tex))
                .map_err(|e| format!("Glass staging 失败: {e}"))?;
            let stg_tex = stg_tex.ok_or("Glass staging 为空")?;
            self.context.CopyResource(&stg_tex, &rt_tex);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&stg_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Glass Map 失败: {e}"))?;
            let pitch = mapped.RowPitch as usize;
            let src_ptr = mapped.pData as *const u8;
            let center_row = std::slice::from_raw_parts(src_ptr.add(64 * pitch), (w as usize) * 4);
            let b = center_row[64 * 4];
            let g = center_row[64 * 4 + 1];
            let r = center_row[64 * 4 + 2];
            self.context.Unmap(&stg_tex, 0);

            if (r as u32 + g as u32 + b as u32) < 20 {
                return Err(format!("Glass shader 输出亮度异常: RGB=({r},{g},{b})"));
            }
            Ok(())
        }
    }

    /// Offscreen GPU 1:1 render + readback for automated bit-exact original-fidelity verification.
    pub fn render_offscreen_1to1(&mut self, frame: &DecodedFrame) -> Result<Vec<u8>, String> {
        self.upload_frame(frame, 0, false, false)?;
        let w = frame.width;
        let h = frame.height;
        unsafe {
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut rt_tex = None;
            self.device
                .CreateTexture2D(&rt_desc, None, Some(&mut rt_tex))
                .map_err(|e| format!("Offscreen RT 创建失败: {e}"))?;
            let rt_tex = rt_tex.ok_or("Offscreen RT 为空")?;

            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))
                .map_err(|e| format!("Offscreen RTV 创建失败: {e}"))?;
            let rtv = rtv.ok_or("Offscreen RTV 为空")?;

            self.render_into_rtv(&rtv, w, h, 1.0, 0.0, 0.0, [0.0, 0.0, 0.0, 0.0], None, false, false);

            let stg_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..rt_desc
            };
            let mut stg_tex = None;
            self.device
                .CreateTexture2D(&stg_desc, None, Some(&mut stg_tex))
                .map_err(|e| format!("Staging Tex 创建失败: {e}"))?;
            let stg_tex = stg_tex.ok_or("Staging Tex 为空")?;

            self.context.CopyResource(&stg_tex, &rt_tex);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&stg_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Staging Map 失败: {e}"))?;

            let mut rgba_out = vec![0u8; (w as usize) * (h as usize) * 4];
            let pitch = mapped.RowPitch as usize;
            let src_ptr = mapped.pData as *const u8;
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts(src_ptr.add(y * pitch), (w as usize) * 4);
                let dst_row = &mut rgba_out[y * (w as usize) * 4..(y + 1) * (w as usize) * 4];
                for x in 0..w as usize {
                    // BGRA -> RGBA
                    dst_row[x * 4] = row[x * 4 + 2];
                    dst_row[x * 4 + 1] = row[x * 4 + 1];
                    dst_row[x * 4 + 2] = row[x * 4];
                    dst_row[x * 4 + 3] = row[x * 4 + 3];
                }
            }
            self.context.Unmap(&stg_tex, 0);
            Ok(rgba_out)
        }
    }
}

pub(crate) fn transform_rgba(
    src: &[u8],
    w: u32,
    h: u32,
    quarters: u8,
    flip_h: bool,
    flip_v: bool,
) -> (Vec<u8>, u32, u32) {
    let (mut buf, rw, rh) = rotate_rgba(src, w, h, quarters);
    if !flip_h && !flip_v {
        return (buf, rw, rh);
    }
    let wu = rw as usize;
    let hu = rh as usize;
    let mut out = vec![0u8; wu * hu * 4];
    for y in 0..hu {
        let dy = if flip_v { hu - 1 - y } else { y };
        for x in 0..wu {
            let dx = if flip_h { wu - 1 - x } else { x };
            let si = (y * wu + x) * 4;
            let di = (dy * wu + dx) * 4;
            out[di..di + 4].copy_from_slice(&buf[si..si + 4]);
        }
    }
    buf.clear();
    (out, rw, rh)
}

fn rotate_rgba(src: &[u8], w: u32, h: u32, quarters: u8) -> (Vec<u8>, u32, u32) {
    let wu = w as usize;
    let hu = h as usize;
    match quarters {
        1 => {
            // 90 CW
            let mut out = vec![0u8; wu * hu * 4];
            for y in 0..hu {
                for x in 0..wu {
                    let dx = hu - 1 - y;
                    let dy = x;
                    let si = (y * wu + x) * 4;
                    let di = (dy * hu + dx) * 4;
                    out[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            (out, h, w)
        }
        2 => {
            // 180
            let mut out = vec![0u8; wu * hu * 4];
            for y in 0..hu {
                for x in 0..wu {
                    let dx = wu - 1 - x;
                    let dy = hu - 1 - y;
                    let si = (y * wu + x) * 4;
                    let di = (dy * wu + dx) * 4;
                    out[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            (out, w, h)
        }
        3 => {
            // 270 CW (90 CCW)
            let mut out = vec![0u8; wu * hu * 4];
            for y in 0..hu {
                for x in 0..wu {
                    let dx = y;
                    let dy = wu - 1 - x;
                    let si = (y * wu + x) * 4;
                    let di = (dy * hu + dx) * 4;
                    out[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            (out, h, w)
        }
        _ => (src.to_vec(), w, h),
    }
}
