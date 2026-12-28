// How far each pixel of a mesh that moved by itself goes, in pixels.
#include "scene3d_motion.hlsli"

Texture2D<float> Z : register(t0, space2);
SamplerState ZPoint : register(s0, space2);

float2 main(float3 then : TEXCOORD0, float4 position : SV_Position) : SV_Target0
{
    // only where the picture shows this very surface: not behind others, and not in the holes of its texture
    float d = Z.Load(int3(position.xy, 0));
    if (abs(position.z - d) > 1e-4 * d) {
        discard;
    }
    // near / depth is the view depth
    return Way((position.xy - Raster.xy) / Raster.z, then * (position.z / Lens.w));
}
