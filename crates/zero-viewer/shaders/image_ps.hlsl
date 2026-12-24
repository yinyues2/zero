cbuffer ViewCB : register(b0) {
    float4 viewport_size; // xy = viewport width/height, z = mip_level, w = unused
    float4 quad_rect;     // xy = clipped quad left/top (px), zw = clipped width/height (px)
    float4 uv_rect;       // xy = clipped visible u0/v0, zw = clipped visible u1/v1
    float4 tex_params;    // xy = tex width/height at mip, z = effective scale, w = mode (1=1:1, 2=mitchell opaque, 0=mitchell alpha, -1=trilinear)
    float4 bg_color;      // rgb = canvas backdrop, a = 0.0 solid | 1.0 checkerboard | 2.0 transparent
    float4 uv_clamp;      // xy = true tile u0/v0, zw = true tile u1/v1
};

Texture2D img_tex : register(t0);
SamplerState samp_point  : register(s0);
SamplerState samp_linear : register(s1);

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

// Branchless algebraically exact Mitchell-Netravali (B=1/3, C=1/3) 4x4 cubic filter:
// For f in [0, 1), w0+w1+w2+w3 == 1.0 identically -> zero branches and zero per-pixel weight division.
float4 sample_mitchell_opaque(float2 uv, float2 tex_size, float mip_level) {
    float2 texel = uv * tex_size - 0.5;
    float2 f = frac(texel);
    float2 base = floor(texel);
    float2 f2 = f * f;
    float2 f3 = f2 * f;

    float2 w0 = (-7.0 * f3 + 15.0 * f2 - 9.0 * f + 1.0) * (1.0 / 18.0);
    float2 w1 = (21.0 * f3 - 36.0 * f2 + 16.0) * (1.0 / 18.0);
    float2 w2 = (-21.0 * f3 + 27.0 * f2 + 9.0 * f + 1.0) * (1.0 / 18.0);
    float2 w3 = (7.0 * f3 - 6.0 * f2) * (1.0 / 18.0);

    float wx[4] = { w0.x, w1.x, w2.x, w3.x };
    float wy[4] = { w0.y, w1.y, w2.y, w3.y };

    float2 inv_size = 1.0 / tex_size;
    float3 accum = float3(0.0, 0.0, 0.0);

    [unroll]
    for (int j = 0; j < 4; ++j) {
        float y_coord = (base.y + (float)(j - 1) + 0.5) * inv_size.y;
        float3 row_rgb = float3(0.0, 0.0, 0.0);
        [unroll]
        for (int i = 0; i < 4; ++i) {
            float x_coord = (base.x + (float)(i - 1) + 0.5) * inv_size.x;
            float2 suv = clamp(float2(x_coord, y_coord), uv_clamp.xy, uv_clamp.zw);
            row_rgb += img_tex.SampleLevel(samp_point, suv, mip_level).rgb * wx[i];
        }
        accum += row_rgb * wy[j];
    }

    return float4(saturate(accum), 1.0);
}

float4 sample_mitchell_alpha(float2 uv, float2 tex_size, float mip_level) {
    float2 texel = uv * tex_size - 0.5;
    float2 f = frac(texel);
    float2 base = floor(texel);
    float2 f2 = f * f;
    float2 f3 = f2 * f;

    float2 w0 = (-7.0 * f3 + 15.0 * f2 - 9.0 * f + 1.0) * (1.0 / 18.0);
    float2 w1 = (21.0 * f3 - 36.0 * f2 + 16.0) * (1.0 / 18.0);
    float2 w2 = (-21.0 * f3 + 27.0 * f2 + 9.0 * f + 1.0) * (1.0 / 18.0);
    float2 w3 = (7.0 * f3 - 6.0 * f2) * (1.0 / 18.0);

    float wx[4] = { w0.x, w1.x, w2.x, w3.x };
    float wy[4] = { w0.y, w1.y, w2.y, w3.y };

    float2 inv_size = 1.0 / tex_size;
    float4 accum = float4(0.0, 0.0, 0.0, 0.0);

    [unroll]
    for (int j = 0; j < 4; ++j) {
        float y_coord = (base.y + (float)(j - 1) + 0.5) * inv_size.y;
        float4 row_col = float4(0.0, 0.0, 0.0, 0.0);
        [unroll]
        for (int i = 0; i < 4; ++i) {
            float x_coord = (base.x + (float)(i - 1) + 0.5) * inv_size.x;
            float2 suv = clamp(float2(x_coord, y_coord), uv_clamp.xy, uv_clamp.zw);
            float4 s = img_tex.SampleLevel(samp_point, suv, mip_level);
            row_col += float4(s.rgb * s.a, s.a) * wx[i];
        }
        accum += row_col * wy[j];
    }

    float outA = saturate(accum.a);
    float3 outRgb = (outA > 1e-5) ? saturate(accum.rgb / outA) : float3(0.0, 0.0, 0.0);
    return float4(outRgb, outA);
}

float4 main(PSIn input) : SV_TARGET {
    float4 c;
    if (tex_params.w > 0.5 && tex_params.w < 1.5) {
        c = img_tex.SampleLevel(samp_point, input.uv, 0);
    } else if (tex_params.w < -0.5 || tex_params.z < 0.5) {
        c = img_tex.Sample(samp_linear, input.uv);
    } else if (tex_params.w > 1.5) {
        c = sample_mitchell_opaque(input.uv, tex_params.xy, viewport_size.z);
    } else {
        c = sample_mitchell_alpha(input.uv, tex_params.xy, viewport_size.z);
    }

    // Real per-pixel transparent backdrop (DirectComposition premultiplied alpha):
    // Minimum 1/255 alpha keeps transparent regions visually invisible while still capturing Win32 mouse hits/drag!
    if (bg_color.a > 1.5) {
        float outA = max(c.a, 1.0 / 255.0);
        return float4(c.rgb * c.a, outA);
    }

    float3 backdrop = bg_color.rgb;
    if (bg_color.a > 0.5 && c.a < 0.999) {
        int2 cell = int2(floor(input.pos.xy / 10.0));
        bool odd = ((cell.x + cell.y) & 1) != 0;
        backdrop = odd ? float3(0.20, 0.20, 0.22) : float3(0.13, 0.13, 0.15);
    }

    // Opaque pixels (c.a == 1.0) pass through 100% bit-exact untouched.
    float3 rgb = lerp(backdrop, c.rgb, c.a);
    return float4(rgb, 1.0);
}
