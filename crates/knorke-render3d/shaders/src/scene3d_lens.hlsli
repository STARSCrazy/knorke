// What the lens programs share (`Exposure` and `Focus` of look.rs).
#ifndef KNORKE_SCENE3D_LENS_HLSLI
#define KNORKE_SCENE3D_LENS_HLSLI

// The finished picture.
Texture2D<float4> Picture : register(t0, space2);
SamplerState PictureLinear : register(s0, space2);

// The frame's depth buffer: near / view depth, 0 = nothing drawn.
Texture2D<float> Z : register(t1, space2);
SamplerState ZPoint : register(s1, space2);

// `LensUniform` of knorke-render3d (look.rs).
cbuffer Lens : register(b0, space3)
{
    float4 Sharp; // near plane, distance up to which all is sharp, blur of what is far behind it (pixels, 0 = off),
                  // distance from which on all is sharp (0 = what is near is sharp too)
    float4 Meter; // width and height of the picture (pixels), share of the way the exposure goes this frame, grain (0 = none)
    float4 Aim;   // brightness aimed at, smallest and largest factor; w: 1 = exposure on
    float4 Rim;   // how dark the corners are (0 = as they are), pixels a side of a grain, number of the grain's picture,
                  // pixels red and blue are off green in the corners (0 = none)
    float4 On;    // 1 = flare, 1 = colour table
};

static const float3 kLuma = float3(0.2126, 0.7152, 0.0722);

// How far a point at pixel p before the sharp part spreads, in pixels.
float SpreadNear(int2 p)
{
    return Sharp.z * saturate(Sharp.w * Z.Load(int3(p, 0)) / Sharp.x - 1.0);
}

// Whether something that spreads so far lies in the blurred front, 0..1; the step is a pixel wide.
float InFront(float spread)
{
    return saturate(spread - 0.5);
}

// Tap k of n: a spiral that is closer in the middle, so that small spreads get their share of taps too.
float2 Spiral(int k, int n)
{
    float a = 2.3999632 * float(k);
    return (float(k) + 0.5) / float(n) * float2(cos(a), sin(a));
}

#endif
