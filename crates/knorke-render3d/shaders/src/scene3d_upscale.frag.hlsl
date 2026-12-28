// Upscaling, first of two passes: each pixel of the target from the twelve texels around it, by a filter that is
// stretched along the edge that runs there and never leaves the range of the four nearest.
#include "scene3d_upscale.hlsli"

float Luma(float3 c)
{
    return 0.5 * c.r + c.g + 0.5 * c.b;
}

// Adds what the texel c and its neighbours above, left, right and below say of the edge, for the share w.
void Lean(inout float2 way, inout float edge, float w, float a, float b, float c, float d, float e)
{
    float2 change = float2(d - b, e - a);
    // 1 on a slope, 0 where c stands out from both sides
    float2 steep = float2(max(abs(d - c), abs(c - b)), max(abs(e - c), abs(c - a)));
    float2 even = saturate(abs(change) / max(steep, 1e-6));
    way += change * w;
    edge += dot(even * even, w.xx);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    float2 at = position.xy * Size.xy / Size.zw - 0.5;
    int2 p = int2(floor(at));
    float2 f = at - float2(p);
    //      b c
    //    e f g h
    //    i j k l
    //      n o
    static const int2 kAt[12] = { int2(0, -1), int2(1, -1), int2(-1, 0), int2(0, 0), int2(1, 0), int2(2, 0),
        int2(-1, 1), int2(0, 1), int2(1, 1), int2(2, 1), int2(0, 2), int2(1, 2) };
    float3 c[12];
    float l[12];
    [unroll] for (int k = 0; k < 12; k++) {
        c[k] = Texel(p + kAt[k], Size.xy);
        l[k] = Luma(c[k]);
    }

    float2 way = 0.0;
    float edge = 0.0;
    Lean(way, edge, (1.0 - f.x) * (1.0 - f.y), l[0], l[2], l[3], l[4], l[7]);
    Lean(way, edge, f.x * (1.0 - f.y), l[1], l[3], l[4], l[5], l[8]);
    Lean(way, edge, (1.0 - f.x) * f.y, l[3], l[6], l[7], l[8], l[10]);
    Lean(way, edge, f.x * f.y, l[4], l[7], l[8], l[9], l[11]);
    float far = dot(way, way);
    way = far < 1.0 / 32768.0 ? float2(1.0, 0.0) : way / sqrt(far);
    edge = 0.25 * edge * edge;
    // narrower across the edge, longer along it, the more so the clearer it is; on a slant up to the root of 2 more
    float slant = 1.0 / max(abs(way.x), abs(way.y));
    float2 scale = float2(1.0 + (slant - 1.0) * edge, 1.0 - 0.5 * edge);
    // Lanczos 2 without its sine; on edges with a smaller negative lobe
    float lobe = 0.5 - 0.29 * edge;
    float reach = 1.0 / lobe;

    float3 sum = 0.0;
    float say = 0.0;
    [unroll] for (int t = 0; t < 12; t++) {
        float2 off = float2(kAt[t]) - f;
        float2 v = float2(dot(off, way), dot(off, float2(-way.y, way.x))) * scale;
        float d = min(dot(v, v), reach);
        float base = 0.4 * d - 1.0, window = lobe * d - 1.0;
        float w = (1.5625 * base * base - 0.5625) * window * window;
        sum += w * c[t];
        say += w;
    }
    float3 low = min(min(c[3], c[4]), min(c[7], c[8])), high = max(max(c[3], c[4]), max(c[7], c[8]));
    float3 o = clamp(sum / say, low, high);
    return float4(o * o, 1.0);
}
