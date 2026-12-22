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

// The 4 x 4 pixels from two before the pixel to one after it, as four blocks of 2 x 2: the pixel whose corner each
// block meets at, from the pixel.
static const int2 kBlocks[4] = { int2(-1, -1), int2(1, -1), int2(-1, 1), int2(1, 1) };

// How the depth buffer's value changes a pixel along one axis, across the face of a pixel of value d. The value
// changes evenly across a flat face; of the neighbours before and after, the nearer in depth lies on the face.
// 0 = nothing drawn there.
float Slope(float before, float after, float d)
{
    if (before <= 0.0 || after <= 0.0) {
        return before > 0.0 ? d - before : after > 0.0 ? after - d : 0.0;
    }
    return abs(after - d) < abs(d - before) ? after - d : d - before;
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float4 depth[4];
    for (int b = 0; b < 4; b++) {
        depth[b] = DepthsAt(p + kBlocks[b]);
    }
    // the pixel itself is the upper left of the last block
    float d = depth[3].w;
    if (d <= 0.0) {
        return 0.0;
    }
    float gx = Slope(depth[2].z, depth[3].z, d);
    float gy = Slope(depth[1].x, depth[3].x, d);
    float shut = 0.0, say = 0.0;
    for (int b = 0; b < 4; b++) {
        float2 corner = float2(kBlocks[b]);
        // on the pixel's face: within 1 % of where the face lies there (the pixel itself always is)
        float4 face = d + gx * (corner.x + kAcross) + gy * (corner.y + kDown);
        float4 on = step(abs(depth[b] - face), 0.01 * d) * float4(depth[b] > 0.0);
        float2 uv = float2(p + kBlocks[b]) / Reach.zw;
        float4 weight = on * Shut.GatherGreen(ShutPoint, uv);
        shut += dot(weight, Shut.GatherRed(ShutPoint, uv));
        say += dot(weight, 1.0);
    }
    float z = Proj.w / d;
    float fogged = Shade.w != 0.0 ? saturate((z - Fog.x) / (Fog.y - Fog.x)) * (1.0 - Fog.z) : 0.0;
    // nothing shut: the picture stays as it is, bit for bit
    return float4(Shade.rgb * fogged, say > 0.0 ? Reach.y * shut / say : 0.0);
}
