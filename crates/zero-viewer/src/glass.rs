use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DeviceContext, ID2D1Factory1, ID2D1RenderTarget,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT,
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
    D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_FILTER_MIN_MAG_MIP_POINT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_WRITE_DISCARD,
    D3D11_RENDER_TARGET_BLEND_DESC, D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC,
    D3D11_SDK_VERSION, D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0,
    D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_UNSPECIFIED, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_DISCARD,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};

use zero_core::{
    dynamic_wallpaper_index, estimate_rgba_luminance, GlassOptics, ThemeTone, UiTheme,
    CARD_BG_PRESETS, DYNAMIC_WALLPAPERS,
};

const QUAD_VS_CSO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/quad_vs.cso"));
const AMBIENT_PS_CSO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ambient_ps.cso"));
const LIQUID_GLASS_PS_CSO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/liquid_glass_ps.cso"));
const WALLPAPER_PS_CSO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wallpaper_ps.cso"));

#[repr(C)]
#[derive(Clone, Copy)]
struct GlassCB {
    viewport_size: [f32; 4],
    quad_rect: [f32; 4],
    uv_rect: [f32; 4],
    panel_rect: [f32; 4],
    shape_params: [f32; 4],
    optical_a: [f32; 4],
    optical_b: [f32; 4],
    rim_params: [f32; 4],
    hair_params: [f32; 4],
    light_press: [f32; 4],
}

/// 1D damped spring integrator for smooth 120Hz UI motion.
#[derive(Debug, Clone, Copy)]
pub struct Spring1D {
    pub val: f32,
    pub vel: f32,
    pub target: f32,
}

impl Spring1D {
    pub fn new(v: f32) -> Self {
        Self { val: v, vel: 0.0, target: v }
    }

    pub fn snap(&mut self, v: f32) {
        self.val = v;
        self.vel = 0.0;
        self.target = v;
    }

    pub fn is_active(&self) -> bool {
        (self.target - self.val).abs() > 0.002 || self.vel.abs() > 0.012
    }

    /// Advance spring by `dt` seconds. Returns `true` if still animating.
    pub fn step(&mut self, stiffness: f32, damping: f32, dt: f32, min_v: f32, max_v: f32) -> bool {
        if !self.is_active() {
            self.val = self.target;
            self.vel = 0.0;
            return false;
        }
        let dt = dt.clamp(0.001, 0.034);
        let mut nv = self.vel + (self.target - self.val) * stiffness * dt;
        nv *= (-damping * dt).exp();
        let nval = (self.val + nv * dt).clamp(min_v, max_v);
        if (self.target - nval).abs() < 0.002 && nv.abs() < 0.012 {
            self.val = self.target;
            self.vel = 0.0;
            false
        } else {
            self.val = nval;
            self.vel = nv;
            true
        }
    }
}

/// 2-DOF tactile hover & press elastic spring.
#[derive(Debug, Clone, Copy)]
pub struct TactileSpring {
    pub hover: Spring1D,
    pub press: Spring1D,
}

