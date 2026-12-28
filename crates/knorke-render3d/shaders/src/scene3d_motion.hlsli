// How far a pixel moves (`Options3d::motion_blur`): the one rule for what stands in the world and for what moves by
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
};

// In the map of the ways: nothing here moves by itself.
static const float kNobody = 10000.0;

// Where a point of this view's space was in the last one. Over any length, so that the sky needs no case of its own.
float3 Then(float4 p)
{
    return float3(dot(Turn[0], p), dot(Turn[1], p), dot(Turn[2], p));
}

// The way pixel `at` moves while the shutter is open, in pixels; `then`: where it was, over its view depth now.
float2 Way(float2 at, float3 then)
{
    if (then.z < 0.05) {
        return 0.0;
    }
    float2 way = Last.w * (at - Last.xy - Last.z * float2(then.x, -then.y) / then.z);
    float l = length(way);
    return l > Streak.x ? way * (Streak.x / l) : way;
}

#endif
