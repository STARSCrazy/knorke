// Takes light away from the opaque picture that the surface programs gave too much of: they do not know the picture's
// depth, so they miss the contact shadows. The pixel is lit once more as a matte surface, before and after, and the
// picture is multiplied by what is left of its light. Exact on matte surfaces that take the plain Lambert light, close on
// the others: what a surface mirrors goes with the light it scatters. Under fog a second draw adds the fog's share
// of the colour back, which the multiplication took with it.
#define SCENE3D_SUN_MAP t2
#define SCENE3D_CUBE_MAP t3
#define SCENE3D_SURFACE t4
#define SCENE3D_PROBE t5
#include "scene3d_relight.hlsli"

// The map of scene3d_contact.frag.hlsl.
Texture2D<float4> Contact : register(t1, space2);
SamplerState ContactPoint : register(s1, space2);

// What pixel p keeps of its light.
float3 Kept(int2 p, float d, float2 contact)
{
    Spot s;
    // the mean of ones is not always one
    if (all(contact > 0.9999) || !SpotAt(p, s)) {
        return 1.0;
    }
    float4 position = float4(float2(p) + 0.5, d, 1.0);
    float3 before = Around(s.pos, s.normal);
    float3 after = before;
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
    float d;
    float4 on[4];
    float3 kept = 1.0;
    if (OnFace(p, d, on)) {
        float2 contact = 0.0;
        float say = 0.0;
        for (int b = 0; b < 4; b++) {
            float2 uv = float2(p + kBlocks[b]) / Reach.zw;
            contact += float2(dot(on[b], Contact.GatherRed(ContactPoint, uv)),
                              dot(on[b], Contact.GatherGreen(ContactPoint, uv)));
            say += dot(on[b], 1.0);
        }
        kept = Kept(p, d, contact / say);
    }
    return float4(fog ? Shade.rgb * FogShare(d) * (1.0 - kept) : kept, 1.0);
}
