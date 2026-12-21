// The frame's light (3D-3 C1) in the surface programs, as the CPU light (knorke-lighting light_at_impl) computes it
// per sample and the CPU renderer (shade.rs surface_h) applies it: ambient, the sun with Lambert and its hard shadow
// (C2, SunShadow), the frame's point lights with Lambert, falloff and their hard shadow (C3, PointShadow; billboards
// as facing each light), times the draw light, stepped by the light levels and clamped. Soft shadows (C4) take the
// CPU's stepped 3x3 pattern (SoftShadow). Without lighting the unlit factor: the clamped draw light, stepped. Fog
// (C5, SurfaceColor) needs scene3d_look.hlsli included first. Materials (C7, no CPU counterpart) need
// scene3d_texel.hlsli: a texture with a surface adds a specular term (Specular, AmbientSpecular). An environment
// (Environment of light.rs, no CPU counterpart either) takes the place of the ambient light: EnvAround for the
// diffuse light, EnvAlong for what a surface mirrors.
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
    uint4 Counts;        // point lights, light levels, point light soft width (float bits), first surface entry
                         // of the texture table (0 = every texture is matte)
    float4 ShadowOrigin; // sun shadow box (shadow.rs SunRows): origin xyz, half size
    float4 ShadowRight;  // map x axis, near depth
    float4 ShadowUp;     // map y axis, far depth
    float4 Shadow;       // 1 = sun shadow on, bias, map size, cube face size (texels); the depth axis is SunDir
    float4 SunSoft;      // SunDir normalized once more (the soft pattern's axis), sun soft width
    float4 EnvZenith;    // linear rgb times strength; w: 1 = environment on
    float4 EnvHorizon;   // linear rgb times strength
    float4 EnvGround;    // linear rgb times strength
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

// How much nearer to the light than the receiver a blocker must be, per world unit of a soft tap's sideways offset
// (knorke-lighting shadow.rs TAP_CONE).
#define TAP_CONE 2.0

// knorke-lighting shadow.rs lookup_tap for the sun map: 1 lit, 0 in shadow; outside the map's area or depth range
// lit. A tap `lateral` world units beside the receiver point `centre` counts a blocker only in front of the nearer of
// both depths by bias plus TAP_CONE * lateral; lateral 0 is the hard lookup.
float SunTap(float3 pos, float3 centre, float lateral, float bias)
{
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
    precise float z = lz;
    if (lateral > 0.0) {
        precise float3 c = centre - ShadowOrigin.xyz;
        z = min(lz, Dot3(c, SunDir.xyz));
    }
    precise float behind = z - bias - TAP_CONE * lateral;
    return behind > blocker ? 0.0 : 1.0;
}

// knorke-lighting shadow.rs lookup_cube_tap: the face by the largest axis of world - light (cube_face, ties to x,
// then y), the point in its light space with the exact axis swaps of cube_light, then as SunTap on atlas row `row`;
// the centre's depth along the tap's face axis (cube_depth).
float CubeTap(float3 world, float3 centre, float3 light, float lateral, float bias, uint row)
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
    precise float z = l.z;
    if (lateral > 0.0) {
        precise float3 c = centre - light;
        float depth = face < 2u ? c.x : (face < 4u ? c.y : c.z);
        z = min(l.z, (face & 1u) != 0u ? -depth : depth);
    }
    precise float behind = z - bias - TAP_CONE * lateral;
    return behind > blocker ? 0.0 : 1.0;
}

// Vec3::cross.
float3 Cross3(float3 a, float3 b)
{
    precise float3 c = float3(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x);
    return c;
}

// Vec3Ext::normalized: times 1 / length, zero for zero.
float3 Normalized(float3 v)
{
    precise float l = sqrt(Dot3(v, v));
    precise float3 n = l > 0.0 ? v * (1.0 / l) : float3(0.0, 0.0, 0.0);
    return n;
}

