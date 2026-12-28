// Many frames to one picture (`Options3d::temporal`). The scene is drawn smaller and shifted by a part of a pixel each
// frame, and what a pixel of the full picture holds is the mean of the samples that fell close to it. It is found again
// by the way it moved, and let go where something else stood there or where it no longer fits what the frame shows. Alpha
// counts the samples, so a new pixel learns fast. After the ideas of Karis 2014 ("High-Quality Temporal Supersampling").
#include "scene3d_motion.hlsli"

Texture2D<float4> Picture : register(t0, space2);
SamplerState PicturePoint : register(s0, space2);
Texture2D<float> Z : register(t1, space2);
SamplerState ZPoint : register(s1, space2);
Texture2D<float2> Ways : register(t2, space2);
SamplerState WaysPoint : register(s2, space2);
// What the frame before left behind, as `Kept`.
Texture2D<float4> Light : register(t3, space2);
SamplerState LightLinear : register(s3, space2);
Texture2D<float2> Deep : register(t4, space2);
SamplerState DeepPoint : register(s4, space2);

struct Kept
{
    float4 light : SV_Target0; // linear; a: how many samples it is the mean of
    float2 deep : SV_Target1;  // near / view depth; how far the brightness around here spreads, over the last frames
};

// Samples the mean remembers: about one round of the shifts, whatever the size.
static const float kMost = 16.0;
// The same where the picture moves: each time it is read between its pixels it gets a little softer.
static const float kMoving = 6.0;
// What the blurred guess from the samples all around counts in a pixel that has none of its own.
static const float kGuess = 0.1;
// Half the box a kept colour has to lie in, in standard deviations of the 3 x 3 samples.
static const float kBox = 1.25;
// How much a frame counts in the spread over the last ones, and how many times that is the least width of the box.
static const float kLate = 0.2;
static const float kWide = 2.0;

// Brightness and two colour differences of the root of the light, about as the eye sees it.
float3 Seen(float3 c)
{
    c = sqrt(max(c, 0.0));
    return float3(0.25 * c.r + 0.5 * c.g + 0.25 * c.b, 0.5 * (c.r - c.b), 0.5 * c.g - 0.25 * (c.r + c.b));
}

float3 Lit(float3 s)
{
    float3 c = max(float3(s.x - s.z + s.y, s.x + s.z, s.x - s.z - s.y), 0.0);
    return c * c;
}

// A glint far beyond white must not outshine all other samples of a pixel.
float Say(float3 c)
{
    return 1.0 / max(1.0, dot(c, float3(0.2126, 0.7152, 0.0722)));
}

// The kept light at pixel `at` by Catmull and Rom, which unlike a linear mix does not blur a little more every frame; its
// four corners count next to nothing.
float3 Before(float2 at, float2 size)
{
    float2 mid = floor(at - 0.5) + 0.5;
    float2 f = at - mid;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w = w1 + w2;
    float2 near = (mid + w2 / w) / size, low = (mid - 1.0) / size, high = (mid + 2.0) / size;
    float4 c = float4(Light.SampleLevel(LightLinear, near, 0).rgb, 1.0) * (w.x * w.y);
    c += float4(Light.SampleLevel(LightLinear, float2(near.x, low.y), 0).rgb, 1.0) * (w.x * w0.y);
    c += float4(Light.SampleLevel(LightLinear, float2(low.x, near.y), 0).rgb, 1.0) * (w0.x * w.y);
    c += float4(Light.SampleLevel(LightLinear, float2(high.x, near.y), 0).rgb, 1.0) * (w3.x * w.y);
    c += float4(Light.SampleLevel(LightLinear, float2(near.x, high.y), 0).rgb, 1.0) * (w.x * w3.y);
    // the weights below zero keep it sharp, but beside a window many times brighter than the wall they would draw a
    // black seam
    float3 least = 1e9, most = 0.0;
    [unroll] for (int k = 0; k < 4; k++) {
        int2 t = clamp(int2(mid) + int2(k & 1, k >> 1), 0, int2(size) - 1);
        float3 v = Light.Load(int3(t, 0)).rgb;
        least = min(least, v);
        most = max(most, v);
    }
    return clamp(c.rgb / c.a, 0.8 * least, 1.25 * most);
}