impl TactileSpring {
    pub fn new() -> Self {
        Self {
            hover: Spring1D::new(0.0),
            press: Spring1D::new(0.0),
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let (hk, hd) = if self.hover.target > 0.5 { (440.0, 25.0) } else { (480.0, 30.0) };
        let (pk, pd) = if self.press.target > 0.5 { (560.0, 28.0) } else { (540.0, 31.0) };
        let h = self.hover.step(hk, hd, dt, 0.0, 1.08);
        let p = self.press.step(pk, pd, dt, 0.0, 1.06);
        h || p
    }

    pub fn is_idle_zero(&self) -> bool {
        !self.hover.is_active()
            && !self.press.is_active()
            && self.hover.val <= 0.001
            && self.press.val <= 0.001
            && self.hover.target <= 0.001
            && self.press.target <= 0.001
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum GlassShapeKind {
    Rect = 0,
    Pill = 1,
    Circle = 2,
}

/// Optical Liquid Glass element descriptor for D3D11 HLSL pass.
#[derive(Debug, Clone, Copy)]
pub struct GlassQuad {
    pub layer: u8,
    pub shape: GlassShapeKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    pub frost: f32,
    pub backdrop_blur: f32,
    pub refraction: f32,
    pub edge_reach: f32,
    pub edge_width: f32,
    pub dispersion: f32,
    pub body: f32,
    pub absorption: f32,
    pub tint: f32,
    pub tint_light: f32,
    pub rim: f32,
    pub reflection: f32,
    pub highlight: f32,
    pub echo: f32,
    pub hairline: f32,
    pub hair_width: f32,
    pub opacity: f32,
    pub shadow_alpha: f32,
    pub pressure: f32,
    pub pressure_axis_y: f32,
}

impl GlassQuad {
    /// Crystal-clear ultra-thin meniscus pill (floating top/bottom bars, welcome pills, tab track).
    pub fn v2_clear_pill(x: f32, y: f32, w: f32, h: f32, opacity: f32) -> Self {
        Self {
            layer: 0,
            shape: GlassShapeKind::Pill,
            x,
            y,
            w,
            h,
            radius: h * 0.5,
            frost: 0.0,
            backdrop_blur: 0.0,
            refraction: 62.6,
            edge_reach: 0.14,
            edge_width: 0.21,
            dispersion: 3.38,
            body: 0.72,
            absorption: 0.52,
            tint: 0.10,
            tint_light: 0.0,
            rim: 0.26,
            reflection: 0.34,
            highlight: 0.38,
            echo: 0.28,
            hairline: 0.94,
            hair_width: 0.54,
            opacity,
            shadow_alpha: 0.20,
            pressure: 0.0,
            pressure_axis_y: 0.90,
        }
    }

    /// Crystal-clear rounded-rect hero card (Blank Welcome card over dynamic wallpaper).
    /// Shares the exact same un-frosted crystal meniscus refraction & RGB prism dispersion as `v2_clear_pill`.
    pub fn v2_clear_card(x: f32, y: f32, w: f32, h: f32, radius: f32, opacity: f32) -> Self {
        Self {
            layer: 0,
            shape: GlassShapeKind::Rect,
            x,
            y,
            w,
            h,
            radius,
            frost: 0.0,
            backdrop_blur: 0.0,
            refraction: 62.6,
            edge_reach: 0.14,
            edge_width: 0.21,
            dispersion: 3.38,
            body: 0.72,
            absorption: 0.52,
            tint: 0.10,
            tint_light: 0.0,
            rim: 0.26,
            reflection: 0.34,
            highlight: 0.38,
            echo: 0.28,
            hairline: 0.94,
            hair_width: 0.54,
            opacity,
            shadow_alpha: 0.24,
            pressure: 0.0,
            pressure_axis_y: 0.90,
        }
    }

    /// Apply user-tunable optical sliders (`GlassOptics`) consistently across cards, pills, and lenses.
    /// When `frost_pct == 0`, strictly enforces `frost = 0.0` and `backdrop_blur = 0.0` for razor-sharp
    /// crystal clarity and vivid un-blurred RGB prism dispersion.
    pub fn with_user_optics(
        mut self,
        opt: GlassOptics,
        backdrop_is_light: bool,
        tint_mul: f32,
    ) -> Self {
        let r = opt.refraction_pct.min(100) as f32 / 100.0;
        let d = opt.dispersion_pct.min(100) as f32 / 100.0;
        let f = opt.frost_pct.min(100) as f32 / 100.0;
        let t = opt.tint_pct.min(100) as f32 / 100.0;

        self.refraction = r * 92.0;
        self.edge_reach = r * (0.15 + (1.0 - f) * 0.04);
        self.edge_width = 0.21;
        self.dispersion = d * 5.2;
        self.frost = if opt.frost_pct == 0 { 0.0 } else { 0.02 + f * 0.40 };
        self.backdrop_blur = if opt.frost_pct == 0 { 0.0 } else { f * 16.0 };

        let base_tint = (t * 0.85 * tint_mul).clamp(0.0, 1.25);
        if backdrop_is_light {
            self.tint_light = 1.0;
            self.tint = if opt.tint_pct == 0 { 0.0 } else { base_tint.max(0.16) };
        } else {
            self.tint_light = 0.0;
            self.tint = base_tint;
        }
        self
    }

    /// Layer-1 sliding optical Liquid Glass Lens (F5 active tab capsule & welcome hover buttons).
    /// Refracts Layer-0 glass track + silk folds underneath with real optical pressure squash!
    pub fn v2_active_lens(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        pulse: f32,
        tint: f32,
        opacity: f32,
    ) -> Self {
        let p = pulse.clamp(0.0, 1.0);
        Self {
            layer: 1,
            shape: GlassShapeKind::Pill,
            x,
            y,
            w,
            h,
            radius: h * 0.5,
            frost: (0.045 * (1.0 - p * 0.65)).max(0.015),
            backdrop_blur: 4.0 * (1.0 - p * 0.7),
            refraction: 52.0,
            edge_reach: 0.13,
            edge_width: 0.20,
            dispersion: 2.0,
            body: 0.72,
            absorption: 0.48,
            tint,
            tint_light: 0.35, // delicate bright crystal veil on active lens
            rim: 0.30,
            reflection: 0.38,
            highlight: 0.46,
            echo: 0.30,
            hairline: 0.96,
            hair_width: 0.54,
            opacity,
            shadow_alpha: 0.14,
            pressure: p * 0.78,
            pressure_axis_y: 0.90,
        }
    }

    /// Legibility-first frosted neutral V2 sheet (Right-click menu, OSD card, F6 drawer, F5 sheet).
    /// Zero blue jelly tint — pure neutral obsidian glass matching `styles.css --sheet-bg`.
    pub fn v2_frosted_sheet(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        blur_px: f32,
        tint: f32,
        shadow_alpha: f32,
    ) -> Self {
        Self {
            layer: 0,
            shape: GlassShapeKind::Rect,
            x,
            y,
            w,
            h,
            radius,
            frost: 0.34,
            backdrop_blur: blur_px,
            refraction: 38.0,
            edge_reach: 0.09,
            edge_width: 0.20,
            dispersion: 1.4,
            body: 0.78,
            absorption: 0.58,
            tint,
            tint_light: 0.0,
            rim: 0.24,
            reflection: 0.26,
            highlight: 0.30,
            echo: 0.16,
            hairline: 0.90,
            hair_width: 0.52,
            opacity: 1.0,
            shadow_alpha,
            pressure: 0.0,
            pressure_axis_y: 0.90,
        }
    }

    /// High-contrast smoky charcoal-gray frosted pill (LiquidGlass image-viewing top/bottom bars).
    /// Readable on BOTH pure `#FFFFFF` white and `#000000` black images with 18px frosted backdrop blur!
    pub fn v2_frosted_pill(x: f32, y: f32, w: f32, h: f32, dpr: f32, opacity: f32) -> Self {
        Self {
            layer: 0,
            shape: GlassShapeKind::Pill,
            x,
            y,
            w,
            h,
            radius: h * 0.5,
            frost: 0.38,
            backdrop_blur: 18.0 * dpr,
            refraction: 26.0,
            edge_reach: 0.08,
            edge_width: 0.18,
            dispersion: 0.9,
            body: 0.82,
            absorption: 0.65,
            tint: 1.18,
            tint_light: 0.0,
            rim: 0.28,
            reflection: 0.28,
            highlight: 0.30,
            echo: 0.14,
            hairline: 0.94,
            hair_width: 0.55,
            opacity,
            shadow_alpha: 0.24,
            pressure: 0.0,
            pressure_axis_y: 0.90,
        }
    }

    /// Feather-light Media Viewer frosted smoky-gray overlay (zero curved lens warp).
    pub fn tg_frosted_media_pill(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        is_pill: bool,
        dpr: f32,
        opacity: f32,
    ) -> Self {
        Self {
            layer: 0,
            shape: if is_pill { GlassShapeKind::Pill } else { GlassShapeKind::Rect },
            x,
            y,
            w,
            h,
            radius,
            frost: 0.40,
            backdrop_blur: 18.0 * dpr,
            refraction: 0.0,
            edge_reach: 0.0,
            edge_width: 0.15,
            dispersion: 0.0,
            body: 0.80,
            absorption: 0.62,
            tint: 1.20,
            tint_light: 0.0,
            rim: 0.12,
            reflection: 0.12,
            highlight: 0.12,
            echo: 0.0,
            hairline: 0.82,
            hair_width: 0.50,
            opacity,
            shadow_alpha: 0.20,
            pressure: 0.0,
            pressure_axis_y: 0.90,
        }
    }
}

struct CachedWallpaper {
    path: String,
    w: u32,
    h: u32,
    luminance: f32,
    _tex: Option<ID3D11Texture2D>,
    srv: Option<ID3D11ShaderResourceView>,
}

/// Hardware-mipmapped scene pyramid target powering `FS_GLASS_V2`'s continuous LOD sampling.
struct MipSceneTarget {
    tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
    w: u32,
    h: u32,
    max_mip: f32,
}

impl MipSceneTarget {
    fn create(device: &ID3D11Device, w: u32, h: u32) -> Result<Self, String> {
        let w = w.max(1);
        let h = h.max(1);
        let max_mip = (w.max(h) as f32).log2().floor().max(0.0);
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 0, // full hardware mipmap pyramid for FS_GLASS_V2 backdropLod
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
            };
            let mut tex = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("MipScene CreateTexture2D({w}x{h}) 失败: {e}"))?;
            let tex = tex.ok_or("MipScene texture 为空")?;

            let mut rtv = None;
            device
                .CreateRenderTargetView(&tex, None, Some(&mut rtv))
                .map_err(|e| format!("MipScene CreateRTV 失败: {e}"))?;
            let rtv = rtv.ok_or("MipScene RTV 为空")?;

            let mut srv = None;
            device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))
                .map_err(|e| format!("MipScene CreateSRV 失败: {e}"))?;
            let srv = srv.ok_or("MipScene SRV 为空")?;

