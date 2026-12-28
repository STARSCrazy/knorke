// Shadows whose edges are as wide as they are by nature (`Options3d::penumbra`): the light has a size, so a place sees
// part of it past what stands before it, the more gradually the farther away that stands. First a few looks into the map
// tell how far away it is on the mean (Fernando, "Percentage-Closer Soft Shadows", 2005), then the lit share of the disc
// that belongs to it. Of what the first looks find only that counts which stands before the light as seen from here.
//
// Each texel is compared with the depth the surface has in the middle of it, taken from the plane of its face, so
// neither a slanting face nor a wide disc needs a bias that would cut a shadow off the foot of a wall.
#ifndef KNORKE_SCENE3D_PENUMBRA_HLSLI
#define KNORKE_SCENE3D_PENUMBRA_HLSLI

static const int kLooks = 16;
static const int kDisc = 24;
// What casts farther away than this counts as this far.
static const float kFarthest = 100.0;

#ifdef SCENE3D_SMOOTH
// The normal of the triangle itself, which Round is not; 0 = unknown.
static float3 Face = float3(0.0, 0.0, 0.0);

// It, from how the depth changes over the pixels: 1 / z is even on a plane.
float3 FaceNormal(float4 position)
{
    float across = ddx_fine(position.z);
    float down = ddy_fine(position.z);
    float2 from = position.xy - LightProj.xy;
    float3 n = float3(across * LightProj.z, -down * LightProj.z, position.z - across * from.x - down * from.y);
    // towards the eye
    return -normalize(LightRight.xyz * n.x + LightUp.xyz * n.y + LightForward.xyz * n.z);
}
#endif

// Place i of a sunflower's, `far` from its middle.
float2 OnDisc(int i, float turn, float far)
{
    float2 way;
    sincos(float(i) * 2.39996323 + turn, way.y, way.x);
    return way * far;
}

// Look i of the first ones: the middle, then all over the disc, or much denser towards the middle, where alone what stands
// near casts.
float2 LookAt(int i, float turn, float reach, bool all_over)
{
    float share = (float(max(i, 1)) - 0.5) / float(kLooks);
    return i == 0 ? 0.0 : OnDisc(i, turn, reach * (all_over ? sqrt(share) : share * share));
}

// Place j of the disc.
float2 Spread(int j, float turn, float radius)
{
    return OnDisc(j, turn, radius * sqrt((float(j) + 0.5) / float(kDisc)));
}

// How far before the surface something `off` beside the point must stand to shade it, so that what curves towards the
// light does not shade itself. `size`: half the light's width one unit away; what hides it stands farther off anyway.
float Clear(float size, float texel, float lean, float off)
{
    return 0.001 + 0.05 * texel * (1.0 + lean) + min(2.0, 0.25 / max(size, 1e-4)) * off;
}

// A map of the sun around a point.
struct SunMap
{
    float2 at;   // the point in its texels
    float texel; // the side of one in the world
    int left;    // where the map starts in the texture
};

uint SunMapCount()
{
    uint k = 0u;
    while (k < kNearBoxes && ShadowNear[k].w > 0.0) {
        k++;
    }
    return k + 1u;
}

// Map k of `count`, the finest first; false where what lies `reach` around the point leaves it.
bool SunMapAt(uint k, uint count, float3 pos, float reach, out SunMap m)
{
    bool wide = k + 1u >= count;
    float4 box = wide ? ShadowOrigin : ShadowNear[min(k, kNearBoxes - 1u)];
    float n = Shadow.z;
    float3 e = pos - box.xyz;
    m.texel = 2.0 * box.w / n;
    m.at = 0.5 * n + float2(Dot3(e, ShadowRight.xyz), -Dot3(e, ShadowUp.xyz)) / m.texel;
    m.left = wide ? 0 : int(n) * int(k + 1u);
    float edge = reach / m.texel + 2.0;
    return all(m.at >= edge) && all(m.at < n - edge);
}

float SunStored(SunMap m, int2 t)
{
    return SunShadowMap.Load(int3(m.left + t.x, t.y, 0));
}

