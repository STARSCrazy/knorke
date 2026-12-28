// What a texture brings beside its colour, for the surface programs: its normal map (Textures::set_relief). Needs
// scene3d_texel.hlsli and scene3d_light.hlsli.
#ifndef KNORKE_SCENE3D_RELIEF_HLSLI
#define KNORKE_SCENE3D_RELIEF_HLSLI

// How the place seen, from the eye, and the texture change from one pixel to the next one right and down.
struct Grain
{
    float3 at;
    float3 ax;
    float3 ay;
    float2 ux;
    float2 uy;
};

// Call it in uniform control flow.
Grain GrainAt(float4 position, float2 uv)
{
    Grain g;
    g.at = (LightForward.xyz + LightRight.xyz * ((position.x - LightProj.x) / LightProj.z)
            + LightUp.xyz * ((LightProj.y - position.y) / LightProj.z)) * (LightProj.w / position.z);
    g.ax = ddx_fine(g.at);
    g.ay = ddy_fine(g.at);
    g.ux = ddx_fine(uv);
    g.uy = ddy_fine(uv);
    return g;
}

// The normal map `relief` (ReliefOf) at `uv` of its texture, `whole` texels wide with footprint `foot`. It is read as
// the texture itself: `mixed` between its texels, or one texel of one level.
float3 ReliefAt(uint relief, float2 uv, float foot, uint whole, bool mixed, bool repeat, float2 pixel, float4 lod)
{
    uint4 map = TextureInfo(relief & 0xffffu);
    float often = float(relief >> 16);
    float l = foot + log2(often * float(map.y) / float(whole)) + lod.y;
    if (mixed) {
        return SmoothBytes(map, uv * often, true, lod.x != 0.0 ? l : 0.0).rgb * 2.0 - 1.0;
    }
    if (lod.x != 0.0) {
        map = PickLevel(map, l, pixel, lod.z != 0.0);
    }
    uint t = Sample(map, uv * often, repeat || often > 1.0);
    return float3(t & 255u, (t >> 8) & 255u, (t >> 16) & 255u) * (2.0 / 255.0) - 1.0;
}

// `normal` leaned by `n` of a normal map: along u and against v in the world, square to the normal. Seen from behind
// (`side` -1, `normal` already turned to the eye) the relief is pressed in.
float3 Leaned(float3 normal, float3 n, Grain g, float side)
{
    float turn = g.ux.x * g.uy.y - g.uy.x * g.ux.y < 0.0 ? -1.0 : 1.0;
    float3 along = (g.ax * g.uy.y - g.ay * g.ux.y) * turn;
    float3 down = (g.ay * g.ux.x - g.ax * g.uy.x) * turn;
    float3 t = Normalized(along - normal * Dot3(along, normal)) * side;
    float3 b = Normalized(down - normal * Dot3(down, normal)) * -side;
    return Normalized(t * n.x + b * n.y + normal * n.z);
}

#ifndef SCENE3D_SMOOTH
// The same for a flat face, which SurfaceLight has to know as well.
float3 LeanedFace(float3 normal, float3 n, Grain g)
{
    float side = Dot3(normal, g.at) > 0.0 ? -1.0 : 1.0;
    Leans = true;
    Facet = normal * side;
    float3 leaned = Leaned(Facet, n, g, side);
    // what leans away from the eye is not seen: back to the edge
    float3 r = Normalized(g.at);
    return Normalized(leaned - r * max(Dot3(leaned, r) + 0.01, 0.0));
}
#endif

#endif
