// Mist in the light (`Mist` of look.rs), first of two passes: how much of the picture behind it the mist hides and
// what it shows instead, for one pixel in 4 x 4. The ray from the eye to the surface is walked in steps; at each the
// sun and the lamps light the mist through the same shadow maps as the surfaces, so a pillar cuts a dark bar into
// their beams. Steps are short near the eye and start a little further on in each pixel of a 4 x 4 block;
// scene3d_mist_lay.frag takes the mean of a block.
// rgb: the colour of the mist; a: the share it hides.
#define SCENE3D_FRAGMENT
#define SCENE3D_SUN_SHADOW
#define SCENE3D_SUN_MAP t1
#define SCENE3D_CUBE_MAP t2
#define SCENE3D_INFOS t3
#define SCENE3D_POOL t4
#define SCENE3D_SRGB t5
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#include "scene3d_mist.hlsli"

static const int kSteps = 32;

#ifdef SCENE3D_FOGS
#define MAX_FOGS 32
struct FogBank
{
    float4 at;    // its middle; w: 1 = round, 0 = a box
    float4 per;   // 1 / half its size; w: share of that over which it thins out
    float4 color; // linear; w: light lost per world unit
    float4 glow;  // light it gives itself
};

// `FogUniform` of knorke-render3d (look.rs).
cbuffer Fogs : register(b3, space3)
{
    uint4 FogCount;
    FogBank Banks[MAX_FOGS];
};

// The view depths between which the ray is in the bank or its box, x > y if it misses it.
float2 Within(FogBank bank, float3 ray)
{
    float3 o = (LightEye.xyz - bank.at.xyz) * bank.per.xyz;
    float3 d = ray * bank.per.xyz;
    if (bank.at.w > 0.0) {
        float a = dot(d, d), b = dot(o, d);
        float s = b * b - a * (dot(o, o) - 1.0);
        return s <= 0.0 ? float2(1.0, 0.0) : float2(-b - sqrt(s), -b + sqrt(s)) / a;
    }
    // a hair of slant: no side is met head on
    d += select(abs(d) < 1e-9, 1e-9, 0.0);
    float3 one = (-1.0 - o) / d, two = (1.0 - o) / d;
    float3 near = min(one, two), far = max(one, two);
    return float2(max(near.x, max(near.y, near.z)), min(far.x, min(far.y, far.z)));
}

// How much of a bank there is at `pos`, 1 but for its soft edge.
float ShareOf(FogBank bank, float3 pos)
{
    float3 p = abs((pos - bank.at.xyz) * bank.per.xyz);
    float edge = 1.0 - bank.per.w;
    if (bank.at.w > 0.0) {
        return 1.0 - smoothstep(edge, 1.0, length(p));
    }
    float3 s = 1.0 - smoothstep(edge, 1.0, p);
    return s.x * s.y * s.z;
}
#endif

// The share of light on its way along `to` that small drops send on along `out` (Henyey and Greenstein, "Diffuse
// Radiation in the Galaxy", 1941), 1 = as if they sent it everywhere alike.
float Onward(float3 to, float3 on)
{
    float g = Grain.z;
    float a = 1.0 + g * g - 2.0 * g * dot(to, on);
    return (1.0 - g * g) / (a * sqrt(a));
}

// A number from 0 to 1 for a cell; the same again after 256 cells, where the drift starts over.
float Cell(int3 c)
{
    uint3 u = uint3(c & 255);
    uint h = (u.x | (u.y << 8) | (u.z << 16)) * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28) + 4u)) ^ h) * 277803737u;
    return float(((h >> 22) ^ h) & 0xffffffu) / 16777216.0;
}

float Smoothly(float3 p)
{
    int3 c = int3(floor(p));
    float3 f = p - floor(p);
    f = f * f * (3.0 - 2.0 * f);
    float4 x;
    for (int k = 0; k < 4; k++) {
        int3 at = c + int3(0, k & 1, k >> 1);
        x[k] = lerp(Cell(at), Cell(at + int3(1, 0, 0)), f.x);
    }
    return lerp(lerp(x[0], x[1], f.y), lerp(x[2], x[3], f.y), f.z);
}

