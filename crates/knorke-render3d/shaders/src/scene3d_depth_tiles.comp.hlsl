// All samples matter: one uncovered pixel leaves the entire tile open.
// Expand fractional boundaries outwards for odd and sub-tile resolutions.
Texture2D<float> Z : register(t0, space0);
SamplerState PointClamp : register(s0, space0);
RWByteAddressBuffer Tiles : register(u0, space1);
cbuffer Target : register(b0, space2) { uint2 Size; float Near; float Pad; };
groupshared float MinZ[64];

[numthreads(64,1,1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint2 tile = uint2(group.x % 32, group.x / 32);
    uint2 grid = uint2(32,16);
    uint2 first = tile * Size / grid;
    uint2 end = ((tile + 1) * Size + grid - 1) / grid;
    uint width = end.x - first.x;
    float z = 1;
    for (uint i = lane; i < width * (end.y - first.y); i += 64) {
        uint2 pixel = first + uint2(i % width, i / width);
        float sampleZ = Z.SampleLevel(PointClamp, (float2(pixel)+0.5)/float2(Size), 0);
        // Depth-clamped geometry at the near plane is not a trusted blocker.
        z = min(z, sampleZ < 0.999 ? sampleZ : 0);
    }
    MinZ[lane] = z;
    [unroll] for (uint step = 32; step > 0; step >>= 1) {
        GroupMemoryBarrierWithGroupSync();
        if (lane < step) MinZ[lane] = min(MinZ[lane], MinZ[lane+step]);
    }
    if (lane == 0) Tiles.Store(group.x * 4, asuint(MinZ[0] > 0 ? Near / MinZ[0] : 3.402823e38));
}
