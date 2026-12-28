// The particles of a swarm (`Swarm` of knorke-scene3d): where each is follows from its number and the time alone.
#include "scene3d.hlsli"
#include "scene3d_swarm.hlsli"

// The light table, for whole particles.
#define SCENE3D_LIGHT_ONLY b2, space1
#define SCENE3D_LAMPS
#include "scene3d_light.hlsli"

// `SwarmUniform` of renderer/swarm.rs.
cbuffer SwarmDraw : register(b1, space1)
{
    float4 At;       // xyz; seconds the longest lives
    float4 Half;     // xyz; 1 = round
    float4 Velocity; // xyz; cosine of the spread
    float4 Gravity;  // xyz; drag
    float4 Air;      // the wind; seconds of its way a streak is long
    float4 Eddies;   // how far they carry it off, 1 / their size, how far they have drifted, how uneven
    float4 Size;     // at the start and at the end, turns a second, distance it fades over before a surface
    float4 Colors[3];
    float4 Births;   // each lives once: 1, seconds since the first start, seconds the starts take. Else 0, the share of the present
                     // life span that is over, and the ages of what started first and last
    uint4 Bits;      // seed, number of the present life span, texture, pictures in a row + 256 rows + 65536 lit + 131072 additive
};

uint Mixed32(uint x)
{
    // PCG (Jarzynski and Olano, "Hash Functions for GPU Rendering", 2020)
    x = x * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28) + 4u)) ^ x) * 277803737u;
    return (x >> 22) ^ x;
}

static uint Lot;

float Draw01()
{
    Lot = Mixed32(Lot);
    return float(Lot >> 8) / 16777216.0;
}

float3 Around()
{
    float y = 2.0 * Draw01() - 1.0;
    float s, c;
    sincos(6.2831853 * Draw01(), s, c);
    return float3(sqrt(1.0 - y * y) * float2(c, s), y).xzy;
}

// An eddying stream without source or sink (Arnold-Beltrami-Childress flow) in three sizes, about 1 fast.
float3 Eddy(float3 p, float drift)
{
    float3 v = 0.0;
    float a = 0.6;
    for (uint k = 0u; k < 3u; k++) {
        float3 q = p + drift * float3(1.0, 0.7, -0.4);
        v += a * (sin(q.zxy) + cos(q.yzx));
        // turned and finer
        p = 1.9 * float3(0.36 * p.x + 0.48 * p.y - 0.8 * p.z, -0.8 * p.x + 0.6 * p.y, 0.48 * p.x + 0.64 * p.y + 0.6 * p.z) + 3.7;
        a *= 0.55;
    }
    return v;
}

// The light on a particle at `p` as the CPU's light_point: ambient, the sun as from above, each lamp as facing it.
float3 LightAt(float3 p)
{
    float3 l = Ambient.rgb + SunColor.rgb * (SunDir.w * max(-SunDir.y, 0.0));
    for (uint k = 0u; k < Counts.x; k++) {
        Lamp lamp = LampAt(k);
        float3 to = lamp.at.xyz - p;
        float d = max(length(to), 1e-6);
        float share = LampFalloff(lamp, d) * ConeFactor(lamp, to, d);
        if (IsPanel(lamp)) {
            float seen = PanelShare(lamp, to, d);
            share *= seen / (1.0 + 0.5 * seen); // Panel::share
        }
        l += lamp.color.rgb * share;
    }
    return saturate(l);
}

static const float2 kCorner[6] = { float2(-1.0, 1.0), float2(1.0, 1.0), float2(1.0, -1.0),
                                   float2(-1.0, 1.0), float2(1.0, -1.0), float2(-1.0, -1.0) };

