// The air (`Air` of air.rs in knorke-scene3d, whose functions these are): what it adds to a ray and what it lets
// through, and the table of the whole sky. Lengths in kilometres. A white surface in the sun above the air is 1.
//
// A program that needs the tables of air.rs defines SCENE3D_AIR_THROUGH and SCENE3D_AIR_AGAIN as their texture
// registers and the same with _S as the samplers'; one that reads the sky defines SCENE3D_AIR_SKY.
#ifndef KNORKE_SCENE3D_AIR_HLSLI
#define KNORKE_SCENE3D_AIR_HLSLI

// `AirUniform` of knorke-render3d (air.rs).
cbuffer AirFrame : register(SCENE3D_AIR)
{
    float4 ToSun;      // unit vector; w: strength of the sky, 0 = there is no air
    float4 AirEye;     // height (km) of the eye the sky's table is of, haze, brightness of the sun's disc
    float4 AirGround;  // linear colour of the land
    float4 AirZenith;  // the sky straight up
};

static const float kEarth = 6360.0;
static const float kTop = 6460.0;
static const float3 kRayleigh = float3(5.802e-3, 13.558e-3, 33.1e-3);
static const float3 kOzone = float3(0.650e-3, 1.881e-3, 0.085e-3);
static const float2 kDust = float2(3.996e-3, 8.396e-3); // scatters, takes away
static const float kAhead = 0.8;
static const float kSunWide = 0.0047;
static const float2 kThrough = float2(96.0, 24.0);
static const float2 kAgain = float2(32.0, 12.0);
static const float2 kSkySize = float2(192.0, 128.0);

float Horizon(float h) { return -sqrt(h * (2.0 * kEarth + h)) / (kEarth + h); }

float HeightAlong(float h, float up, float t)
{
    float a = h * (2.0 * kEarth + h) + 2.0 * (kEarth + h) * t * up + t * t;
    return a / (sqrt(max(kEarth * kEarth + a, 0.0)) + kEarth);
}

// Kilometres to the end of the air, or to the ground (below the horizon).
float Reach(float h, float up)
{
    float r = kEarth + h;
    float b = r * up;
    if (up < Horizon(h)) {
        return -b - sqrt(max(b * b - h * (2.0 * kEarth + h), 0.0));
    }
    return -b + sqrt(max(b * b + (kTop - r) * (kTop + r), 0.0));
}

// Where in a table of `size` texels the share `at` (0..1, first to last texel) lies.
float2 Inside(float2 at, float2 size) { return (saturate(at) * (size - 1.0) + 0.5) / size; }

#ifdef SCENE3D_AIR_THROUGH
Texture2D<float4> Through : register(SCENE3D_AIR_THROUGH, space2);
SamplerState ThroughLinear : register(SCENE3D_AIR_THROUGH_S, space2);
Texture2D<float4> Again : register(SCENE3D_AIR_AGAIN, space2);
SamplerState AgainLinear : register(SCENE3D_AIR_AGAIN_S, space2);

// The sunlight at height h under a sun whose sine over the level is `up`.
float3 SunlightAt(float h, float up)
{
    float edge = Horizon(h);
    float risen = saturate((up - edge) / (2.0 * kSunWide) + 0.5);
    float below = sqrt(h * (2.0 * kEarth + h));
    float longest = sqrt((kTop - kEarth) * (kTop + kEarth));
    float least = kTop - kEarth - h;
    float d = Reach(h, max(up, edge));
    float2 at = float2((d - least) / (below + longest - least), below / longest);
    return risen * Through.SampleLevel(ThroughLinear, Inside(at, kThrough), 0.0).rgb;
}