// How thick the mist is at `pos`, 1 on average: patches half as high as wide, with smaller ones in them.
float Uneven(float3 pos)
{
    float3 p = pos * float3(1.0, 2.0, 1.0) * Patch.x - Patches.xyz;
    float n = (2.0 * Smoothly(p) + Smoothly(2.0 * p + 0.5)) / 3.0;
    return 1.0 + Patches.w * (2.0 * smoothstep(0.3, 0.7, n) - 1.0);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 texel = int2(position.xy);
    int2 q = PixelOf(texel);
    float z = DepthOf(q);
    float3 ray = LightForward.xyz + LightRight.xyz * ((float(q.x) + 0.5 - MistProj.x) / MistProj.z)
        + LightUp.xyz * ((MistProj.y - float(q.y) - 0.5) / MistProj.z);
    float along = length(ray);
    float3 back = -ray / along;
    // light from everywhere: the mean of above and around
    float3 around = Glow.x * (EnvZenith.w != 0.0 ? 0.5 * (EnvZenith.rgb + EnvHorizon.rgb) : Ambient.rgb);
    float sun = 0.25 * Onward(SunDir.xyz, back);
    float first = (float(kBayer4[texel.y & 3][texel.x & 3]) + 0.5) / 16.0;
    float left = 1.0;
    float3 seen = 0.0;
    float from = 0.0;
#ifdef SCENE3D_FOGS
    // only the banks the ray meets, and without mist only the way through them
    uint met[MAX_FOGS];
    uint many = 0u;
    float2 span = float2(z, 0.0);
    for (uint b = 0u; b < FogCount.x; b++) {
        float2 in_ = Within(Banks[b], ray);
        in_ = float2(max(in_.x, 0.0), min(in_.y, z));
        if (in_.x < in_.y) {
            met[many++] = b;
            span = float2(min(span.x, in_.x), max(span.y, in_.y));
        }
    }
    bool misty = Thick.x > 0.0;
    if (misty) {
        span = float2(0.0, max(span.y, min(z, Grain.w)));
    } else if (many == 0u) {
        return 0.0;
    }
    from = span.x;
#endif
    for (int s = 0; s < kSteps; s++) {
        float u = (float(s) + 1.0) / float(kSteps);
#ifdef SCENE3D_FOGS
        float to = span.x + (span.y - span.x) * (misty ? u * u : u);
#else
        float to = z * u * u;
#endif
        float3 pos = LightEye.xyz + ray * lerp(from, to, first);
        float thick = Thick.x * exp(-max(pos.y - Thick.y, 0.0) * Thick.z);
        if (Patches.w > 0.0) {
            thick *= Uneven(pos);
        }
#ifdef SCENE3D_FOGS
        // the mist ends at its reach, amid a step if a bank lies farther
        thick *= saturate((Grain.w - from) / (to - from));
        float3 color = thick;
        float3 glow = 0.0;
        for (uint m = 0u; m < many; m++) {
            FogBank bank = Banks[met[m]];
            float some = bank.color.w * ShareOf(bank, pos);
            if (some > 0.0 && Patches.w > 0.0) {
                some *= Uneven(pos);
            }
            thick += some;
            color += some * bank.color.rgb;
            glow += some * bank.glow.rgb;
        }
        if (thick <= 0.0) {
            from = to;
            continue;
        }
        color /= thick;
        glow /= thick;
#endif
        float passed = exp(-thick * (to - from) * along);
        from = to;
        float3 light = around;
        if (SunDir.w != 0.0) {
            light += SunLight(pos) * sun * (Shadow.x != 0.0 ? SunTap(0u, pos, pos, 0.0, 0.0) : 1.0);
        }
        for (uint k = 0u; k < Counts.x; k++) {
            Lamp lamp = LampAt(k);
            float3 way = lamp.at.xyz - pos;
            float d = length(way);
            float share = LampFalloff(lamp, d) * ConeFactor(lamp, way, d);
            if (lamp.wide.w != 0.0) {
                share *= PanelShare(lamp, way, d);
            }
            if (share > 0.0) {
                share *= lamp.color.w != 0.0 ? CubeTap(pos, pos, lamp.at.xyz, 0.0, 0.0, k) : 1.0;
                light += lamp.color.rgb * MaskShare(lamp, way) * (0.25 * Glow.y * share * Onward(-way / d, back));
            }
        }
#ifdef SCENE3D_FOGS
        light = light * color + glow;
#endif
        seen += light * (left * (1.0 - passed));
        left *= passed;
    }
    float hidden = 1.0 - left;
    return float4(Grade(seen / max(hidden, 1e-6)), hidden);
}
