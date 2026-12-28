// Clouds with a body (`Clouds` of air.rs): for one pixel in 4 x 4 the ray through their layer is walked in steps, each
// start a little further on in the next pixel; scene3d_cloud_lay.frag spreads the map over the picture as it does the
// mist's. Where the pattern of scene3d_cloud_noise.frag leaves a cloud, a few steps towards the sun tell how much of
// its light gets there; what a drop sends on goes ahead for the most part, so thin rims before the sun shine, and what
// is scattered often goes anywhere (three terms after Wrenninge, Kulla and Lundqvist, "Oz: The Great and Volumetric",
// 2013). Lengths in kilometres.
// rgb: the colour of the clouds, with the air before them; a: the share they hide.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#define SCENE3D_CLOUDS
#include "scene3d_mist.hlsli"
#define SCENE3D_AIR b3, space3
#define SCENE3D_AIR_THROUGH t1
#define SCENE3D_AIR_THROUGH_S s1
#define SCENE3D_AIR_AGAIN t2
#define SCENE3D_AIR_AGAIN_S s2
#include "scene3d_air.hlsli"
#include "scene3d_clouds.hlsli"

Texture2D<float4> Cube : register(t3, space2);
SamplerState CubeLinear : register(s3, space2);

static const int kSteps = 48;
static const int kSunSteps = 5;
// How deep the small heaps cut into the large ones, whose pattern goes from 0 to 1.
static const float kTorn = 0.35;
// The longest way through the layer that is walked; near the horizon all behind it is hidden anyway.
static const float kFarthest = 30.0;

// The cube of noise at p, which repeats after 1.
float4 CubeAt(float3 p)
{
    p = frac(p) * float(kCube);
    float z = p.z - 0.5;
    int slice = int(floor(z));
    float2 size = float2(kSlices * kCell3, kSlices * kCell3);
    float4 two[2];
    for (int k = 0; k < 2; k++) {
        int s = (slice + k + kCube) % kCube;
        two[k] = Cube.SampleLevel(CubeLinear, (float2(s % kSlices, s / kSlices) * float(kCell3) + 1.0 + p.xy) / size, 0.0);
    }
    return lerp(two[0], two[1], z - floor(z));
}

// Light lost per kilometre at p (x, z: over the ground, y: height); `fine` = with the small heaps at the rims.
float Thickness(float3 p, bool fine)
{
    float share = (p.y - CloudLayer.x) / (CloudLayer.y - CloudLayer.x);
    if (share <= 0.0 || share >= 1.0) {
        return 0.0;
    }
    float3 at = float3(p.x - CloudForm.y, p.z - CloudForm.z, p.y) * CloudForm.x;
    // flat below, round on top; where more clouds are they stand higher
    float where_ = CubeAt(float3(0.2 * at.xy, 0.31)).a;
    float cover = saturate(CloudLayer.z + 2.8 * (where_ - 0.5) * CloudLayer.z * (1.0 - CloudLayer.z));
    float form = smoothstep(0.0, 0.12, share) * smoothstep(0.0, 0.7, 1.0 - share / (0.35 + 0.65 * cover));
    float body = CubeAt(at).r * form - (1.0 - cover);
    if (body <= 0.0) {
        return 0.0;
    }
    if (fine) {
        float torn = 0.65 * CubeAt(3.0 * at).g + 0.35 * CubeAt(7.0 * at).b;
        // wisps below, heaps above
        torn = lerp(1.0 - torn, torn, saturate(4.0 * share));
        body -= kTorn * (1.0 - torn);
    }
    // a heap has hard rims: it is thick from a few metres on
    return CloudLayer.w * saturate(12.0 * body);
}

// The share of light on its way that drops send on by the angle whose cosine is `c`, 1 = everywhere alike.
float SentOn(float c, float g)
{
    float a = 1.0 + g * g - 2.0 * g * c;
    return (1.0 - g * g) / (a * sqrt(a));
}

// Where a ray from height h crosses the sphere at height `at`: both ways, x > y if it does not.
float2 Crosses(float h, float up, float at)
{
    float b = (kEarth + h) * up;
    float d = b * b - (h - at) * (2.0 * kEarth + h + at);
    if (d < 0.0) {
        return float2(1.0, -1.0);
    }
    return float2(-b - sqrt(d), -b + sqrt(d));
}

