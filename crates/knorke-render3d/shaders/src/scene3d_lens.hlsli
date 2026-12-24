// What the two lens programs share (`Exposure` and `Focus` of look.rs).
#ifndef KNORKE_SCENE3D_LENS_HLSLI
#define KNORKE_SCENE3D_LENS_HLSLI

// The finished picture.
Texture2D<float4> Picture : register(t0, space2);
SamplerState PicturePoint : register(s0, space2);

// `LensUniform` of knorke-render3d (look.rs).
cbuffer Lens : register(b0, space3)
{
    float4 Sharp; // near plane, distance up to which all is sharp, blur of what is far behind it (pixels, 0 = off)
    float4 Meter; // width and height of the picture (pixels), share of the way the exposure goes this frame, grain (0 = none)
    float4 Aim;   // brightness aimed at, smallest and largest factor; w: 1 = exposure on
    float4 Rim;   // how dark the corners are (0 = as they are), pixels a side of a grain, number of the grain's picture
};

static const float3 kLuma = float3(0.2126, 0.7152, 0.0722);

#endif
