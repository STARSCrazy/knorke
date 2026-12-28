// The sea (sea.rs): where its surface is, the same for the mesh's vertices and for the pixels, and the sky it mirrors.
//
// Before a shore the crests of the breakers are where t + Travel(s) is a multiple of the time between two: Travel is
// how long shallow water takes a wave to the shore, sqrt(g d) fast at depth d, so the crests crowd and slow down as
// real ones. A crest gets higher as the water gets shallower (Green's law) and breaks where it is about as high as the
// water is deep.
#ifndef KNORKE_SCENE3D_SEA_HLSLI
#define KNORKE_SCENE3D_SEA_HLSLI

// `SeaUniform` of knorke-render3d (sea.rs).
cbuffer SeaFrame : register(SCENE3D_SEA)
{
    float4 Water;    // level, seconds (breakers), slope of the ground (0 = no shore), seconds between breakers
    float4 Coast;    // a point of the waterline (x, z), out to sea (x, z)
    float4 Surf;     // height of the breakers, how far they run up; the fan of the mesh: middle and half width (radians)
    float4 Absorbs;  // share of light lost per metre
    float4 Deep;     // linear colour of deep water
    float4 Widths;   // of the tiles
    float4 Steep;    // mean square slope of their waves
    float4 Finest;   // both of the fifth tile; seconds
    float4 Back;     // the picture's background (linear); w: the sun's glow
    float4 Clouds;   // share of the sky, drift (x, z)
    float4 SeaSize;  // target (pixels); z: height of the water at the eye, w: some of the picture is under it
    float4 SeaProj;  // cx, cy, focal, near
};

static const int kTiles = 5;
static const float kTile = 256.0;   // texels a side of a tile, and one more around it
static const float kCell = kTile + 2.0;
static const float kPi = 3.14159265;

float TileWidth(int tile) { return tile < 4 ? Widths[tile] : Finest.x; }
float TileSteep(int tile) { return tile < 4 ? Steep[tile] : Finest.y; }

// Where `xz` lies in the tiles' texture; row 0 is how far the waves move a point, row 1 their slope.
float2 TileUv(int tile, int row, float2 xz)
{
    float2 at = frac(xz / TileWidth(tile)) * kTile + 1.0;
    return (float2(tile, row) * kCell + at) / float2(kTiles * kCell, 2.0 * kCell);
}

float Hash(float2 p)
{
    uint2 u = uint2(int2(p) + 32768);
    uint h = (u.x * 1597334677u) ^ (u.y * 3812015801u);
    h = h * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28) + 4u)) ^ h) * 277803737u;
    return float(((h >> 22) ^ h) & 0xffffffu) / 16777216.0;
}

// Smooth noise 0..1 along a line, another line for each `row`.
float Along(float x, float row)
{
    float c = floor(x);
    float f = x - c;
    f = f * f * (3.0 - 2.0 * f);
    return lerp(Hash(float2(c, row)), Hash(float2(c + 1.0, row)), f);
}

float Noise(float2 p)
{
    float2 c = floor(p);
    float2 f = p - c;
    f = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(Hash(c), Hash(c + float2(1.0, 0.0)), f.x),
                lerp(Hash(c + float2(0.0, 1.0)), Hash(c + 1.0), f.x), f.y);
}

// x: metres out to sea from the waterline, y: along it (`Shore::off`).
float2 ShoreAt(float2 xz)
{
    float2 q = xz - Coast.xy;
    float along = q.y * Coast.z - q.x * Coast.w;
    return float2(dot(q, Coast.zw) + 0.7 * sin(along / 7.0) + 2.2 * sin(along / 31.0 + 1.0), along);
}

struct Wave
{
    float height;  // of the surface over the resting water
    float lean;    // metres the crest falls ahead, towards the shore
    float film;    // depth of the sheet on the sand
    float wet;     // 0..1: the sand is wet
    float foam;    // how much foam there is, 0..1
    float depth;   // of the resting water; below 0 on land
};

// How far breaker `n` runs up the sand at `along`: in lobes.
float RunsUp(float n, float along)
{
    return Surf.y * (0.45 + 0.75 * Along(along / 11.0, n) + 0.35 * Along(along / 2.7 + 90.0, n)
                     + 0.08 * Along(along / 0.6, n));
}

