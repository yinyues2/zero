// Optical liquid glass pixel shader for Zero (MIT License):
// meniscus refraction, 6th-order superellipse normal, chromatic dispersion,
// Beer-Lambert absorption, and 0.74px adaptive contrast + 136-deg corner specular hairline.

cbuffer GlassCB : register(b0) {
    float4 viewport_size; // xy = vp_w, vp_h, z = max_mip, w = dpr
    float4 quad_rect;     // xy = quad left/top, zw = quad w/h
    float4 uv_rect;       // xy = u0/v0, zw = u1/v1
    float4 panel_rect;    // xy = center_x, center_y, zw = half_w, half_h (px)
    float4 shape_params;  // x = corner_radius, y = shape_kind (0=rect, 1=pill, 2=circle), z = frost (0..1), w = backdrop_blur_px
    float4 optical_a;     // x = refraction, y = edge_reach, z = edge_width, w = dispersion
    float4 optical_b;     // x = body, y = absorption, z = tint, w = tint_light (0=dark neutral, 1=light neutral)
    float4 rim_params;    // x = rim, y = reflection, z = highlight, w = echo
    float4 hair_params;   // x = hairline, y = hair_width, z = opacity, w = shadow_alpha
    float4 light_press;   // xy = light_dir, z = pressure (0..1), w = pressure_axis_y
};

Texture2D scene_tex      : register(t0);
SamplerState samp_point  : register(s0);
SamplerState samp_linear : register(s1);

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

static const float FROST_PREBLUR_SCALE = 0.05;
static const float PRESS_SQUASH = 0.85;
static const float CAPTURE_REACH_SCALE = 1.24;

