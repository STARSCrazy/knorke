// Takes light away from the opaque picture that the surface programs gave too much of: they do not know the picture's
// depth, so they miss the contact shadows, the ambient occlusion that is to darken the light around alone, and the
// capsules. The pixel is lit once more as a matte surface, before and after, and the picture is multiplied by what is
// left of its light. Exact on matte surfaces that take the plain Lambert light, close on the others: what a surface
// mirrors goes with the light it scatters. Under fog a second draw adds the fog's share of the colour back, which the
// multiplication took with it.
#define SCENE3D_SHUT t2
#define SCENE3D_SHUT_POINT s2
#define SCENE3D_SUN_MAP t3
#define SCENE3D_CUBE_MAP t4
#define SCENE3D_SURFACE t5
#define SCENE3D_PROBE t6
#include "scene3d_relight.hlsli"
#include "scene3d_capsule.hlsli"

// The map of scene3d_contact.frag.hlsl.
Texture2D<float4> Contact : register(t1, space2);
SamplerState ContactPoint : register(s1, space2);
STORAGE_BUFFER(GpuCapsule, Capsules, t7, space2);

// What pixel p keeps of its light, if so much of the light around and of sun and strongest lamp is left.
float3 Kept(int2 p, float d, float around, float2 contact)
{
    Spot s;
    // the mean of ones is not always one
    uint capsules = uint(Spare.y);
    if ((around >= 1.0 && capsules == 0u && all(contact > 0.9999)) || !SpotAt(p, s)) {
        return 1.0;
    }
    float2 past = 1.0;
    for (uint c = 0u; c < capsules; c++) {
        past *= PastCapsule(STORAGE_LOAD(GpuCapsule, Capsules, c), s.pos, s.normal, SunDir.w != 0.0 ? -SunDir.xyz : 0.0);
    }
    around *= past.x;
    contact.x *= past.y;
    if (around >= 1.0 && all(contact > 0.9999)) {
        return 1.0;
    }
    float4 position = float4(float2(p) + 0.5, d, 1.0);
    float3 before = Around(s.pos, s.normal);
    float3 after = before * around;
    float3 sun = SunLight(position, s);
    before += sun;
    after += sun * contact.x;
    float most = 0.0;
    float3 lamp = 0.0; // the light of the strongest, whose contact shadows the map holds
    for (uint k = 0u; k < Counts.x; k++) {
        float3 to;
        float far, lean;
        float3 e = LampLight(k, s, to, far, lean);
        float strength = Strength(e);
        if (strength <= 0.0) {
            continue;
        }
        e *= PointShadow(k, position, s.pos, s.normal, float4(s.normal, 0.0), 0.0, s.pos + to, far, lean);
        before += e;
        after += e;
        if (strength > most) {
            most = strength;
            lamp = e;
        }
    }
    after -= lamp * (1.0 - contact.y);
    before = saturate(StepLight(before, Counts.y));
    after = saturate(StepLight(after, Counts.y));
    return select(before > 0.0, after / before, 1.0);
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
        kept = Kept(p, face.x, Reach.y > 0.0 ? 1.0 - ShutOff(p, face, on) : 1.0, contact);
    }
    return float4(fog ? Shade.rgb * FogShare(face.x) * (1.0 - kept) : kept, 1.0);
}
