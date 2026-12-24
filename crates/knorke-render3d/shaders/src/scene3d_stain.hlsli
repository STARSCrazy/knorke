// What the two stain programs share (`Stain` of knorke-scene3d).
#ifndef KNORKE_SCENE3D_STAIN_HLSLI
#define KNORKE_SCENE3D_STAIN_HLSLI

#include "storage.hlsli"

// `GpuStain` of knorke-render3d (renderer/stains.rs).
struct GpuStain
{
    float4 at;     // middle, radius
    float4 normal; // normal, radius / depth - 1 (0 = a ball)
    float4 color;  // linear rgb, share of the radius that fades
    float4 more;   // how ragged, towards the sun (0 = no sun)
    float4 along;  // drawn out to both sides, how deep it is pressed in
};

struct StainOut
{
    nointerpolation uint id : TEXCOORD0;
    float4 position : SV_Position;
};

#endif
