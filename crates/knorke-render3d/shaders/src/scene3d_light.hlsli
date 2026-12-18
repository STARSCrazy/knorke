// The frame's light (3D-3 C1) in the surface programs, as the CPU light (knorke-lighting light_at_impl) computes it
// per sample and the CPU renderer (shade.rs surface_h) applies it: ambient, the sun with Lambert and its hard shadow
// (C2, SunShadow), the frame's point lights with Lambert and falloff (billboards as facing each light), times the
// draw light, stepped by the light levels and clamped. Without lighting the unlit factor: the clamped draw light,
// stepped.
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
    float4 Shadow;       // 1 = sun shadow on, bias, map size in texels; the depth axis is SunDir
    float4 Points[2 * MAX_LIGHTS]; // per light: position, radius; colour times flickered strength
};

// The sun shadow map (R32F, linear depth along SunDir), read with Load only.
Texture2D<float> SunShadowMap : register(t0, space2);

// Vec3::dot, left to right.
float Dot3(float3 a, float3 b)
{
    precise float d = a.x * b.x + a.y * b.y + a.z * b.z;
    return d;
}

// knorke-lighting shadow.rs lookup for the sun map: 1 lit, 0 in shadow; outside the map's area or depth range lit.
// The bias is the CPU's slope_bias for n.l = ndl.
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
    precise float bias = Shadow.y + 2.0 * Shadow.y * (1.0 - saturate(ndl));
    precise float behind = lz - bias;
    return behind > blocker ? 0.0 : 1.0;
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

// The light factor of a surface pixel (SV_Position `position`), with its front normal (xyz, w = 1 billboard)
// and the draw light.
float3 SurfaceLight(float4 position, float4 normal, float light)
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
        l += Points[2u * k + 1u].rgb * ndl * fall;
    }
    precise float3 lit = l * light;
    return saturate(StepLight(lit, Counts.y));
}

#endif
