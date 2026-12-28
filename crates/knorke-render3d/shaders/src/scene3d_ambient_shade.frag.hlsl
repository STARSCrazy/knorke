// Ambient occlusion (3D-3 C10), second pass: lays the shade over the opaque picture, drawn with alpha blending into
// its RGB. The shade covers the picture by that share: with black, and under fog with the fog's share of the picture's
// colour at that depth, which is what the fog would have laid over the darker surface.
#define SCENE3D_FRAGMENT
#define SCENE3D_SHUT t1
#define SCENE3D_SHUT_POINT s1
#include "scene3d.hlsli"
#include "scene3d_ambient.hlsli"

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float3 face;
    float4 on[4];
    if (!OnFace(p, face, on)) {
        return 0.0;
    }
    // nothing shut: the picture stays as it is, bit for bit
    return float4(Shade.rgb * FogShare(face.x), ShutOff(p, face, on));
}