            Ok(Self { tex, rtv, srv, w, h, max_mip })
        }
    }
}

/// Cache key for stationary image backdrop mip pyramid (avoids redundant 4K GenerateMips during Dock/OSC hover!).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneBackdropKey {
    pub grid_id: u64,
    pub patch_id: u64,
    pub width: u32,
    pub height: u32,
    pub zoom_bits: u64,
    pub pan_x_bits: u64,
    pub pan_y_bits: u64,
    pub qcx_bits: u64,
    pub qcy_bits: u64,
    pub has_qcenter: bool,
    pub bg_bits: [u32; 4],
    pub is_stage_mode: bool,
    pub is_zoom_animating: bool,
}

/// Reusable D3D11 + HLSL Liquid Glass optical pipeline with hardware mipmap pyramid
/// and true Layer-0 -> Layer-1 GPU refraction feedback.
pub struct GlassPipeline {
    vs: ID3D11VertexShader,
    ambient_ps: ID3D11PixelShader,
    liquid_ps: ID3D11PixelShader,
    wallpaper_ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    samp_point: ID3D11SamplerState,
    samp_linear: ID3D11SamplerState,
    blend_premul: ID3D11BlendState,
    scene: Option<MipSceneTarget>,
    cached_scene_key: Option<SceneBackdropKey>,
    wallpaper: Option<CachedWallpaper>,
}

impl GlassPipeline {
    pub fn new(device: &ID3D11Device) -> Result<Self, String> {
        unsafe {
            let mut vs = None;
            device
                .CreateVertexShader(QUAD_VS_CSO, None, Some(&mut vs))
                .map_err(|e| format!("Glass CreateVS 失败: {e}"))?;
            let vs = vs.ok_or("Glass VS 为空")?;

            let mut ambient_ps = None;
            device
                .CreatePixelShader(AMBIENT_PS_CSO, None, Some(&mut ambient_ps))
                .map_err(|e| format!("Glass CreatePS(ambient) 失败: {e}"))?;
            let ambient_ps = ambient_ps.ok_or("Ambient PS 为空")?;

            let mut liquid_ps = None;
            device
                .CreatePixelShader(LIQUID_GLASS_PS_CSO, None, Some(&mut liquid_ps))
                .map_err(|e| format!("Glass CreatePS(liquid) 失败: {e}"))?;
            let liquid_ps = liquid_ps.ok_or("Liquid PS 为空")?;

            let mut wallpaper_ps = None;
            device
                .CreatePixelShader(WALLPAPER_PS_CSO, None, Some(&mut wallpaper_ps))
                .map_err(|e| format!("Glass CreatePS(wallpaper) 失败: {e}"))?;
            let wallpaper_ps = wallpaper_ps.ok_or("Wallpaper PS 为空")?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<GlassCB>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cb = None;
            device
                .CreateBuffer(&cb_desc, None, Some(&mut cb))
                .map_err(|e| format!("Glass CreateBuffer 失败: {e}"))?;
            let cb = cb.ok_or("Glass CB 为空")?;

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
                .map_err(|e| format!("Glass PointSampler 失败: {e}"))?;
            let samp_point = samp_point.ok_or("Glass PointSampler 为空")?;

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
                .map_err(|e| format!("Glass LinearSampler 失败: {e}"))?;
            let samp_linear = samp_linear.ok_or("Glass LinearSampler 为空")?;

            // Premultiplied alpha blending matching FS_GLASS_V2 output
            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend_premul = None;
            device
                .CreateBlendState(&blend_desc, Some(&mut blend_premul))
                .map_err(|e| format!("Glass BlendState 失败: {e}"))?;
            let blend_premul = blend_premul.ok_or("Glass BlendState 为空")?;

            Ok(Self {
                vs,
                ambient_ps,
                liquid_ps,
                wallpaper_ps,
                cb,
                samp_point,
                samp_linear,
                blend_premul,
                scene: None,
                cached_scene_key: None,
                wallpaper: None,
            })
        }
    }

    pub fn ensure_targets(&mut self, device: &ID3D11Device, w: u32, h: u32) -> Result<(), String> {
        let w = w.max(1);
        let h = h.max(1);
        if self.scene.as_ref().map(|t| (t.w, t.h)) != Some((w, h)) {
            self.scene = Some(MipSceneTarget::create(device, w, h)?);
            self.cached_scene_key = None;
        }
        Ok(())
    }

    pub fn cached_scene_key(&self) -> Option<SceneBackdropKey> {
        self.cached_scene_key
    }

    pub fn set_cached_scene_key(&mut self, key: Option<SceneBackdropKey>) {
        self.cached_scene_key = key;
    }

    /// Release stale mipmap scene target whenever window dimensions change so shrunk windows free VRAM immediately.
    pub fn drop_targets_if_resized(&mut self, w: u32, h: u32) {
        if let Some(ref sc) = self.scene {
            if sc.w != w.max(1) || sc.h != h.max(1) {
                self.scene = None;
                self.cached_scene_key = None;
            }
        }
    }

