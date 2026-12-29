cbuffer GlassCB : register(b0) {
    float4 viewport_size;
    float4 quad_rect;
    float4 uv_rect;
    float4 panel_rect;    // xy = panel top-left px, zw = panel width/height px
    float4 shape_params;  // x = dpr, y = corner_radius_px (0 = sharp/opaque)
    float4 optical_a;
    float4 optical_b;
    float4 rim_params;
    float4 hair_params;
    float4 light_press;
};

Texture2D wp_tex         : register(t0);
SamplerState samp_linear : register(s1);

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float sdRoundBoxWp(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float4 main(PSIn input) : SV_TARGET {
    float3 rgb = wp_tex.Sample(samp_linear, input.uv).rgb;
    float corner_r = shape_params.y;
    if (corner_r > 0.5 && panel_rect.z > 0.5 && panel_rect.w > 0.5) {
        float2 halfSize = max(panel_rect.zw * 0.5, float2(1.0, 1.0));
        float r = min(corner_r, min(halfSize.x, halfSize.y));
        float2 local_px = input.pos.xy - panel_rect.xy;
        float d = sdRoundBoxWp(local_px - halfSize, halfSize, r);
        float cov = 1.0 - smoothstep(-0.65, 0.65, d);
        if (cov <= 0.001) {
            discard;
        }
        return float4(rgb * cov, cov);
    }
    return float4(rgb, 1.0);
}