Kept main(float4 position : SV_Position)
{
    uint w, h;
    Picture.GetDimensions(w, h);
    int2 last = int2(w, h) - 1;
    Light.GetDimensions(w, h);
    float2 size = float2(w, h);
    // the pixel's middle among the samples, and the nearest of them
    float2 at = position.xy * Raster.z + Raster.xy;
    int2 q = clamp(int2(at), 0, last);

    float4 own = 0.0, guess = 0.0;
    float fell = 0.0;
    float3 mean = 0.0, square = 0.0;
    float depth = 0.0;
    int2 front = q;
    float nearest = -1.0;
    [unroll] for (int k = 0; k < 9; k++) {
        int2 t = clamp(q + int2(k % 3, k / 3) - 1, 0, last);
        float3 c = max(Picture.Load(int3(t, 0)).rgb, 0.0);
        float z = Z.Load(int3(t, 0));
        depth = k == 4 ? z : depth;
        if (z > nearest) {
            nearest = z;
            front = t;
        }
        float2 off = float2(t) + 0.5 - at;
        float r = dot(off, off);
        // for the mean a kernel about as wide as a pixel of the full picture, for the guess one wider than a sample
        float close = exp(-4.6 * r / (Raster.z * Raster.z));
        fell += close;
        own += float4(c, 1.0) * (Say(c) * close);
        guess += float4(c, 1.0) * (Say(c) * exp(-2.3 * r));
        float3 s = Seen(c);
        mean += s / 9.0;
        square += s * s / 9.0;
    }

    // the outline of a thing moves with the thing: the nearest of the nine samples says where all of this was
    float2 stood = (float2(front) + 0.5 - Raster.xy) / Raster.z;
    float2 way = Stands(stood, nearest);
    bool alive = false;
    if (Raster.w != 0.0) {
        float2 moved = Ways.Load(int3(front, 0));
        alive = moved.x < kNobody;
        way = alive ? moved : way;
    }
    float2 from = position.xy - way;

    // The nine samples may miss what is there: the wire between two of them, the dark tile. What shows again and again
    // widens the box also in the frames without it; an edge that only passes does so little.
    float3 spread = sqrt(max(square - mean * mean, 0.0));
    float late = 0.0;
    bool beside = nearest > 1.1 * depth, known = false;
    if (Last.w != 0.0 && all(from > 0.0) && all(from < size)) {
        float was = depth / max(ThenAt(position.xy, depth).z, 0.05);
        float far = 1.0, near = 0.0;
        [unroll] for (int i = 0; i < 9; i++) {
            int2 t = int2(from) + int2(i % 3, i / 3) - 1;
            float z = Deep.Load(int3(clamp(t, 0, int2(size) - 1), 0)).r;
            far = min(far, z);
            near = max(near, z);
        }
        // something stood before this if all around there was nearer
        known = far <= 1.1 * was;
        beside = beside || near > 1.1 * was;
        late = known ? Deep.Load(int3(from, 0)).g : 0.0;
    }
    late = alive ? 0.0 : lerp(late, spread.x, kLate);
    if (beside) {
        // what goes past because the eye moves would leave its colour here; before the sky it may be anywhere: as if it
        // were 30 units away
        float before = max(2.0 * depth, Lens.w / 30.0);
        late *= saturate(1.0 - 2.0 * length(Stands(position.xy, depth) - Stands(position.xy, before)));
    }

    float3 kept = 0.0;
    float count = 0.0;
    if (known) {
        kept = Before(from, size);
        count = Light.SampleLevel(LightLinear, from / size, 0).a;
        count = min(count, lerp(kMost, kMoving, saturate(2.0 * length(way))));
        float3 box = kBox * max(spread, kWide * late * float3(1.0, 0.5, 0.5)) + 0.002;
        float3 seen = Seen(kept) - mean;
        float3 over = abs(seen) / box;
        float out_ = max(over.x, max(over.y, over.z));
        kept = out_ > 1.0 ? Lit(mean + seen / out_) : kept;
    }

    float unsure = max(kGuess - count, 0.0);
    float say = count * Say(kept);
    float4 sum = float4(kept * say, say) + own + guess * (unsure / guess.a);
    Kept o;
    o.light = float4(sum.rgb / sum.a, min(count + unsure + fell, kMost));
    o.deep = float2(depth, late);
    return o;
}
