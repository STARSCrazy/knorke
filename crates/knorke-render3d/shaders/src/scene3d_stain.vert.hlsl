// Stains: each as the rectangle of the picture its ball may cover, two triangles.
#include "scene3d.hlsli"
#include "scene3d_stain.hlsli"

STORAGE_BUFFER(GpuStain, Stains, t0, space0);

StainOut main(uint vertexId : SV_VertexID)
{
    static const uint kCorner[6] = { 0u, 1u, 3u, 0u, 3u, 2u };
    GpuStain s = STORAGE_LOAD(GpuStain, Stains, vertexId / 6u);
    uint c = kCorner[vertexId % 6u];
    float r = s.at.w * (1.0 + s.more.x) + length(s.along.xyz);
    float3 d = s.at.xyz - Eye.xyz;
    float3 v = float3(dot(d, Right.xyz), -dot(d, Up.xyz), dot(d, Forward.xyz));
    float2 lo = 0.0;
    float2 hi = Target.xy;
    float near = v.z - r;
    if (near > Proj.w) {
        // a ball's cube: its nearer or its farther face reaches out more, by the side it lies on
        float2 a = v.xy - r;
        float2 b = v.xy + r;
        lo = Proj.xy + Proj.z * min(a / near, a / (v.z + r));
        hi = Proj.xy + Proj.z * max(b / near, b / (v.z + r));
    }
    float2 px = float2((c & 1u) != 0u ? hi.x : lo.x, (c & 2u) != 0u ? hi.y : lo.y);
    StainOut o;
    o.id = vertexId / 6u;
    // behind the eye: no triangle
    o.position = v.z + r < Proj.w ? float4(2.0, 2.0, 0.0, 1.0)
                                  : float4(px.x / Target.x * 2.0 - 1.0, 1.0 - px.y / Target.y * 2.0, 0.0, 1.0);
    return o;
}
