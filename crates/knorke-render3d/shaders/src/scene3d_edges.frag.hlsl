// `Options3d::smooth_edges`: an edge that runs in steps over the pixel grid gets the mixed pixels in between. After the
// idea of FXAA 3.11 (Timothy Lottes, NVIDIA 2011): walk along the edge to both ends of the step, then read the picture
// moved towards the other side by as much as the true edge covers there. Brightness is taken on the root of the linear
// light, about as the eye sees it; what it mixes is linear.
#include "scene3d_lens.hlsli"

// Contrast from which on a pixel is an edge: this much, and this share of the brightest around it.
static const float kLeast = 0.04;
static const float kShare = 0.125;
// How much of a lone pixel or a thin line is taken away, 0..1.
static const float kLone = 0.5;
// How far the walk goes from step to step, in pixels.
static const int kSteps = 11;
static const float kStride[kSteps] = { 1.0, 1.0, 1.0, 1.0, 1.5, 2.0, 2.0, 2.0, 4.0, 8.0, 8.0 };

float Bright(float3 c)
{
    return sqrt(max(dot(c, kLuma), 0.0));
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    uint w, h;
    Picture.GetDimensions(w, h);
    int2 p = int2(position.xy), last = int2(w, h) - 1;
    float3 own = Picture.Load(int3(p, 0)).rgb;
    // the pixel and its eight neighbours, [y + 1][x + 1]
    float b[3][3];
    [unroll] for (int k = 0; k < 9; k++) {
        int2 q = clamp(p + int2(k % 3, k / 3) - 1, 0, last);
        b[k / 3][k % 3] = Bright(Picture.Load(int3(q, 0)).rgb);
    }
    float m = b[1][1], n = b[0][1], s = b[2][1], west = b[1][0], e = b[1][2];
    float high = max(m, max(max(n, s), max(west, e))), low = min(m, min(min(n, s), min(west, e)));
    float contrast = high - low;
    if (contrast < max(kLeast, high * kShare)) {
        return float4(own, 1.0);
    }

    // which way the edge runs
    float corners = b[0][0] + b[0][2] + b[2][0] + b[2][2];
    float rows = abs(b[0][0] + b[2][0] - 2.0 * west) + 2.0 * abs(n + s - 2.0 * m) + abs(b[0][2] + b[2][2] - 2.0 * e);
    float columns = abs(b[0][0] + b[0][2] - 2.0 * n) + 2.0 * abs(west + e - 2.0 * m) + abs(b[2][0] + b[2][2] - 2.0 * s);
    bool level = rows >= columns;

    // the side of the pixel the edge lies on
    float before = level ? n : west, behind = level ? s : e;
    float gradient = max(abs(before - m), abs(behind - m));
    float2 across = level ? float2(0.0, 1.0) : float2(1.0, 0.0);
    across *= abs(before - m) >= abs(behind - m) ? -1.0 : 1.0;
    float2 along = level ? float2(1.0, 0.0) : float2(0.0, 1.0);

    // between the two rows a tap mixes both; it changes where the edge steps aside
    float2 px = 1.0 / float2(w, h);
    float2 seam = position.xy + 0.5 * across;
    float mixed = Bright(Picture.SampleLevel(PictureLinear, seam * px, 0).rgb);
    float2 far = 0.0;   // pixels to the end, back and ahead
    float2 change = 0.0;
    [unroll] for (int side = 0; side < 2; side++) {
        float2 way = side == 0 ? -along : along;
        for (int i = 0; i < kSteps; i++) {
            far[side] += kStride[i];
            change[side] = Bright(Picture.SampleLevel(PictureLinear, (seam + far[side] * way) * px, 0).rgb) - mixed;
            if (abs(change[side]) >= 0.25 * gradient) {
                break;
            }
        }
    }
    // at the nearer end the edge has moved half a pixel, in its middle not at all; only the pixels on the side it
    // moves away from take from the other
    float nearer = min(far.x, far.y);
    float end = far.x < far.y ? change.x : change.y;
    bool over = (end < 0.0) != (m < mixed);
    float by = over ? 0.5 - nearer / (far.x + far.y) : 0.0;

    // what stands out from all around it is smaller than a pixel
    float lone = saturate(abs((2.0 * (n + s + west + e) + corners) / 12.0 - m) / contrast);
    lone = lone * lone * (3.0 - 2.0 * lone);
    by = max(by, lone * lone * kLone);
    return float4(Picture.SampleLevel(PictureLinear, (position.xy + by * across) * px, 0).rgb, 1.0);
}
