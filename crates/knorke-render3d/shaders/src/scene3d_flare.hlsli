// What the flare programs share (`Flare` of look.rs). Their maps are a quarter as wide and high as the picture.
#ifndef KNORKE_SCENE3D_FLARE_HLSLI
#define KNORKE_SCENE3D_FLARE_HLSLI

// The picture, or the map the pass before wrote.
Texture2D<float4> From : register(t0, space2);
SamplerState FromLinear : register(s0, space2);

// `FlareUniform` of knorke-render3d (look.rs) and a row of renderer/flare.rs.
cbuffer Flare : register(b0, space3)
{
    float4 Parts; // threshold, strength of glow, ghosts and halo
    float4 Glass; // strength of the dirt, width of the picture over its height
    float4 Along; // direction of the spread, in texels
};

float2 FromSize()
{
    uint w, h;
    From.GetDimensions(w, h);
    return float2(w, h);
}

#endif