// The place t along the ray n from the eye at height h, as Thickness takes it.
float3 PlaceAt(float h, float3 n, float t)
{
    return float3(0.001 * LightEye.x + n.x * t, HeightAlong(h, n.y, t), 0.001 * LightEye.z + n.z * t);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 texel = int2(position.xy);
    int2 q = PixelOf(texel);
    float3 ray = LightForward.xyz + LightRight.xyz * ((float(q.x) + 0.5 - MistProj.x) / MistProj.z)
        + LightUp.xyz * ((MistProj.y - float(q.y) - 0.5) / MistProj.z);
    float along = length(ray);
    float3 n = ray / along;
    float h = max(0.001 * LightEye.y, 0.0);
    float2 low = Crosses(h, n.y, CloudLayer.x);
    float2 high = Crosses(h, n.y, CloudLayer.y);
    float a = 0.0, b = 0.0;
    if (h < CloudLayer.x) {
        a = low.y;
        b = n.y < Horizon(h) ? 0.0 : high.y;
    } else {
        a = h > CloudLayer.y ? high.x : 0.0;
        b = low.x < low.y && low.x > 0.0 ? low.x : high.y;
        if (a < 0.0 || high.x > high.y) {
            return 0.0;
        }
    }
    b = min(b, a + kFarthest);
    float d = Z.Load(int3(q, 0));
    if (d > 0.0) {
        b = min(b, 0.001 * along * MistProj.w / d);
    }
    if (a >= b || a > 150.0) {
        return 0.0;
    }
    float first = (float(kBayer4[texel.y & 3][texel.x & 3]) + 0.5) / 16.0;
    float toward = dot(n, CloudSun.xyz);
    float3 sent = float3(0.25 * min(SentOn(toward, 0.8), 12.0), 0.25 * SentOn(toward, 0.4), 0.65 * SentOn(toward, 0.1));
    // from within, steps are short near the eye
    float bend = lerp(2.0, 1.0, saturate(0.5 * a));
    float high_ = CloudLayer.y - CloudLayer.x;
    float left = 1.0;
    float3 seen = 0.0;
    float far = 0.0;
    float from = a;
    float clear_ = a;
    bool within = false;
    for (int s = 0; s < kSteps && left > 0.01; s++) {
        float to = a + (b - a) * pow((float(s) + 1.0) / float(kSteps), bend);
        float t = lerp(from, to, first);
        float step_ = to - from;
        from = to;
        float3 p = PlaceAt(h, n, t);
        float thick = Thickness(p, true);
        if (thick <= 0.0) {
            clear_ = t;
            within = false;
            continue;
        }
        if (!within) {
            // where in the last step the cloud begins, or its rim would show the starts of the steps
            float in_ = t;
            for (int k = 0; k < 4; k++) {
                float middle = 0.5 * (clear_ + in_);
                if (Thickness(PlaceAt(h, n, middle), true) > 0.0) {
                    in_ = middle;
                } else {
                    clear_ = middle;
                }
            }
            step_ = 0.5 * step_ + t - in_;
            p = PlaceAt(h, n, in_);
            within = true;
        }
        float before = 0.0;
        float gone = 0.0;
        for (int k = 0; k < kSunSteps; k++) {
            // each twice as long as the last, as long as the layer is high in all
            float long_ = high_ * float(1u << uint(k)) / float((1u << uint(kSunSteps)) - 1u);
            before += long_ * Thickness(p + CloudSun.xyz * (gone + 0.5 * long_), k < 2);
            gone += long_;
        }
        float share = saturate((p.y - CloudLayer.x) / high_);
        float3 lit = float3(exp(-before), exp(-0.3 * before), exp(-0.08 * before));
        // light has to get in before it comes out: the rims of a heap are darker seen from the sun's side
        float powder = 1.0 - 0.6 * saturate(0.5 - 0.5 * toward) * exp(-2.0 * (before + 0.05 * thick));
        float3 light = CloudLight.rgb * (dot(sent, lit) * powder)
            + lerp(CloudBelow.rgb, CloudAbove.rgb, share) * (0.15 + 0.4 * share);
        float passed = exp(-thick * step_);
        float gives = left * (1.0 - passed);
        seen += gives * light;
        far += gives * t;
        left *= passed;
    }
    float hidden = 1.0 - left;
    if (hidden < 0.004) {
        return 0.0;
    }
    far /= hidden;
    seen /= hidden;
    // the air before them
    if (ToSun.w > 0.0) {
        float3 through;
        float3 air = AirAlong(h, n, far, 8, through);
        seen = seen * through + air;
    } else {
        seen = lerp(CloudBelow.rgb, seen, exp(-far / 25.0));
    }
    return float4(Grade(seen), hidden);
}