// One tap of the soft pattern: the sun map (cube false) or the cube of the point light at `light` in atlas row `row`,
// with the normal offset `off` on tap and centre (soft_point).
float Tap(bool cube, float3 p, float3 centre, float lateral, float bias, float3 light, float3 off, uint row)
{
    if (cube) {
        precise float3 q = p + off;
        precise float3 c = centre + off;
        return CubeTap(q, c, light, lateral, bias, row);
    }
    return SunTap(p, centre, lateral, bias);
}

// knorke-lighting shadow.rs soft_shadow: 0, 1/3, 2/3 or 1 at `pos` (normal n) for light along `f` (unit, with the
// basis right, up of light_basis): nine taps on a 3x3 grid `soft` wide, each slid along f onto the receiver plane;
// centre and corners first, all equal = no edge. The lit fraction in thirds, the screen dither picks between the two
// neighbouring steps.
float SoftShadow(float3 pos, float3 n, float3 f, float3 right, float3 up, float soft, float dither, bool cube,
                 float bias, float3 light, float3 off, uint row)
{
    precise float nf = Dot3(n, f);
    precise float h = soft * 0.5;
    float centre = Tap(cube, pos, pos, 0.0, bias, light, off, row);
    float cone = centre > 0.0 ? h : 0.0;
    // (a, b) of the taps: corners, then edges; sqrt(a^2 + b^2) as the CPU's correctly rounded square root
    static const float2 kTaps[8] = { float2(-1.0, -1.0), float2(1.0, -1.0), float2(-1.0, 1.0), float2(1.0, 1.0),
                                     float2(0.0, -1.0), float2(-1.0, 0.0), float2(1.0, 0.0), float2(0.0, 1.0) };
    float sum = centre;
    for (uint k = 0u; k < 8u; k++) {
        if (k == 4u && (sum == 0.0 || sum == 5.0)) {
            return sum / 5.0;
        }
        float a = kTaps[k].x;
        float b = kTaps[k].y;
        precise float ah = a * h;
        precise float bh = b * h;
        precise float3 d = right * ah + up * bh;
        float t = 0.0;
        if (abs(nf) > 1e-4) {
            precise float raw = -Dot3(n, d) / nf;
            t = isnan(raw) ? 0.0 : clamp(raw, -2.0 * soft, 2.0 * soft);
        }
        precise float3 p = pos + d + f * t;
        precise float lateral = (k < 4u ? 1.41421356 : 1.0) * cone;
        sum += Tap(cube, p, pos, lateral, bias, light, off, row);
    }
    precise float v = sum / 3.0;
    float step = floor(v);
    precise float frac = v - step;
    float level = step + (frac > dither + 1e-4 ? 1.0 : 0.0);
    return saturate(level / 3.0);
}

// The ordered dither threshold (0..1) of screen pixel `position` (scene.rs dither_at, the colour dither's matrix).
float DitherAt(float4 position)
{
    uint2 p = uint2(position.xy) & 3u;
    return (float(kBayer4[p.y][p.x]) + 0.5) / 16.0;
}

// The sun's shadow on a surface point (n.l = ndl): hard, or soft over SunSoft.w (soft_sun).
float SunShadow(float4 position, float3 pos, float3 n, float ndl)
{
    if (Shadow.x == 0.0) {
        return 1.0;
    }
    float bias = SlopeBias(ndl);
    if (SunSoft.w > 0.0) {
        float3 none = float3(0.0, 0.0, 0.0);
        return SoftShadow(pos, n, SunSoft.xyz, ShadowRight.xyz, ShadowUp.xyz, SunSoft.w, DitherAt(position), false,
                          bias, none, none, 0u);
    }
    return SunTap(pos, pos, 0.0, bias);
}

