// Stains (`Stain` of knorke-scene3d), multiplied onto the opaque picture: the pixel's place in the world from the depth
// buffer, and how deep in the stain it lies.
#include "scene3d_stain.hlsli"

// The frame's depth buffer: near / view depth, 0 = nothing drawn.
Texture2D<float> Z : register(t0, space2);
SamplerState ZPoint : register(s0, space2);
STORAGE_BUFFER(GpuStain, Stains, t1, space2);

cbuffer View : register(b0, space3) // `ViewUniform`
{
    float4 Eye;
    float4 Right;
    float4 Up;
    float4 Forward;
    float4 Proj; // cx, cy, focal, near
    float4 Target;
};

float Hash(int3 p)
{
    uint h = uint(p.x) * 0x8da6b343u ^ uint(p.y) * 0xd8163841u ^ uint(p.z) * 0xcb1ab31fu;
    h = (h ^ (h >> 15)) * 0x2c1b3c6du;
    return float((h ^ (h >> 12)) & 0xffffu) / 65535.0;
}

// Smooth noise in space, 0..1.
float Noise(float3 p)
{
    int3 i = int3(floor(p));
    float3 f = p - float3(i);
    f = f * f * (3.0 - 2.0 * f);
    float4 x = lerp(float4(Hash(i), Hash(i + int3(0, 1, 0)), Hash(i + int3(0, 0, 1)), Hash(i + int3(0, 1, 1))),
                    float4(Hash(i + int3(1, 0, 0)), Hash(i + int3(1, 1, 0)), Hash(i + int3(1, 0, 1)),
                           Hash(i + int3(1, 1, 1))), f.x);
    float2 y = lerp(x.xz, x.yw, f.y);
    return lerp(y.x, y.y, f.z);
}

float4 main(StainOut i) : SV_Target0
{
    GpuStain s = STORAGE_LOAD(GpuStain, Stains, i.id);
    float d = Z.Load(int3(int2(i.position.xy), 0));
    if (d <= 0.0) {
        discard;
    }
    float2 at = (i.position.xy - Proj.xy) / Proj.z;
    float3 p = Eye.xyz + (Forward.xyz + Right.xyz * at.x - Up.xyz * at.y) * (Proj.w / d) - s.at.xyz;
    p += s.normal.xyz * (dot(p, s.normal.xyz) * s.normal.w);
    // from the nearest point of the line it is drawn out along
    float far = dot(s.along.xyz, s.along.xyz);
    float3 off = far > 0.0 ? p - s.along.xyz * clamp(dot(p, s.along.xyz) / far, -1.0, 1.0) : p;
    float r = length(off) / s.at.w;
    if (r >= 1.0 + s.more.x) {
        discard;
    }
    if (s.more.x > 0.0) {
        // where it lies makes each one different
        float3 q = p * (4.0 / s.at.w) + s.at.xyz * 7.0;
        r *= 1.0 + s.more.x * (2.0 * lerp(Noise(q), Noise(3.0 * q), 0.35) - 1.0);
    }
    float covered = 1.0 - smoothstep(1.0 - s.color.w, 1.0, r);
    float3 c = lerp(1.0, s.color.rgb, covered);
    if (s.along.w > 0.0) {
        // down the wall, and up the rim that was pushed out around it
        float wall = smoothstep(0.35, 0.6, r) * (1.0 - smoothstep(0.7, 0.82, r));
        float rim = smoothstep(0.74, 0.88, r) * (1.0 - smoothstep(0.88, 1.0, r));
        float faces = dot(off, s.more.yzw) / max(length(off), 1e-5);
        c *= 1.0 + s.along.w * faces * (0.6 * rim - 0.85 * wall);
    }
    return float4(c, 1.0);
}
