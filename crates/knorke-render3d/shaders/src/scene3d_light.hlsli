// The frame's light (3D-3 C1) in the surface programs, as the CPU light (knorke-lighting light_at_impl) computes it
// per sample and the CPU renderer (shade.rs surface_h) applies it: ambient, the sun with Lambert and its hard shadow
// (C2, SunShadow), the frame's point lights with Lambert, falloff and their hard shadow (C3, PointShadow; billboards
// as facing each light), times the draw light, stepped by the light levels and clamped. Without lighting the unlit
// factor: the clamped draw light, stepped.
#ifndef KNORKE_SCENE3D_LIGHT_HLSLI
#define KNORKE_SCENE3D_LIGHT_HLSLI

#define MAX_LIGHTS 16

// `LightUniform` of knorke-render3d (light.rs).
cbuffer Light : register(b1, space3)
{
    float4 LightEye;     // view as ViewUniform: eye xyz
    float4 LightRight;   // xyz
    float4 LightUp;      // xyz
    float4 LightForward; // xyz
    float4 LightProj;    // cx, cy, focal, near (pixels)
    float4 Ambient;      // linear rgb; w: 1 = lighting on
    float4 SunDir;       // normalized direction the light travels; w: 1 = sun
    float4 SunColor;     // colour times strength
    uint4 Counts;        // point lights, light levels
    float4 ShadowOrigin; // sun shadow box (shadow.rs SunRows): origin xyz, half size
    float4 ShadowRight;  // map x axis, near depth
    float4 ShadowUp;     // map y axis, far depth
    float4 Shadow;       // 1 = sun shadow on, bias, map size, cube face size (texels); the depth axis is SunDir
    float4 Points[2 * MAX_LIGHTS]; // per light: position, radius; colour times flickered strength, cube atlas row + 1
};

// The sun shadow map (R32F, linear depth along SunDir), read with Load only.
Texture2D<float> SunShadowMap : register(t0, space2);
// The cube atlas (R32F): per shadowing point light a row of its six faces, +x -x +y -y +z -z, linear depth along
// each face's axis.
Texture2D<float> CubeShadowMap : register(t1, space2);

// Vec3::dot, left to right.
float Dot3(float3 a, float3 b)
{
    precise float d = a.x * b.x + a.y * b.y + a.z * b.z;
    return d;
}

// knorke_scene3d::light::slope_bias of the frame's bias for n.l = ndl.
float SlopeBias(float ndl)
{
    precise float bias = Shadow.y + 2.0 * Shadow.y * (1.0 - saturate(ndl));
    return bias;
}

// knorke-lighting shadow.rs lookup for the sun map: 1 lit, 0 in shadow; outside the map's area or depth range lit.
float SunShadow(float3 pos, float ndl)
{
    if (Shadow.x == 0.0) {
        return 1.0;
    }
    precise float3 d = pos - ShadowOrigin.xyz;
    precise float lx = Dot3(d, ShadowRight.xyz);
    precise float ly = Dot3(d, ShadowUp.xyz);
    precise float lz = Dot3(d, SunDir.xyz);
    if (lz < ShadowRight.w || lz > ShadowUp.w) {
        return 1.0;
    }
    float halfSize = ShadowOrigin.w;
    float n = Shadow.z;
    precise float x = (lx / halfSize * 0.5 + 0.5) * n;
    precise float y = (0.5 - ly / halfSize * 0.5) * n;
    if (!(x >= 0.0 && y >= 0.0 && x < n && y < n)) {
        return 1.0;
    }
    float blocker = SunShadowMap.Load(int3(int(x), int(y), 0));
    precise float behind = lz - SlopeBias(ndl);
    return behind > blocker ? 0.0 : 1.0;
}

// knorke-lighting shadow.rs lookup_cube: the face by the largest axis of world - light (cube_face, ties to x, then y),
// the point in its light space with the exact axis swaps of cube_light, then as lookup on atlas row `row`.
float CubeShadow(float3 world, float3 light, float bias, uint row)
{
    precise float3 d = world - light;
    float ax = abs(d.x);
    float ay = abs(d.y);
    float az = abs(d.z);
    uint face;
    float3 l;
    if (ax >= ay && ax >= az) {
        face = d.x >= 0.0 ? 0u : 1u;
        l = d.x >= 0.0 ? float3(-d.z, d.y, d.x) : float3(d.z, d.y, -d.x);
    } else if (ay >= az) {
        face = d.y >= 0.0 ? 2u : 3u;
        l = d.y >= 0.0 ? float3(-d.x, d.z, d.y) : float3(d.x, d.z, -d.y);
    } else {
        face = d.z >= 0.0 ? 4u : 5u;
        l = d.z >= 0.0 ? d : float3(-d.x, d.y, -d.z);
    }
    if (l.z <= 0.0) {
        return 1.0;
    }
    float n = Shadow.w;
    precise float iw = 1.0 / l.z;
    precise float x = (l.x * iw * 0.5 + 0.5) * n;
    precise float y = (0.5 - l.y * iw * 0.5) * n;
    if (!(x >= 0.0 && y >= 0.0 && x < n && y < n)) {
        return 1.0;
    }
    uint size = uint(n);
    float blocker = CubeShadowMap.Load(int3(int(face * size) + int(x), int(row * size) + int(y), 0));
    precise float behind = l.z - bias;
    return behind > blocker ? 0.0 : 1.0;
}