// The shadow of point light `k` (at `lp`, distance d, n.l = ndl) on a surface point, as light_at_impl: pushed about one
// texel at its distance along the normal (normal offset); a billboard (normal.w 1) looks up on its axis at the pixel's
// height, about one texel towards the light (billboard_point_shadow), where its own caster stands.
float PointShadow(uint k, float4 position, float3 pos, float3 n, float4 normal, float2 axis, float3 lp, float d,
                  float ndl)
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
        return CubeTap(p, p, lp, 0.0, SlopeBias(1.0), r);
    }
    float soft = asfloat(Counts.z);
    if (soft > 0.0) {
        // soft_point: the pattern across the direction from the light, the normal offset on every tap
        precise float k3 = 3.0 * d / Shadow.w;
        precise float3 off = n * k3;
        precise float3 fwd = pos - lp;
        float3 f = Normalized(fwd);
        float3 ref = abs(f.y) > 0.99 ? float3(0.0, 0.0, 1.0) : float3(0.0, 1.0, 0.0);
        float3 right = Normalized(Cross3(ref, f));
        float3 up = Cross3(f, right);
        return SoftShadow(pos, n, f, right, up, soft, DitherAt(position), true, SlopeBias(ndl), lp, off, r);
    }
    precise float texel = 2.0 * d / Shadow.w;
    precise float3 p = pos + n * (1.5 * texel);
    return CubeTap(p, p, lp, 0.0, SlopeBias(ndl), r);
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

// The surface of texture `id` (pool.rs, TexelPool::surfaces): roughness (0 = matte) and metallic.
float2 SurfaceOf(uint id)
{
    if (Counts.w == 0u) {
        return float2(0.0, 0.0);
    }
    return asfloat(STORAGE_LOAD(TexInfo, Infos, Counts.w + id).info.xy);
}

// What a surface (normal n, reflectance f0 at normal incidence, roughness) mirrors towards the eye (unit v) of light
// from unit direction l with n.l = ndl > 0, as a factor on that light's Lambert term: GGX, height-correlated Smith
// and Schlick, times pi because the Lambert term carries no 1/pi either.
float3 Specular(float3 n, float3 v, float3 l, float ndl, float3 f0, float rough)
{
    float3 h = Normalized(v + l);
    float ndv = max(Dot3(n, v), 1e-4);
    float ndh = saturate(Dot3(n, h));
    float vdh = saturate(Dot3(v, h));
    float a = rough * rough;
    float a2 = a * a;
    float d = ndh * ndh * (a2 - 1.0) + 1.0;
    float vis = 0.5 / (ndl * sqrt(ndv * ndv * (1.0 - a2) + a2) + ndv * sqrt(ndl * ndl * (1.0 - a2) + a2));
    float w = 1.0 - vdh;
    float w2 = w * w;
    float3 f = f0 + (1.0 - f0) * (w2 * w2 * w);
    return f * (a2 / (d * d) * vis);
}