// The breakers and the sheet on the sand at `at` (ShoreAt); `rough` = metres between two points that ask, a front is
// never steeper than those can show.
Wave Breakers(float2 at, float rough)
{
    Wave w = (Wave)0;
    float s = at.x;
    float along = at.y;
    float slope = Water.z;
    float every = Water.w;
    w.depth = slope * s;
    float bent = 0.35 * every * (Along(along / 38.0, 7.0) - 0.5) + 0.12 * every * Along(along / 9.0, 8.0);
    float turns = (Water.y + bent) / every;
    if (s > 0.0 && s < 260.0) {
        float d = max(w.depth, 0.02);
        float phase = turns + 2.0 * sqrt(s / (9.81 * slope)) / every;
        float n = floor(phase + 0.5);
        float x = phase - n; // below 0: before the crest
        float deep = Surf.x * (0.45 + 1.1 * Along(along / 27.0, n + 0.5)) * (1.0 - smoothstep(90.0, 250.0, s));
        float high = deep * pow(max(3.0 / d, 0.3), 0.25);
        float ripe = high / (0.8 * d);
        float broken = smoothstep(0.9, 1.35, ripe);
        high = min(high, 0.62 * d + 0.05);
        // metres per share of the time
        float metres = max(sqrt(9.81 * d) * every, 1.0);
        float stands = smoothstep(0.35, 1.0, ripe);
        float front = max(lerp(0.13, 0.028, stands), 1.2 * rough / metres);
        float back = lerp(0.13, 0.17, stands);
        float c = cosh(min(abs(x) / (x < 0.0 ? front : back), 20.0));
        float crest = 1.0 / (c * c);
        // each wave has its own height: 0 where the next one takes over, or a step shows there
        float edge = 1.0 - 4.0 * x * x;
        w.height = high * (crest - 0.16) * edge;
        // the roller of a broken one tumbles: lumps that turn over as they run
        float2 lump = float2(along, x * metres);
        float tumbles = Noise(lump * float2(0.9, 1.3) + float2(9.0 * n, 0.8 * Water.y)) * 0.55
            + Noise(lump * float2(2.3, 2.9) + float2(5.0 * n, -1.7 * Water.y)) * 0.3
            + Noise(lump * float2(5.7, 6.5) + float2(3.0 * n, 2.9 * Water.y)) * 0.15;
        w.height += high * broken * edge * sqrt(crest) * (tumbles - 0.5) * 1.1 * saturate(1.0 - 2.0 * rough);
        float falls = smoothstep(0.75, 1.0, ripe) * (1.0 - smoothstep(1.25, 2.0, ripe));
        w.lean = high * (0.25 * stands + 0.9 * falls) * crest * crest * saturate(1.0 - rough);
        // white: the face of a broken one, what it leaves behind, and the lip that falls
        float face = x < 0.0 ? smoothstep(-2.2 * front, -0.7 * front, x) : 0.35 * exp(-x / 0.035) + 0.65 * exp(-x / 0.16);
        face = saturate(face * (0.55 + 0.9 * tumbles));
        // the last bit it runs out in patches
        face *= lerp(0.35 + 0.65 * smoothstep(0.3, 0.7, Noise(float2(along / 1.6, 3.0 * s + 5.0 * n))), 1.0, smoothstep(0.1, 0.5, d));
        w.foam = max(broken * face, falls * smoothstep(0.55, 0.95, crest));
        w.foam = max(w.foam, 0.42 * broken * exp(-max(x, 0.0) / 0.7));
    }
    if (s < 12.0) {
        // the last breakers on the sand: up fast, back slowly under its own weight
        float n0 = floor(turns);
        float up = -s;
        float reached = -1.0;
        for (int k = 0; k < 3; k++) {
            float n = n0 - float(k);
            float q = (turns - n) / 1.35;
            float most = RunsUp(n, along);
            float far = q < 1.0 ? most * 4.0 * q * (1.0 - q) : 0.0;
            float left = q < 1.0 ? (1.0 - q) : 0.0;
            float share = saturate(1.0 - up / max(far, 1e-3));
            float film = (0.05 + 0.07 * left) * left * sqrt(share) * saturate(8.0 * q) * exp(-max(s, 0.0) / 4.0);
            if (film > w.film) {
                w.film = film;
            }
            float edge = far - up;
            if (q < 1.0 && edge > 0.0) {
                float rim = exp(-edge / (0.10 + 0.35 * q));
                float inside = 0.62 * (1.0 - q) * (1.0 - smoothstep(0.0, 6.0, s));
                w.foam = max(w.foam, max(rim * lerp(1.0, 0.35, q), inside));
            }
            // wet as far as it came, drying from above
            float came = q < 0.5 ? far : most;
            reached = max(reached, came - 0.18 * max(q - 0.5, 0.0) * most);
        }
        w.wet = smoothstep(-0.25, 0.35, reached - up);
    }
    return w;
}

