// Zero-copy multiplicative SDF rounded-corner & global opacity mask for DirectComposition
// Premultiplied swapchain (WS_EX_NOREDIRECTIONBITMAP):
// - Interior pixels (d <= -1.25 when opacity == 1.0) call `discard` -> 100% untouched bit-exact RGB!
// - 4 corner tips premultiply (rgb * cov, a * cov) with smooth sub-pixel anti-aliasing -> zero shadow, zero black fringe!

cbuffer ViewCB : register(b0) {
    float4 viewport_size; // xy = width/height, z = corner_radius_px, w = global_opacity
    float4 quad_rect;
    float4 uv_rect;
    float4 tex_params;
    float4 bg_color;
};

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float sdRoundBox(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float4 main(PSIn input) : SV_TARGET {
    float2 halfSize = max(viewport_size.xy * 0.5, float2(1.0, 1.0));
    float r = min(max(viewport_size.z, 0.0), min(halfSize.x, halfSize.y));
    float opacity = saturate(viewport_size.w);
    float2 p = input.pos.xy - halfSize;
    float d = sdRoundBox(p, halfSize, r);

    if (opacity >= 0.999 && (r <= 0.5 || d <= -1.25)) {
        discard;
    }

    float cornerCov = (r > 0.5) ? (1.0 - smoothstep(-0.65, 0.65, d)) : 1.0;
    float cov = saturate(cornerCov * opacity);
    return float4(cov, cov, cov, cov);
}
