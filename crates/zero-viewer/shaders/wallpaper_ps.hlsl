Texture2D wp_tex        : register(t0);
SamplerState samp_linear : register(s1);

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float4 main(PSIn input) : SV_TARGET {
    float3 rgb = wp_tex.Sample(samp_linear, input.uv).rgb;
    return float4(rgb, 1.0);
}