// The lit share of the sun at `pos` on a face with normal n, by map `from` or the next that holds all that counts.
float SoftSunFrom(uint from, float3 pos, float3 n, float turn)
{
    uint count = SunMapCount();
    float z = Dot3(pos - ShadowOrigin.xyz, SunDir.xyz);
    if (z < ShadowRight.w || z > ShadowUp.w) {
        return 1.0;
    }
    float size = SunEdges.x;
    float reach = size * min(z - ShadowRight.w, kFarthest);
    SunMap m = (SunMap)0;
    bool holds = false;
    for (; from < count && !holds; from++) {
        holds = SunMapAt(from, count, pos, reach, m);
    }
    if (!holds) {
        return 1.0;
    }
    // how the depth of the surface grows along the map; a card is lit from behind too
    float to_sun = -Dot3(n, SunDir.xyz);
    float2 slope = float2(Dot3(n, ShadowRight.xyz), -Dot3(n, ShadowUp.xyz)) * sign(to_sun) / max(abs(to_sun), 0.03);
    float lean = length(slope);
    float far = 0.0;
    // over all that could stand in the way, if there is nothing once more closer, then over what the found needs
    bool known = false;
    [loop] for (int pass_ = 0; pass_ < 3; pass_++) {
        float sum = 0.0;
        float found = 0.0;
        float most = 0.0;
        int before = 0;
        [loop] for (int i = 0; i <= kLooks; i++) {
            int2 t = int2(floor(m.at + LookAt(i, turn, reach, known) / m.texel));
            float2 off = (float2(t) + 0.5 - m.at) * m.texel;
            float beside = length(off);
            float ahead = z - SunStored(m, t);
            if (ahead + dot(slope, off) > Clear(size, m.texel, lean, beside)) {
                before++;
                if (beside <= ahead * size + m.texel) {
                    sum += ahead;
                    found += 1.0;
                    most = max(most, ahead);
                }
            }
        }
        if (found == 0.0) {
            if (known) {
                break;
            }
            if (pass_ > 0) {
                return 1.0;
            }
            reach *= 0.125;
            continue;
        }
        if (before > kLooks) {
            return 0.0;
        }
        far = min(sum / found, kFarthest);
        if (known) {
            break;
        }
        known = true;
        reach = 1.15 * min(most, kFarthest) * size;
    }
    float radius = far * size;
    // a coarser map shows a wide disc as well, and there the places leave no gaps between them
    [loop] for (uint k = from; k < count; k++) {
        SunMap next;
        if (!SunMapAt(k, count, pos, radius, next) || next.texel > 0.25 * radius) {
            break;
        }
        m = next;
    }
    radius = max(radius, 0.75 * m.texel);
    float lit = 0.0;
    [loop] for (int j = 0; j < kDisc; j++) {
        float2 at = m.at - 0.5 + Spread(j, turn, radius) / m.texel;
        int2 t = int2(floor(at));
        float2 w = at - float2(t);
        for (int c = 0; c < 4; c++) {
            int2 q = int2(c & 1, c >> 1);
            float2 off = (float2(t + q) + 0.5 - m.at) * m.texel;
            float behind = z + dot(slope, off) - Clear(size, m.texel, lean, length(off));
            float2 part = select(q == 0, 1.0 - w, w);
            lit += behind > SunStored(m, t + q) ? 0.0 : part.x * part.y;
        }
    }
    return lit / float(kDisc);
}

float SoftSun(float4 position, float3 pos, float3 n)
{
    float share;
    uint box = min(SunBoxAt(pos, share), SunMapCount() - 1u);
    float turn = 6.2831853 * DitherAt(position);
    float lit = SoftSunFrom(box, pos, n, turn);
    return share < 1.0 ? lerp(SoftSunFrom(box + 1u, pos, n, turn), lit, share) : lit;
}

bool HasCone(uint lamp)
{
    return Cones[3u * lamp].w != 0.0;
}

// The face of a lamp's cube that direction d from it falls on, as in CubeTap; a cone has one.
uint LampFace(uint lamp, float3 d)
{
    float3 a = abs(d);
    if (HasCone(lamp)) {
        return 0u;
    }
    if (a.x >= a.y && a.x >= a.z) {
        return d.x >= 0.0 ? 0u : 1u;
    }
    if (a.y >= a.z) {
        return d.y >= 0.0 ? 2u : 3u;
    }
    return d.z >= 0.0 ? 4u : 5u;
}

// d along the axes of that face's map, z ahead.
float3 LampAxes(uint lamp, uint face, float3 d)
{
    if (HasCone(lamp)) {
        return float3(Dot3(d, Cones[3u * lamp + 1u].xyz), Dot3(d, Cones[3u * lamp + 2u].xyz),
                      Dot3(d, Cones[3u * lamp].xyz));
    }
    if (face < 2u) {
        return face == 0u ? float3(-d.z, d.y, d.x) : float3(d.z, d.y, -d.x);
    }
    if (face < 4u) {
        return face == 2u ? float3(-d.x, d.z, d.y) : float3(d.x, d.z, -d.y);
    }
    return face == 4u ? d : float3(-d.x, d.y, -d.z);
}

