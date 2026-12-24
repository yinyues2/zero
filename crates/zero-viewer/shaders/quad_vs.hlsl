cbuffer ViewCB : register(b0) {
    float4 viewport_size; // xy = viewport width/height, z = mip_level / corner_radius, w = unused / opacity
    float4 quad_rect;     // xy = top-left in pixels, zw = width/height in pixels
    float4 uv_rect;       // xy = u0/v0, zw = u1/v1 (clipped visible sub-UV)
    float4 tex_params;    // xy = tex width/height at mip, z = effective scale, w = mode
    float4 bg_color;      // rgb = canvas backdrop, a = mode
    float4 uv_clamp;      // xy = tile u0/v0, zw = tile u1/v1 (true tile clamp bounds)
};

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

VSOut main(uint vid : SV_VertexID) {
    // Fullscreen/tile triangle strip: 0=(0,0), 1=(1,0), 2=(0,1), 3=(1,1)
    float2 corner = float2((vid & 1) ? 1.0 : 0.0, (vid & 2) ? 1.0 : 0.0);
    float2 px = quad_rect.xy + corner * quad_rect.zw;

    float2 ndc;
    ndc.x = (px.x / viewport_size.x) * 2.0 - 1.0;
    ndc.y = 1.0 - (px.y / viewport_size.y) * 2.0;

    VSOut o;
    o.pos = float4(ndc, 0.0, 1.0);
    o.uv = lerp(uv_rect.xy, uv_rect.zw, corner);
    return o;
}
