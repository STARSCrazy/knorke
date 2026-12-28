// Bounced light (`Options3d::bounce`): what the surfaces the picture shows send on to those near them, at a quarter of
// the width and height. Each texel looks along eight rays, spread over the half sphere above its pixel as a matte face
// takes light from it, for the first thing in the frame's depth buffer, and takes the colour the opaque picture has
// there. That picture is without bounced light, so none goes round in circles. The rays turn from texel to texel and from
// frame to frame; four fifths of a texel are what the last frame had there, found again by the last view and the depth.
// scene3d_relight.frag.hlsl spreads the texels over the pixels.
// rgb: the light; w: the view depth of the pixel it was taken at, 0 = none.
#define SCENE3D_SURFACE t3
#include "scene3d_relight.hlsli"
#include "scene3d_bounce.hlsli"

Texture2D<float4> Picture : register(t1, space2);
SamplerState PicturePoint : register(s1, space2);
Texture2D<float4> Last : register(t2, space2);
SamplerState LastPoint : register(s2, space2);

cbuffer Gather : register(b2, space3)
{
    // the last frame's view, as ViewUniform
    float4 LastEye;
    float4 LastRight;
    float4 LastUp;
    float4 LastForward;
    float4 LastProj;
    float4 Rays; // how far they reach (world units), number of the frame, 1 = there is a last frame
};

static const int kRays = 8;
static const int kSteps = 24;
static const float kKeep = 0.8;

// The light the last frame had at the point pos of the world; w: 0 = it did not see it.
float4 Before(float3 pos)
{
    float3 v = pos - LastEye.xyz;
    float z = dot(v, LastForward.xyz);
    if (Rays.z == 0.0 || z <= LastProj.w) {
        return 0.0;
    }
    float2 at = float2(LastProj.x + dot(v, LastRight.xyz) / z * LastProj.z, LastProj.y - dot(v, LastUp.xyz) / z * LastProj.z);
    at = (at - 0.5 - float2(kOff, kOff)) / float(kScale);
    int2 t = int2(floor(at));
    float2 part = at - float2(t);
    int2 size = int2(ceil(Reach.zw / float(kScale)));
    float4 sum = 0.0;
    for (int k = 0; k < 4; k++) {
        int2 o = int2(k & 1, k >> 1);
        int2 q = t + o;
        if (any(q < 0) || any(q >= size)) {
            continue;
        }
        float4 c = Last.Load(int3(q, 0));
        float2 w = lerp(1.0 - part, part, float2(o));
        sum += float4(c.rgb, 1.0) * (w.x * w.y * float(abs(c.w - z) < 0.05 * z));
    }
    return sum.w > 0.01 ? float4(sum.rgb / sum.w, 1.0) : 0.0;
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 texel = int2(position.xy);
    int2 p = min(texel * kScale + kOff, int2(Reach.zw) - 1);
    Spot s;
    if (!SpotAt(p, s)) {
        return 0.0;
    }
    float3 side = normalize(cross(s.n, abs(s.n.y) < 0.9 ? float3(0.0, 1.0, 0.0) : float3(1.0, 0.0, 0.0)));
    float3 other = cross(s.n, side);
    // an even spread over sixteen texels and the frames
    float j = float(kBayer4[texel.y & 3][texel.x & 3]) + 16.0 * Rays.y;
    float3 turn = frac((j + 0.5) * float3(0.8191725, 0.6710436, 0.5497005));
    float3 light = 0.0;
    for (int k = 0; k < kRays; k++) {
        float out2 = (float(k) + turn.x) / float(kRays);
        float a = 6.2831853 * frac(float(k) * 0.618034 + turn.y);
        float3 l = (side * cos(a) + other * sin(a)) * sqrt(out2) + s.n * sqrt(1.0 - out2);
        int2 q;
        float met = Meet(p, s, l, Rays.x, kSteps, frac(turn.z + float(k) * 0.7548777), q);
        if (met > 0.0) {
            // only the side the eye sees is known; the ray meets another one: a thing in the way, dark
            float3 n = FromWorld(Surface.Load(int3(q, 0)).xyz);
            n *= dot(n, Place(q, 1.0)) > 0.0 ? -1.0 : 1.0;
            if (dot(n, l) < 0.0) {
                // without the fog before it, which is no light of the surface
                float fog = FogShare(DepthAt(q));
                float3 c = Picture.Load(int3(q, 0)).rgb - Shade.rgb * fog;
                light += max(c, 0.0) / max(1.0 - fog, 0.01) * met;
            }
        }
    }
    light /= float(kRays);
    float4 last = Before(s.pos);
    return float4(lerp(light, last.rgb, kKeep * last.w), s.at.z);
}