// A place in the maps of a lamp, in texels of one face; false past the map of a cone.
bool LampTexel(uint lamp, float3 way, out uint face, out float2 t)
{
    face = LampFace(lamp, way);
    float3 l = LampAxes(lamp, face, way);
    float res = Extras[lamp].z;
    t = (l.xy / max(l.z, 1e-6) * float2(0.5, -0.5) + 0.5) * res;
    return l.z > 0.0 && all(t >= 0.0) && all(t < res);
}

// How far before the plane through the surface that stands which texel t shows, as a share of the way from the lamp to the
// plane. `n`: the plane's normal along the map's axes, c: n times a point of the plane, seen from the lamp.
float Ahead(uint lamp, uint face, int2 t, float3 n, float c)
{
    int res = int(Extras[lamp].z);
    t = clamp(t, 0, res - 1);
    float3 way = float3(float2(2 * t + 1 - res) / float(res) * float2(1.0, -1.0), 1.0);
    // a texel that looks past the plane: anything stands before it
    float deep = c / min(dot(n, way), -1e-6);
    int2 corner = int2(int(Cones[3u * lamp + 2u].w) + int(face) * res, int(Points[2u * lamp + 1u].w) - 1);
    return max(1.0 - CubeShadowMap.Load(int3(corner + t, 0)) / deep, 0.0);
}

// The lit share of lamp `lamp`, a ball of radius `size` at `at`, at `pos` on a face with normal n.
float SoftLamp(uint lamp, float4 position, float3 pos, float3 n, float3 at, float size)
{
    float3 to = pos - at;
    float d = max(length(to), 1e-4);
    // a card is lit from behind too
    n = dot(n, to) > 0.0 ? -n : n;
    float c = min(dot(n, to), -0.03 * d);
    float3 f = to / d;
    float3 right = normalize(cross(abs(f.y) > 0.99 ? float3(0.0, 0.0, 1.0) : float3(0.0, 1.0, 0.0), f));
    float3 up = cross(f, right);
    float texel = 2.0 * d / Extras[lamp].z;
    if (HasCone(lamp)) {
        texel /= max(length(Cones[3u * lamp + 1u].xyz), 1e-6);
    }
    float lean = d / -c;
    float turn = 6.2831853 * DitherAt(position);
    // what stands nearer to the lamp than a quarter of the way casts no wider edge than from there
    float widest = min(3.0 * size, 0.25 * d);
    float reach = widest;
    float radius = 0.0;
    uint face;
    float2 t;
    bool known = false;
    [loop] for (int pass_ = 0; pass_ < 3; pass_++) {
        float sum = 0.0;
        float found = 0.0;
        float most = 0.0;
        int before = 0;
        [loop] for (int i = 0; i <= kLooks; i++) {
            float2 off = LookAt(i, turn, reach, known);
            if (!LampTexel(lamp, to + right * off.x + up * off.y, face, t)) {
                continue;
            }
            float ahead = Ahead(lamp, face, int2(t), LampAxes(lamp, face, n), c);
            float beside = length(off);
            if (ahead * d > Clear(size / d, texel, lean, beside)) {
                before++;
                float over = size * ahead / max(1.0 - ahead, 1e-3);
                if (beside <= over + texel) {
                    sum += over;
                    found += 1.0;
                    most = max(most, over);
                }
            }
        }
        if (found == 0.0) {
            if (known) {
                break;
            }
            if (pass_ > 0) {
                return 1.0;
            }
            reach *= 0.125;
            continue;
        }
        if (before > kLooks) {
            return 0.0;
        }
        radius = sum / found;
        if (known) {
            break;
        }
        known = true;
        reach = 1.15 * min(most, widest);
    }
    radius = clamp(radius, 0.75 * texel, max(widest, 0.75 * texel));
    float lit = 0.0;
    [loop] for (int j = 0; j < kDisc; j++) {
        float2 off = Spread(j, turn, radius);
        if (!LampTexel(lamp, to + right * off.x + up * off.y, face, t)) {
            lit += 1.0;
            continue;
        }
        t -= 0.5;
        int2 q = int2(floor(t));
        float2 w = t - float2(q);
        float3 m = LampAxes(lamp, face, n);
        float behind = Clear(size / d, texel, lean, length(off));
        for (int k = 0; k < 4; k++) {
            int2 s = int2(k & 1, k >> 1);
            float2 part = select(s == 0, 1.0 - w, w);
            lit += Ahead(lamp, face, q + s, m, c) * d > behind ? 0.0 : part.x * part.y;
        }
    }
    return lit / float(kDisc);
}

#endif
