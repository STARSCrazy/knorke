// The colour of the sea (`Sea` of sea.rs): what it mirrors, by Fresnel; the ground through the water, less red the
// deeper; the water's own blue-green, brighter in crests against the light; the sun's glitter; foam. On the beach the
// same for a sheet a finger deep and for wet sand.
//
// Waves too small for a pixel are no longer drawn as slopes but widen the glitter and soften the mirror image (Bruneton,
// Neyret and Holzschuch, "Real-time Realistic Ocean Lighting using Seamless Transitions from Geometry to BRDF", 2010).
#define SCENE3D_FRAGMENT
#define SCENE3D_SUN_SHADOW
#define SCENE3D_LAMPS // the sun's mask
#define SCENE3D_SUN_MAP t4
#define SCENE3D_CUBE_MAP t5
#define SCENE3D_INFOS t6
#define SCENE3D_POOL t7
#define SCENE3D_SRGB t8
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#define SCENE3D_SEA b0, space3
#define SCENE3D_AIR b3, space3
#define SCENE3D_AIR_SKY t3
#define SCENE3D_AIR_SKY_S s3
#include "scene3d_sea.hlsli"

Texture2D<float4> Tiles : register(t0, space2);
SamplerState TilesLinear : register(s0, space2);
Texture2D<float4> Foam : register(t1, space2);
SamplerState FoamLinear : register(s1, space2);
Texture2D<float4> Ground : register(t2, space2); // scene3d_sea_ground.frag.hlsl
SamplerState GroundPoint : register(s2, space2);

#include "scene3d_sea_shafts.hlsli"

struct SeaOut
{
    float3 pos : TEXCOORD0;
    float2 rest : TEXCOORD1;
    float3 normal : TEXCOORD2;
    float4 position : SV_Position;
};

// Wet sand is darker than dry, by this much.
static const float3 kWet = float3(0.62, 0.59, 0.56);

float4 FoamAt(float2 xz, float width)
{
    // half a texel inside: the sampler does not repeat
    float2 uv = frac(xz / width);
    return Foam.SampleLevel(FoamLinear, clamp(uv, 0.5 / 512.0, 1.0 - 0.5 / 512.0), 0.0);
}

float3 WorldAt(float2 px, float depth)
{
    return LightEye.xyz + (LightForward.xyz + LightRight.xyz * ((px.x - SeaProj.x) / SeaProj.z)
                           + LightUp.xyz * ((SeaProj.y - px.y) / SeaProj.z)) * depth;
}

// x, y: the pixel of a point, z: its view depth.
float3 PixelOf(float3 p)
{
    float3 d = p - LightEye.xyz;
    float z = dot(d, LightForward.xyz);
    return float3(SeaProj.x + dot(d, LightRight.xyz) / z * SeaProj.z, SeaProj.y - dot(d, LightUp.xyz) / z * SeaProj.z, z);
}

// What stands along the mirrored ray in the picture itself; a: how much of it to take.
float4 Standing(float3 pos, float3 r)
{
    float t = 0.05, last = 0.0;
    for (int k = 0; k < 20; k++) {
        float3 q = PixelOf(pos + r * t);
        if (q.z < SeaProj.w || any(q.xy < 0.0) || any(q.xy >= SeaSize.xy)) {
            return 0.0;
        }
        float4 g = Ground.Load(int3(q.xy, 0));
        float behind = q.z - g.a;
        if (g.a > 0.0 && behind > 0.0 && behind < 0.1 + 1.5 * (t - last)) {
            // not the sand itself, which only a flat ray grazes
            float high = WorldAt(q.xy, g.a).y - pos.y;
            return float4(g.rgb, smoothstep(0.02, 0.06, high) * saturate(2.0 - t / 4.0));
        }
        last = t;
        t = t * 1.3 + 0.03;
    }
    return 0.0;
}

