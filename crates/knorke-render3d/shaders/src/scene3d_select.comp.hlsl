// One candidate per thread. An incomplete split always draws its parent.
// The indirect array keeps stable tree order even across workgroups.
#include "storage.hlsli"

struct Node {
    float4 centre; // world xyz, accumulated geometric error
    float4 extent; // half sizes, optional retained split threshold
    uint4 draw;    // first vertex, count, parent index, both children available
};
STORAGE_BUFFER(Node, Nodes, t0, space0);
RWByteAddressBuffer Commands : register(u0, space1);
cbuffer Selection : register(b0, space2) {
    float4 Eye;     // xyz, pixel threshold
    float4 Right;   // xyz, camera focal length
    float4 Up;      // xyz, candidate count (bits)
    float4 Forward; // xyz, near
    float4 Slopes;  // left, right, top, bottom
#ifdef OCCLUSION
    float4 Screen; // principal point and target dimensions in pixels
#ifndef GPU_DEPTH
    float4 Depth[170]; // 32x16, 16x8, 8x4, 4x2, farthest positive view depth
#endif
#endif
};
#ifdef GPU_DEPTH
STORAGE_BUFFER(float, Pyramid, t1, space0);
#endif

float support(Node n, float3 axis) {
    return dot(n.centre.xyz - Eye.xyz, axis) + dot(n.extent.xyz, abs(axis));
}
bool split(Node n) {
    float z = max(Forward.w, -support(n, -Forward.xyz));
    float threshold = n.extent.w > 0 ? n.extent.w : Eye.w;
    return n.draw.w != 0 && (threshold == 0 || n.centre.w * Right.w > threshold * z);
}

#ifdef OCCLUSION
// Bound all eight corners, including for off-axis projection. Never reject a
// group crossing the near plane. A clear cell has infinite depth.
bool hidden(Node n) {
    float z = -support(n, -Forward.xyz);
    if (z <= Forward.w) return false;
    float2 lo = Screen.zw;
    float2 hi = 0;
    [unroll] for (uint j = 0; j < 8; ++j) {
        float3 signs = float3(j & 1, (j >> 1) & 1, j >> 2) * 2 - 1;
        float3 d = n.centre.xyz - Eye.xyz + n.extent.xyz * signs;
        float2 p = Screen.xy + float2(dot(d,Right.xyz), -dot(d,Up.xyz)) * Right.w / dot(d,Forward.xyz);
        lo = min(lo,p);
        hi = max(hi,p);
    }
    uint2 size = uint2(32,16);
    uint2 a = min(size - 1, uint2(saturate((lo-2)/Screen.zw)*size));
    uint2 b = min(size - 1, uint2(saturate((hi+2)/Screen.zw)*size));
    uint base = 0;
    while (size.x > 4 && any(b-a > 1)) {
        base += size.x * size.y;
        size >>= 1;
        a >>= 1;
        b >>= 1;
    }
    for (uint y = a.y; y <= b.y; ++y) {
        for (uint x = a.x; x <= b.x; ++x) {
            uint index = base + y * size.x + x;
#ifdef GPU_DEPTH
            float blocker = STORAGE_LOAD(float, Pyramid, index);
#else
            float blocker = Depth[index >> 2][index & 3];
#endif
            if (!(z > blocker * 1.001 + 0.001)) return false;
        }
    }
    return true;
}
#endif

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint i = id.x;
    if (i >= asuint(Up.w)) return;
    Node n = STORAGE_LOAD(Node, Nodes, i);
    // A negative extent.w carries a precomputed interval of coverage ranks.
    bool fade = n.extent.w < 0;
    uint code = uint(max(0.0, -n.extent.w - 1.0));
    bool draw = (fade ? code / 17u < code % 17u : !split(n))
        && support(n, Forward.xyz) >= Forward.w
        && support(n, Right.xyz + Slopes.x * Forward.xyz) >= 0
        && support(n, -Right.xyz + Slopes.y * Forward.xyz) >= 0
        && support(n, -Up.xyz + Slopes.z * Forward.xyz) >= 0
        && support(n, Up.xyz + Slopes.w * Forward.xyz) >= 0;
    uint parent = fade ? 0xffffffffu : n.draw.z;
    while (draw && parent != 0xffffffffu) {
        Node p = STORAGE_LOAD(Node, Nodes, parent);
        draw = split(p);
        parent = p.draw.z;
    }
#ifdef OCCLUSION
    if (draw && hidden(n)) draw = false;
#endif
    // Use first_index and zero vertex_offset. A nonzero first_vertex changes
    // SV_VertexID on Vulkan but not on D3D12.
    Commands.Store4(i * 20, uint4(draw ? n.draw.y : 0, 1, n.draw.x, 0));
    Commands.Store(i * 20 + 16, 0);
}