// The shadow of point light `k` (at `lp`, distance d, n.l = ndl) on a surface point, as light_at_impl: pushed about one
// texel at its distance along the normal (normal offset); a billboard (normal.w 1) looks up on its axis at the pixel's
// height, about one texel towards the light (billboard_point_shadow), where its own caster stands.
float PointShadow(uint k, float3 pos, float3 n, float4 normal, float2 axis, float3 lp, float d, float ndl)
{
    float row = Points[2u * k + 1u].w;
    if (row == 0.0) {
        return 1.0;
    }
    uint r = uint(row) - 1u;
    if (normal.w != 0.0) {
        precise float3 q = float3(axis.x, pos.y, axis.y);
        precise float3 to = lp - q;
        precise float3 h = float3(to.x, 0.0, to.z);
        precise float hl = sqrt(Dot3(h, h));
        precise float3 hn = hl > 1e-6 ? h * (1.0 / hl) : float3(0.0, 0.0, 0.0);
        precise float texel = 2.0 * sqrt(Dot3(to, to)) / Shadow.w;
        precise float3 p = q + hn * (1.5 * texel);
        return CubeShadow(p, lp, SlopeBias(1.0), r);
    }
    precise float texel = 2.0 * d / Shadow.w;
    precise float3 p = pos + n * (1.5 * texel);
    return CubeShadow(p, lp, SlopeBias(ndl), r);
}

// knorke_scene3d::light::falloff: (1 - (d/r)^2)^2 inside the radius, 0 outside.
float Falloff(float d, float r)
{
    if (!(r > 0.0) || !(d < r)) {
        return 0.0;
    }
    precise float q = d / r;
    precise float t = 1.0 - q * q;
    precise float f = t * t;
    return f;
}

// knorke_scene3d::light::step_light: levels steps by the strongest channel, keeping the hue.
float3 StepLight(float3 l, uint levels)
{
    if (levels == 0u) {
        return l;
    }
    float m = max(max(l.x, l.y), l.z);
    if (!(m > 0.0)) {
        return float3(0.0, 0.0, 0.0);
    }
    float n = float(levels);
    precise float s = RoundAway(m * n) / n / m;
    precise float3 o = l * s;
    return o;
}

// The light factor of a surface pixel (SV_Position `position`), with its front normal (xyz, w = 1 billboard), a
// billboard's axis and the draw light.
float3 SurfaceLight(float4 position, float4 normal, float2 axis, float light)
{
    if (Ambient.w == 0.0) {
        // the CPU's unlit shading without fog: clamped light, stepped
        float l = saturate(light);
        if (Counts.y > 0u) {
            float n = float(Counts.y);
            precise float s = RoundAway(l * n) / n;
            l = s;
        }
        return float3(l, l, l);
    }
    // the world position as the CPU's world_pos: the ray through the pixel centre (position.xy) to the view depth,
    // which is near / depth (reverse-Z)
    precise float z = LightProj.w / position.z;
    precise float sx = (position.x - LightProj.x) / LightProj.z;
    precise float sy = (LightProj.y - position.y) / LightProj.z;
    precise float3 ray = LightForward.xyz + LightRight.xyz * sx + LightUp.xyz * sy;
    precise float len = sqrt(Dot3(ray, ray));
    precise float3 r = len > 0.0 ? ray * (1.0 / len) : float3(0.0, 0.0, 0.0);
    precise float3 pos = LightEye.xyz + r * (z / Dot3(r, LightForward.xyz));
    // the normal faces the eye, as the CPU's light samples
    float3 n = normal.xyz;
    if (Dot3(n, pos - LightEye.xyz) > 0.0) {
        n = -n;
    }
    precise float3 l = Ambient.rgb;
    if (SunDir.w != 0.0) {
        float ndl = max(-Dot3(n, SunDir.xyz), 0.0);
        if (ndl > 0.0) {
            l += SunColor.rgb * ndl * SunShadow(pos, ndl);
        }
    }
    for (uint k = 0u; k < Counts.x; k++) {
        float4 p = Points[2u * k];
        precise float3 to = p.xyz - pos;
        float r2 = p.w * p.w * 1.001;
        float dd = Dot3(to, to);
        if (dd > r2) {
            continue;
        }
        precise float d = sqrt(dd);
        float fall = Falloff(d, p.w);
        if (fall <= 0.0 || d <= 0.0) {
            continue;
        }
        precise float ndl = normal.w != 0.0 ? 1.0 : Dot3(n, to) / d;
        if (ndl <= 0.0) {
            continue;
        }
        float shadow = PointShadow(k, pos, n, normal, axis, p.xyz, d, ndl);
        l += Points[2u * k + 1u].rgb * ndl * fall * shadow;
    }
    precise float3 lit = l * light;
    return saturate(StepLight(lit, Counts.y));
}

#endif
