// Zero (零) — Unified Procedural Dynamic Wallpaper & Studio Card Backdrop Pixel Shader
// Modes 0..=15:   16 procedural animated wallpapers across 8 shader engines
// Modes 100..=105: 6 curated studio backgrounds for the LightCard theme

cbuffer GlassCB : register(b0) {
    float4 viewport_size; // xy = width/height, z = time_sec, w = mode_id
    float4 quad_rect;     // xy = draw top-left px, zw = draw width/height px
    float4 uv_rect;
    float4 panel_rect;    // xy = logical panel top-left px, zw = logical panel width/height px (0 = full viewport)
    float4 shape_params;  // x = dpr (>= 1.0), y = corner_radius_px (0 = sharp/opaque)
    float4 optical_a;
    float4 optical_b;
    float4 rim_params;
    float4 hair_params;
    float4 light_press;
};

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

static const float PI = 3.14159265358979323846;
static const float TWO_PI = 6.28318530718;

float2 rot2(float2 v, float a) {
    float c = cos(a);
    float s = sin(a);
    return float2(c * v.x - s * v.y, s * v.x + c * v.y);
}

float2 make_contain_uv(float2 gl_uv, float2 res, float scale, float offX, float offY, float rotDeg) {
    float2 uv = gl_uv - float2(offX, -offY);
    float min_dim = max(min(res.x, res.y), 1.0);
    uv *= res / min_dim;
    uv /= max(scale, 1e-4);
    if (abs(rotDeg) > 1e-4) {
        uv = rot2(uv, -rotDeg * PI / 180.0);
    }
    return uv;
}

float2 make_cover_uv(float2 gl_uv, float2 res, float scale, float offX, float offY, float rotDeg) {
    float2 uv = gl_uv - float2(offX, -offY);
    float max_dim = max(max(res.x, res.y), 1.0);
    uv *= res / max_dim;
    uv /= max(scale, 1e-4);
    if (abs(rotDeg) > 1e-4) {
        uv = rot2(uv, -rotDeg * PI / 180.0);
    }
    return uv;
}

float hash11(float p) {
    p = frac(p * 0.3183099) + 0.1;
    p *= p + 19.19;
    return frac(p * p);
}

float hash21(float2 p) {
    p = frac(p * float2(0.3183099, 0.3678794)) + 0.1;
    p += dot(p, p + 19.19);
    return frac(p.x * p.y);
}