float sdRoundBox(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float softMax(float a, float b, float k) {
    return 0.5 * (a + b + sqrt((a - b) * (a - b) + k * k)) - k * 0.5;
}

float sdRoundBoxSoft(float2 p, float2 b, float r, float k) {
    float2 q = abs(p) - b + r;
    return min(softMax(q.x, q.y, k), 0.0) + length(max(q, 0.0)) - r;
}

float shapeSdf(float2 pt, float2 center, float2 halfSize, int kind, float rad) {
    float2 p = pt - center;
    float minH = min(halfSize.x, halfSize.y);
    if (kind == 0) return sdRoundBox(p, halfSize, min(rad, minH));
    if (kind == 1) return sdRoundBox(p, halfSize, minH);
    return length(p) - minH;
}

float shapeField(float2 pt, float2 center, float2 halfSize, int kind, float rad) {
    float2 p = pt - center;
    float minH = min(halfSize.x, halfSize.y);
    float k = clamp(minH * 0.08, 1.5, 12.0);
    if (kind == 0) return sdRoundBoxSoft(p, halfSize, min(rad, minH), k);
    if (kind == 1) return sdRoundBoxSoft(p, halfSize, minH, k);
    return length(p) - minH;
}

float2 opticalNormal(float2 pt, float2 center, float2 halfSize, int kind, float2 sdfNormal) {
    float2 p = pt - center;
    float2 hs = max(halfSize, float2(1.0, 1.0));
    if (kind == 0) {
        float2 q = p / hs;
        float2 g = float2(
            (q.x >= 0.0 ? 1.0 : -1.0) * pow(abs(q.x), 5.0) / hs.x,
            (q.y >= 0.0 ? 1.0 : -1.0) * pow(abs(q.y), 5.0) / hs.y
        );
        return normalize(g + sdfNormal * 0.0001);
    }
    if (kind == 1) {
        float2 closest;
        if (hs.x >= hs.y) {
            float seg = max(hs.x - hs.y, 0.0);
            closest = float2(clamp(p.x, -seg, seg), 0.0);
        } else {
            float seg = max(hs.y - hs.x, 0.0);
            closest = float2(0.0, clamp(p.y, -seg, seg));
        }
        return normalize(p - closest + sdfNormal * 0.0001);
    }
    return normalize(p + sdfNormal * 0.0001);
}

// D3D11 B8G8R8A8_UNORM scene_tex is already display-referred sRGB -> direct SampleLevel!
float3 backdropLod(float2 uv, float lod) {
    float maxMip = max(viewport_size.z, 0.0);
    return scene_tex.SampleLevel(
        samp_linear,
        clamp(uv, float2(0.001, 0.001), float2(0.999, 0.999)),
        clamp(lod, 0.0, maxMip)
    ).rgb;
}

float footprintLod(float2 uv, float2 res) {
    float2 dx = ddx(uv) * res;
    float2 dy = ddy(uv) * res;
    return 0.5 * log2(max(max(dot(dx, dx), dot(dy, dy)), 1e-8));
}

float3 softBackdrop(float2 uv, float radius, float2 res) {
    float lod = log2(max(radius * 0.9, 1.0));
    float2 r = float2(max(radius * 0.42, 0.35), max(radius * 0.42, 0.35)) / res;
    float2 center = clamp(uv, float2(0.001, 0.001), float2(0.999, 0.999));
    float3 c = backdropLod(center, lod) * 0.44;
    c += backdropLod(center + float2(r.x, 0.0), lod) * 0.14;
    c += backdropLod(center - float2(r.x, 0.0), lod) * 0.14;
    c += backdropLod(center + float2(0.0, r.y), lod) * 0.14;
    c += backdropLod(center - float2(0.0, r.y), lod) * 0.14;
    return c;
}

float3 preBlurredBackdrop(float2 uv, float radius, float footprint, float2 res) {
    if (radius <= 0.001) return backdropLod(uv, footprint);
    float lod = max(log2(max(radius * 0.9, 1e-3)), footprint);
    float2 r = float2(radius * 0.42, radius * 0.42) / res;
    float2 center = clamp(uv, float2(0.001, 0.001), float2(0.999, 0.999));
    float3 c = backdropLod(center, lod) * 0.44;
    c += backdropLod(center + float2(r.x, 0.0), lod) * 0.14;
    c += backdropLod(center - float2(r.x, 0.0), lod) * 0.14;
    c += backdropLod(center + float2(0.0, r.y), lod) * 0.14;
    c += backdropLod(center - float2(0.0, r.y), lod) * 0.14;
    return c;
}

float luminance(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

float3 interfaceColor(float2 pt, float2 normal, float preBlur, float2 res) {
    float radius = max(2.0, preBlur);
    float3 outsideColor = softBackdrop((pt + normal * 1.8) / res, radius, res);
    float3 insideColor = softBackdrop((pt - normal * 1.8) / res, radius, res);
    float outsideVal = max(outsideColor.r, max(outsideColor.g, outsideColor.b));
    float insideVal = max(insideColor.r, max(insideColor.g, insideColor.b));
    float outsideLight = max(luminance(outsideColor), outsideVal * 0.72);
    float insideLight = max(luminance(insideColor), insideVal * 0.72);
    float ifaceLight = outsideLight * 0.68 + insideLight * 0.32;
    float darkLine = smoothstep(0.40, 0.61, ifaceLight);
    return lerp(float3(0.92, 0.93, 0.96), float3(0.014, 0.013, 0.018), darkLine);
}

float4 main(PSIn input) : SV_TARGET {
    float surfaceOpacity = saturate(hair_params.z);
    if (surfaceOpacity <= 0.002) {
        discard;
    }

    float2 res = max(viewport_size.xy, float2(1.0, 1.0));
    float dpr = max(viewport_size.w, 1.0);
    float2 pt = input.pos.xy;
    float2 center = panel_rect.xy;
    float2 halfSize = max(panel_rect.zw, float2(1.0, 1.0));
    float rad = shape_params.x;
    int kind = (int)(shape_params.y + 0.5);
    float uFrost = saturate(shape_params.z);
    float uBackdropBlur = max(shape_params.w, 0.0);

    float uRefraction = optical_a.x;
    float uEdgeReach = optical_a.y;
    float uEdgeWidth = optical_a.z;
    float uDispersion = optical_a.w;

    float uBody = optical_b.x;
    float uAbsorption = optical_b.y;
    float uTint = optical_b.z;
    float uTintLight = saturate(optical_b.w);

    float uRim = rim_params.x;
    float uReflection = rim_params.y;
    float uHighlight = rim_params.z;
    float uEcho = rim_params.w;

    float uHairline = hair_params.x;
    float uHairWidth = hair_params.y;
    float shadowStrength = hair_params.w;

    float chosenD = shapeSdf(pt, center, halfSize, kind, rad);
    float edgeAA = max(fwidth(chosenD), 0.72);

    // Subtle soft ambient drop shadow outside the glass capsule (never muddy)
    float shadowD = shapeSdf(pt - float2(0.0, 4.0 * dpr), center, halfSize, kind, rad);
    float shadowA = shadowStrength * exp(-max(shadowD, 0.0) / (9.0 * dpr)) * smoothstep(26.0 * dpr, 0.0, max(shadowD, 0.0));

    // Evaluate derivatives in uniform control flow BEFORE early branch
    float minHalf = min(halfSize.x, halfSize.y);
    float e = 1.35;
    float dx = shapeField(pt + float2(e, 0.0), center, halfSize, kind, rad)
             - shapeField(pt - float2(e, 0.0), center, halfSize, kind, rad);
    float dy = shapeField(pt + float2(0.0, e), center, halfSize, kind, rad)
             - shapeField(pt - float2(0.0, e), center, halfSize, kind, rad);
    float2 normal = normalize(float2(dx, dy) + float2(0.0001, 0.0001));

    float depth = saturate(-chosenD / max(12.0, minHalf * 0.62));
    float refractionSupport = max(14.0, minHalf * 0.50);
    float edgeCurve = pow(1.0 - smoothstep(0.0, refractionSupport, -chosenD), 2.2);
    float2 local = (pt - center) / max(halfSize, float2(1.0, 1.0));

    float edgeDepth = max(-chosenD, 0.0);
    float causticSupport = max(8.0, minHalf * uEdgeWidth);
    float captureX = saturate(edgeDepth / causticSupport);
    float causticT = 1.0 - smoothstep(0.0, causticSupport, edgeDepth);
    float causticShade = causticT * causticT * (3.0 - 2.0 * causticT);
    float captureProfile = pow(1.0 - captureX, 1.64);
    float refractionX = saturate(edgeDepth / refractionSupport);
    float refractionProfile = pow(1.0 - refractionX, 2.2);

    float opticalNormalMix = smoothstep(0.12, 0.55, captureX);
    float2 bendNormal = normalize(lerp(normal, opticalNormal(pt, center, halfSize, kind, normal), opticalNormalMix));
    float2 inward = -bendNormal;

    float captureDistance = uEdgeReach * minHalf * 2.0 * CAPTURE_REACH_SCALE * captureProfile;
    float shallowRefraction = uRefraction * refractionProfile * 0.32;
    float2 lensShift = inward * (shallowRefraction + captureDistance);
    lensShift += -local * (uRefraction * 0.035) * smoothstep(0.16, 0.92, depth);

    // Liquid swell / pressed squash (used by Layer-1 sliding Category Tab Lens!)
    float pressure = saturate(light_press.z);
    float pressDepth = saturate(edgeDepth / max(minHalf, 1.0));
    lensShift *= 1.0 - pressure * 0.35;
    float2 pressAxes = float2(0.68, saturate(light_press.w));
    lensShift += normal * pressAxes * (PRESS_SQUASH * minHalf * pressure * pressDepth * (1.0 - pressDepth));

    float2 chromaShift = bendNormal * uDispersion * (0.32 + edgeCurve * 0.95);
    float2 uvR = (pt + lensShift * (1.0 + uDispersion * 0.009) + chromaShift) / res;
    float2 uvG = (pt + lensShift) / res;
    float2 uvB = (pt + lensShift * (1.0 - uDispersion * 0.011) - chromaShift) / res;

    float causticBlur = min(0.7 + 1.13 * dpr, 0.7 + captureDistance * 0.026);
    float frostRadius = uFrost * minHalf * 2.0 * FROST_PREBLUR_SCALE;
    float preBlur = sqrt(frostRadius * frostRadius + uBackdropBlur * uBackdropBlur);

    float lodR = footprintLod(uvR, res);
    float lodG = footprintLod(uvG, res);
    float lodB = footprintLod(uvB, res);
    float2 echoUv = (pt - normal * 11.0) / res;
    float echoLod = footprintLod(echoUv, res);

    if (chosenD > 2.1) {
        if (shadowA <= 0.002) {
            discard;
        }
        return float4(0.0, 0.0, 0.0, shadowA * surfaceOpacity);
    }

    float3 sr = preBlurredBackdrop(uvR, preBlur, lodR, res);
    float3 sg = preBlurredBackdrop(uvG, preBlur, lodG, res);
    float3 sb = preBlurredBackdrop(uvB, preBlur, lodB, res);

    float causticMix = causticShade * 0.18;
    if (causticMix > 0.001 && causticBlur > preBlur) {
        sr = lerp(sr, softBackdrop(uvR, causticBlur, res), causticMix);
        sg = lerp(sg, softBackdrop(uvG, causticBlur, res), causticMix);
        sb = lerp(sb, softBackdrop(uvB, causticBlur, res), causticMix);
    }
    float3 transmitted = float3(sr.r, sg.g, sb.b);

    // Pure neutral optical glass body & Beer-Lambert optical path absorption (ZERO fake blue tint!)
    float transmittedLum = luminance(transmitted);
    float3 bodyTarget = lerp(float3(0.030, 0.031, 0.038), float3(0.94, 0.95, 0.97), smoothstep(0.58, 0.82, transmittedLum));
    transmitted = lerp(transmitted, bodyTarget, clamp(uBody * (0.034 + edgeCurve * 0.012), 0.0, 0.11));
    float lum2 = luminance(transmitted);
    transmitted = lerp(float3(lum2, lum2, lum2), transmitted, 1.0 - uBody * 0.045);

    float opticalPath = 0.26 + sqrt(depth) * 0.74;
    transmitted *= exp(-float3(0.018, 0.011, 0.004) * opticalPath * 2.4 * uAbsorption);

    float3 tintTarget = lerp(float3(0.098, 0.106, 0.122), float3(0.975, 0.970, 0.955), uTintLight);
    float tintOpacity = smoothstep(0.0, 1.45, uTint) * 0.84;
    transmitted = lerp(transmitted, tintTarget, tintOpacity * (0.88 + depth * 0.12));

    // Adaptive rim reflection, tight 136-deg corner specular catchlight & subtle internal echo
    float mask = 1.0 - smoothstep(0.0, 1.35, chosenD);
    float thinRim = exp(-pow((chosenD + 0.65) / 1.4, 2.0));
    float innerRim = exp(-pow((chosenD + 6.2) / 3.8, 2.0));
    float fresnel = pow(saturate(edgeCurve), 0.72);
    float2 lightDir = normalize(light_press.xy + float2(0.0001, 0.0001));
    float key = pow(max(dot(normal, lightDir), 0.0), 7.0) * fresnel;
    float opposite = pow(max(dot(normal, -lightDir), 0.0), 5.0) * innerRim;
    float3 color = transmitted;

    float rimMix = clamp((thinRim * 0.42 + innerRim * 0.18 + fresnel * 0.10) * uRim * uReflection, 0.0, 0.72);
    if (rimMix > 0.0005) {
        float3 reflected = softBackdrop((pt + normal * (8.0 + uRefraction * 0.17)) / res, max(5.2, preBlur), res);
        float3 adaptiveRim = reflected * 1.45 + float3(0.06, 0.035, 0.08);
        adaptiveRim = lerp(adaptiveRim, float3(0.96, 0.97, 1.0), 0.24);
        adaptiveRim = lerp(adaptiveRim, float3(0.035, 0.025, 0.045), smoothstep(0.78, 0.98, luminance(reflected)) * 0.48);
        color = lerp(color, adaptiveRim, rimMix);
    }
    color += float3(1.0, 0.88, 0.96) * key * 0.30 * uRim * uHighlight;
    color *= 1.0 - opposite * 0.12 * uRim;

    float echoMix = exp(-pow((chosenD + 11.0) / 5.5, 2.0)) * 0.075 * uRim * uEcho;
    if (echoMix > 0.0005) {
        float3 echoColor = preBlurredBackdrop(echoUv, preBlur, echoLod, res);
        color = lerp(color, echoColor * 1.12, echoMix);
    }

    // Razor-thin sub-pixel adaptive hairline (0.74px) + corner-only white specular arc
    float lineWidth = lerp(0.34, 1.08, saturate(uHairWidth));
    float strokeDistance = abs(chosenD + 0.10) - lineWidth * 0.5;
    float hairline = 1.0 - smoothstep(-edgeAA * 0.72, edgeAA * 0.72, strokeDistance);
    float hairAlpha = saturate(hairline * uHairline * (0.22 + uRim * 0.20));
    float3 hairColor = float3(0.0, 0.0, 0.0);
    if (hairAlpha > 0.0001) {
        hairColor = interfaceColor(pt, normal, preBlur, res);
        float hairHighlight = clamp(key * uHighlight * 2.5 * (0.65 + uRim * 0.60), 0.0, 0.96);
        hairColor = lerp(hairColor, float3(0.985, 0.99, 1.0), hairHighlight);
    }

    color = saturate(color);
    float alpha = hairAlpha + mask * (1.0 - hairAlpha);
    float3 premul = hairColor * hairAlpha + color * mask * (1.0 - hairAlpha);

    // Premultiplied composition with clean soft ambient shadow behind the capsule
    float finalAlpha = (alpha + shadowA * (1.0 - alpha)) * surfaceOpacity;
    return float4(premul * surfaceOpacity, finalAlpha);
}
