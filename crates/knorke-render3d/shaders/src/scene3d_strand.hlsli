// The way the strands run at a vertex, inside its normal (`with_strand` of knorke-render3d renderer.rs, which writes
// it): the normal keeps its direction, and its length says by which angle the strand turns around it, from 1.1 for
// -180 degrees to 2.9 for 180. Length 1 = no strand.
// Wet cloth: 3, and 8 steps up to 11 for how covered the skin below it is, and up to 0.9 for how wet it is.
// Under slime: 20, and up to 0.9 for how much of it.
// Tight cloth: 32, a step per 1/256 fold, and 0.05 to 0.95 for how deep the folds are.
#ifndef KNORKE_SCENE3D_STRAND_HLSLI
#define KNORKE_SCENE3D_STRAND_HLSLI

// Two directions square to unit vector n and to each other (Duff et al., "Building an Orthonormal Basis, Revisited",
// 2017).
void Across(float3 n, out float3 a, out float3 b)
{
    float s = n.z >= 0.0 ? 1.0 : -1.0;
    float k = -1.0 / (s + n.z);
    float m = n.x * n.y * k;
    a = float3(1.0 + s * n.x * n.x * k, s * m, -s * n.x);
    b = float3(m, s + n.y * n.y * k, -n.y);
}

// Takes the strand out of `normal`, which is a plain unit normal afterwards; 0 = none.
float3 TakeStrand(inout float3 normal)
{
    float l = length(normal);
    if (l < 1.05) {
        return 0.0;
    }
    normal /= l;
    float turn = (l - 2.0) * (3.14159265 / 0.9);
    float3 a, b;
    Across(normal, a, b);
    return a * cos(turn) + b * sin(turn);
}

// Takes how many folds there are up to here (x) and how deep they are (y) out of `normal`.
float2 TakeCrease(inout float3 normal)
{
    float l = length(normal);
    if (l < 31.5) {
        return 0.0;
    }
    normal /= l;
    return float2(floor(l - 32.0) / 256.0, saturate((frac(l) - 0.05) / 0.9));
}

// Takes how wet (x; below 0: how much slime is on it) and how covered (y) out of `normal`.
float2 TakeWear(inout float3 normal)
{
    float l = length(normal);
    if (l < 2.97) {
        return float2(0.0, 1.0);
    }
    normal /= l;
    if (l > 19.5) {
        return float2(-saturate((l - 20.0) / 0.9), 1.0);
    }
    float covered = floor(l - 3.0 + 0.02);
    return float2(saturate((l - 3.0 - covered) / 0.9), covered / 8.0);
}

float3 WithWear(float3 normal, float wet, float covered)
{
    if (wet < 0.0) {
        return normal * (20.0 - 0.9 * wet);
    }
    return wet > 0.0 ? normal * (3.0 + round(covered * 8.0) + 0.9 * wet) : normal;
}

// `Wet::much`, below 0 where it is slime, and the colour of that (sRGB 0..255), as the renderer packs them.
float TakeMuch(float bits, out float3 slime)
{
    uint b = uint(bits);
    slime = float3((b >> 8) & 31u, (b >> 13) & 31u, (b >> 18) & 31u) * (255.0 / 31.0);
    float much = float(b & 255u) / 255.0;
    return (b >> 23) != 0u ? -much : much;
}

float3 WithStrand(float3 normal, float3 strand)
{
    float3 a, b;
    Across(normal, a, b);
    return normal * (2.0 + atan2(dot(strand, b), dot(strand, a)) * (0.9 / 3.14159265));
}

#endif