    pub fn ensure_wallpaper_loaded(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        path: &str,
    ) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            self.wallpaper = None;
            return;
        }
        self.ensure_wallpaper_cached(device, ctx, trimmed);
    }

    fn ensure_wallpaper_cached(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        path: &str,
    ) {
        if self.wallpaper.as_ref().map(|w| w.path.as_str()) == Some(path) {
            return;
        }
        // Zero-lock decode: opens with FILE_SHARE_READ|WRITE|DELETE and closes file handle immediately!
        let loaded = zero_core::decode_file_unlocked(Path::new(path)).ok().and_then(|img| {
            let f = img.frames.into_iter().next()?;
            let w = f.width.max(1);
            let h = f.height.max(1);
            let lum = estimate_rgba_luminance(&f.rgba, w, h);
            unsafe {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 0,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                };
                let mut tex = None;
                device.CreateTexture2D(&desc, None, Some(&mut tex)).ok()?;
                let tex = tex?;
                ctx.UpdateSubresource(&tex, 0, None, f.rgba.as_ptr() as *const c_void, w * 4, 0);
                let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_SRV {
                            MostDetailedMip: 0,
                            MipLevels: u32::MAX,
                        },
                    },
                };
                let mut srv = None;
                device.CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv)).ok()?;
                let srv = srv?;
                ctx.GenerateMips(&srv);
                Some((w, h, lum, tex, srv))
            }
        });
        self.wallpaper = Some(match loaded {
            Some((w, h, lum, tex, srv)) => CachedWallpaper {
                path: path.to_string(),
                w,
                h,
                luminance: lum,
                _tex: Some(tex),
                srv: Some(srv),
            },
            None => CachedWallpaper {
                path: path.to_string(),
                w: 1,
                h: 1,
                luminance: 0.5,
                _tex: None,
                srv: None,
            },
        });
    }

    /// Resolve adaptive `(backdrop_is_light, card_is_dark)` polarity from custom wallpaper luminance or preset metadata + `ThemeTone`.
    pub fn resolve_theme_polarity(
        &self,
        ui_theme: UiTheme,
        tone: ThemeTone,
        wallpaper_path: &str,
        dyn_wallpaper_id: &str,
        card_bg_preset: u8,
    ) -> (bool, bool) {
        let trimmed = wallpaper_path.trim();
        let (raw_light, raw_dark) = if !trimmed.is_empty() {
            if let Some(wp) = self.wallpaper.as_ref().filter(|w| w.path == trimmed && w.srv.is_some()) {
                (wp.luminance >= 0.58, wp.luminance < 0.36)
            } else if ui_theme == UiTheme::LiquidGlass {
                let idx = dynamic_wallpaper_index(dyn_wallpaper_id);
                let l = DYNAMIC_WALLPAPERS[idx].2;
                (l, !l)
            } else {
                let idx = (card_bg_preset as usize).min(CARD_BG_PRESETS.len() - 1);
                let l = CARD_BG_PRESETS[idx].2;
                (l, !l)
            }
        } else if ui_theme == UiTheme::LiquidGlass {
            let idx = dynamic_wallpaper_index(dyn_wallpaper_id);
            let l = DYNAMIC_WALLPAPERS[idx].2;
            (l, !l)
        } else {
            let idx = (card_bg_preset as usize).min(CARD_BG_PRESETS.len() - 1);
            let l = CARD_BG_PRESETS[idx].2;
            // Pastel Dawn (preset 0) is medium brightness (~0.68) where crisp white outer text with subtle shadow looks airy,
            // while ultra-light Glacier/WarmSand/Mint/Twilight (presets 1..4) use dark slate outer ink for crisp contrast.
            let outer_light = matches!(idx, 1 | 2 | 3 | 4);
            (outer_light, !l)
        };

        let backdrop_is_light = match ui_theme {
            UiTheme::LiquidGlass => match tone {
                ThemeTone::Auto => raw_light,
                ThemeTone::Light => true,
                ThemeTone::Dark => false,
            },
            UiTheme::LightCard => match tone {
                ThemeTone::Auto => raw_light,
                ThemeTone::Light => raw_light,
                ThemeTone::Dark => raw_light, // Outer text always remains legible against the real wallpaper behind it!
            },
        };
        let card_is_dark = match tone {
            ThemeTone::Auto => raw_dark,
            ThemeTone::Light => false,
            ThemeTone::Dark => true,
        };
        (backdrop_is_light, card_is_dark)
    }

    /// Render custom `object-fit: cover` wallpaper if `wallpaper_path` is valid, or fallback to built-in studio card background (`100..=105`).
    #[allow(clippy::too_many_arguments)]
    pub fn render_tg_wallpaper(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        dpr: f32,
        wallpaper_path: &str,
        card_bg_preset: u8,
    ) {
        self.render_tg_wallpaper_in_rect(
            device,
            ctx,
            rtv,
            vp_w,
            vp_h,
            dpr,
            wallpaper_path,
            card_bg_preset,
            None,
            0.0,
        );
    }

    /// Render `LightCard` theme backdrop either across the full viewport (`target_rect = None`)
    /// or inside a rounded floating panel (`target_rect = Some([x, y, w, h])`, `corner_radius > 0`).
    #[allow(clippy::too_many_arguments)]
    pub fn render_tg_wallpaper_in_rect(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        dpr: f32,
        wallpaper_path: &str,
        card_bg_preset: u8,
        target_rect: Option<[f32; 4]>,
        corner_radius: f32,
    ) {
        let fallback_mode = 100.0 + (card_bg_preset.min(5) as f32);
        let trimmed = wallpaper_path.trim();
        if trimmed.is_empty() {
            self.wallpaper = None;
            self.render_silk_in_rect(
                ctx,
                rtv,
                vp_w,
                vp_h,
                dpr,
                0.0,
                fallback_mode,
                target_rect,
                target_rect,
                corner_radius,
            );
            return;
        }
        self.ensure_wallpaper_cached(device, ctx, trimmed);
        let Some(wp) = self.wallpaper.as_ref() else {
            self.render_silk_in_rect(
                ctx,
                rtv,
                vp_w,
                vp_h,
                dpr,
                0.0,
                fallback_mode,
                target_rect,
                target_rect,
                corner_radius,
            );
            return;
        };
        let Some(ref srv) = wp.srv else {
            self.render_silk_in_rect(
                ctx,
                rtv,
                vp_w,
                vp_h,
                dpr,
                0.0,
                fallback_mode,
                target_rect,
                target_rect,
                corner_radius,
            );
            return;
        };
        self.blit_cover_srv_in_rect(
            ctx,
            rtv,
            vp_w,
            vp_h,
            wp.w,
            wp.h,
            srv,
            target_rect,
            target_rect,
            corner_radius,
        );
    }

    /// Render Liquid Glass backdrop: custom `object-fit: cover` image wallpaper if set, otherwise one of the 16 dynamic shaders (`0..=15`).
    #[allow(clippy::too_many_arguments)]
    pub fn render_glass_backdrop(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        dpr: f32,
        time_sec: f32,
        dyn_wallpaper_id: &str,
        wallpaper_path: &str,
    ) {
        self.render_glass_backdrop_in_rect(
            device,
            ctx,
            rtv,
            vp_w,
            vp_h,
            dpr,
            time_sec,
            dyn_wallpaper_id,
            wallpaper_path,
            None,
            None,
            0.0,
        );
    }

    /// Render `LiquidGlass` dynamic/custom wallpaper inside `quad_rect` with coordinate frame `panel_rect`
    /// and optional anti-aliased `corner_radius` clipping (premultiplied blend over existing backbuffer).
    #[allow(clippy::too_many_arguments)]
    pub fn render_glass_backdrop_in_rect(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        dpr: f32,
        time_sec: f32,
        dyn_wallpaper_id: &str,
        wallpaper_path: &str,
        quad_rect: Option<[f32; 4]>,
        panel_rect: Option<[f32; 4]>,
        corner_radius: f32,
    ) {
        let trimmed = wallpaper_path.trim();
        if !trimmed.is_empty() {
            self.ensure_wallpaper_cached(device, ctx, trimmed);
            if let Some(wp) = self.wallpaper.as_ref() {
                if let Some(ref srv) = wp.srv {
                    self.blit_cover_srv_in_rect(
                        ctx,
                        rtv,
                        vp_w,
                        vp_h,
                        wp.w,
                        wp.h,
                        srv,
                        quad_rect,
                        panel_rect,
                        corner_radius,
                    );
                    return;
                }
            }
        }
        let mode_id = dynamic_wallpaper_index(dyn_wallpaper_id) as f32;
        self.render_silk_in_rect(
            ctx,
            rtv,
            vp_w,
            vp_h,
            dpr,
            time_sec,
            mode_id,
            quad_rect,
            panel_rect,
            corner_radius,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_cover_srv_in_rect(
        &self,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        tw_u: u32,
        th_u: u32,
        srv: &ID3D11ShaderResourceView,
        quad_rect: Option<[f32; 4]>,
        panel_rect: Option<[f32; 4]>,
        corner_radius: f32,
    ) {
        let vw = vp_w.max(1) as f32;
        let vh = vp_h.max(1) as f32;
        let [px, py, pw, ph] = panel_rect.unwrap_or([0.0, 0.0, vw, vh]);
        let [qx, qy, qw, qh] = quad_rect.unwrap_or([px, py, pw, ph]);
        let tw = tw_u.max(1) as f32;
        let th = th_u.max(1) as f32;
        // Strict `object-fit: cover` framed to the panel rect (or full viewport): zero letterboxing or whitespace!
        let scale = (pw.max(1.0) / tw).max(ph.max(1.0) / th);
        let vis_w = (pw.max(1.0) / scale).min(tw);
        let vis_h = (ph.max(1.0) / scale).min(th);
        let u0_p = ((tw - vis_w) * 0.5) / tw;
        let v0_p = ((th - vis_h) * 0.5) / th;
        let du_dx = (vis_w / tw) / pw.max(1.0);
        let dv_dy = (vis_h / th) / ph.max(1.0);
        let u0 = u0_p + (qx - px) * du_dx;
        let v0 = v0_p + (qy - py) * dv_dy;
        let u1 = u0 + qw * du_dx;
        let v1 = v0 + qh * dv_dy;

        let cb_data = GlassCB {
            viewport_size: [vw, vh, 0.0, 0.0],
            quad_rect: [qx, qy, qw, qh],
            uv_rect: [u0, v0, u1, v1],
            panel_rect: if panel_rect.is_some() { [px, py, pw, ph] } else { [0.0; 4] },
            shape_params: [1.0, corner_radius.max(0.0), 0.0, 0.0],
            optical_a: [0.0; 4],
            optical_b: [0.0; 4],
            rim_params: [0.0; 4],
            hair_params: [0.0; 4],
            light_press: [0.0; 4],
        };
        self.write_cb(ctx, &cb_data);
        unsafe {
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: vw,
                Height: vh,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            if corner_radius > 0.5 {
                ctx.OMSetBlendState(&self.blend_premul, None, 0xFFFF_FFFF);
            } else {
                ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
            }
            ctx.RSSetViewports(Some(&[vp]));
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.wallpaper_ps, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetSamplers(
                0,
                Some(&[Some(self.samp_point.clone()), Some(self.samp_linear.clone())]),
            );
            ctx.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            ctx.Draw(4, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
            ctx.OMSetRenderTargets(None, None);
        }
    }

    pub fn scene_rtv(&self) -> Option<&ID3D11RenderTargetView> {
        self.scene.as_ref().map(|t| &t.rtv)
    }

    /// Copy mip 0 of `self.scene` onto a single-mip target texture (such as swapchain backbuffer).
    pub fn copy_scene_to(&self, ctx: &ID3D11DeviceContext, dst_tex: &ID3D11Texture2D) {
        if let Some(ref sc) = self.scene {
            unsafe {
                ctx.CopySubresourceRegion(dst_tex, 0, 0, 0, 0, &sc.tex, 0, None);
            }
        }
    }

    /// Rebuild hardware mipmap pyramid on `self.scene` (must be called after writing mip 0).
    pub fn generate_mips(&self, ctx: &ID3D11DeviceContext) {
        if let Some(ref sc) = self.scene {
            unsafe {
                ctx.OMSetRenderTargets(None, None);
                ctx.GenerateMips(&sc.srv);
            }
        }
    }

    pub fn upload_scene_bgra(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        w: u32,
        h: u32,
        bgra: &[u8],
    ) -> Result<(), String> {
        self.ensure_targets(device, w, h)?;
        if bgra.len() < (w as usize) * (h as usize) * 4 {
            return Err("BGRA 缓冲尺寸不足".into());
        }
        if let Some(ref sc) = self.scene {
            unsafe {
                ctx.OMSetRenderTargets(None, None);
                ctx.UpdateSubresource(
                    &sc.tex,
                    0,
                    None,
                    bgra.as_ptr() as *const c_void,
                    w * 4,
                    0,
                );
                ctx.GenerateMips(&sc.srv);
            }
        }
        Ok(())
    }

    fn write_cb(&self, ctx: &ID3D11DeviceContext, data: &GlassCB) {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if ctx
                .Map(&self.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
                .is_ok()
            {
                std::ptr::copy_nonoverlapping(
                    data as *const GlassCB as *const u8,
                    mapped.pData as *mut u8,
                    size_of::<GlassCB>(),
                );
                ctx.Unmap(&self.cb, 0);
            }
        }
    }

    /// Render procedural dynamic wallpaper backdrop into `self.scene` and generate mips.
    #[allow(clippy::too_many_arguments)]
    pub fn render_silk_into_scene(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        w: u32,
        h: u32,
        dpr: f32,
        time_sec: f32,
        style_mode: f32,
    ) -> Result<(), String> {
        self.ensure_targets(device, w, h)?;
        self.cached_scene_key = None;
        let Some(rtv) = self.scene.as_ref().map(|t| t.rtv.clone()) else {
            return Ok(());
        };
        self.render_silk(ctx, &rtv, w, h, dpr, time_sec, style_mode);
        self.generate_mips(ctx);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_silk(
        &self,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        w: u32,
        h: u32,
        dpr: f32,
        time_sec: f32,
        style_mode: f32,
    ) {
        self.render_silk_in_rect(ctx, rtv, w, h, dpr, time_sec, style_mode, None, None, 0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_silk_in_rect(
        &self,
        ctx: &ID3D11DeviceContext,
        rtv: &ID3D11RenderTargetView,
        w: u32,
        h: u32,
        dpr: f32,
        time_sec: f32,
        style_mode: f32,
        quad_rect: Option<[f32; 4]>,
        panel_rect: Option<[f32; 4]>,
        corner_radius: f32,
    ) {
        let wf = w.max(1) as f32;
        let hf = h.max(1) as f32;
        let [px, py, pw, ph] = panel_rect.unwrap_or([0.0, 0.0, wf, hf]);
        let [qx, qy, qw, qh] = quad_rect.unwrap_or([px, py, pw, ph]);
        let cb_data = GlassCB {
            viewport_size: [wf, hf, time_sec, style_mode],
            quad_rect: [qx, qy, qw, qh],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            panel_rect: if panel_rect.is_some() { [px, py, pw, ph] } else { [0.0; 4] },
            shape_params: [dpr.max(1.0), corner_radius.max(0.0), 0.0, 0.0],
            optical_a: [0.0; 4],
            optical_b: [0.0; 4],
            rim_params: [0.0; 4],
            hair_params: [0.0; 4],
            light_press: [0.0; 4],
        };
        self.write_cb(ctx, &cb_data);
        unsafe {
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: wf,
                Height: hf,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            ctx.PSSetShaderResources(0, Some(&[None]));
            if corner_radius > 0.5 {
                ctx.OMSetBlendState(&self.blend_premul, None, 0xFFFF_FFFF);
            } else {
                ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
            }
            ctx.RSSetViewports(Some(&[vp]));
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ambient_ps, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.Draw(4, 0);
            ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
            ctx.OMSetRenderTargets(None, None);
        }
    }

    fn draw_layer_slice(
        &self,
        ctx: &ID3D11DeviceContext,
        target_rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        dpr: f32,
        quads: &[GlassQuad],
        layer_filter: u8,
    ) {
        let Some(ref sc) = self.scene else {
            return;
        };
        let wf = vp_w.max(1) as f32;
        let hf = vp_h.max(1) as f32;
        let vp = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: wf,
            Height: hf,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        // 136-degree top-left optical light direction matching DEFAULT_MATERIAL_V2.lightAngle = 136
        let light_x = -0.7193f32;
        let light_y = -0.6947f32;

        unsafe {
            ctx.RSSetViewports(Some(&[vp]));
            ctx.OMSetRenderTargets(Some(&[Some(target_rtv.clone())]), None);
            ctx.OMSetBlendState(&self.blend_premul, None, 0xFFFF_FFFF);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.liquid_ps, None);
            ctx.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetSamplers(
                0,
                Some(&[Some(self.samp_point.clone()), Some(self.samp_linear.clone())]),
            );
            ctx.PSSetShaderResources(0, Some(&[Some(sc.srv.clone())]));

            for q in quads {
                if q.layer != layer_filter || q.w < 2.0 || q.h < 2.0 || q.opacity <= 0.002 {
                    continue;
                }
                let pad = if q.shadow_alpha > 0.005 { 26.0 * dpr } else { 3.0 * dpr };
                let qx = (q.x - pad).max(0.0);
                let qy = (q.y - pad).max(0.0);
                let qr = (q.x + q.w + pad).min(wf);
                let qb = (q.y + q.h + pad + 6.0 * dpr).min(hf);
                if qr <= qx || qb <= qy {
                    continue;
                }

                let cx = q.x + q.w * 0.5;
                let cy = q.y + q.h * 0.5;
                let cb_data = GlassCB {
                    viewport_size: [wf, hf, sc.max_mip, dpr],
                    quad_rect: [qx, qy, qr - qx, qb - qy],
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                    panel_rect: [cx, cy, q.w * 0.5, q.h * 0.5],
                    shape_params: [q.radius, q.shape as u32 as f32, q.frost, q.backdrop_blur],
                    optical_a: [q.refraction, q.edge_reach, q.edge_width, q.dispersion],
                    optical_b: [q.body, q.absorption, q.tint, q.tint_light],
                    rim_params: [q.rim, q.reflection, q.highlight, q.echo],
                    hair_params: [q.hairline, q.hair_width, q.opacity, q.shadow_alpha],
                    light_press: [light_x, light_y, q.pressure, q.pressure_axis_y],
                };
                self.write_cb(ctx, &cb_data);
                ctx.Draw(4, 0);
            }

            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetBlendState(None, None, 0xFFFF_FFFF);
            ctx.OMSetRenderTargets(None, None);
        }
    }

    /// Draw Layer-0 and optional Layer-1 optical Liquid Glass elements with true GPU backdrop feedback:
    /// Layer-1 capsules (e.g. sliding active tab lens, raised pills) refract Layer-0 glass underneath!
    pub fn draw_glass_quads(
        &mut self,
        ctx: &ID3D11DeviceContext,
        target_tex: &ID3D11Texture2D,
        target_rtv: &ID3D11RenderTargetView,
        vp_w: u32,
        vp_h: u32,
        dpr: f32,
        quads: &[GlassQuad],
    ) {
        if quads.is_empty() {
            return;
        }
        let has_l0 = quads.iter().any(|q| q.layer == 0);
        let has_l1 = quads.iter().any(|q| q.layer >= 1);

        if has_l0 {
            self.draw_layer_slice(ctx, target_rtv, vp_w, vp_h, dpr, quads, 0);
        }
        if has_l1 {
            if has_l0 {
                // Feed Layer-0 composite back into scene mip pyramid so Layer-1 refracts Layer-0!
                // Invalidate cached backdrop key since mip 0 of `self.scene` is overwritten with Layer-0 glass.
                self.cached_scene_key = None;
                if let Some(ref sc) = self.scene {
                    unsafe {
                        ctx.OMSetRenderTargets(None, None);
                        ctx.PSSetShaderResources(0, Some(&[None]));
                        ctx.CopySubresourceRegion(&sc.tex, 0, 0, 0, 0, target_tex, 0, None);
                        ctx.GenerateMips(&sc.srv);
                    }
                }
            }
            self.draw_layer_slice(ctx, target_rtv, vp_w, vp_h, dpr, quads, 1);
        }
    }
}

/// Fast (<1 ms) top-down BGRA desktop screen capture for real underlying refraction behind popup menus.
pub fn capture_screen_bgra(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let hdc_screen = GetDC(HWND::default());
        if hdc_screen.is_invalid() {
            return None;
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_invalid() {
            let _ = ReleaseDC(HWND::default(), hdc_screen);
            return None;
        }
        let hbmp = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbmp.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(HWND::default(), hdc_screen);
            return None;
        }

        let old = SelectObject(hdc_mem, hbmp);
        let blt_ok = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, x, y, SRCCOPY).is_ok();

        let mut out = if blt_ok {
            let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let lines = GetDIBits(
                hdc_mem,
                hbmp,
                0,
                h as u32,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if lines > 0 {
                for px in buf.chunks_exact_mut(4) {
                    px[3] = 255;
                }
                Some(buf)
            } else {
                None
            }
        } else {
            None
        };

        let _ = SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(HWND::default(), hdc_screen);

        if let Some(ref buf) = out {
            let any_lit = buf.iter().step_by(4).take(128).any(|&b| b > 0)
                || buf.iter().skip(1).step_by(4).take(128).any(|&g| g > 0);
            if !any_lit {
                out = None;
            }
        }
        out
    }
}

/// Crisp glass text helper matching `styles.css --text-shadow`.
pub unsafe fn draw_glass_text(
    rt: &ID2D1RenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: &D2D_RECT_F,
    fg: &ID2D1Brush,
    shadow_alpha: f32,
    dpi_scale: f32,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if shadow_alpha > 0.01 {
        if let Ok(sh_br) = rt.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: shadow_alpha.clamp(0.0, 0.72),
            },
            None,
        ) {
            let sr = D2D_RECT_F {
                left: rect.left,
                top: rect.top + (1.0 * dpi_scale).max(1.0),
                right: rect.right,
                bottom: rect.bottom + (1.0 * dpi_scale).max(1.0),
            };
            rt.DrawText(&wide, fmt, &sr, &sh_br, D2D1_DRAW_TEXT_OPTIONS_CLIP, Default::default());
        }
    }
    rt.DrawText(&wide, fmt, rect, fg, D2D1_DRAW_TEXT_OPTIONS_CLIP, Default::default());
}

/// Self-contained D3D11 + Optical Liquid Glass + Direct2D rendering surface for standalone windows
/// (Right-click cascading menus and the F5 Preferences / Liquid Glass Tabs window).
pub struct StandaloneGlassSurface {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    pub glass: GlassPipeline,
    pub d2d: ID2D1Factory1,
    d2d_ctx: Option<ID2D1DeviceContext>,
    pub dwrite: IDWriteFactory,
    pub width: u32,
    pub height: u32,
    // Keep pristine base scene separate so multi-layer feedback on each frame starts from clean backdrop
    base_backdrop: Option<ID3D11Texture2D>,
    backdrop_ready: bool,
    scene_mips_dirty: bool,
}

impl StandaloneGlassSurface {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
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
            .map_err(|e| format!("Standalone D3D11CreateDevice 失败: {e}"))?;
            let device = device.ok_or("Standalone D3D11 Device 为空")?;
            let context = context.ok_or("Standalone D3D11 Context 为空")?;

            let dxgi_device: IDXGIDevice = device.cast().map_err(|e| format!("{e}"))?;
            let adapter = dxgi_device.GetAdapter().map_err(|e| format!("{e}"))?;
            let factory: IDXGIFactory2 = adapter.GetParent().map_err(|e| format!("{e}"))?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
            };
            let swap_chain = match factory.CreateSwapChainForHwnd(&device, hwnd, &desc, None, None) {
                Ok(sc) => sc,
                Err(_) => {
                    let mut legacy = desc;
                    legacy.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
                    legacy.AlphaMode = DXGI_ALPHA_MODE_UNSPECIFIED;
                    factory
                        .CreateSwapChainForHwnd(&device, hwnd, &legacy, None, None)
                        .map_err(|e| format!("Standalone SwapChain 失败: {e}"))?
                }
            };

            let glass = GlassPipeline::new(&device)?;
            let d2d: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("Standalone D2D 失败: {e}"))?;
            let d2d_ctx = d2d
                .CreateDevice(&dxgi_device)
                .ok()
                .and_then(|dev| dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok());
            if let Some(ref dc) = d2d_ctx {
                dc.SetDpi(96.0, 96.0);
            }
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("Standalone DWrite 失败: {e}"))?;

            let mut s = Self {
                device,
                context,
                swap_chain,
                rtv: None,
                glass,
                d2d,
                d2d_ctx,
                dwrite,
                width: w,
                height: h,
                base_backdrop: None,
                backdrop_ready: false,
                scene_mips_dirty: false,
            };
            s.rebuild_rtv()?;
            Ok(s)
        }
    }

    fn rebuild_rtv(&mut self) -> Result<(), String> {
        unsafe {
            self.rtv = None;
            let bb: ID3D11Texture2D = self
                .swap_chain
                .GetBuffer(0)
                .map_err(|e| format!("Standalone GetBuffer 失败: {e}"))?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&bb, None, Some(&mut rtv))
                .map_err(|e| format!("Standalone CreateRTV 失败: {e}"))?;
            self.rtv = rtv;
            Ok(())
        }
    }

    fn ensure_base_backdrop(&mut self) -> Result<(), String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: self.width.max(1),
            Height: self.height.max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: 0,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        unsafe {
            let mut tex = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("BaseBackdrop CreateTexture2D 失败: {e}"))?;
            self.base_backdrop = tex;
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height {
            return Ok(());
        }
        unsafe {
            self.context.OMSetRenderTargets(None, None);
            self.rtv = None;
            self.swap_chain
                .ResizeBuffers(2, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))
                .map_err(|e| format!("Standalone ResizeBuffers 失败: {e}"))?;
            self.width = w;
            self.height = h;
            self.base_backdrop = None;
            self.backdrop_ready = false;
            self.scene_mips_dirty = false;
            self.rebuild_rtv()?;
        }
        Ok(())
    }

    /// Upload captured screen pixels behind a popup menu as the clean base backdrop.
    pub fn set_captured_backdrop(&mut self, bgra: &[u8]) {
        if self
            .glass
            .upload_scene_bgra(&self.device, &self.context, self.width, self.height, bgra)
            .is_ok()
        {
            if self.ensure_base_backdrop().is_ok() {
                if let Some(ref base) = self.base_backdrop {
                    self.glass.copy_scene_to(&self.context, base);
                }
            }
            self.backdrop_ready = true;
            self.scene_mips_dirty = false;
        }
    }

    /// Render procedural dynamic wallpaper as the clean base backdrop.
    pub fn render_silk_backdrop(&mut self, time_sec: f32, style_mode: f32) {
        if self
            .glass
            .render_silk_into_scene(
                &self.device,
                &self.context,
                self.width,
                self.height,
                1.0,
                time_sec,
                style_mode,
            )
            .is_ok()
        {
            if self.ensure_base_backdrop().is_ok() {
                if let Some(ref base) = self.base_backdrop {
                    self.glass.copy_scene_to(&self.context, base);
                }
            }
            self.backdrop_ready = true;
            self.scene_mips_dirty = false;
        }
    }

    /// Render LightCard full-bleed `object-fit: cover` wallpaper (or studio default) as base backdrop.
    #[allow(dead_code)]
    pub fn render_tg_backdrop(&mut self, wallpaper_path: &str, card_bg_preset: u8) {
        if self.glass.ensure_targets(&self.device, self.width, self.height).is_ok() {
            if let Some(rtv) = self.glass.scene_rtv().cloned() {
                self.glass.render_tg_wallpaper(
                    &self.device,
                    &self.context,
                    &rtv,
                    self.width,
                    self.height,
                    1.0,
                    wallpaper_path,
                    card_bg_preset,
                );
                self.glass.generate_mips(&self.context);
                if self.ensure_base_backdrop().is_ok() {
                    if let Some(ref base) = self.base_backdrop {
                        self.glass.copy_scene_to(&self.context, base);
                    }
                }
                self.backdrop_ready = true;
                self.scene_mips_dirty = false;
            }
        }
    }

    /// Render a complete frame with optional Layer-0 -> Layer-1 GPU glass feedback + crisp D2D overlay.
    #[allow(dead_code)]
    pub fn render_frame<F>(
        &mut self,
        dpr: f32,
        flat_clear_rgba: Option<[f32; 4]>,
        glass_quads: &[GlassQuad],
        draw_d2d: F,
    ) where
        F: FnOnce(&ID2D1RenderTarget),
    {
        self.render_frame_vsync(dpr, flat_clear_rgba, glass_quads, 0, draw_d2d);
    }

    /// VSync-paced variant (`sync_interval = 1` locks smoothly to 60/120/144/165Hz monitor VBlank).
    pub fn render_frame_vsync<F>(
        &mut self,
        dpr: f32,
        flat_clear_rgba: Option<[f32; 4]>,
        glass_quads: &[GlassQuad],
        sync_interval: u32,
        draw_d2d: F,
    ) where
        F: FnOnce(&ID2D1RenderTarget),
    {
        if flat_clear_rgba.is_none() && !self.backdrop_ready {
            self.render_silk_backdrop(0.0, 1.0);
        }
        let Some(ref rtv) = self.rtv else {
            return;
        };
        unsafe {
            if let Some(clear) = flat_clear_rgba {
                self.context.ClearRenderTargetView(rtv, &clear);
            } else if let Ok(bb) = self.swap_chain.GetBuffer::<ID3D11Texture2D>(0) {
                // Restore clean base backdrop into backbuffer; only rebuild scene mips if a previous Layer-1
                // feedback pass actually overwrote mip 0 of `sc.tex` (saves per-frame GenerateMips on popup menus!).
                if let (Some(ref base), Some(ref sc)) = (&self.base_backdrop, &self.glass.scene) {
                    self.context
                        .CopySubresourceRegion(&bb, 0, 0, 0, 0, base, 0, None);
                    if !glass_quads.is_empty() && self.scene_mips_dirty {
                        self.context
                            .CopySubresourceRegion(&sc.tex, 0, 0, 0, 0, base, 0, None);
                        self.context.GenerateMips(&sc.srv);
                        self.scene_mips_dirty = false;
                    }
                } else {
                    self.glass.copy_scene_to(&self.context, &bb);
                }
                if !glass_quads.is_empty() {
                    let has_l0 = glass_quads.iter().any(|q| q.layer == 0);
                    let has_l1 = glass_quads.iter().any(|q| q.layer >= 1);
                    self.glass.draw_glass_quads(
                        &self.context,
                        &bb,
                        rtv,
                        self.width,
                        self.height,
                        dpr,
                        glass_quads,
                    );
                    if has_l0 && has_l1 {
                        self.scene_mips_dirty = true;
                    }
                }
            }

            if let Ok(surface) = self.swap_chain.GetBuffer::<IDXGISurface>(0) {
                if let Some(ref dc) = self.d2d_ctx {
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
                        dc.SetTarget(&bmp);
                        dc.BeginDraw();
                        let rt_ref: ID2D1RenderTarget = dc.cast().unwrap();
                        draw_d2d(&rt_ref);
                        let _ = dc.EndDraw(None, None);
                        // Immediately release backbuffer target so ResizeBuffers never fails!
                        dc.SetTarget(None);
                    }
                } else {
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
                    if let Ok(rt) = self.d2d.CreateDxgiSurfaceRenderTarget(&surface, &props) {
                        rt.BeginDraw();
                        draw_d2d(&rt);
                        let _ = rt.EndDraw(None, None);
                    }
                }
            }

            let t0 = Instant::now();
            let _ = self.swap_chain.Present(sync_interval, DXGI_PRESENT(0));
            if sync_interval > 0 && t0.elapsed().as_micros() < 1500 {
                // Safety guard when occluded/minimized so VSync loop never spins CPU
                std::thread::sleep(Duration::from_millis(12));
            }
        }
    }
}