float valueNoise(float2 st) {
    float2 i = floor(st);
    float2 f = frac(st);
    float a = hash21(i);
    float b = hash21(i + float2(1.0, 0.0));
    float c = hash21(i + float2(0.0, 1.0));
    float d = hash21(i + float2(1.0, 1.0));
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

float fbmR(float2 n0, float2 n1, float2 n2, float2 n3) {
    float v = 0.0;
    v += 0.40 * valueNoise(n0);
    v += 0.25 * valueNoise(n1);
    v += 0.15 * valueNoise(n2);
    v += 0.20 * valueNoise(n3);
    return v;
}

float3 mod289_3(float3 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
float2 mod289_2(float2 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
float3 permute3(float3 x) { return mod289_3(((x * 34.0) + 1.0) * x); }

float snoise2(float2 v) {
    const float4 C = float4(0.211324865405187, 0.366025403784439, -0.577350269189626, 0.024390243902439);
    float2 i = floor(v + dot(v, C.yy));
    float2 x0 = v - i + dot(i, C.xx);
    float2 i1 = (x0.x > x0.y) ? float2(1.0, 0.0) : float2(0.0, 1.0);
    float4 x12 = x0.xyxy + C.xxzz;
    x12.xy -= i1;
    i = mod289_2(i);
    float3 p = permute3(permute3(i.y + float3(0.0, i1.y, 1.0)) + i.x + float3(0.0, i1.x, 1.0));
    float3 m = max(0.5 - float3(dot(x0, x0), dot(x12.xy, x12.xy), dot(x12.zw, x12.zw)), 0.0);
    m = m * m;
    m = m * m;
    float3 x = 2.0 * frac(p * C.www) - 1.0;
    float3 h = abs(x) - 0.5;
    float3 ox = floor(x + 0.5);
    float3 a0 = x - ox;
    m *= 1.79284291400159 - 0.85373472095314 * (a0 * a0 + h * h);
    float3 g;
    g.x = a0.x * x0.x + h.x * x0.y;
    g.yz = a0.yz * x12.xz + h.yz * x12.yw;
    return 130.0 * dot(m, g);
}

// ---------- Studio Card Backgrounds (modes 100..=105) ----------
float3 eval_card_bg(int preset, float2 p) {
    if (preset == 1) {
        // 1: 极简冰川 (Glacier Mist)
        float3 col = lerp(float3(0.847, 0.914, 0.969), float3(0.933, 0.957, 0.980), smoothstep(0.0, 1.0, p.x * 0.6 + p.y * 0.4));
        float2 d1 = (p - float2(0.18, 0.20)) * float2(1.0, 1.2);
        col = lerp(col, float3(0.773, 0.875, 0.965), exp(-dot(d1, d1) * 2.4) * 0.55);
        float2 d2 = (p - float2(0.82, 0.78)) * float2(1.0, 1.15);
        col = lerp(col, float3(0.820, 0.886, 0.973), exp(-dot(d2, d2) * 2.2) * 0.50);
        return col;
    } else if (preset == 2) {
        // 2: 晨雾暖砂 (Warm Sand)
        float3 col = lerp(float3(0.961, 0.922, 0.882), float3(0.918, 0.867, 0.816), smoothstep(0.0, 1.0, p.y));
        float2 d1 = (p - float2(0.25, 0.25)) * float2(1.0, 1.1);
        col = lerp(col, float3(0.984, 0.945, 0.898), exp(-dot(d1, d1) * 2.1) * 0.65);
        float2 d2 = (p - float2(0.78, 0.72)) * float2(1.05, 1.2);
        col = lerp(col, float3(0.929, 0.812, 0.753), exp(-dot(d2, d2) * 2.3) * 0.48);
        return col;
    } else if (preset == 3) {
        // 3: 翡翠薄荷 (Mint Sage)
        float3 col = lerp(float3(0.824, 0.933, 0.898), float3(0.796, 0.902, 0.937), smoothstep(0.0, 1.0, p.x));
        float2 d1 = (p - float2(0.22, 0.78)) * float2(1.0, 1.2);
        col = lerp(col, float3(0.690, 0.894, 0.835), exp(-dot(d1, d1) * 2.2) * 0.52);
        float2 d2 = (p - float2(0.76, 0.24)) * float2(1.05, 1.1);
        col = lerp(col, float3(0.890, 0.961, 0.941), exp(-dot(d2, d2) * 2.5) * 0.62);
        return col;
    } else if (preset == 4) {
        // 4: 暮光紫罗兰 (Twilight Iris)
        float3 col = lerp(float3(0.769, 0.761, 0.961), float3(0.729, 0.831, 0.973), smoothstep(0.0, 1.0, p.x));
        float2 d1 = (p - float2(0.55, 0.75)) * float2(1.0, 1.25);
        col = lerp(col, float3(0.882, 0.784, 0.961), exp(-dot(d1, d1) * 2.1) * 0.62);
        float2 d2 = (p - float2(0.18, 0.22)) * float2(1.1, 1.1);
        col = lerp(col, float3(0.698, 0.671, 0.945), exp(-dot(d2, d2) * 2.3) * 0.45);
        return col;
    } else if (preset == 5) {
        // 5: 深邃曜石 (Obsidian Slate — dark studio backdrop, triggers DarkCard auto mode!)
        float3 col = lerp(float3(0.075, 0.090, 0.133), float3(0.055, 0.067, 0.098), smoothstep(0.0, 1.0, p.y));
        float2 d1 = (p - float2(0.22, 0.20)) * float2(1.0, 1.2);
        col = lerp(col, float3(0.145, 0.200, 0.345), exp(-dot(d1, d1) * 2.4) * 0.55);
        float2 d2 = (p - float2(0.80, 0.82)) * float2(1.05, 1.2);
        col = lerp(col, float3(0.165, 0.135, 0.295), exp(-dot(d2, d2) * 2.6) * 0.48);
        return col;
    }
    // 0: 晴空粉霞 (Pastel Dawn — default)
    float3 top_mix = lerp(float3(0.486, 0.655, 0.941), float3(0.569, 0.698, 0.949), smoothstep(0.0, 1.0, p.x));
    float3 bot_mix = lerp(float3(0.682, 0.612, 0.902), float3(0.580, 0.710, 0.945), smoothstep(0.0, 1.0, p.x));
    float3 col = lerp(top_mix, bot_mix, smoothstep(0.0, 1.0, p.y));
    float2 d_rose = (p - float2(0.46, 0.80)) * float2(1.05, 1.35);
    col = lerp(col, float3(0.886, 0.620, 0.776), exp(-dot(d_rose, d_rose) * 2.55) * 0.68);
    float2 d_lav = (p - float2(0.18, 0.52)) * float2(1.1, 1.1);
    col = lerp(col, float3(0.663, 0.608, 0.910), exp(-dot(d_lav, d_lav) * 2.2) * 0.36);
    float2 d_sky = (p - float2(0.84, 0.22)) * float2(1.1, 1.2);
    col = lerp(col, float3(0.535, 0.690, 0.955), exp(-dot(d_sky, d_sky) * 2.4) * 0.35);
    return col;
}

// ---------- Engine 1: Warp (modes 0, 1, 2) ----------
float3 eval_warp(int mode_id, float2 gl_uv, float2 eff_css, float2 base_pat_uv, float time_sec, float px_aa) {
    float2 uv = 0.43 * base_pat_uv;
    float speed = 1.0;
    float distortion = 0.25;
    float swirl = 0.76;
    int swirl_iters = 7;
    float proportion = 0.45;
    float shape_scale = 0.1;
    int shape_kind = 0; // 0=checks, 2=edge
    float3 colors[4];
    int color_cnt = 4;

    if (mode_id == 1) {
        // warp_nectar
        uv = 0.44 * ((gl_uv + float2(0.0, 0.52)) * eff_css * 0.01 / 2.0);
        speed = 4.2;
        distortion = 0.21;
        swirl = 0.57;
        swirl_iters = 7;
        proportion = 0.24;
        shape_scale = 0.75;
        shape_kind = 2;
        colors[0] = float3(0.082, 0.075, 0.063); // #151310
        colors[1] = float3(0.827, 0.659, 0.420); // #d3a86b
        colors[2] = float3(0.941, 0.929, 0.918); // #f0edea
        colors[3] = colors[2];
        color_cnt = 3;
    } else if (mode_id == 2) {
        // warp_passion
        uv = 0.44 * rot2(base_pat_uv / 2.2, 1.35 * PI / 180.0);
        speed = 3.0;
        distortion = 0.09;
        swirl = 0.9;
        swirl_iters = 6;
        proportion = 0.50;
        shape_scale = 0.25;
        shape_kind = 0;
        colors[0] = float3(0.231, 0.082, 0.082); // #3b1515
        colors[1] = float3(0.584, 0.278, 0.318); // #954751
        colors[2] = float3(1.000, 0.753, 0.522); // #ffc085
        colors[3] = colors[2];
        color_cnt = 3;
    } else {
        // warp_default
        colors[0] = float3(0.0706, 0.0706, 0.0706); // #121212
        colors[1] = float3(0.5804, 0.4392, 1.0000); // #9470ff
        colors[2] = float3(0.0706, 0.0706, 0.0706); // #121212
        colors[3] = float3(0.5333, 0.2196, 1.0000); // #8838ff
    }

    float t = 0.0625 * (time_sec * speed + 114.0);
    float n1 = valueNoise(uv * 1.0 + t);
    float n2 = valueNoise(uv * 2.0 - t);
    float angle = n1 * TWO_PI;
    uv.x += 4.0 * distortion * n2 * cos(angle);
    uv.y += 4.0 * distortion * n2 * sin(angle);

    [unroll]
    for (int i = 1; i < 10; ++i) {
        if (i < swirl_iters) {
            float iF = (float)i;
            uv.x += (swirl / iF) * cos(t + iF * 1.5 * uv.y);
            uv.y += (swirl / iF) * cos(t + iF * 1.0 * uv.x);
        }
    }

    float shape = 0.0;
    if (shape_kind == 2) {
        float sc = 5.0 * (1.0 - shape_scale);
        float e0 = 0.45 - sc;
        float e1 = 0.55 + sc;
        shape = smoothstep(min(e0, e1), max(e0, e1), 1.0 - uv.y + 0.3 * (proportion - 0.5));
    } else {
        float2 checks_uv = uv * (0.5 + 3.5 * shape_scale);
        shape = 0.5 + 0.5 * sin(checks_uv.x) * cos(checks_uv.y);
        shape += 0.48 * sign(proportion - 0.5) * pow(abs(proportion - 0.5), 0.5);
    }
    shape = saturate(shape);

    float mixer = shape * (float)(color_cnt - 1);
    float3 col = colors[0];
    [unroll]
    for (int j = 1; j < 4; ++j) {
        if (j < color_cnt) {
            float m = saturate(mixer - (float)(j - 1));
            float soft = 0.5 + px_aa;
            float sm = smoothstep(max(0.0, 0.5 - soft), min(1.0, 0.5 + soft), m);
            col = lerp(col, colors[j], lerp(sm, m, 1.0));
        }
    }
    return col;
}

// ---------- Engine 2: Mesh Gradient (modes 3, 4, 5) ----------
float2 mesh_pos(int i, float t) {
    float a = (float)i * 0.37;
    float b = 0.6 + frac((float)i / 3.0) * 0.9;
    float c = 0.8 + frac((float)(i + 1) / 4.0);
    return 0.5 + 0.5 * float2(sin(t * b + a), cos(t * c + a * 1.5));
}

float3 eval_mesh_gradient(int mode_id, float2 gl_uv, float2 res, float time_sec) {
    float2 obj_uv = make_cover_uv(gl_uv, res, 1.32, 0.0, 0.0, 0.0);
    float2 uv = obj_uv + 0.5;
    float distortion = 0.8;
    float swirl = 0.1;
    float speed = 1.0;
    float3 colors[4];
    int cnt = 4;

    if (mode_id == 4) {
        // mesh_purple
        distortion = 1.0;
        swirl = 1.0;
        speed = 0.6;
        colors[0] = float3(0.667, 0.655, 0.843); // #aaa7d7
        colors[1] = float3(0.235, 0.169, 0.557); // #3c2b8e
        colors[2] = colors[0];
        colors[3] = colors[1];
        cnt = 2;
    } else if (mode_id == 5) {
        // mesh_beach (bright daylight dynamic!)
        distortion = 0.8;
        swirl = 0.35;
        speed = 0.12;
        colors[0] = float3(0.737, 0.925, 0.965); // #bcecf6
        colors[1] = float3(0.000, 0.667, 1.000); // #00aaff
        colors[2] = float3(0.000, 0.969, 1.000); // #00f7ff
        colors[3] = float3(1.000, 0.831, 0.278); // #ffd447
    } else {
        // mesh_default
        colors[0] = float3(0.878, 0.918, 1.000); // #e0eaff
        colors[1] = float3(0.141, 0.114, 0.604); // #241d9a
        colors[2] = float3(0.969, 0.314, 0.573); // #f75092
        colors[3] = float3(0.624, 0.314, 0.827); // #9f50d3
    }

    float t = 0.5 * (time_sec * speed + 41.5);
    float radius = smoothstep(0.0, 1.0, length(uv - 0.5));
    float center = 1.0 - radius;
    [unroll]
    for (int i = 1; i <= 2; ++i) {
        float fi = (float)i;
        uv.x += distortion * center / fi * sin(t + fi * 0.4 * smoothstep(0.0, 1.0, uv.y)) * cos(0.2 * t + fi * 2.4 * smoothstep(0.0, 1.0, uv.y));
        uv.y += distortion * center / fi * cos(t + fi * 2.0 * smoothstep(0.0, 1.0, uv.x));
    }

    float2 uvr = rot2(uv - 0.5, -3.0 * swirl * radius) + 0.5;
    float3 col = float3(0.0, 0.0, 0.0);
    float totalW = 0.0;
    [unroll]
    for (int k = 0; k < 4; ++k) {
        if (k < cnt) {
            float2 pos = mesh_pos(k, t);
            float dist = pow(max(length(uvr - pos), 1e-4), 3.5);
            float w = 1.0 / (dist + 1e-3);
            col += colors[k] * w;
            totalW += w;
        }
    }
    return col / max(1e-4, totalW);
}

// ---------- Engine 3: Grain Gradient (modes 6, 7) ----------
float3 eval_grain_gradient(int mode_id, float2 gl_uv, float2 res, float2 css_res, float2 base_pat_uv, float time_sec) {
    float t = 0.1 * (time_sec + 7.0);
    float3 backC = float3(0.0, 0.0, 0.0);
    float3 colors[4];
    int cnt = 4;
    float softness = 0.5;
    float intensity = 0.5;
    float noise_amt = 0.25;
    float shape = 0.0;
    float2 grain_uv;

    if (mode_id == 7) {
        // grain_wave: sweeping broad golden waves + velvety fine film grain
        backC = float3(0.000, 0.039, 0.059); // #000a0f
        colors[0] = float3(0.769, 0.451, 0.043); // #c4730b
        colors[1] = float3(0.741, 0.678, 0.373); // #bdad5f
        colors[2] = float3(0.847, 0.800, 0.780); // #d8ccc7
        colors[3] = colors[2];
        cnt = 3;
        softness = 0.7;
        intensity = 0.15;
        noise_amt = 0.32;
        float2 shape_uv = 0.42 * base_pat_uv;
        float wave = cos(0.5 * shape_uv.x - 4.0 * t) * sin(1.5 * shape_uv.x + 2.0 * t) * (0.75 + 0.25 * cos(6.0 * t));
        shape = 1.0 - smoothstep(-1.0, 1.0, shape_uv.y + wave);
        grain_uv = gl_uv * css_res * 1.15;
    } else {
        // grain_aurora (corners): zoomed-in luminous aurora corners + refined film grain
        colors[0] = float3(0.451, 0.000, 1.000); // #7300ff
        colors[1] = float3(0.922, 0.659, 1.000); // #eba8ff
        colors[2] = float3(0.000, 0.749, 1.000); // #00bfff
        colors[3] = float3(0.165, 0.000, 1.000); // #2a00ff
        noise_amt = 0.20;
        float2 shape_uv = make_cover_uv(gl_uv, res, 1.28, 0.0, 0.0, 0.0);
        float2 suv = shape_uv * 0.6;
        float2 outer = float2(0.5, 0.5);
        float2 bl = smoothstep(float2(0.0, 0.0), outer, suv + float2(0.1 + 0.1 * sin(3.0 * t), 0.2 - 0.1 * sin(5.25 * t)));
        float2 tr = smoothstep(float2(0.0, 0.0), outer, 1.0 - suv);
        shape = 1.0 - bl.x * bl.y * tr.x * tr.y;
        suv = -suv;
        bl = smoothstep(float2(0.0, 0.0), outer, suv + float2(0.1 + 0.1 * sin(3.0 * t), 0.2 - 0.1 * cos(5.25 * t)));
        tr = smoothstep(float2(0.0, 0.0), outer, 1.0 - suv);
        shape -= bl.x * bl.y * tr.x * tr.y;
        shape = 1.0 - smoothstep(0.0, 1.0, shape);
        grain_uv = shape_uv * max(css_res.x, css_res.y) * 0.65;
    }

    float bn = snoise2(grain_uv * 0.5);
    float fbm = fbmR(
        0.002 * grain_uv + 10.0,
        0.003 * grain_uv,
        0.001 * grain_uv,
        rot2(0.4 * grain_uv, 2.0)
    );
    float gdist = bn * snoise2(grain_uv * 0.2) - fbm;
    float nval = saturate(0.75 * bn - fbm);

    shape += intensity * 1.4 / (float)cnt * (gdist + 0.5);
    shape += noise_amt * 1.8 / (float)cnt * nval;
    shape = saturate(shape - 0.5 / (float)cnt);
    float totalShape = smoothstep(0.0, softness + 0.02, saturate(shape * (float)cnt));
    float mixer = shape * (float)(cnt - 1);
    float3 grad = colors[0];
    [unroll]
    for (int i = 1; i < 4; ++i) {
        if (i < cnt) {
            float lt = saturate(mixer - (float)(i - 1));
            lt = smoothstep(0.5 - 0.5 * softness, 0.5 + 0.5 * softness, lt);
            grad = lerp(grad, colors[i], lt);
        }
    }
    return lerp(backC, grad, totalShape);
}

// ---------- Engine 4: God Rays (modes 8, 9) ----------
float rays_shape(float2 uv, float r, float freq, float intensity) {
    float a = atan2(uv.y, uv.x);
    float2 left = float2(a * freq, r);
    float2 right = float2(frac(a / TWO_PI) * TWO_PI * freq, r);
    float nl = pow(max(valueNoise(left), 1e-4), intensity);
    float nr = pow(max(valueNoise(right), 1e-4), intensity);
    return lerp(nr, nl, smoothstep(-0.15, 0.15, uv.x));
}

float3 eval_god_rays(int mode_id, float2 gl_uv, float2 res, float time_sec) {
    float2 suv;
    float3 backC;
    float3 bloomC;
    float4 colors[4];
    int cnt;
    float density;
    float spotty;
    float mid_size;
    float mid_int;
    float u_int;
    float bloom;
    float speed;

    if (mode_id == 9) {
        // godrays_ether: off-bezel left origin, zoomed-in broad volumetric shafts
        suv = make_contain_uv(gl_uv, res, 1.45, -0.56, 0.0, 0.0);
        backC = float3(0.035, 0.059, 0.114); // #090f1d
        bloomC = float3(1.0, 1.0, 1.0);
        colors[0] = float4(0.078, 0.557, 1.000, 0.65); // #148effa6
        colors[1] = float4(0.769, 0.875, 0.996, 0.75); // #c4dffebe
        colors[2] = float4(0.137, 0.165, 0.278, 1.00); // #232a47
        colors[3] = float4(0.0, 0.0, 0.0, 0.0);
        cnt = 3;
        density = 0.024;
        spotty = 0.77;
        mid_size = 0.10;
        mid_int = 0.6;
        u_int = 0.6;
        bloom = 0.6;
        speed = 1.0;
    } else {
        // godrays_aurora: off-bezel top origin, wide atmospheric aurora curtains
        suv = make_contain_uv(gl_uv, res, 1.45, 0.0, -0.52, 0.0);
        backC = float3(0.0, 0.0, 0.0);
        bloomC = float3(0.0, 0.0, 1.0);
        colors[0] = float4(0.651, 0.000, 1.000, 0.43); // #a600ff6e
        colors[1] = float4(0.384, 0.000, 1.000, 0.94); // #6200fff0
        colors[2] = float4(1.000, 1.000, 1.000, 1.00);
        colors[3] = float4(0.200, 1.000, 0.961, 1.00); // #33fff5
        cnt = 4;
        density = 0.15;
        spotty = 0.24;
        mid_size = 0.24;
        mid_int = 0.40;
        u_int = 0.80;
        bloom = 0.40;
        speed = 0.75;
    }

    float t = 0.2 * (time_sec * speed + 12.0);
    float radius = length(suv);
    float spots = 6.5 * spotty;
    float intensity = 4.0 - 3.0 * u_int;
    float ms = 10.0 * mid_size;
    float midShape = pow(mid_int, 0.3) * (1.0 - smoothstep(0.02 * ms, max(ms, 1e-4), 3.0 * radius));
    midShape = pow(max(midShape, 0.0), 5.0);

    float3 accumC = float3(0.0, 0.0, 0.0);
    float accumA = 0.0;
    [unroll]
    for (int i = 0; i < 4; ++i) {
        if (i < cnt) {
            float2 ruv = rot2(suv, (float)i + 1.0);
            float r1 = radius * (1.0 + 0.4 * (float)i) - 3.0 * t;
            float r2 = 0.5 * radius * (1.0 + spots) - 2.0 * t;
            float f = lerp(1.0, 3.0 + 0.5 * (float)i, hash11((float)i * 15.0)) * (6.0 * density);
            float ray = rays_shape(ruv, r1, 5.0 * f, intensity) * rays_shape(ruv, r2, 4.0 * f, intensity);
            ray = saturate(ray + (1.0 + 4.0 * ray) * midShape);
            float sa = colors[i].a * ray;
            float3 sc = colors[i].rgb * sa;
            float3 abC = accumC + (1.0 - accumA) * sc;
            float abA = accumA + (1.0 - accumA) * sa;
            accumC = lerp(abC, accumC + sc, bloom);
            accumA = lerp(abA, accumA + sa, bloom);
        }
    }
    accumC = lerp(accumC, accumC + accumA * bloomC, bloom);
    return saturate(accumC + (1.0 - saturate(accumA)) * backC);
}

// ---------- Engine 5: Color Panels (modes 10, 11) ----------
float3 eval_panel_geom(float angle, float2 uv, float2 uvPx, float invLen, float angle1, float angle2, float blurAmt, bool edges) {
    float sinA = sin(angle);
    float cosA = cos(angle);
    float denom = sinA - uv.y * cosA;
    if (abs(denom) < 1e-4) return float3(0.0, 0.0, 0.0);
    float z = uv.y / denom;
    if (z <= 0.0 || z > 0.5) return float3(0.0, 0.0, 0.0);
    float zRatio = z * 2.0;
    float pMap = 1.0 - zRatio;
    float persp = (cosA * z + 1.0) * invLen;
    float x = uv.x * persp;
    float aa = max(length(uvPx) * abs(persp) * 1.15, 0.0014);
    float zOff = zRatio - 0.5;
    float left = -0.5 + zOff * angle1;
    float right = 0.5 - zOff * angle2;
    float bl = aa + 2.0 * pMap * blurAmt;
    float panel = smoothstep(left - bl, left + 0.25 * bl, x) * (1.0 - smoothstep(right - 0.25 * bl, right + bl, x));
    panel *= lerp(0.0, panel, smoothstep(0.0, 0.015, pMap));
    float midS = abs(sinA);
    if (edges) {
        pMap = lerp(0.99, pMap, panel * saturate(pMap / max(0.15 * (1.0 - pow(max(midS, 1e-4), 0.1)), 1e-4)));
    } else if (midS < 0.07) {
        panel *= midS / 0.07;
    }
    return float3(panel, pMap, aa);
}

float3 eval_color_panels(int mode_id, float2 uv, float2 uvPx, float time_sec) {
    float3 backC;
    float3 colors[7];
    int cnt;
    float speed;
    float density;
    float angle1 = 0.0;
    float angle2 = 0.0;
    float invLen = 1.5 / 1.1;
    float blurAmt = 0.0;
    float fadeIn = 1.0;
    float fadeOut = 0.3;
    bool edges = false;

    if (mode_id == 11) {
        // panels_glass (bright daylight glass panels!)
        backC = float3(0.933, 0.957, 1.000); // #eef4ff
        colors[0] = float3(0.000, 0.812, 1.000); // #00cfff
        colors[1] = float3(1.000, 0.176, 0.333); // #ff2d55
        colors[2] = float3(0.204, 0.780, 0.349); // #34c759
        colors[3] = float3(0.686, 0.322, 0.871); // #af52de
        colors[4] = colors[0];
        colors[5] = colors[1];
        colors[6] = colors[2];
        cnt = 4;
        speed = 1.0;
        density = 1.6;
        angle1 = 0.3;
        angle2 = 0.3;
        invLen = 1.5;
        blurAmt = 0.25;
        fadeIn = 0.85;
        edges = true;
    } else {
        // panels_prism
        backC = float3(0.0, 0.0, 0.0);
        colors[0] = float3(1.000, 0.616, 0.000); // #ff9d00
        colors[1] = float3(0.992, 0.310, 0.188); // #fd4f30
        colors[2] = float3(0.502, 0.608, 1.000); // #809bff
        colors[3] = float3(0.427, 0.180, 1.000); // #6d2eff
        colors[4] = float3(0.200, 0.227, 1.000); // #333aff
        colors[5] = float3(0.945, 0.361, 1.000); // #f15cff
        colors[6] = float3(1.000, 0.835, 0.341); // #ffd557
        cnt = 7;
        speed = 0.5;
        density = 3.0;
    }

    float t = frac(0.02 * (time_sec * speed + 18.0));
    bool rev = (t < 0.5);
    int panelsN = (cnt == 4) ? 16 : 14;
    float dNorm = (cnt == 4) ? 1.34 : 1.17;
    float3 col = float3(0.0, 0.0, 0.0);
    float opa = 0.0;

    // Forward fan
    [loop]
    for (int i = 0; i < panelsN; ++i) {
        int idx = panelsN - 1 - i;
        float off = (float)idx / (float)panelsN + (rev ? 0.5 : 0.0);
        float df = dNorm * frac(t + off);
        float aN = df / density;
        if (df < 0.5 && aN < 0.3) {
            float smD = saturate((0.5 - df) * 10.0) * saturate(df * 100.0);
            float smA = saturate((0.3 - aN) * 20.0);
            float3 pg = eval_panel_geom(aN * TWO_PI + PI, uv, uvPx, invLen, angle1, angle2, blurAmt, edges);
            float pm = pg.x * smD * smA;
            if (pm > 0.001) {
                float fade = (1.0 - smoothstep(min(0.97 - 0.97 * fadeIn, 0.99), 1.0, pg.y))
                    * smoothstep(-0.2 * (1.0 - fadeOut), fadeOut, pg.y);
                float3 pc = colors[idx % cnt] * fade * pm;
                float pa = fade * pm;
                col = pc + col * (1.0 - pa);
                opa = pa + opa * (1.0 - pa);
            }
        }
    }
    // Backward fan
    [loop]
    for (int j = 0; j < panelsN; ++j) {
        int idx = panelsN - 1 - j;
        float off = (float)idx / (float)panelsN + (rev ? 0.0 : 0.5);
        float df = dNorm * frac(-t + off);
        float aN = -df / density;
        if (df < 0.5 && aN > -0.3) {
            float smD = saturate((0.5 - df) * 10.0) * saturate(df * 100.0);
            float smA = saturate((aN + 0.3) * 20.0);
            float3 pg = eval_panel_geom(aN * TWO_PI + PI, uv, uvPx, invLen, angle1, angle2, blurAmt, edges);
            float pm = pg.x * smD * smA;
            if (pm > 0.001) {
                float fade = (1.0 - smoothstep(min(0.97 - 0.97 * fadeIn, 0.99), 1.0, pg.y))
                    * smoothstep(-0.2 * (1.0 - fadeOut), fadeOut, pg.y);
                int cidx = (cnt - (idx % cnt)) % cnt;
                float3 pc = colors[cidx] * fade * pm;
                float pa = fade * pm;
                col = pc + col * (1.0 - pa);
                opa = pa + opa * (1.0 - pa);
            }
        }
    }
    return saturate(col + backC * (1.0 - saturate(opa)));
}

// ---------- Engine 6: Neuro Noise (mode 12) ----------
float3 eval_neuro_noise(float2 base_pat_uv, float time_sec) {
    float2 uv = base_pat_uv * 0.11;
    float t = 0.5 * (time_sec + 10.0);
    float2 sine_acc = float2(0.0, 0.0);
    float2 acc = float2(0.0, 0.0);
    float scale = 8.0;
    [unroll]
    for (int j = 0; j < 12; ++j) {
        uv = rot2(uv, 1.0);
        sine_acc = rot2(sine_acc, 1.0);
        float2 layer = uv * scale + (float)j + sine_acc - t;
        sine_acc += sin(layer);
        acc += (0.5 + 0.5 * cos(layer)) / scale;
        scale *= 1.2;
    }
    float n = acc.x + acc.y;
    n = 1.05 * n * n;
    n = pow(max(n, 0.0), 0.7 + 6.0 * 0.3);
    n = min(1.4, n);
    float blend = smoothstep(0.7, 1.4, n);
    float3 frontC = lerp(float3(0.278, 0.651, 1.000), float3(1.0, 1.0, 1.0), blend);
    float3 col = frontC * n;
    return saturate(col);
}

// ---------- Engine 7: Smoke Ring (modes 13, 14) ----------
float2 smoke_fbm(float2 n0, float2 n1, int iters) {
    float2 total = float2(0.0, 0.0);
    float amp = 0.4;
    [unroll]
    for (int i = 0; i < 8; ++i) {
        if (i < iters) {
            total.x += valueNoise(n0) * amp;
            total.y += valueNoise(n1) * amp;
            n0 *= 1.99;
            n1 *= 1.99;
            amp *= 0.65;
        }
    }
    return total;
}

float3 eval_smoke_ring(int mode_id, float2 gl_uv, float2 res, float time_sec) {
    float2 suv;
    float3 backC;
    float3 colors[4];
    int cnt;
    float nScale;
    int nIters;
    float radius;
    float thickness;
    float innerShape;
    float speed;

    if (mode_id == 14) {
        // smoke_cloud (bright sky, broad soft billowing clouds)
        suv = make_contain_uv(gl_uv, res, 3.30, 0.0, 0.0, 0.0);
        backC = float3(0.506, 0.678, 0.925); // #81ADEC
        colors[0] = float3(1.0, 1.0, 1.0);
        colors[1] = float3(0.95, 0.98, 1.0);
        colors[2] = colors[0];
        colors[3] = colors[0];
        cnt = 2;
        nScale = 2.2;
        nIters = 6;
        radius = 0.50;
        thickness = 0.65;
        innerShape = 0.85;
        speed = 0.5;
    } else {
        // smoke_solar (grand solar corona arc rising from bottom edge)
        suv = make_contain_uv(gl_uv, res, 2.65, 0.0, 0.92, 0.0);
        backC = float3(0.0, 0.0, 0.0);
        colors[0] = float3(1.000, 1.000, 1.000);
        colors[1] = float3(1.000, 0.792, 0.039); // #ffca0a
        colors[2] = float3(0.988, 0.384, 0.012); // #fc6203
        colors[3] = float3(0.450, 0.140, 0.005);
        cnt = 4;
        nScale = 1.55;
        nIters = 3;
        radius = 0.40;
        thickness = 0.80;
        innerShape = 2.0;
        speed = 1.0;
    }

    float t = time_sec * speed + 9.0;
    float cyc = 3.0;
    float p2 = 6.0;
    float lt1 = frac((0.1 * t + cyc) / p2) * p2;
    float lt2 = frac((0.1 * t) / p2) * p2;
    float tb = 0.5 + 0.5 * sin(0.1 * t * PI / cyc - 0.5 * PI);
    float atg = atan2(suv.y, suv.x) + 0.001;
    float l = length(suv);
    float roff = 0.5 * l - rsqrt(max(1e-4, l));
    float2 p1 = float2(atg, lt1 - roff) * nScale;
    float2 p2uv = float2(atg, lt2 - roff) * nScale;
    float per = max(abs(nScale * TWO_PI), 1e-5);
    float2 f1 = smoke_fbm(p1 + 0.03 * t, float2(frac(p1.x / per) * per, p1.y) + 0.03 * t, nIters);
    float2 f2 = smoke_fbm(p2uv + 0.03 * t, float2(frac(p2uv.x / per) * per, p2uv.y) + 0.03 * t, nIters);
    float smx = smoothstep(-0.25, 0.25, suv.x);
    float noise = lerp(lerp(f1.y, f1.x, smx), lerp(f2.y, f2.x, smx), tb);

    suv *= (0.8 + 1.2 * noise);
    float dist = length(suv);
    float ring = (1.0 - smoothstep(radius, radius + thickness, dist))
        * smoothstep(radius - pow(innerShape, 3.0) * thickness, radius, dist);

    float mixer = ring * ring * (float)(cnt - 1);
    float3 grad = colors[cnt - 1];
    [unroll]
    for (int k = 2; k >= 0; --k) {
        if (k < cnt - 1) {
            float lt = saturate(mixer - (float)(cnt - 1 - k - 1));
            grad = lerp(grad, colors[k], lt);
        }
    }
    return saturate(lerp(backC, grad, ring));
}

// ---------- Engine 8: Swirl (mode 15 — swirl_candy) ----------
float3 eval_swirl_candy(float2 gl_uv, float2 res, float time_sec) {
    float2 suv = make_cover_uv(gl_uv, res, 1.45, 0.0, 0.0, 0.0);
    float l = max(1e-4, length(suv));
    float t = time_sec + 4.0;
    float angle = 2.0 * atan2(suv.y, suv.x) + t;
    float aNorm = angle / TWO_PI;
    float twist = 0.34;
    float twistPow = min(pow(l, -twist), 1e4);
    float shape = 1.0 - abs(2.0 * frac(twistPow + aNorm) - 1.0);
    float midPow = pow(l, twist);
    float mid = smoothstep(0.18, 0.36, midPow);
    shape = max(0.0, lerp(0.0, shape, mid));

    float3 backC = float3(1.000, 0.804, 0.400); // #ffcd66
    float3 c0 = float3(0.420, 0.737, 0.922);    // #6bbceb
    float3 c1 = float3(0.843, 0.702, 1.000);    // #d7b3ff
    float3 c2 = float3(1.000, 0.624, 1.000);    // #ff9fff

    float mixer = shape * 3.0;
    float m1 = smoothstep(0.0, 1.0, saturate(mixer));
    float m2 = smoothstep(0.0, 1.0, saturate(mixer - 1.0));
    float m3 = smoothstep(0.0, 1.0, saturate(mixer - 2.0));
    float3 grad = lerp(c0, c1, m2);
    grad = lerp(grad, c2, m3);
    float outerShape = lerp(0.0, m1, smoothstep(0.18, 0.28, midPow));
    return saturate(lerp(backC, grad, outerShape));
}

float sdRoundBoxPanel(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float4 main(PSIn input) : SV_TARGET {
    bool has_panel = (panel_rect.z > 0.5 && panel_rect.w > 0.5);
    float2 origin = has_panel ? panel_rect.xy : float2(0.0, 0.0);
    float2 res = has_panel ? panel_rect.zw : max(viewport_size.xy, float2(1.0, 1.0));
    float dpr = max(shape_params.x, 1.0);
    float2 local_px = input.pos.xy - origin;
    float2 p = local_px / res;
    // WebGL Y-up normalized coordinate centered at (0, 0)
    float2 gl_uv = float2(p.x - 0.5, 0.5 - p.y);
    float2 css_res = res / dpr;
    // Gentle zoom-in factor: ~960px effective width on 860x620 window, and 0.72x zoomed-in on large 1080p/2K monitors
    // so patterns stay broad and atmospheric instead of becoming dense/busy at high resolutions.
    float desktop_boost = clamp(960.0 / max(css_res.x, 1.0), 0.72, 1.12);
    float2 eff_css = css_res * desktop_boost;
    float2 base_pat_uv = gl_uv * eff_css * 0.01;
    float minRes = min(res.x, res.y);
    float px_aa = 1.5 / max(minRes, 1.0);

    // Evaluate screen-space derivatives in UNIFORM control flow BEFORE any mode branch!
    float2 panel_uv0 = make_contain_uv(gl_uv, res, 1.30, 0.0, 0.0, 0.0);
    float2 panel_uv1 = make_contain_uv(gl_uv, res, 1.45, 0.0, 0.0, 112.0);
    float2 panel_fw0 = max(fwidth(panel_uv0), float2(1e-4, 1e-4));
    float2 panel_fw1 = max(fwidth(panel_uv1), float2(1e-4, 1e-4));

    float dither = (frac(sin(dot(0.014 * local_px, float2(12.9898, 78.233))) * 43758.5453123) - 0.5) / 256.0;

    int mode_id = (int)round(viewport_size.w);
    float3 col;

    if (mode_id >= 100) {
        col = eval_card_bg(mode_id - 100, saturate(p));
    } else if (mode_id <= 2) {
        col = eval_warp(mode_id, gl_uv, eff_css, base_pat_uv, viewport_size.z, px_aa);
    } else if (mode_id <= 5) {
        col = eval_mesh_gradient(mode_id, gl_uv, res, viewport_size.z);
    } else if (mode_id <= 7) {
        col = eval_grain_gradient(mode_id, gl_uv, res, css_res, base_pat_uv, viewport_size.z);
    } else if (mode_id <= 9) {
        col = eval_god_rays(mode_id, gl_uv, res, viewport_size.z);
    } else if (mode_id <= 11) {
        float2 puv = (mode_id == 11) ? panel_uv1 : panel_uv0;
        float2 pfw = (mode_id == 11) ? panel_fw1 : panel_fw0;
        col = eval_color_panels(mode_id, puv, pfw, viewport_size.z);
    } else if (mode_id == 12) {
        col = eval_neuro_noise(base_pat_uv, viewport_size.z);
    } else if (mode_id <= 14) {
        col = eval_smoke_ring(mode_id, gl_uv, res, viewport_size.z);
    } else {
        col = eval_swirl_candy(gl_uv, res, viewport_size.z);
    }

    float3 rgb = saturate(col + dither);
    float corner_r = shape_params.y;
    if (corner_r > 0.5) {
        float2 halfSize = max(res * 0.5, float2(1.0, 1.0));
        float r = min(corner_r, min(halfSize.x, halfSize.y));
        float d = sdRoundBoxPanel(local_px - halfSize, halfSize, r);
        float cov = 1.0 - smoothstep(-0.65, 0.65, d);
        if (cov <= 0.001) {
            discard;
        }
        return float4(rgb * cov, cov);
    }
    return float4(rgb, 1.0);
}
