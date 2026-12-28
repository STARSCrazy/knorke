// How far a pixel moves (`Options3d::motion_blur`, `Options3d::temporal`): the one rule for what stands in the world and for what moves by
// itself.
#ifndef KNORKE_SCENE3D_MOTION_HLSLI
#define KNORKE_SCENE3D_MOTION_HLSLI

#ifndef MOTION_REGISTER
#define MOTION_REGISTER register(b0, space3)
#endif

// `MotionUniform` of knorke-render3d (look.rs).
cbuffer Motion : MOTION_REGISTER
{
    float4 Turn[3]; // the last view's axes in this view; w: how far the eye has moved along each
    float4 Lens;    // cx, cy, focal, near
    float4 Last;    // cx, cy, focal of the last view; w: share of the way the shutter is open for, 0 = no motion
    float4 Streak;  // longest streak, side of a tile (pixels)
    float4 Raster;  // how the scene is drawn: shifted by xy (its pixels), in z of the size; w: 1 = something moved by itself
};

// In the map of the ways: nothing here moves by itself.
static const float kNobody = 10000.0;

// Where a point of this view's space was in the last one. Over any length, so that the sky needs no case of its own.
float3 Then(float4 p)
{
    return float3(dot(Turn[0], p), dot(Turn[1], p), dot(Turn[2], p));
}

// `way`, but no longer than the longest streak.
float2 Bounded(float2 way)
{
    float l = length(way);
    return l > Streak.x ? way * (Streak.x / l) : way;
}

// The way pixel `at` moves while the shutter is open, in pixels; `then`: where it was, over its view depth now.
float2 Way(float2 at, float3 then)
{
    if (then.z < 0.05) {
        return 0.0;
    }
    return Bounded(Last.w * (at - Last.xy - Last.z * float2(then.x, -then.y) / then.z));
}

// Where what stands in the world at pixel `at` with depth d (0 = the sky) was, for `Way`.
float3 ThenAt(float2 at, float d)
{
    return Then(float4((at.x - Lens.x) / Lens.z, (Lens.y - at.y) / Lens.z, 1.0, d / Lens.w));
}

// Its way.
float2 Stands(float2 at, float d)
{
    return Way(at, ThenAt(at, d));
}

#endif
