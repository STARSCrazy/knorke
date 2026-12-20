// Each group owns an 8x8 block, including all its ancestors up to 4x2.
#include "storage.hlsli"
STORAGE_BUFFER(float, Tiles, t0, space0);
RWByteAddressBuffer Pyramid : register(u0, space1);
cbuffer Grid : register(b0, space2) { uint Width; uint3 Pad; };
groupshared float Block[64];

[numthreads(64,1,1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint2 origin = uint2(group.x % 4, group.x / 4) * 8;
    uint2 p = origin + uint2(lane % 8, lane / 8);
    uint i = p.y * Width + p.x;
    Block[lane] = STORAGE_LOAD(float, Tiles, i);
    Pyramid.Store(i*4, asuint(Block[lane]));
    uint offset = 0;
    uint width = Width;
    [unroll] for (uint stride = 1; stride <= 4; stride *= 2) {
        GroupMemoryBarrierWithGroupSync();
        offset += width * (width/2);
        width >>= 1;
        if (((p.x | p.y) & (stride*2-1)) == 0) {
            float farZ = max(max(Block[lane], Block[lane+stride]),
                             max(Block[lane+8*stride], Block[lane+9*stride]));
            Block[lane] = farZ;
            uint2 dest = p / (2*stride);
            Pyramid.Store(4*(offset + dest.y * width + dest.x), asuint(farZ));
        }
    }
}