float4 main(SeaOut i) : SV_Target0
{
    int2 pixel = int2(i.position.xy);
    float3 v = LightEye.xyz - i.pos;
    float far = length(v);
    v /= far;
    float z = SeaProj.w / i.position.z;
    float2 at = ShoreAt(i.rest);
    bool coast = Water.z > 0.0;
    Wave w = (Wave)0;
    w.depth = 1e3;
    if (coast) {
        w = Breakers(at, 0.0);
    }
    float4 ground = Ground.Load(int3(pixel, 0));
    float ground_y = coast ? Water.x - w.depth : -1e3;
    // how deep the water is here; the mesh lies a little over the sand, so not by its own height
    float deep = max(i.pos.y - 0.012 - ground_y, 0.0);
    bool sheet = coast && w.height < -w.depth + w.film + 0.01;
    if (sheet) {
        deep = w.film;
    }
    if (sheet && w.film <= 0.0 && w.wet <= 0.0) {
        discard; // dry land
    }
    float3 behind = WorldAt(i.position.xy, ground.a);
    if (sheet && ground.a > 0.0) {
        // what stands on the sand is dry above the sheet
        float2 b = ShoreAt(behind.xz);
        float over = behind.y - (Water.x - Water.z * b.x);
        if (over > w.film + 0.02) {
            discard;
        }
    }
    // metres of water a pixel covers, across and along the view
    float across = far / SeaProj.z;
    float along = across / max(dot(normalize(i.normal), v), 0.02);
    float print = sqrt(across * along);

    float2 slope = 0.0;
    float left = 0.0; // the waves that are too small to see
    for (int k = 0; k < kTiles; k++) {
        float mid = 0.25 * TileWidth(k);
        float share = Afloat(k, sheet ? 0.6 * deep : w.depth + 0.2);
        float seen = 1.0 - smoothstep(0.08, 0.45, print / mid);
        if (seen > 0.0) {
            slope += share * seen * Tiles.SampleLevel(TilesLinear, TileUv(k, 1, i.rest), 0.0).xy;
        }
        left += share * share * (1.0 - seen * seen) * TileSteep(k);
    }
    if (sheet) {
        slope *= 0.6;
    }
    float3 n = normalize(i.normal);
    n = normalize(n / max(n.y, 0.15) - float3(slope.x, 0.0, slope.y));
    if (Drowned(i.position.xy) > 0.0) {
        if (sheet) {
            discard;
        }
        // from below: the whole sky in a round window straight above, around it the water mirrors itself
        float3 m = dot(n, v) > 0.0 ? n : -n;
        float3 sunny = SunColor.rgb * SunDir.w;
        float3 lit = WaterLight(sunny, -SunDir.xyz);
        float3 out_ = refract(-v, m, 1.33);
        float3 above = 0.0;
        float back = 1.0;
        if (dot(out_, out_) > 0.0) {
            back = 0.02 + 0.98 * pow(1.0 - saturate(dot(out_, -m)), 5.0);
            float3 top = Zenith();
            above = ClearSky(out_, top, Sky.w, SunDir.xyz, sunny);
            float4 cloud = CloudsTo(out_, SunDir.xyz, sunny, lerp(Back.rgb, top, 0.4), 3);
            above = lerp(above, cloud.rgb, cloud.a);
            above += sunny * (6.0 * smoothstep(0.996, 0.9995, -dot(out_, SunDir.xyz)));
        }
        float3 r = reflect(-v, m);
        r.y = -abs(r.y);
        // of the ground as much as the water between lets through
        float down = coast ? w.depth / max(-r.y, 0.02) : 1e3;
        float3 c = lerp(above, ThroughWater(0.35 * lit, lit, i.pos.y, r, down), back);
        // foam keeps light out and glows itself
        c = lerp(c, 0.55 * lit, 0.8 * saturate(w.foam * (0.3 + FoamAt(i.rest, 5.3).r)));
        c = ThroughWater(c, lit, LightEye.y, -v, far) + Shafts(-v, far, sunny, -SunDir.xyz, i.position.xy);
        return float4(Grade(c), 1.0);
    }
    if (!sheet && dot(n, v) < 0.02) {
        // a slope that looks away is hidden behind the wave before it
        n = normalize(n + v * (0.02 - dot(n, v)));
    }
    // and the finest, which no tile holds
    float sigma = left + 0.008;

    float3 l = -SunDir.xyz;
    float3 sun = SunColor.rgb * SunDir.w;
    float shadow = SunDir.w != 0.0 && Shadow.x != 0.0 ? SunTap(0u, i.pos, i.pos, 0.0, 0.02) : 1.0;
    if (MaskOf(SunColor.w) != 0u) {
        shadow *= SunShare(i.pos).g; // clouds are grey
    }
    float3 zenith = Zenith();
    float3 around = lerp(Back.rgb, zenith, 0.45);

    // the mirror image, less of it the rougher
    float nv = saturate(dot(n, v));
    float rough = sqrt(sigma);
    float fresnel = 0.02 + 0.98 * pow(1.0 - nv, 5.0 * exp(-2.69 * rough)) / (1.0 + 22.7 * pow(rough, 1.5));
    float3 r = reflect(-v, n);
    r.y = abs(r.y) + 0.35 * rough;
    r = normalize(r);
    float3 mirror = ClearSky(r, zenith, Sky.w, SunDir.xyz, 0.5 * sun);
    float4 cloud = CloudsTo(r, SunDir.xyz, sun, around, 3);
    mirror = lerp(mirror, cloud.rgb, 0.8 * cloud.a);
    if (far < 40.0) {
        float4 stands = Standing(i.pos, r);
        mirror = lerp(mirror, stands.rgb, stands.a);
    }

    // the sun in all the little waves (Beckmann)
    float3 h = normalize(l + v);
    float nh = max(dot(n, h), 1e-3);
    float t2 = (1.0 - nh * nh) / (nh * nh);
    float m2 = 2.0 * sigma + 0.0008;
    float spread = exp(-t2 / m2) / (kPi * m2 * nh * nh * nh * nh);
    float glint = spread * (0.02 + 0.98 * pow(1.0 - saturate(dot(h, v)), 5.0)) / (4.0 * max(nv, 0.12));
    glint *= kPi * saturate(4.0 * dot(n, l));
    // near by a facet is as large as the picture of the sun in it: many small ones in truth
    glint *= lerp(0.35, 1.0, saturate(far / 25.0));
    float3 glitter = sun * (shadow * glint / (1.0 + 0.5 * glint));

    // through the water to the ground, bent by the slope
    float3 light = (sun * (shadow * saturate(l.y)) + around * 0.9);
    float3 through = 0.0;
    float reach = 1e3;
    if (ground.a > 0.0) {
        float2 bend = float2(dot(n, LightRight.xyz) - LightRight.y, LightUp.y - dot(n, LightUp.xyz));
        float2 px = i.position.xy + bend * (SeaProj.z / z * 0.35 * min(deep, 1.0));
        float4 g = Ground.Load(int3(clamp(px, 0.0, SeaSize.xy - 1.0), 0));
        if (g.a < z) {
            g = ground;
            px = i.position.xy;
        }
        float3 b = WorldAt(px, g.a);
        float down = sheet ? deep : max(i.pos.y - b.y, 0.0);
        reach = sheet ? deep : length(b - i.pos);
        through = g.rgb;
        // the waves gather the light in moving strings
        float strings = min(FoamAt(b.xz + 0.11 * Finest.z, 2.9).a, FoamAt(b.zx - 0.13 * Finest.z, 3.7).a);
        float gathers = smoothstep(0.05, 0.4, down) * exp(-down / 1.6) * exp(-across * 90.0) * shadow;
        through *= 1.0 + gathers * (1.9 * strings * strings - 0.2);
        // the ground is wet, but not who stands in the water
        if (!sheet && coast && b.y < Water.x - Water.z * ShoreAt(b.xz).x + 0.03) {
            through *= kWet;
        }
        // the way of the light down to it, too
        through *= exp(-Absorbs.rgb * down * 0.8);
    }
    float3 kept = exp(-Absorbs.rgb * reach);
    float3 body = Deep.rgb * light;
    // shallow water over sand sends back more green
    body += float3(0.0, 0.045, 0.04) * light * exp(-max(deep, 0.0) / 3.5);
    // a crest with the sun behind it lets its light through
    float lit = pow(saturate(dot(v, -normalize(l + 0.4 * n))), 3.0);
    float crest = coast ? saturate(1.3 * w.height) * saturate(1.0 - n.y + 0.3) : 0.0;
    body += float3(0.02, 0.33, 0.27) * sun * (shadow * (0.6 * crest * (0.35 + lit)));
    float3 water = through * kept + body * (1.0 - exp(-(Absorbs.rgb + 0.12) * reach));

    float3 c;
    if (sheet) {
        // wet sand is darker, and under the last of the sheet it still shines
        float wet = max(w.wet, saturate(w.film * 200.0));
        float3 sand = through * lerp(1.0, kWet, wet);
        float shine = wet * smoothstep(0.1, 0.9, wet);
        fresnel = (0.02 + 0.98 * pow(1.0 - saturate(v.y), 5.0)) * lerp(0.75, 1.0, saturate(w.film * 100.0));
        c = lerp(sand, mirror, fresnel * shine) + glitter * shine * 0.4;
        // where the sheet thins out it is no edge
        c = lerp(c, lerp(water * lerp(1.0, kWet, wet), mirror, fresnel) + 0.6 * glitter, saturate(w.film * 60.0));
    } else {
        c = lerp(water, mirror, fresnel) + glitter;
    }

    if (w.foam > 0.0) {
        // it tears into a net as it gets less; from far away only its mean is left
        float2 q = i.rest + Coast.zw * (0.25 * sin(0.4 * Finest.z + 0.1 * at.y));
        float4 big = FoamAt(q, 5.3);
        float4 small = FoamAt(q.yx + 1.7, 1.37);
        float thick = 0.55 * big.r + 0.25 * small.r + 0.35 * (big.b - 0.5) + 0.12 * small.g;
        float blur = saturate(print * 6.0);
        // where it is thrown up water shows between the heaps, drawn out down the face
        float2 f = q + float2(0.0, 0.3 * Finest.z * w.foam);
        float heap = FoamAt(f, 1.9).b;
        float torn = FoamAt(float2(at.y, 0.45 * at.x + 0.5 * Finest.z), 1.15).b;
        w.foam *= lerp(1.0, saturate(0.45 + 1.1 * torn), 0.75 * w.foam * (1.0 - blur));
        float share = smoothstep(1.0 - w.foam, 1.0 - w.foam + 0.32, lerp(thick, 0.45, blur) + 0.42 * w.foam * w.foam);
        // froth: heaps with light and shade of their own
        const float e = 0.03;
        float2 rise = float2(FoamAt(f + float2(e, 0.0), 1.9).b, FoamAt(f + float2(0.0, e), 1.9).b) - heap;
        rise *= 2.6 * w.foam * (1.0 - blur);
        float3 up = normalize(normalize(i.normal) - float3(rise.x, 0.0, rise.y) + float3(small.g - 0.5, 0.0, small.b - 0.5) * 0.3 * (1.0 - blur));
        // light seeps through it: no side is quite dark
        float3 white = 0.86 * (sun * (shadow * (0.38 + 0.62 * saturate(dot(up, l)))) + around * 0.8);
        white *= lerp(1.0, 0.45 + 0.62 * heap + 0.38 * torn, w.foam * (1.0 - blur));
        white *= 0.93 + 0.14 * (lerp(small.g, 0.5, blur) - 0.5);
        c = lerp(c, white, share * lerp(0.75, 0.97, w.foam));
    }
    // the air between: far water takes on the light of the horizon; real air comes after it (scene3d_haze.frag)
    if (ToSun.w <= 0.0) {
        c = lerp(Back.rgb, c, 0.35 + 0.65 * exp(-far / 3500.0));
    }
    return float4(Grade(Fogged(c, z)), 1.0);
}
