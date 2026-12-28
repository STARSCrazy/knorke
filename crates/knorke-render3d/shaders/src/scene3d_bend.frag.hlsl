// A transparent mesh that bends what is seen through it (MeshDraw::bend): the opaque picture behind it, looked up
// along the refracted ray, blurred by the roughness of the surface and in the colour of its texture; the texture's
// own lit colour lies over it by the alpha, highlights and mirror image in full.
#define SCENE3D_FRAGMENT
#define SCENE3D_SMOOTH
#define SCENE3D_SUN_SHADOW
#define SCENE3D_BEHIND
#define SCENE3D_RICH
#include "scene3d.hlsli"
#include "scene3d_photo.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#include "scene3d_relief.hlsli"

cbuffer BlendDraw : register(b0, space3)
{
    float4 Blend; // draw alpha, unused, how much it bends (index of refraction - 1), unused
    float4 Lod;   // texture LOD as scene3d_surface
};

static const int kBendSteps = 24;
static const int kBlurTaps = 32;

// Whether something at view depth `there` (0 = nothing, so endlessly far) lies behind the glass at `z`.
bool IsBehind(float there, float z)
{
    // the picture's depth has 11 bits
    return there == 0.0 || there > 0.998 * z;
}

// The picture at `at`, mixed between its pixels, without what stands before the glass; alpha 0 = nothing else there.
float4 SeenAt(float2 at, float z, float2 size)
{
    at = clamp(at, 0.5, size - 0.5) - 0.5;
    int2 p = int2(at);
    float2 t = at - float2(p);
    float4 c = 0.0;
    for (int k = 0; k < 4; k++) {
        int2 o = int2(k & 1, k >> 1);
        float w = (o.x != 0 ? t.x : 1.0 - t.x) * (o.y != 0 ? t.y : 1.0 - t.y);
        float4 s = Mirrored.Load(int3(min(p + o, int2(size) - 1), 0));
        c += IsBehind(s.a, z) ? w * float4(s.rgb, 1.0) : 0.0;
    }
    return c.a > 0.0 ? float4(c.rgb / c.a, 1.0) : 0.0;
}

// What is seen along the unit direction d from the glass at SV_Position `position`.
float3 Beyond(float4 position, float3 d, float rough)
{
    float2 size;
    Mirrored.GetDimensions(size.x, size.y);
    float z = ViewDepth(position);
    // the ray runs to where its direction vanishes in the picture, x, y and 1 / depth evenly
    float3 b = float3(Dot3(d, LightRight.xyz), Dot3(d, LightUp.xyz), max(Dot3(d, LightForward.xyz), 0.05));
    float2 way = LightProj.xy + float2(b.x, -b.y) * (LightProj.z / b.z) - position.xy;
    float2 room = float2(way.x > 0.0 ? size.x - position.x : position.x, way.y > 0.0 ? size.y - position.y : position.y);
    float end = saturate(min(room.x / max(abs(way.x), 1e-3), room.y / max(abs(way.y), 1e-3)));
    float lo = 0.0;
    float hi = 0.0;
    float seen = 0.0; // the last part of the way where the picture shows what is behind the glass
    bool hit = false;
    for (int k = 1; k <= kBendSteps && !hit; k++) {
        lo = hi;
        hi = end * float(k) / float(kBendSteps);
        float there = Mirrored.Load(int3(min(int2(position.xy + way * hi), int2(size) - 1), 0)).a;
        if (IsBehind(there, z)) {
            seen = hi;
            hit = there > 0.0 && there * (1.0 - hi) <= z;
        }
    }
    for (int j = 0; j < 6 && hit; j++) {
        float mid = 0.5 * (lo + hi);
        float there = Mirrored.Load(int3(int2(position.xy + way * mid), 0)).a;
        if (there > 0.0 && IsBehind(there, z) && there * (1.0 - mid) <= z) {
            hi = mid;
            seen = mid;
        } else {
            lo = mid;
        }
    }
    float2 at = position.xy + way * seen;
    float4 c = SeenAt(at, z, size);
    // the farther behind the glass, the wider; `seen` is that way as a share of the whole one
    float wide = 0.35 * rough * rough * LightProj.z * (hit ? seen : 1.0);
    if (wide > 0.5) {
        float turn = 6.2831853 * DitherAt(position);
        for (int i = 0; i < kBlurTaps; i++) {
            float r = wide * sqrt((float(i) + 0.5) / float(kBlurTaps));
            float a = 2.3999632 * float(i) + turn;
            c += SeenAt(at + r * float2(cos(a), sin(a)), z, size);
        }
    }
    return c.a > 0.0 ? c.rgb / c.a : Mirrored.Load(int3(int2(position.xy), 0)).rgb;
}

float4 main(SurfaceOut i, bool back : SV_IsFrontFace) : SV_Target0 // the CPU's front faces turn the other way
{
    DitherShift = DitherTurn();
    uint id = i.texture & kTexture;
    uint4 info = TextureInfo(id);
    uint whole = info.y;
    float foot = Footprint(info, i.uv, i.position, i.near);
    Grain grain = GrainAt(i.position, i.uv);
    float side = back ? -1.0 : 1.0;
    float3 n = Normalized(i.normal.xyz) * side;
    bool mixed = TextureSmooth(id);
    Reading reading = { i.uv, foot, whole, mixed, true, i.position, Lod, (float2)0, (float2)0 };
    float4 paint = FromCodes(MapAt(id, 1.0, reading));
    uint relief = ReliefOf(id);
    if (relief != 0u) {
        n = Leaned(n, ReliefAt(relief, reading), grain, side);
    }
    float3 eye = Normalized(grain.at);
    // between two vertices a normal may point past the outline
    n = Normalized(n - eye * max(Dot3(n, eye), 0.0));
    Round = n;
    Shine = n;
    float a = saturate(Blend.x * paint.a);
    float rough = SurfaceOf(id).x;
    float3 through = paint.rgb * (1.0 - a);
    if (Ambient.w != 0.0 && rough > 0.0) {
        float w = 1.0 - saturate(-Dot3(n, eye));
        through *= 0.96 * (1.0 - w * w * w * w * w); // the rest it mirrors
    }
    float3 c = SurfaceColor(paint.rgb * a, i.position, float4(n, 0.0), i.axis, i.light, i.texture)
               + GlowAt(ExtrasOf(id), paint.rgb, reading);
    // the picture has the fog of the whole way already
    c -= through * FogColor.rgb * (1.0 - FogFactor(ViewDepth(i.position)));
    return float4(Grade(c) + through * Beyond(i.position, refract(eye, n, 1.0 / (1.0 + Blend.z)), rough), 1.0);
}
