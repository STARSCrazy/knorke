// The sea's mesh: a fan of rings around the eye, each a hundredth wider than the one before, out to the horizon, only
// as wide as the picture looks. Each point goes where the waves take it.
#include "scene3d.hlsli"
#define SCENE3D_SEA b1, space1
#include "scene3d_sea.hlsli"

Texture2D<float4> Tiles : register(t0, space0);
SamplerState TilesLinear : register(s0, space0);

// `RINGS` and `SPOKES` of renderer/sea.rs
static const uint kRings = 1000u;
static const uint kSpokes = 320u;
static const float kFirst = 0.25;
static const float kGrows = 0.0114;
static const float kBehind = 1.5;

struct SeaOut
{
    float3 pos : TEXCOORD0;
    float2 rest : TEXCOORD1;   // where the point is in the resting water
    float3 normal : TEXCOORD2; // of the breakers alone
    float4 position : SV_Position;
};

// The breakers' surface over the resting point `xz`.
float3 Shaped(float2 xz, float rough)
{
    if (Water.z == 0.0) {
        return float3(xz.x, 0.0, xz.y);
    }
    Wave w = Breakers(ShoreAt(xz), rough);
    float ground = -w.depth;
    // over dry sand it goes under
    float y = max(w.height, ground + (w.film > 0.0 || w.wet > 0.0 ? w.film + 0.012 : -0.5));
    float2 at = xz - Coast.zw * w.lean;
    return float3(at.x, y, at.y);
}

SeaOut main(uint vertexId : SV_VertexID)
{
    static const uint2 kCorner[6] = { uint2(0, 0), uint2(1, 0), uint2(1, 1), uint2(0, 0), uint2(1, 1), uint2(0, 1) };
    uint quad = vertexId / 6u;
    uint2 at = uint2(quad % kSpokes, quad / kSpokes) + kCorner[vertexId % 6u];
    float angle = Surf.z + Surf.w * (2.0 * float(at.x) / float(kSpokes) - 1.0);
    // from the very point below the eye: no hole for who looks straight down
    float r = at.y == 0u ? 0.0 : kFirst * exp(kGrows * float(at.y));
    float2 way = float2(cos(angle), sin(angle));
    // and from behind it, or the waves near by would pull the fan's edges into the picture
    float2 xz = Eye.xz - kBehind * float2(cos(Surf.z), sin(Surf.z)) + way * r;
    // metres to the next point
    float rough = max(r * kGrows, r * 2.0 * Surf.w / float(kSpokes));
    float e = max(0.6 * rough, 0.04);
    float3 p = Shaped(xz, rough);
    float3 dx = Shaped(xz + float2(e, 0.0), rough) - p;
    float3 dz = Shaped(xz + float2(0.0, e), rough) - p;
    float3 n = cross(dz, dx);
    float depth = Water.z == 0.0 ? 1e3 : Water.z * ShoreAt(xz).x;
    for (int k = 0; k < 4; k++) {
        float mid = 0.25 * TileWidth(k);
        float share = Afloat(k, depth) * (1.0 - smoothstep(0.12, 0.5, rough / mid));
        if (share > 0.0) {
            p += share * Tiles.SampleLevel(TilesLinear, TileUv(k, 0, xz), 0.0).xyz;
        }
    }
    p.y += Water.x;
    SeaOut o;
    o.pos = p;
    o.rest = xz;
    o.normal = n.y > 0.0 || dot(n, n) > 0.0 ? normalize(n) : float3(0.0, 1.0, 0.0);
    o.position = ClipPosition(ToView(p));
    return o;
}
