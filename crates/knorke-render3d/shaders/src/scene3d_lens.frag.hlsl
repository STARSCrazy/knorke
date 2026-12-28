// The lens (`Exposure` and `Focus` of look.rs), last pass: the finished picture, blurred where it lies behind what
// is in focus and covered by the blurred front of scene3d_near.frag, its colours apart towards the corners (`Film`), and
// the flare of scene3d_flare_glass.frag over it; times the factor scene3d_meter.frag found; then the dark corners and
// the grain of `Film`, and what the colour table makes of it.
#define SCENE3D_LUT t5
#include "scene3d_lens.hlsli"
#include "scene3d_lut.hlsli"

Texture2D<float4> Met : register(t2, space2);
SamplerState MetPoint : register(s2, space2);
Texture2D<float4> Front : register(t3, space2);
SamplerState FrontLinear : register(s3, space2);
Texture2D<float4> Glare : register(t4, space2);
SamplerState GlareLinear : register(s4, space2);

static const int kTaps = 48;

// How far a point at pixel p spreads, in pixels: as with a real lens, more the farther behind the sharp part, to a
// limit.
float Spread(int2 p)
{
    return Sharp.z * saturate(1.0 - Sharp.y * Z.Load(int3(p, 0)) / Sharp.x);
}

// The picture at pixel q, red from `apart` pixels farther on and blue from as many before.
float3 Seen(int2 q, float2 apart)
{
    float3 c = Picture.Load(int3(q, 0)).rgb;
    if (Rim.w > 0.0) {
        float2 at = float2(q) + 0.5;
        c.r = Picture.SampleLevel(PictureLinear, (at + apart) / Meter.xy, 0).r;
        c.b = Picture.SampleLevel(PictureLinear, (at - apart) / Meter.xy, 0).b;
    }
    return c;
}

// The blurred front at a place of the picture in pixels.
float4 FrontAt(float2 at)
{
    uint w, h;
    Front.GetDimensions(w, h);
    return Front.SampleLevel(FrontLinear, 0.5 * at / float2(w, h), 0);
}

// What probably lies behind the front at pixel p, which has the colour c and spreads so far: what is around it and
// spreads less, the nearest most. Where there is hardly any it stays c, bit by bit.
float3 Behind(int2 p, float3 c, float spread, float2 apart)
{
    float say = 1.0 / (1.0 + Sharp.z * Sharp.z);
    float3 sum = say * c;
    for (int k = 0; k < kTaps; k++) {
        float2 off = Sharp.z * Spiral(k, kTaps);
        int2 q = clamp(p + int2(round(off)), 0, int2(Meter.xy) - 1);
        float w = saturate(1.0 - SpreadNear(q) / spread) / (1.0 + dot(off, off));
        sum += w * Seen(q, apart);
        say += w;
    }
    return sum / say;
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    // with the square of the way from the middle
    float2 outward = position.xy - 0.5 * Meter.xy;
    float2 apart = Rim.w * length(outward) * outward / dot(0.5 * Meter.xy, 0.5 * Meter.xy);
    float3 c = Seen(p, apart);
    float wide = Sharp.z > 0.0 ? Spread(p) : 0.0;
    if (wide > 0.5) {
        // taps in a sunflower's pattern; what is sharp does not run into the blur behind it
        float say = 1.0;
        for (int k = 1; k < kTaps; k++) {
            float r = wide * sqrt(float(k) / float(kTaps));
            float a = 2.3999632 * float(k);
            int2 q = clamp(p + int2(round(r * float2(cos(a), sin(a)))), 0, int2(Meter.xy) - 1);
            float w = saturate(Spread(q) - r + 1.0);
            c += w * Seen(q, apart);
            say += w;
        }
        c /= say;
    }
    if (Sharp.z * Sharp.w > 0.0) {
        float4 front = FrontAt(position.xy);
        float spread = SpreadNear(p), own = InFront(spread);
        if (own > 0.0 && front.a < 0.999) {
            c = lerp(c, Behind(p, c, spread, apart), own);
        }
        float3 covered = front.a;
        if (Rim.w > 0.0) {
            float4 red = FrontAt(position.xy + apart), blue = FrontAt(position.xy - apart);
            covered.rb = float2(red.a, blue.a);
            front.rb = float2(red.r, blue.b);
        }
        c = c * (1.0 - covered) + front.rgb;
    }
    if (On.x != 0.0) {
        uint w, h;
        Glare.GetDimensions(w, h);
        c += Glare.SampleLevel(GlareLinear, 0.25 * position.xy / float2(w, h), 0).rgb;
    }
    if (Aim.w != 0.0) {
        float e = clamp(Aim.x / exp2(Met.Load(int3(0, 0, 0)).r), Aim.y, Aim.z);
        // brighter: white stays white, and what is near it does not burn out
        c *= e / (1.0 + max(e - 1.0, 0.0) * saturate(max(c.r, max(c.g, c.b))));
    }
    if (Rim.x > 0.0) {
        // 1 in the corners of any picture
        float2 off = (position.xy / Meter.xy - 0.5) * 1.41421356;
        c *= 1.0 - Rim.x * smoothstep(0.3, 1.0, length(off));
    }
    if (Meter.w > 0.0) {
        // on the root of the light, about as the eye sees it
        uint3 g = uint3(uint2(position.xy / Rim.y), uint(Rim.z));
        uint h = ((g.x * 1597334677u) ^ (g.y * 3812015801u) ^ (g.z * 2798796415u)) * 747796405u + 2891336453u;
        h = ((h >> ((h >> 28) + 4u)) ^ h) * 277803737u;
        float grain = float(((h >> 22) ^ h) & 0xffffffu) / 16777216.0 - 0.5;
        float3 seen = max(sqrt(max(c, 0.0)) + Meter.w * grain, 0.0);
        c = seen * seen;
    }
    if (On.y != 0.0) {
        c = Graded(c);
    }
    return float4(c, 1.0);
}
