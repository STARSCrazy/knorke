// What the particles of a swarm and the bands share (renderer/swarm.rs).
#ifndef KNORKE_SCENE3D_SWARM_HLSLI
#define KNORKE_SCENE3D_SWARM_HLSLI

struct SwarmOut
{
    float2 uv : TEXCOORD0;
    nointerpolation uint texture : TEXCOORD1; // 0xffffffff = none
    nointerpolation float4 look : TEXCOORD2;  // 1 = additive, distance it fades over before a surface, 1 = a band, 0
    float4 color : TEXCOORD3;                 // linear rgb and opacity
    nointerpolation float4 frame : TEXCOORD4; // the part of the texture that is its own: lowest and highest u and v
    float4 position : SV_Position;
};

#endif