// What the air adds to a ray of `far` kilometres from height h along the unit vector n (rgb), and the share of what is
// behind it that it lets through (`left`).
float3 AirAlong(float h, float3 n, float far, int steps, out float3 left)
{
    float toward = dot(n, ToSun.xyz);
    float thinPhase = 3.0 / 16.0 * (1.0 + toward * toward);
    float a = 1.0 + kAhead * kAhead - 2.0 * kAhead * toward;
    float dustPhase = 0.25 * (1.0 - kAhead * kAhead) / (a * sqrt(a));
    float3 seen = 0.0;
    left = 1.0;
    float from = 0.0;
    for (int k = 0; k < steps; k++) {
        // short steps near the eye, where the air is thick
        float u = (float(k) + 1.0) / float(steps);
        float to = far * u * u;
        float t = 0.5 * (from + to);
        float here = max(HeightAlong(h, n.y, t), 0.0);
        float up = ((kEarth + h) * ToSun.y + t * toward) / (kEarth + here);
        float3 thin = kRayleigh * exp(-here / 8.0);
        float dust = AirEye.y * exp(-here / 1.2);
        float3 lost = thin + kDust.y * dust + kOzone * max(1.0 - abs(here - 25.0) / 15.0, 0.0);
        dust *= kDust.x;
        float2 at = float2(0.5 + 0.5 * up, sqrt(here / (kTop - kEarth)));
        float3 often = Again.SampleLevel(AgainLinear, Inside(at, kAgain), 0.0).rgb;
        float3 source = SunlightAt(here, up) * (thin * thinPhase + dust * dustPhase) + often * (thin + dust);
        float3 passed = exp(-lost * (to - from));
        seen += left * source / lost * (1.0 - passed);
        left *= passed;
        from = to;
    }
    return seen * ToSun.w;
}
#endif

// The table of the sky: across from the sun to the point opposite, finer at the sun; down from straight up, finer at
// the horizon, which lies in the middle. The sky is the same on both sides of the sun.
static const float kHalfPi = 1.57079633;

float2 SkyUv(float3 n)
{
    float horizon = asin(Horizon(AirEye.x));
    float over = asin(clamp(n.y, -1.0, 1.0)) - horizon;
    // both halves end on the horizon, so that no texel mixes sky and land
    float share = sqrt(saturate(over >= 0.0 ? over / (kHalfPi - horizon) : -over / (kHalfPi + horizon)));
    float2 rows = float2(0.5 * kSkySize.y - 1.0, 0.5 * kSkySize.y);
    float row = over >= 0.0 ? rows.x * (1.0 - share) : rows.y + rows.x * share;
    float2 flat = n.xz / max(length(n.xz), 1e-6);
    float2 sun = ToSun.xz / max(length(ToSun.xz), 1e-6);
    float across = sqrt(saturate(0.5 - 0.5 * dot(flat, sun)));
    return float2(across * (kSkySize.x - 1.0) + 0.5, row + 0.5) / kSkySize;
}

// The direction a texel of the table stands for (the way back of SkyUv), with the sun ahead along x.
float3 SkyRay(float2 texel)
{
    float horizon = asin(Horizon(AirEye.x));
    float half_ = 0.5 * kSkySize.y;
    float share = texel.y < half_ ? 1.0 - texel.y / (half_ - 1.0) : (texel.y - half_) / (half_ - 1.0);
    share *= share;
    // a hair off the horizon, to its own side
    float over = texel.y < half_ ? max(share * (kHalfPi - horizon), 1e-5) : -max(share * (kHalfPi + horizon), 1e-5);
    float2 up;
    sincos(horizon + over, up.y, up.x);
    float u = texel.x / (kSkySize.x - 1.0);
    float c = 1.0 - 2.0 * u * u;
    return float3(up.x * c, up.y, up.x * sqrt(saturate(1.0 - c * c)));
}

#ifdef SCENE3D_AIR_SKY
Texture2D<float4> SkyTable : register(SCENE3D_AIR_SKY, space2);
SamplerState SkyLinear : register(SCENE3D_AIR_SKY_S, space2);

// The sky or the land towards n; a: the share of what lies behind the air that shows.
float4 AirSky(float3 n) { return SkyTable.SampleLevel(SkyLinear, SkyUv(n), 0.0); }
#endif

#endif
