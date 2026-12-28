// Blur of what moves (`Options3d::motion_blur`). What stands in the world tells by its depth and the last frame's view
// where it was then; with MOTION_OWN the map of the ways tells it of what moves by itself.
#include "scene3d_motion.hlsli"

Texture2D<float4> Picture : register(t0, space2);
SamplerState PictureLinear : register(s0, space2);
Texture2D<float> Z : register(t1, space2);
SamplerState ZPoint : register(s1, space2);
#ifdef MOTION_OWN
Texture2D<float2> Ways : register(t2, space2);
SamplerState WaysPoint : register(s2, space2);
Texture2D<float2> Tiles : register(t3, space2);
SamplerState TilesPoint : register(s3, space2);
#endif

static const int kMost = 24;

// The way of what stands in the world at pixel `at` with depth d (0 = the sky).
float2 Stands(float2 at, float d)
{
    return Way(at, Then(float4((at.x - Lens.x) / Lens.z, (Lens.y - at.y) / Lens.z, 1.0, d / Lens.w)));
}

// The picture at `at`, in pixel q of depth dq.
float3 Colour(float2 at, int3 q, float dq, int2 last)
{
#ifdef MOTION_OWN
    // no mixing across the edge of a thing: before a world that streaks a sharp figure would get a glow
    int3 beside = int3(clamp(int2(at + sign(frac(at) - 0.5)), 0, last), 0);
    if (abs(Z.Load(beside) - dq) > 0.02 * dq) {
        return Picture.Load(q).rgb;
    }
#endif
    return Picture.SampleLevel(PictureLinear, at / float2(last + 1), 0).rgb;
}

#ifdef MOTION_OWN
// How much something at depth dq that goes `way` is another thing before one at depth d that goes `own`. Things stand
// on others: no gap in depth is asked for.
float Before(float dq, float2 way, float d, float2 own)
{
    return dq > 0.98 * d ? saturate(2.0 * length(way - own) / max(length(way), 1e-3) - 0.5) : 0.0;
}

// `under` with what passes over pixel p of depth d and way `own` from beside it.
float3 Passing(float2 p, float d, float2 own, float3 under, int2 last)
{
    // The four nearest tiles reach half a tile in every direction, and no streak reaches farther.
    float2 fast = 0.0;
    int2 corner = int2(floor(p / Streak.y - 0.5));
    uint w, h;
    Tiles.GetDimensions(w, h);
    for (int i = 0; i < 4; i++) {
        float2 way = Tiles.Load(int3(clamp(corner + int2(i & 1, i >> 1), 0, int2(w, h) - 1), 0));
        fast = dot(way, way) > dot(fast, fast) ? way : fast;
    }
    float l = length(fast);
    if (l < 0.5) {
        return under;
    }
    int n = min(int(l) + 2, kMost);
    float gap = l / float(n);
    float3 sum = 0.0;
    float share = 0.0;
    for (int k = 0; k < n; k++) {
        float t = (float(k) + 0.5) / float(n) - 0.5;
        float2 at = p + t * fast;
        int3 q = int3(clamp(int2(at), 0, last), 0);
        float2 way = Ways.Load(q);
        if (way.x >= kNobody) {
            continue;
        }
        float speed = length(way);
        // a slow thing beside a fast one must not fall between two samples
        float reach = max(speed, 2.0 * gap);
        float passed = saturate(0.5 * reach - abs(t) * l + 0.5) * saturate(2.0 * speed - 1.0);
        // what goes across this line does not come by here
        float along = dot(way, fast) / max(speed * l, 1e-3);
        float dq = Z.Load(q);
        passed *= along * along * Before(dq, way, d, own) * gap / reach;
        sum += passed * Colour(at, q, dq, last);
        share += passed;
    }
    return share > 0.0 ? lerp(under, sum / share, min(share, 1.0)) : under;
}
#endif

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float3 own = Picture.Load(int3(p, 0)).rgb;
    if (Last.w == 0.0) {
        return float4(own, 1.0);
    }
    uint w, h;
    Picture.GetDimensions(w, h);
    int2 last = int2(w, h) - 1;
    float d = Z.Load(int3(p, 0));
    float2 way = Stands(position.xy, d);
#ifdef MOTION_OWN
    float2 moved = Ways.Load(int3(p, 0));
    way = moved.x < kNobody ? moved : way;
#endif
    float l = length(way);
    float3 mean = own;
    // a camera that stands must not blur by the rounding of its axes
    if (l >= 0.5) {
        int n = min(int(l) + 2, kMost);
        float3 sum = 0.0;
        float say = 0.0;
        for (int k = 0; k < n; k++) {
            float t = (float(k) + 0.5) / float(n) - 0.5;
            float2 at = position.xy + t * way;
            int3 q = int3(clamp(int2(at), 0, last), 0);
            float dq = Z.Load(q);
            float2 there = Stands(at, dq);
            float passed = 1.0;
#ifdef MOTION_OWN
            moved = Ways.Load(q);
            if (moved.x < kNobody) {
                there = moved;
                // `Passing` has it
                passed -= Before(dq, moved, d, way);
            }
#endif
            // something nearer that does not get as far as here did not pass
            if (dq > 1.05 * d) {
                passed *= saturate(0.5 * length(there) - abs(t) * l + 1.0);
            }
            sum += passed * Colour(at, q, dq, last);
            say += passed;
        }
        mean = say > 0.0 ? sum / say : own;
    }
#ifdef MOTION_OWN
    mean = Passing(position.xy, d, way, mean, last);
#endif
    return float4(mean, 1.0);
}
