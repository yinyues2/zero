cbuffer ViewCB : register(b0) {
    float4 viewport_size;
    float4 quad_rect;
    float4 uv_rect;
    float4 tex_params; // xy = tex width/height, z = scale, w = exact_1to1 (1.0 if exact 1:1)
    float4 bg_color;   // rgb = canvas backdrop, a = 0.0 solid | 1.0 checkerboard | 2.0 transparent
};

Texture2D img_tex : register(t0);
SamplerState samp_point  : register(s0);
SamplerState samp_linear : register(s1);

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

// Pure Mitchell-Netravali (B=1/3, C=1/3): faithful neutral cubic without artificial sharpening halos.
float mitchell_weight(float x) {
    float ax = abs(x);
    float ax2 = ax * ax;
    float ax3 = ax2 * ax;
    if (ax < 1.0) {
        return (7.0 * ax3 - 12.0 * ax2 + 5.3333333) / 6.0;
    } else if (ax < 2.0) {
        return (-2.3333333 * ax3 + 12.0 * ax2 - 20.0 * ax + 10.6666667) / 6.0;
    }
    return 0.0;
}

float4 sample_mitchell_4x4(float2 uv, float2 tex_size) {
    float2 texel = uv * tex_size - 0.5;
    float2 f = frac(texel);
    float2 base = floor(texel);

    float wx[4];
    float wy[4];
    wx[0] = mitchell_weight(f.x + 1.0);
    wx[1] = mitchell_weight(f.x);
    wx[2] = mitchell_weight(1.0 - f.x);
    wx[3] = mitchell_weight(2.0 - f.x);

    wy[0] = mitchell_weight(f.y + 1.0);
    wy[1] = mitchell_weight(f.y);
    wy[2] = mitchell_weight(1.0 - f.y);
    wy[3] = mitchell_weight(2.0 - f.y);

    float4 accum = float4(0.0, 0.0, 0.0, 0.0);
    float wsum = 0.0;
    float2 inv_size = 1.0 / tex_size;

    [unroll]
    for (int j = 0; j < 4; ++j) {
        float y_coord = (base.y + (float)(j - 1) + 0.5) * inv_size.y;
        float4 row_col = float4(0.0, 0.0, 0.0, 0.0);
        float rw = 0.0;
        [unroll]
        for (int i = 0; i < 4; ++i) {
            float x_coord = (base.x + (float)(i - 1) + 0.5) * inv_size.x;
            float2 suv = clamp(float2(x_coord, y_coord), uv_rect.xy, uv_rect.zw);
            float4 s = img_tex.SampleLevel(samp_point, suv, 0);
            float4 sp = float4(s.rgb * s.a, s.a);
            row_col += sp * wx[i];
            rw += wx[i];
        }
        accum += row_col * wy[j];
        wsum += rw * wy[j];
    }

    float invW = 1.0 / max(wsum, 1e-5);
    float outA = saturate(accum.a * invW);
    float3 outRgb = (outA > 1e-5) ? saturate((accum.rgb * invW) / outA) : float3(0.0, 0.0, 0.0);
    return float4(outRgb, outA);
}

float4 main(PSIn input) : SV_TARGET {
    float4 c;
    if (tex_params.w > 0.5) {
        c = img_tex.SampleLevel(samp_point, input.uv, 0);
    } else if (tex_params.z < 0.5) {
        c = img_tex.Sample(samp_linear, input.uv);
    } else {
        c = sample_mitchell_4x4(input.uv, tex_params.xy);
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
