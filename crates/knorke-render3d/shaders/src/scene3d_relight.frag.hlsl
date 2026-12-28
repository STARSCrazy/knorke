// Corrects the light of the opaque picture: the surface programs do not know its depth, so they miss the contact
// shadows, the ambient occlusion that is to darken the light around alone, the capsules, and the light other surfaces
// send on. The pixel is lit once more as a matte surface, before and after, and the picture is multiplied by what is
// left of its light. Exact on matte surfaces that take the plain Lambert light, close on the others: what a surface
// mirrors goes with the light it scatters. Under fog a second draw adds the fog's share of the colour back, which the
// multiplication took with it.
#define SCENE3D_SHUT t2
#define SCENE3D_SHUT_POINT s2
#define SCENE3D_SUN_MAP t4
#define SCENE3D_CUBE_MAP t5
#define SCENE3D_SURFACE t6
#define SCENE3D_PROBE t7
#define SCENE3D_INFOS t9
#define SCENE3D_POOL t10
#define SCENE3D_MANY t11
#define SCENE3D_SRGB t12
#include "scene3d_relight.hlsli"
#include "scene3d_capsule.hlsli"
#include "scene3d_bounce.hlsli"

// The map of scene3d_contact.frag.hlsl.
Texture2D<float4> Contact : register(t1, space2);
SamplerState ContactPoint : register(s1, space2);
STORAGE_BUFFER(GpuCapsule, Capsules, t8, space2);
// The map of scene3d_bounce.frag.hlsl.
Texture2D<float4> Bounced : register(t3, space2);
SamplerState BouncedPoint : register(s3, space2);

// The light other surfaces send on to pixel p, whose face is as from OnFace: the 4 x 4 texels around it, the nearer the
// more, by their depth.
float3 Sent(int2 p, float3 face)
{
    int2 size = int2(ceil(Reach.zw / float(kScale)));
    int2 first = ((p - kOff) >> 2) - 1;
    float4 sum = 0.0;
    for (int k = 0; k < 16; k++) {
        int2 t = first + int2(k & 3, k >> 2);
        if (any(t < 0) || any(t >= size)) {
            continue;
        }
        float4 c = Bounced.Load(int3(t, 0));
        float2 way = float2(t * kScale + kOff - p);
        float2 near = saturate(1.0 - abs(way) / float(2 * kScale));
        float there = face.x + dot(face.yz, way);
        sum += float4(c.rgb, 1.0) * (near.x * near.y * SameFace(c.w, there, face.x).x);
    }
    if (sum.w <= 0.0) {
        return 0.0;
    }
    // it comes from the graded picture, and the grade's tint lies on this pixel already
    return Bounce.x * sum.rgb / sum.w / (LookOn.x != 0u ? max(GradeTint.rgb, 1e-4) : 1.0);
}

// What pixel p keeps of its light, if so much of the light around and of sun and strongest lamp is left and `sent` comes on
// top; above 1 = it gets more.
float3 Kept(int2 p, float d, float around, float2 contact, float3 sent)
{
    Spot s;
    // the mean of ones is not always one
    uint capsules = uint(Spare.y);
    bool same = all(sent <= 0.0);
    if ((same && around >= 1.0 && capsules == 0u && all(contact > 0.9999)) || !SpotAt(p, s)) {
        return 1.0;
    }
    float2 past = 1.0;
    for (uint c = 0u; c < capsules; c++) {
        past *= PastCapsule(STORAGE_LOAD(GpuCapsule, Capsules, c), s.pos, s.normal, SunDir.w != 0.0 ? -SunDir.xyz : 0.0);
    }
    around *= past.x;
    contact.x *= past.y;
    if (same && around >= 1.0 && all(contact > 0.9999)) {
        return 1.0;
    }
    float4 position = float4(float2(p) + 0.5, d, 1.0);
    float3 before = Around(s.pos, s.normal);
    float3 after = before * around + sent;
    float3 sun = SunOn(position, s);
    before += sun;
    after += sun * contact.x;
    float most = 0.0;
    float3 lamp = 0.0; // the light of the strongest, whose contact shadows the map holds
    for (uint k = 0u; k < Counts.x; k++) {
        float3 to;
        float far, lean;
        float3 e = LampLight(LampAt(k), s, to, far, lean);
        float strength = Strength(e);
        if (strength <= 0.0) {
            continue;
        }
        // a billboard's shadow is that of its axis, which nobody knows here: its lamps count as if nothing stood
        // before them
        if (!s.board && Points[2u * k + 1u].w != 0.0) {
            e *= PointShadow(k, position, s.pos, s.normal, float4(s.normal, 0.0), 0.0, s.pos + to, far, lean);
        }
        before += e;
        after += e;
        if (strength > most) {
            most = strength;
            lamp = e;
        }
    }
    after -= lamp * (1.0 - contact.y);
    if (ManyRows.z != 0u) {
        uint2 run = ManyRun(position.xy, s.at.z);
        [loop] for (uint j = run.x; j < run.x + run.y; j++) {
            float3 to;
            float far, lean;
            float3 e = LampLight(ManyLamp(j), s, to, far, lean);
            before += e;
            after += e;
        }
    }
    // graded as the picture, or coloured light would show in one without colours
    before = Grade(saturate(StepLight(before, Counts.y)));
    after = max(Grade(saturate(StepLight(after, Counts.y))), 0.0);
    // past the largest half float the blend may turn a black channel into NaN
    return select(before > 0.0, min(after / before, 65504.0), 1.0);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    bool fog = Spare.w != 0.0; // the second draw
    float3 face;
    float4 on[4];
    float3 kept = 1.0;
    if (OnFace(p, face, on)) {
        float2 contact = 1.0;
        if (Spare.x > 0.0) {
            contact = 0.0;
            float say = 0.0;
            for (int b = 0; b < 4; b++) {
                float2 uv = float2(p + kBlocks[b]) / Reach.zw;
                contact += float2(dot(on[b], Contact.GatherRed(ContactPoint, uv)),
                                  dot(on[b], Contact.GatherGreen(ContactPoint, uv)));
                say += dot(on[b], 1.0);
            }
            contact /= say;
        }
        kept = Kept(p, face.x, Reach.y > 0.0 ? 1.0 - ShutOff(p, face, on) : 1.0, contact,
                    Bounce.x > 0.0 ? Sent(p, face) : 0.0);
    }
    return float4(fog ? Shade.rgb * FogShare(face.x) * (1.0 - kept) : kept, 1.0);
}
