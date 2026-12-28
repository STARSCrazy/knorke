// What the programs share that light a pixel of the finished opaque picture once more (contact shadows, bounced light,
// relight): its place in the world out of the depth buffer, the way its face looks as the opaque programs wrote it, and
// the sun and the frame's lamps on it.
#ifndef KNORKE_SCENE3D_RELIGHT_HLSLI
#define KNORKE_SCENE3D_RELIGHT_HLSLI

#define SCENE3D_FRAGMENT
#define SCENE3D_SMOOTH // for RoundSunShadow
#define SCENE3D_LAMPS
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#include "scene3d_ambient.hlsli"

// The second target of the opaque programs (OpaqueOut).
Texture2D<float4> Surface : register(SCENE3D_SURFACE, space2);

// A pixel's point and its normal, in view space (x right, y up, z into the picture) and in the world.
struct Spot
{
    bool round; // of a mesh with a normal per vertex
    bool board; // of a billboard, which faces every lamp
    float3 at;
    float3 n;
    float3 pos;
    float3 normal;
};

float3 ToWorld(float3 v)
{
    return LightRight.xyz * v.x + LightUp.xyz * v.y + LightForward.xyz * v.z;
}

float3 FromWorld(float3 v)
{
    return float3(dot(v, LightRight.xyz), dot(v, LightUp.xyz), dot(v, LightForward.xyz));
}

// What pixel p shows; false for nothing and for what shines of itself (Shining).
bool SpotAt(int2 p, out Spot s)
{
    s = (Spot)0;
    float z = Deep(DepthAt(p));
    float4 surface = Surface.Load(int3(p, 0));
    float mark = dot(surface.xyz, surface.xyz);
    if (z <= 0.0 || surface.w == 0.0 || mark > 2.0) {
        return false;
    }
    s.board = mark < 0.5;
    surface.xyz *= s.board ? 2.0 : 1.0;
    s.at = Place(p, z);
    s.pos = LightEye.xyz + ToWorld(s.at);
    s.round = surface.w < 0.0;
    // towards the eye, as SurfaceLight turns it
    float3 ray = normalize(ToWorld(s.at));
    float away = dot(surface.xyz, ray);
    s.normal = surface.xyz;
    if (away > 0.0) {
        s.normal = s.round ? Normalized(s.normal - ray * away) : -s.normal;
    }
    s.n = FromWorld(s.normal);
    return true;
}

// The light of the sun on the spot of pixel `position`, past its shadow map.
float3 SunOn(float4 position, Spot s)
{
    float ndl = SunDir.w != 0.0 ? -dot(s.normal, SunDir.xyz) : 0.0;
    if (ndl <= 0.0) {
        return 0.0;
    }
    Round = s.normal;
    return SunLight(s.pos) * (ndl * (s.round ? RoundSunShadow(s.pos) : SunShadow(position, s.pos, s.normal, ndl)));
}

// The light of a lamp on the spot before any shadow; `to` leads from the spot to the lamp, d far, ndl = n.l. The light
// channels of what the pixel shows are not known: it counts as lit by all of them.
float3 LampLight(Lamp lamp, Spot s, out float3 to, out float d, out float ndl)
{
    to = 0.0;
    d = 0.0;
    ndl = 0.0;
    if (!Reaches(lamp.at, s.pos)) {
        return 0.0;
    }
    float share = LampReach(lamp, s.pos, to, d);
    if (share <= 0.0) {
        return 0.0;
    }
    ndl = s.board ? 1.0 : saturate(dot(s.normal, to) / d);
    float falls = ndl;
    if (IsPanel(lamp)) {
        float seen = PanelShare(lamp, to, d);
        falls = seen <= 0.0 ? 0.0 : s.board ? seen / (1.0 + 0.5 * seen) : max(dot(PanelLight(lamp, to, s.normal), s.normal), 0.0);
    }
    return lamp.color.rgb * MaskShare(lamp, to) * (share * falls);
}

// How strong a light is: by its brightest channel, as the light levels count.
float Strength(float3 light)
{
    return max(light.r, max(light.g, light.b));
}

// A thing is taken to be this deep behind what the picture shows of it, as a share of the reach. What stands farther
// before a ray lets it by.
static const float kDeep = 0.5;

// Walks from the spot of pixel p through the frame's depth buffer in the unit direction l, up to `far` away, in so many
// steps, short ones first; `first` (0..1) is where in its step each sample lies. How much what it meets counts,
// 0 = it meets nothing: less towards the end of the way and at the picture's edge, beyond which nothing is known. q is
// the pixel that shows it.
float Meet(int2 p, Spot s, float3 l, float far, int steps, float first, out int2 q)
{
    q = p;
    if (dot(s.n, l) <= 0.0) {
        return 0.0;
    }
    if (l.z < 0.0) {
        far = min(far, 0.9 * (s.at.z - Proj.w) / -l.z); // the ray ends before the eye
    }
    float3 end = s.at + l * far;
    // x, y and 1 / depth change evenly over the picture
    float3 a = float3(float2(p) + 0.5, 1.0 / s.at.z);
    float3 b = float3(Proj.x + end.x * Proj.z / end.z, Proj.y - end.y * Proj.z / end.z, 1.0 / end.z);
    float pixels = length(b.xy - a.xy);
    if (!(far > 0.0) || pixels < 1.0) {
        return 0.0;
    }
    for (int k = 0; k < steps; k++) {
        float t = (float(k) + first) / float(steps);
        float3 r = lerp(a, b, max(t * t, 1.0 / pixels));
        q = int2(floor(r.xy));
        float z = Deep(DepthAt(q));
        float behind = 1.0 / r.z - z;
        float3 v = Place(q, z) - s.at;
        // clearly above the spot's own face and by more than a pixel, or the face and the flat sides of a round thing
        // would shade themselves
        if (z > 0.0 && behind > 0.0 && behind < kDeep * far && dot(v, s.n) > max(s.at.z / Proj.z, 0.1 * length(v))) {
            float gone = length(float3((r.x - Proj.x) / Proj.z, (Proj.y - r.y) / Proj.z, 1.0) / r.z - s.at) / far;
            float2 edge = saturate(20.0 * min(r.xy, Reach.zw - r.xy) / Reach.zw);
            return saturate(3.0 - 3.0 * gone) * edge.x * edge.y;
        }
    }
    return 0.0;
}

#endif