SwarmOut main(uint vertexId : SV_VertexID)
{
    SwarmOut o = (SwarmOut)0;
    o.position = kCulled;
    uint own = vertexId / 6u;
    float2 corner = kCorner[vertexId % 6u];

    // born when? each has a place in the life span that stays its own, and a new lot in every one
    Lot = Mixed32(Bits.x) + own;
    float turn = Draw01();
    float age;
    if (Births.x != 0.0) {
        age = Births.y - turn * Births.z;
    } else {
        bool before = turn > Births.y;
        age = (Births.y - turn + (before ? 1.0 : 0.0)) * At.w;
        if (age > Births.z || age < Births.w) {
            return o;
        }
        Lot += Mixed32(Bits.y - (before ? 1u : 0u));
    }
    float life = At.w * (0.5 + 0.5 * Draw01());
    if (!(age >= 0.0 && age < life)) {
        return o;
    }
    float t = age / life;

    float3 from = Around() * pow(Draw01(), 1.0 / 3.0);
    float3 box = float3(Draw01(), Draw01(), Draw01()) * 2.0 - 1.0;
    float3 p = At.xyz + Half.xyz * (Half.w != 0.0 ? from : box);
    // evenly within the cone
    float speed = length(Velocity.xyz) * (1.0 - Eddies.w * Draw01());
    float3 v = Around();
    if (Velocity.w > -1.0) {
        float3 z = normalize(Velocity.xyz + float3(0.0, 1e-12, 0.0));
        float c = lerp(1.0, Velocity.w, Draw01());
        float3 side = cross(v, z);
        v = z * c + side * (sqrt(max(1.0 - c * c, 0.0)) / max(length(side), 1e-6));
    }
    v *= speed;
    float drag = Gravity.w;
    if (drag >= 0.01) {
        // towards the speed at which the air holds it
        float3 last = Air.xyz + Gravity.xyz / drag;
        float left = exp(-drag * age);
        p += last * age + (v - last) * ((1.0 - left) / drag);
        v = last + (v - last) * left;
    } else {
        p += v * age + Gravity.xyz * (0.5 * age * age);
        v += Gravity.xyz * age;
    }
    if (Eddies.x > 0.0) {
        // it needs a while to go along
        p += Eddy(p * Eddies.y, Eddies.z) * (Eddies.x * age / (age + 1.0));
    }

    float3 at = ToView(p);
    if (!(at.z > Proj.w)) {
        return o;
    }
    float size = lerp(Size.x, Size.y, t) * (1.0 - 0.7 * Eddies.w * Draw01());
    float4 color = t < 0.5 ? lerp(Colors[0], Colors[1], 2.0 * t) : lerp(Colors[1], Colors[2], 2.0 * t - 1.0);
    // no narrower than a pixel, and paler for it
    float pixel = at.z / Proj.z;
    float wide = max(size, pixel);
    color.a *= size / wide;
    float2 x = float2(1.0, 0.0);
    float high = wide;
    if (Air.w > 0.0) {
        // along what is seen of its way
        float3 w = float3(dot(v, Right.xyz), dot(v, Up.xyz), dot(v, Forward.xyz));
        float2 way = (w.xy - at.xy / at.z * w.z) * Air.w;
        float far = length(way);
        x = far > 1e-6 ? float2(way.y, -way.x) / far : x;
        high += far;
    } else {
        color.a *= size / wide; // both ways too narrow
        float s, c;
        sincos(6.2831853 * (Draw01() + Size.z * age * (2.0 * Draw01() - 1.0)), s, c);
        x = Size.z != 0.0 ? float2(c, s) : x;
    }
    at.xy += 0.5 * (x * corner.x * wide + float2(-x.y, x.x) * corner.y * high);

    uint4 grid = uint4(Bits.w & 255u, (Bits.w >> 8) & 255u, 0u, 0u);
    uint picture = min(uint(t * float(grid.x * grid.y)), grid.x * grid.y - 1u);
    float2 cell = float2(picture % grid.x, picture / grid.x);
    float2 uv = 0.5 + 0.5 * float2(corner.x, -corner.y);
    o.uv = (cell + uv) / float2(grid.xy);
    o.frame = float4(cell, cell + 1.0) / float4(grid.xyxy);
    o.texture = Bits.z;
    o.look = float4((Bits.w >> 17) & 1u, Size.w, 0.0, 0.0);
    o.color = color;
    if (((Bits.w >> 16) & 1u) != 0u && Ambient.w != 0.0) {
        o.color.rgb *= LightAt(p);
    }
    o.position = ClipPosition(at);
    return o;
}