// Share of the waves of a tile left over water `d` deep: long ones feel the ground first.
float Afloat(int tile, float d)
{
    float a = 0.015 * TileWidth(tile);
    d = max(d, 0.0);
    return d * d / (d * d + a * a);
}

#ifdef SCENE3D_AIR
#include "scene3d_air.hlsli"
#endif

// The clear sky towards unit vector n: Look::sky as the backdrop draws it, brighter around the sun; with air its own.
float3 ClearSky(float3 n, float3 zenith, float top, float3 sunDir, float3 sun)
{
#ifdef SCENE3D_AIR_SKY
    if (ToSun.w > 0.0) {
        return AirSky(n).rgb;
    }
#endif
    float t = top > 0.0 ? saturate(n.y / top) : 0.0;
    float3 c = lerp(Back.rgb, zenith, t * t * (3.0 - 2.0 * t));
    float a = saturate(-dot(n, sunDir));
    float glow = 0.10 * pow(a, 6.0) + 0.22 * pow(a, 48.0) + 0.5 * pow(a, 700.0);
    return c + sun * (Back.w * glow * saturate(1.0 + 12.0 * n.y));
}

#ifdef SCENE3D_FRAGMENT
// The sky straight up.
float3 Zenith()
{
#ifdef SCENE3D_AIR
    if (ToSun.w > 0.0) {
        return AirZenith.rgb;
    }
#endif
    return Sky.rgb * SkyTint.rgb;
}

// The light that gets into the water: of the sun `sun` from unit direction l, and of the sky.
float3 WaterLight(float3 sun, float3 l)
{
    return sun * saturate(l.y) + lerp(Back.rgb, Zenith(), 0.45) * 0.9;
}

// `c` seen through `far` metres of water from an eye at height `eye` that looks along `way`: up it is brighter.
float3 ThroughWater(float3 c, float3 light, float eye, float3 way, float far)
{
    float deep = max(Water.x - eye - way.y * min(far, 6.0), 0.0);
    float3 body = (3.0 * Deep.rgb + float3(0.0, 0.05, 0.05)) * light * exp(-Absorbs.rgb * deep * 0.8);
    return c * exp(-Absorbs.rgb * far) + body * (1.0 - exp(-(Absorbs.rgb + 0.09) * far));
}
#endif

// How thick the clouds are over a point of the sky's plane (kilometres), 0 = none.
float CloudAt(float2 p, int octaves)
{
    float sum = 0.0, by = 0.5, all = 0.0;
    float2 q = p;
    for (int k = 0; k < octaves; k++) {
        sum += by * Noise(q);
        all += by;
        by *= 0.52;
        q = float2(0.8 * q.x - 0.6 * q.y, 0.6 * q.x + 0.8 * q.y) * 2.13 + 7.3;
    }
    float cover = Clouds.x * (0.55 + 0.9 * Noise(0.23 * p + 31.0));
    return saturate((sum / all - (0.78 - 0.5 * cover)) * 4.0);
}

// The clouds towards n: colour and share they hide.
float4 CloudsTo(float3 n, float3 sunDir, float3 sun, float3 around, int octaves)
{
    if (Clouds.x <= 0.0 || n.y < 0.004) {
        return 0.0;
    }
    // the plane 1.5 km up, bent down to the horizon by the round earth
    float far = 1.5 / (n.y + 0.035);
    float2 p = (n.xz * far - 0.001 * Clouds.yz) * 0.62;
    float thick = CloudAt(p, octaves);
    if (thick <= 0.0) {
        return 0.0;
    }
    // thinner towards the sun: that side is bright
    float2 to = -sunDir.xz / max(length(sunDir.xz), 1e-3);
    float shade = CloudAt(p + 0.14 * to, max(octaves - 1, 1));
    float lit = saturate(0.95 - 0.55 * shade - 0.25 * thick + 0.35 * (thick - shade));
    float a = saturate(-dot(n, sunDir));
    float3 c = around * 0.75 + sun * (0.62 * lit + 0.5 * pow(a, 24.0) * (1.0 - thick));
    // far ones drown in the haze
    float haze = exp(-far / 16.0);
    return float4(lerp(Back.rgb * 1.02, c, haze), smoothstep(0.0, 0.7, thick) * saturate(haze * 1.6) * 0.95);
}

#endif
