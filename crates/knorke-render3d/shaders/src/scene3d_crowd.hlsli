// The places of a crowd (`Crowd` of knorke-scene3d, renderer/crowd.rs) and the wind that bends what stands there.
#ifndef KNORKE_SCENE3D_CROWD_HLSLI
#define KNORKE_SCENE3D_CROWD_HLSLI

#include "storage.hlsli"

// `GpuPlace` of renderer/crowd.rs.
struct Place
{
    float4 at;   // xyz, scale
    float4 turn; // unit quaternion
    float4 tint; // linear rgb; w: 0..1 at random, its own
};

STORAGE_BUFFER(Place, Places, t1, space0);

// `CrowdUniform` of renderer/crowd.rs.
cbuffer CrowdDraw : register(b2, space1)
{
    float4 Blows; // unit direction x and z, radians a steady wind bends a unit of height, gusts 0..1
    float4 Gust;  // how far the two waves of gusts and the flutter have come (radians), sight range (0 = none)
};

float3 Turned(float4 q, float3 v)
{
    float3 t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

// `position` and `normal` of the mesh at `place` in the world, bent by the wind.
void Stand(Place place, inout float3 position, inout float3 normal)
{
    position = Turned(place.turn, position * place.at.w);
    normal = Turned(place.turn, normal);
    float bend = Blows.z;
    if (bend > 0.0) {
        float along = dot(place.at.xz, Blows.xy);
        float across = dot(place.at.xz, float2(-Blows.y, Blows.x));
        // two waves that run with the wind, and what each does by itself, in whole multiples of the flutter, which
        // starts anew after every full turn
        float gust = 0.55 * sin(0.7 * along + 0.23 * across - Gust.x) + 0.3 * sin(1.9 * along - 0.8 * across - Gust.y)
                     + 0.25 * sin(Gust.z * (2.0 + round(2.0 * place.tint.w)) + 6.2831853 * place.tint.w);
        // an arc as long as the thing is high, flat at most
        float high = max(position.y, 0.0);
        float turn = min(bend * high * max(1.0 + Blows.w * gust, 0.0), 1.45);
        float s, c;
        sincos(turn, s, c);
        float2 arc = turn > 1e-3 ? high / turn * float2(1.0 - c, s) : float2(0.5 * turn * high, high);
        position.xz += Blows.xy * arc.x;
        position.y += arc.y - high;
        float lean = dot(normal.xz, Blows.xy);
        normal.xz += Blows.xy * (lean * c + normal.y * s - lean);
        normal.y = normal.y * c - lean * s;
    }
    position += place.at.xyz;
}

// How many of 16 pixels show of what stands at `place`, seen from `eye`: near the end of the sight range each goes at
// a distance of its own.
float Shown(Place place, float3 eye)
{
    if (Gust.w <= 0.0) {
        return 16.0;
    }
    float left = saturate((1.0 - distance(place.at.xyz, eye) / Gust.w) / 0.3);
    return round(16.0 * saturate(2.0 * left - place.tint.w));
}

#endif
