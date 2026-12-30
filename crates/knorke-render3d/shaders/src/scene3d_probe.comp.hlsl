// The probe of knorke-render3d (renderer/probe.rs), one thread per entry of its table. Faces holds six pictures of
// the scene side by side, +x -x +y -y +z -z, each Face texels square: level 0. Every further level halves them, down
// to one texel a face; a texel is the mean of the texels of level 0 below it, so a higher level is a wider blur.
// Six more entries follow, one per side: the light of a matte surface that faces it. From the middle of a cube such
// a surface gets 0.554 of its light from the side it faces and 0.1115 from each of the four around it (their shares
// of the cosine-weighted half space).
// Below the six pictures the strip holds small ones of the same six sides, Place texels square, for `Places` places of
// the scene (`Places` of light.rs), Face / Place of them in a row; the table ends with Block entries for each: six
// such ones, then how far away things are, for PlaceSeen of scene3d_light.hlsli: per side Nodes x Nodes directions, those
// at the edges the same as those of the side next to it, each the mean of the distances around it and how much they
// differ, as two half floats. The strip has the depth buffers of those pictures Face texels below them.
// An entry holds 10 bits per channel of the square root of the linear colour, divided by 16 as often as the top two bits
// say: never where light ends at white (Open = 0), and then the colour is clamped to 1. The levels go face after face, row after row, as ProbeLevel of scene3d_light.hlsli reads them.
Texture2D<float4> Faces : register(t0, space0);
SamplerState LinearClamp : register(s0, space0);
RWByteAddressBuffer Probe : register(u0, space1);
cbuffer Size : register(b0, space2) { uint Face; uint Levels; uint Place; uint Places; uint Open; uint Tall; float Near; float Reach; };

static const uint Nodes = 9;
static const uint Block = 6 + 6 * Nodes * Nodes;

// ProbeForward, ProbeRight and ProbeUp of scene3d_light.hlsli.
static const float3 Forward[6] = {
    float3(1, 0, 0), float3(-1, 0, 0), float3(0, 1, 0), float3(0, -1, 0), float3(0, 0, 1), float3(0, 0, -1)
};
static const float3 Right[6] = {
    float3(0, 0, 1), float3(0, 0, -1), float3(1, 0, 0), float3(1, 0, 0), float3(-1, 0, 0), float3(1, 0, 0)
};
static const float3 Up[6] = {
    float3(0, 1, 0), float3(0, 1, 0), float3(0, 0, 1), float3(0, 0, -1), float3(0, 1, 0), float3(0, 1, 0)
};

// The direction through the spot `at` of a side, -1 to 1 from its left and top edge on; as long as it is on the plane 1 away.
float3 Through(uint side, float2 at)
{
    return Forward[side] + Right[side] * at.x - Up[side] * at.y;
}

// The distances from a place around the direction d, whose depth buffers start at texel `corner`.
uint Distances(uint2 corner, float3 d)
{
    float3 sum = float3(0, 0, 0);
    for (uint t = 0; t < 6 * Place * Place; t++) {
        uint side = t / (Place * Place);
        uint2 texel = uint2(t % Place, t / Place % Place);
        float3 way = Through(side, (float2(texel) + 0.5) * 2.0 / float(Place) - 1.0);
        float far = length(way);
        float along = dot(way, d) / far;
        if (along <= 0.9) {
            continue;
        }
        float z = Faces.Load(int3(corner + uint2(side * Place, 0) + texel, 0)).r;
        float gone = z > 0.0 ? min(Near / z * far, Reach) : Reach;
        // a texel at a corner covers less of what is around
        float share = pow(along, 128.0) / (far * far * far);
        sum += float3(1.0, gone, gone * gone) * share;
    }
    float mean = sum.y / sum.x;
    return f32tof16(mean) | (f32tof16(sqrt(max(sum.z / sum.x - mean * mean, 0.0))) << 16);
}

// Mean of the `block` x `block` texels of the strip from texel `origin` on.
float3 Mean(float2 origin, uint block)
{
    // a linear tap between four texels takes their mean, so half as many taps a side do
    uint taps = max(block / 2, 1);
    float pitch = float(block) / float(taps);
    float3 sum = float3(0.0, 0.0, 0.0);
    for (uint y = 0; y < taps; y++) {
        for (uint x = 0; x < taps; x++) {
            float2 at = origin + (float2(x, y) + 0.5) * pitch;
            sum += Faces.SampleLevel(LinearClamp, at / float2(6 * Face, Tall), 0).rgb;
        }
    }
    return sum / float(taps * taps);
}

[numthreads(64,1,1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint index = group.x * 64 + lane;
    uint k = index;
    uint n = Face;
    uint level = 0;
    for (; level < Levels; level++) {
        uint count = 6 * n * n;
        if (k < count) {
            break;
        }
        k -= count;
        n >>= 1;
    }
    float3 color;
    if (level < Levels) {
        uint block = Face / n;
        color = Mean(float2((k / (n * n)) * Face + (k % n) * block, ((k / n) % n) * block), block);
    } else if (k < 6 + Block * Places) {
        float2 corner = float2(0, 0);
        uint wide = Face;
        if (k >= 6) {
            uint place = (k - 6) / Block;
            wide = Place;
            corner = float2(place % (Face / Place) * 6 * Place, Face + place / (Face / Place) * Place);
            k = (k - 6) % Block;
            if (k >= 6) {
                k -= 6;
                uint2 node = uint2(k % Nodes, k / Nodes % Nodes);
                float3 d = normalize(Through(k / (Nodes * Nodes), float2(node) * 2.0 / float(Nodes - 1) - 1.0));
                Probe.Store(index * 4, Distances(uint2(corner) + uint2(0, Face), d));
                return;
            }
        }
        float3 around = float3(0.0, 0.0, 0.0);
        for (uint side = 0; side < 6; side++) {
            if (side / 2 != k / 2) {
                around += Mean(corner + float2(side * wide, 0), wide);
            }
        }
        color = Mean(corner + float2(k * wide, 0), wide) * 0.554 + around * 0.1115;
    } else {
        // the last group reaches past the table
        return;
    }
    uint often = 0;
    float top = max(color.r, max(color.g, color.b));
    for (; Open != 0 && top > 1.0 && often < 3; often++) {
        top /= 16.0;
        color /= 16.0;
    }
    uint3 q = uint3(sqrt(saturate(color)) * 1023.0 + 0.5);
    Probe.Store(index * 4, q.x | (q.y << 10) | (q.z << 20) | (often << 30));
}
