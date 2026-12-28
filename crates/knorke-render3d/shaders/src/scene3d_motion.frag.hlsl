// Blur of a moving camera (`Options3d::motion_blur`). Everything counts as standing in the world: a pixel's depth and
// the last frame's view say where it was then.
Texture2D<float4> Picture : register(t0, space2);
SamplerState PictureLinear : register(s0, space2);
Texture2D<float> Z : register(t1, space2);
SamplerState ZPoint : register(s1, space2);

// `MotionUniform` of knorke-render3d (look.rs).
cbuffer Motion : register(b0, space3)
{
    float4 Turn[3]; // the last view's axes in this view; w: how far the eye has moved along each
    float4 Lens;    // cx, cy, focal, near
    float4 Last;    // cx, cy, focal of the last view; w: share of the way the shutter is open for, 0 = no motion
};

static const int kMost = 24;
// Longest streak as a share of the picture's height.
static const float kLongest = 0.09;

// The way pixel `at` of depth d (0 = the sky) moves while the shutter is open, in pixels.
float2 Way(float2 at, float d, float longest)
{
    // the place over its view depth, so that the sky needs no case of its own
    float4 ray = float4((at.x - Lens.x) / Lens.z, (Lens.y - at.y) / Lens.z, 1.0, d / Lens.w);
    float3 then = float3(dot(Turn[0], ray), dot(Turn[1], ray), dot(Turn[2], ray));
    if (then.z < 0.05) {
        return 0.0;
    }
    float2 way = Last.w * (at - Last.xy - Last.z * float2(then.x, -then.y) / then.z);
    float l = length(way);
    return l > longest ? way * (longest / l) : way;
}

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
    float2 way = Way(position.xy, d, kLongest * float(h));
    float l = length(way);
    // a camera that stands must not blur by the rounding of its axes
    if (l < 0.5) {
        return float4(own, 1.0);
    }
    int n = min(int(l) + 2, kMost);
    float3 sum = 0.0;
    float say = 0.0;
    for (int k = 0; k < n; k++) {
        float t = (float(k) + 0.5) / float(n) - 0.5;
        float2 at = position.xy + t * way;
        float dq = Z.Load(int3(clamp(int2(at), 0, last), 0));
        // something nearer that does not get as far as here did not pass
        float passed = 1.0;
        if (dq > 1.05 * d) {
            passed = saturate(0.5 * length(Way(at, dq, kLongest * float(h))) - abs(t) * l + 1.0);
        }
        sum += passed * Picture.SampleLevel(PictureLinear, at / float2(w, h), 0).rgb;
        say += passed;
    }
    return float4(say > 0.0 ? sum / say : own, 1.0);
}
