// The tiles of the sea (`Spectrum` of sea.rs): for each texel the sum of its tile's waves. Row 0: how far a point of
// the resting water moves (x, up, z) - towards the crests, which makes them sharp; row 1: the slope of the surface.
#define SCENE3D_SEA b0, space3
#include "scene3d_sea.hlsli"

static const int kWaves = 40;

cbuffer Spectrum : register(b1, space3)
{
    float4 Waves[kTiles * kWaves]; // how often it fits across the tile (x, z), height, phase
};

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 cell = int2(position.xy / kCell);
    float2 at = (position.xy - float2(cell) * kCell - 1.0) / kTile;
    float width = TileWidth(cell.x);
    float4 sum = 0.0;
    for (int i = 0; i < kWaves; i++) {
        float4 w = Waves[cell.x * kWaves + i];
        float s, c;
        sincos(2.0 * kPi * dot(w.xy, at) + w.w, s, c);
        if (cell.y == 0) {
            sum.xz -= normalize(w.xy) * (w.z * s);
            sum.y += w.z * c;
        } else {
            sum.xy -= w.xy * (2.0 * kPi / width * w.z * s);
        }
    }
    return sum;
}
