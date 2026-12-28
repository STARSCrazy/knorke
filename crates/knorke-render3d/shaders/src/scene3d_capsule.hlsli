// Capsule shadows (`Capsule` of knorke-scene3d): how much a round limb shuts off of the light around and of the sun, by
// formula and so without noise.
#ifndef KNORKE_SCENE3D_CAPSULE_HLSLI
#define KNORKE_SCENE3D_CAPSULE_HLSLI

#include "storage.hlsli"

// `GpuCapsule` of knorke-render3d (renderer/relight.rs).
struct GpuCapsule
{
    float4 a; // one end, radius
    float4 b; // the other end, how much the sun's shadow spreads
};

// Shade below this does not count, so that a capsule ends somewhere without an edge.
static const float kFaint = 0.004;

// The integral behind AroundLimb: of (up + lean * x) / (dd + x^2)^2 over x.
float Rod(float x, float up, float lean, float dd)
{
    float d = sqrt(dd);
    float at = dd + x * x;
    return up * (x / (2.0 * dd * at) + atan(x / d) / (2.0 * dd * d)) - lean / (2.0 * at);
}

// The part of the light around that a ball of radius r takes from a face with the normal n, its middle at v from it.
float AroundBall(float3 v, float3 n, float r)
{
    float d = max(length(v), r);
    return r * r * max(dot(v, n), 0.0) / (d * d * d);
}

// The same for a capsule from v along the unit vector u, `far` long: a thin rod seen from the face, cut off where it
// sinks below it, and half a ball for each end. Exact for a ball and for a long rod, both above the face.
float AroundLimb(float3 v, float3 u, float far, float3 n, float r)
{
    float from = dot(v, u);
    float3 foot = v - u * from; // the point of the axis next to the face lies at x = 0
    float dd = max(dot(foot, foot), r * r);
    float up = dot(foot, n), lean = dot(u, n);
    float lo = from, hi = from + far;
    if (lean > 1e-4) {
        lo = max(lo, -up / lean);
    } else if (lean < -1e-4) {
        hi = min(hi, -up / lean);
    } else if (up <= 0.0) {
        hi = lo;
    }
    float rod = hi > lo ? Rod(hi, up, lean, dd) - Rod(lo, up, lean, dd) : 0.0;
    return rod * (2.0 / 3.14159265) * r * sqrt(dd) + 0.5 * (AroundBall(v, n, r) + AroundBall(v + u * far, n, r));
}

// The share of a band `wide` to both sides of 0 that lies before x, as of a round disc.
float DiscTo(float x, float wide)
{
    return smoothstep(-1.0, 1.0, x / wide);
}

// The share of the sun, a disc in the unit direction l that spreads by `soft` per unit of way, that a capsule from v to
// v + limb covers.
float SunLimb(float3 v, float3 limb, float3 l, float r, float soft)
{
    float vl = dot(v, l), bl = dot(limb, l);
    // where on the capsule it is next to the ray, and how far along the ray that is
    float square = dot(limb, limb) - bl * bl;
    float s = square > 1e-8 ? saturate((vl * bl - dot(v, limb)) / square) : 0.5;
    float t = vl + s * bl;
    if (t <= 0.0) {
        return 0.0;
    }
    float wide = max(soft * t, 0.2 * r);
    // as the sun sees it: a strip from a to b
    float3 a = v - l * vl;
    float3 b = a + limb - l * bl;
    float3 way = b - a;
    float far = length(way);
    float3 e = far > 1e-4 ? way / far : normalize(cross(l, abs(l.y) < 0.9 ? float3(0.0, 1.0, 0.0) : float3(1.0, 0.0, 0.0)));
    float beside = dot(a, cross(l, e)), first = dot(a, e);
    float cover = (DiscTo(beside + r, wide) - DiscTo(beside - r, wide))
        * (DiscTo(first + far + r, wide) - DiscTo(first - r, wide));
    // a small thing covers no more of the disc than its own area
    return min(cover, r * (3.14159265 * r + 2.0 * far) / (3.14159265 * wide * wide));
}

// What the capsule leaves of the light around (x) and of the sun (y) at pos with the normal n; l = the unit way to the
// sun, 0 = there is none.
float2 PastCapsule(GpuCapsule c, float3 pos, float3 n, float3 l)
{
    float3 v = c.a.xyz - pos;
    float3 limb = c.b.xyz - c.a.xyz;
    float r = c.a.w;
    float far = length(limb);
    float3 u = far > 0.0 ? limb / far : 0.0;
    // the point of the axis next to pos
    float3 q = v + u * clamp(-dot(v, u), 0.0, far);
    float dd = dot(q, q);
    float2 left = 1.0;
    if (dd * kFaint < r * (r + 0.64 * far)) {
        left.x = 1.0 - saturate(AroundLimb(v, u, far, n, r) - kFaint);
    }
    if (c.b.w > 0.0 && dot(n, l) > 0.0) {
        float cover = saturate(SunLimb(v, limb, l, r, c.b.w) - kFaint);
        // the skin of the limb itself lies around the capsule and looks away from it
        float d = max(sqrt(dd), 1e-6);
        float own = saturate(-4.0 * dot(q, n) / d) * saturate(4.0 - 2.5 * d / r);
        left.y = 1.0 - cover * (1.0 - own);
    }
    return left;
}

#endif
