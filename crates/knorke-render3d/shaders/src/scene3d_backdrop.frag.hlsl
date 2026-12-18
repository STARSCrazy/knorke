// Backdrop layers behind all geometry without light (3D-2 C4): knorke-render backdrop.rs `composite` over the
// background colour, back to front, for every pixel; the opaque geometry drawn after it covers it. With the look
// (3D-3 C5) as shade.rs: the sky gradient over the background, the sky tint on it and on layers with BACKDROP_TINT
// (lighting only), the fog colour mix at fog_min on layers with BACKDROP_FOG, then the grade. The angles come from
// the GPU's asin and atan2, so band edges may move by a pixel.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b1
#include "scene3d_look.hlsli"

// `BackLayer` of knorke-render3d (backdrop.rs).
struct BackLayer
{
    uint4 a;  // kind (0 band, 1 spot), texture id, flags, blend
    float4 b; // band: azimuth, elevation, height (radians), repeats; spot: x0, y0, scale, width (int bits)
    float4 c; // band: du, dv, 1 = scrolls; spot: height (int bits); alpha
};

STORAGE_BUFFER(BackLayer, Layers, t3, space2);

cbuffer Backdrop : register(b0, space3)
{
    float4 Right;      // xyz
    float4 Up;         // xyz
    float4 Forward;    // xyz
    float4 Proj;       // cx, cy, focal (pixels), unused
    float4 Background; // linear rgb
    uint4 Count;       // x: layers
};

static const float kTau = 6.28318548; // f32 TAU

OpaqueOut main(float4 position : SV_Position)
{
    int x = int(position.x);
    int y = int(position.y);
    // View::ray, then the band mapping's angles
    precise float sx = (float(x) + 0.5 - Proj.x) / Proj.z;
    precise float sy = (Proj.y - (float(y) + 0.5)) / Proj.z;
    precise float3 d = Forward.xyz + Right.xyz * sx + Up.xyz * sy;
    precise float len = sqrt(d.x * d.x + d.y * d.y + d.z * d.z);
    precise float3 n = len > 0.0 ? d * (1.0 / len) : float3(0.0, 0.0, 0.0);
    float e = asin(n.y);
    float az = atan2(n.x, -n.z);
    float3 c = Background.rgb;
    if (Sky.w > 0.0) {
        // Look::sky: smoothstep from the horizon up to the gradient height
        precise float t = saturate(n.y / Sky.w);
        precise float st = t * t * (3.0 - 2.0 * t);
        precise float3 g = c + (Sky.rgb - c) * st;
        c = g;
    }
    bool tint = LookOn.y != 0u;
    if (tint) {
        c = c * SkyTint.rgb;
    }
    for (uint k = 0u; k < Count.x; k++) {
        BackLayer l = STORAGE_LOAD(BackLayer, Layers, k);
        uint flags = l.a.z;
        uint4 info = TextureInfo(l.a.y);
        uint texel;
        if (l.a.x == 0u) {
            precise float v = 1.0 - (e - l.b.y) / l.b.z;
            if ((v < 0.0 && (flags & 1u) == 0u) || (v >= 1.0 && (flags & 2u) == 0u) || isnan(v)) {
                continue;
            }
            v = clamp(v, 0.0, 0.9999);
            precise float u = (az - l.b.x) / kTau * l.b.w;
            if (l.c.z != 0.0) {
                u = u + l.c.x;
                v = v + l.c.y;
            }
            texel = Sample(info, float2(u, v), true);
        } else {
            int s = asint(l.b.z);
            int w = asint(l.b.w);
            int h = asint(l.c.x);
            int dx = x - asint(l.b.x);
            int dy = y - asint(l.b.y);
            if (dx < 0 || dy < 0 || dx >= w * s || dy >= h * s) {
                continue;
            }
            texel = TexelAt(info, dx / s, dy / s);
        }
        uint blend = l.a.w;
        float alpha;
        if (blend == 1u || blend == 2u) {
            // step_alpha: 1/8 steps
            precise float t = l.c.w * float(texel >> 24) / 255.0;
            alpha = isnan(t) || t <= 0.0 ? 0.0 : RoundAway(min(t, 1.0) * 8.0) / 8.0;
        } else {
            alpha = (texel >> 24) >= 128u || (flags & 0x80000000u) != 0u ? 1.0 : 0.0;
        }
        if (alpha <= 0.0) {
            continue;
        }
        float3 v = Decoded(texel);
        if (tint && (flags & 4u) != 0u) {
            v = v * SkyTint.rgb;
        }
        if (FogColor.w != 0.0 && (flags & 8u) != 0u) {
            precise float3 fv = v * Fog.z + FogColor.rgb * (1.0 - Fog.z);
            v = fv;
        }
        if (blend == 2u) {
            c = c + v * alpha;
        } else if (alpha >= 1.0) {
            c = v;
        } else {
            c = c * (1.0 - alpha) + v * alpha;
        }
    }
    // nothing drawn for the outlines: depth 0
    OpaqueOut o;
    o.color = float4(Grade(c), 1.0);
    o.surface = float4(0.0, 0.0, 0.0, 0.0);
    return o;
}