// What the surface mirrors of the ambient light, taken as the same from every direction (Karis, "Physically Based
// Shading on Mobile", 2014: a fit of the pre-integrated environment term). Keeps metals from going black where no
// lamp reflects.
float3 AmbientSpecular(float3 f0, float rough, float ndv)
{
    float4 r = rough * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a004 = min(r.x * r.x, exp2(-9.28 * ndv)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

// The environment seen along unit direction d: from the horizon up to the zenith, most of the change near the
// horizon as in a real sky, and the ground a little below the horizon.
float3 EnvAlong(float3 d)
{
    if (d.y >= 0.0) {
        return lerp(EnvHorizon.rgb, EnvZenith.rgb, sqrt(d.y));
    }
    return lerp(EnvHorizon.rgb, EnvGround.rgb, saturate(-8.0 * d.y));
}

// The environment's light on a matte surface facing unit direction n, also what a fully rough surface mirrors
// along n: the ground from below, the mean sky from above, half of each sideways.
float3 EnvAround(float3 n)
{
    float3 sky = 0.5 * (EnvZenith.rgb + EnvHorizon.rgb);
    return lerp(EnvGround.rgb, sky, 0.5 * n.y + 0.5);
}

// The light factor of a lit surface pixel (SV_Position `position`), with its front normal (xyz, w = 1 billboard), a
// billboard's axis and the draw light. With rough > 0 `spec` takes the mirrored light of a surface with reflectance
// f0 (stepped and clamped like the factor, to add to the colour); else 0.
float3 SurfaceLight(float4 position, float4 normal, float2 axis, float light, float3 f0, float rough, out float3 spec)
{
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
    bool env = EnvZenith.w != 0.0;
    precise float3 l = Ambient.rgb;
    if (env) {
        l = EnvAround(n);
    }
    float3 v = float3(0.0, 0.0, 0.0);
    float3 s = float3(0.0, 0.0, 0.0);
    if (rough > 0.0) {
        v = Normalized(LightEye.xyz - pos);
        float ndv = Dot3(n, v);
        float3 around = Ambient.rgb;
        if (env) {
            // the mirrored view direction; a rough surface gathers light from all around it
            float3 r = n * (2.0 * ndv) - v;
            around = lerp(EnvAlong(r), EnvAround(r), rough);
        }
        s = around * AmbientSpecular(f0, rough, saturate(ndv));
    }
    if (SunDir.w != 0.0) {
        float ndl = max(-Dot3(n, SunDir.xyz), 0.0);
        if (ndl > 0.0) {
            precise float3 e = SunColor.rgb * ndl * SunShadow(position, pos, n, ndl);
            l += e;
            if (rough > 0.0) {
                s += e * Specular(n, v, -SunDir.xyz, ndl, f0, rough);
            }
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
        float shadow = PointShadow(k, position, pos, n, normal, axis, p.xyz, d, ndl);
        precise float3 e = Points[2u * k + 1u].rgb * ndl * fall * shadow;
        l += e;
        if (rough > 0.0) {
            s += e * Specular(n, v, to / d, ndl, f0, rough);
        }
    }
    precise float3 lit = l * light;
    spec = saturate(StepLight(s * light, Counts.y));
    return saturate(StepLight(lit, Counts.y));
}

// shade.rs surface_h: the colour of a surface pixel of linear colour `base` under the frame's light and fog (C5).
// Unlit, the light levels step light times fog together, and the fog colour fills what the distance took away.
// Lit, a texture (`id`) with a surface (C7) keeps base * (1 - metallic) for the diffuse light and adds what it
// mirrors; billboards stay matte (they face every light, so they have no highlight).
float3 SurfaceColor(float3 base, float4 position, float4 normal, float2 axis, float light, uint id)
{
    float z = ViewDepth(position);
    bool fogOn = FogColor.w != 0.0;
    if (Ambient.w == 0.0) {
        // the legacy directional shading by the face normal, unlit only (C6)
        float l = light;
        if (LegacySun.w > 0.0) {
            precise float lam = max(-Dot3(normal.xyz, LegacySun.xyz), 0.0);
            precise float s = 1.0 - LegacySun.w + LegacySun.w * lam;
            precise float ls = l * s;
            l = ls;
        }
        l = saturate(l);
        float f = fogOn ? FogBlend(z) : 1.0;
        precise float lf = l * f;
        if (Counts.y > 0u) {
            float n = float(Counts.y);
            precise float s = RoundAway(lf * n) / n;
            lf = s;
            precise float r = lf / l;
            f = l > 0.0 ? min(r, 1.0) : 1.0;
        }
        float fade = fogOn ? 1.0 - min(f, 1.0) : 0.0;
        precise float3 c = base * lf + FogColor.rgb * fade;
        return c;
    }
    float2 surface = normal.w != 0.0 ? float2(0.0, 0.0) : SurfaceOf(id);
    float3 f0 = lerp(float3(0.04, 0.04, 0.04), base, surface.y);
    float3 spec;
    float3 l = SurfaceLight(position, normal, axis, light, f0, surface.x, spec);
    float f = fogOn ? FogBlend(z) : 1.0;
    if (surface.x > 0.0) {
        float3 m = saturate(base * (1.0 - surface.y) * l + spec);
        return m * f + FogColor.rgb * (1.0 - f);
    }
    precise float3 c = base * l * f + FogColor.rgb * (1.0 - f);
    return c;
}

#endif
