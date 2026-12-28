// Four grounds in one (`Layers` of knorke-scene3d): a texture of shares, and how the four it names mix.
#ifndef KNORKE_SCENE3D_LAYERS_HLSLI
#define KNORKE_SCENE3D_LAYERS_HLSLI

// `LAYERED` of knorke-render3d (pool.rs): what such a texture has in place of a finish is this and its entry.
static const uint kLayered = 256u;

struct Ground
{
    float3 base;
    float3 surface; // roughness and metallic, and how much of it is not matte
    float3 relief;  // the normal in the texture's space, any length
};

// The level of a texture `width` texels wide where a pixel takes 2^foot of its coordinates.
float LayerLevel(uint width, float foot, float4 lod)
{
    return lod.x != 0.0 ? foot + log2(float(width)) + lod.y : 0.0;
}

// The layers of entry `entry` with `shares` of the first three at `uv`; a pixel takes
// 2^foot of that, a photo's coordinates change by dx and dy.
Ground GroundAt(uint entry, float3 shares, float2 uv, float foot, float4 lod, float2 dx, float2 dy)
{
    uint4 rec = STORAGE_LOAD(TexInfo, Infos, entry).info;
    float2 repeat = asfloat(rec.zw);
    float share[4] = { shares.r, shares.g, shares.b, 1.0 - shares.r - shares.g - shares.b };
    uv *= repeat;
    dx *= repeat;
    dy *= repeat;
    foot += log2(max(repeat.x, repeat.y));
    uint ids[4] = { rec.x & 0xffffu, rec.x >> 16, rec.y & 0xffffu, rec.y >> 16 };
    float3 colors[4];
    float ranks[4];
    float top = 0.0;
    uint k;
    [unroll] for (k = 0u; k < 4u; k++) {
        ranks[k] = 0.0;
        colors[k] = 0.0;
        // less than the rounding of the shares
        if (share[k] > 0.008) {
            uint4 info = TextureInfo(ids[k]);
            float4 c;
            if (!PhotoAt(PlaceOf(ids[k]), kPhotoColor, uv, true, dx, dy, c)) {
                c = SmoothSample(info, uv, true, LayerLevel(info.y, foot, lod));
            }
            colors[k] = c.rgb;
            // how bright the spot is for this texture, or a bright one would bury a dark one everywhere
            float3 mean = SmoothSample(info, 0.5, true, 16.0).rgb;
            const float3 luma = float3(0.2, 0.7, 0.1);
            ranks[k] = share[k] * min(sqrt((dot(colors[k], luma) + 0.01) / (dot(mean, luma) + 0.01)), 2.0);
            top = max(top, ranks[k]);
        }
    }
    Ground g = (Ground)0;
    float sum = 0.0;
    [unroll] for (k = 0u; k < 4u; k++) {
        float much = max(ranks[k] - 0.7 * top, 0.0);
        if (much > 0.0) {
            sum += much;
            g.base += much * colors[k];
            float2 surface = SurfaceOf(ids[k]);
            g.surface += much * float3(surface, surface.x > 0.0 ? 1.0 : 0.0);
            uint relief = ReliefOf(ids[k]);
            float3 n = float3(0.0, 0.0, 1.0);
            if (relief != 0u && !PhotoRelief(relief, uv, dx, dy, n)) {
                uint4 map = TextureInfo(relief & 0xffffu);
                float often = float(relief >> 16);
                float level = LayerLevel(map.y, foot + log2(often), lod);
                n = SmoothBytes(map, uv * often, true, level).rgb * 2.0 - 1.0;
            }
            g.relief += much * n;
        }
    }
    g.base /= sum;
    // the matte ones do not mirror and so have no say in how rough it is
    g.surface.x /= max(g.surface.z, 1e-6);
    g.surface.yz /= sum;
    return g;
}

#endif
