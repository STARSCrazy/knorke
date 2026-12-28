// A mesh that moved by itself, into the map of the ways: where each vertex is, and where it was in the last frame.
#define MOTION_REGISTER register(b1, space1)
#include "scene3d.hlsli"
#include "storage.hlsli"
#include "scene3d_motion.hlsli"

// `MeshVertex` of knorke-render3d (renderer.rs).
struct MeshVertex
{
    float4 a; // x, y, z, u
    float4 b;
};

STORAGE_BUFFER(MeshVertex, Vertices, t0, space0);
STORAGE_BUFFER(MeshVertex, Before, t1, space0);

struct WaysOut
{
    float3 then : TEXCOORD0;
    float4 position : SV_Position;
};

WaysOut main(uint vertexId : SV_VertexID)
{
    MeshVertex now = STORAGE_LOAD(MeshVertex, Vertices, vertexId);
    MeshVertex before = STORAGE_LOAD(MeshVertex, Before, vertexId);
    WaysOut o;
    o.then = Then(float4(ToView(before.a.xyz), 1.0));
    o.position = ClipPosition(ToView(now.a.xyz));
    return o;
}
