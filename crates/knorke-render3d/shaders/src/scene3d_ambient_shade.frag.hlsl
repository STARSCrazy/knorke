// Ambient occlusion (3D-3 C10), second pass: lays the shade over the opaque picture, drawn with alpha blending into
// its RGB. A pixel takes the mean of what is shut off from the 4 x 4 pixels around it, one of each of the sixteen
// directions of scene3d_ambient_occlusion.frag and each by its say, leaving out those on another surface. The shade
// covers the picture by that share: with black, and under fog with the fog's share of the picture's colour at that
// depth, which is what the fog would have laid over the darker surface.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_ambient.hlsli"

// r: the share of the light shut off along each pixel's line; g: the say of that line in the mean.
Texture2D<float4> Shut : register(t1, space2);
SamplerState ShutPoint : register(s1, space2);

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float d;
    float4 on[4];
    if (!OnFace(p, d, on)) {
        return 0.0;
    }
    float shut = 0.0, say = 0.0;
    for (int b = 0; b < 4; b++) {
        float2 uv = float2(p + kBlocks[b]) / Reach.zw;
        float4 weight = on[b] * Shut.GatherGreen(ShutPoint, uv);
        shut += dot(weight, Shut.GatherRed(ShutPoint, uv));
        say += dot(weight, 1.0);
    }
    // nothing shut: the picture stays as it is, bit for bit
    return float4(Shade.rgb * FogShare(d), say > 0.0 ? Reach.y * shut / say : 0.0);
}
