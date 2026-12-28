// Shadows whose edges are as wide as they are by nature (`Options3d::penumbra`): the light has a size, so a place sees
// part of it past what stands before it, the more gradually the farther away that stands. First a few looks into the map
// tell how far away it is on the mean (Fernando, "Percentage-Closer Soft Shadows", 2005), then the lit share of the disc
// that belongs to it. Of what the first looks find only that counts which stands before the light as seen from here.
//
// Each texel is compared with the depth the surface has in the middle of it, taken from the plane of its face, so
// neither a slanting face nor a wide disc needs a bias that would cut a shadow off the foot of a wall.
#ifndef KNORKE_SCENE3D_PENUMBRA_HLSLI
#define KNORKE_SCENE3D_PENUMBRA_HLSLI

static const int kSeek = 32;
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

// How far from the middle look i of the first ones is: as many of them between 1 and 2 texels as between a half of the
// reach and all of it, since what is found may stand anywhere. `shift`: 0 to 1, another one for the pixel beside.
float SeekAt(int i, float shift, float texel, float reach)
{
    return i == 0 ? 0.0 : texel * pow(max(reach / texel, 1.0), (float(i) - 1.0 + shift) / float(kSeek));
}

// Place j of `count` all over a disc.
float2 Spread(int j, int count, float turn, float radius)
{
    return OnDisc(j, turn, radius * sqrt((float(j) + 0.5) / float(count)));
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
    float room;  // so far around the point it reaches
    int2 corner; // where the map starts in the texture
    int2 turn;   // the texel its first column and row are in (kept boxes go around the edges)
};

uint SunMapCount()
{
    if (SunEdges.y != 0.0) {
        return uint(SunEdges.y);
    }
    uint k = 0u;
    while (k < kNearBoxes && ShadowNear[k].w > 0.0) {
        k++;
    }
    return k + 1u;
}

// Map k of `count`, the finest first.
SunMap SunMapAt(uint k, uint count, float3 pos)
{
    SunMap m;
    float n = Shadow.z;
    float4 box;
    if (SunEdges.y != 0.0) {
        k = min(k, count - 1u);
        box = Levels[k];
        m.corner = int2(k & 3u, k >> 2u) * int(n);
        uint turn = LevelTurns[k >> 2u][k & 3u];
        m.turn = int2(turn & 0xffffu, turn >> 16u);
    } else {
        bool wide = k + 1u >= count;
        box = wide ? ShadowOrigin : ShadowNear[min(k, kNearBoxes - 1u)];
        m.corner = int2(wide ? 0 : int(n) * int(k + 1u), 0);
        m.turn = 0;
    }
    float3 e = pos - box.xyz;
    m.texel = 2.0 * box.w / n;
    m.at = 0.5 * n + float2(Dot3(e, ShadowRight.xyz), -Dot3(e, ShadowUp.xyz)) / m.texel;
    float2 edge = min(m.at, n - m.at);
    m.room = (min(edge.x, edge.y) - 2.0) * m.texel;
    return m;
}

// The finest map from k on that holds what lies `reach` around the point, or the widest.
SunMap SunMapFor(inout uint k, uint count, float3 pos, float reach)
{
    SunMap m = SunMapAt(k, count, pos);
    while (m.room < reach && k + 1u < count) {
        k++;
        m = SunMapAt(k, count, pos);
    }
    return m;
}

float SunStored(SunMap m, int2 t)
{
    int n = int(Shadow.z);
    t += m.turn;
    return SunShadowMap.Load(int3(m.corner + t - select(t >= n, n, 0), 0));
}

// SunTap in the kept boxes.
float LevelTap(float3 pos, float bias)
{
    uint k = 0u;
    SunMap m = SunMapFor(k, SunMapCount(), pos, 0.0);
    float z = Dot3(pos - ShadowOrigin.xyz, SunDir.xyz);
    return m.room >= 0.0 && z - bias > SunStored(m, int2(m.at)) ? 0.0 : 1.0;
}

// SunBoxAt for the kept boxes.
uint LevelAt(float3 pos, uint count, out float share)
{
    float3 e = pos - LevelsAt.xyz;
    float out_ = max(abs(Dot3(e, ShadowRight.xyz)), abs(Dot3(e, ShadowUp.xyz)));
    share = 1.0;
    uint k = 0u;
    for (; k + 1u < count; k++) {
        float room = LevelsAt.w - out_ / Levels[k].w;
        if (room > 0.0) {
            share = min(10.0 * room, 1.0);
            break;
        }
    }
    return k;
}

// What hides the light from a place: how much of the looks (`before`), and of what belongs to it for sure the sum, the
// number and the most of what tells how wide its edge is.
struct Hidden
{
    int before;
    float sum;
    float found;
    float most;
};

// Look `off` beside the point into a map of the sun. z: how deep the point lies, slope: how the depth of its surface grows.
void LookSun(SunMap m, float2 off, float z, float2 slope, float size, inout Hidden h)
{
    int2 t = int2(floor(m.at + off / m.texel));
    off = (float2(t) + 0.5 - m.at) * m.texel;
    float beside = length(off);
    float ahead = z - SunStored(m, t);
    if (ahead + dot(slope, off) > Clear(size, m.texel, length(slope), beside)) {
        h.before++;
        if (beside <= ahead * size + m.texel) {
            h.sum += ahead;
            h.found += 1.0;
            h.most = max(h.most, ahead);
        }
    }
}

// The mean over a disc `radius` wide of what map k or a coarser one lets through.
float SunDisc(SunMap m, uint k, uint count, float3 pos, float z, float2 slope, float size, float radius, float turn)
{
    // a coarser map shows a wide disc as well, and there the places leave no gaps between them
    [loop] for (k++; k < count; k++) {
        SunMap next = SunMapAt(k, count, pos);
        if (next.room < radius || next.texel > 0.25 * radius) {
            break;
        }
        m = next;
    }
    radius = max(radius, 0.75 * m.texel);
    float lit = 0.0;
    [loop] for (int j = 0; j < kDisc; j++) {
        float2 at = m.at - 0.5 + Spread(j, kDisc, turn, radius) / m.texel;
        int2 t = int2(floor(at));
        float2 w = at - float2(t);
        for (int c = 0; c < 4; c++) {
            int2 q = int2(c & 1, c >> 1);
            float2 off = (float2(t + q) + 0.5 - m.at) * m.texel;
            float behind = z + dot(slope, off) - Clear(size, m.texel, length(slope), length(off));
            float2 part = select(q == 0, 1.0 - w, w);
            lit += behind > SunStored(m, t + q) ? 0.0 : part.x * part.y;
        }
    }
    return lit / float(kDisc);
}

// The lit share of the sun at `pos` on a face with normal n, by the maps from `from` on. `shift`: 0 to 1, the pixel's own.
float SoftSunFrom(uint from, float3 pos, float3 n, float shift)
{
    uint count = SunMapCount();
    float z = Dot3(pos - ShadowOrigin.xyz, SunDir.xyz);
    if (SunEdges.y == 0.0 && (z < ShadowRight.w || z > ShadowUp.w)) {
        return 1.0;
    }
    float turn = 6.2831853 * shift;
    float size = SunEdges.x;
    float reach = size * clamp(z - ShadowRight.w, 0.0, kFarthest);
    // how the depth of the surface grows along the map; a card is lit from behind too
    float to_sun = -Dot3(n, SunDir.xyz);
    float2 slope = float2(Dot3(n, ShadowRight.xyz), -Dot3(n, ShadowUp.xyz)) * sign(to_sun) / max(abs(to_sun), 0.03);
    uint k = from;
    SunMap m = SunMapFor(k, count, pos, 0.0);
    if (m.room < 0.0) {
        return 1.0;
    }
    if (SunEdges.w == 0.0) {
        // edges as wide everywhere as Options3d::shadow_soft says
        float soft = 0.5 * SunSoft.w;
        m = SunMapFor(k, count, pos, soft);
        return SunDisc(m, k, count, pos, z, slope, 0.0, min(soft, m.room), turn);
    }
    float texel = m.texel;
    Hidden h = (Hidden)0;
    // over all that could stand in the way, each look by the finest map that holds it
    [loop] for (int i = 0; i <= kSeek; i++) {
        float far = SeekAt(i, shift, texel, reach);
        if (far > m.room) {
            m = SunMapFor(k, count, pos, far);
            if (far > m.room) {
                break;
            }
        }
        LookSun(m, OnDisc(i, turn, far), z, slope, size, h);
    }
    if (h.found == 0.0) {
        return 1.0;
    }
    if (h.before > kSeek) {
        return 0.0;
    }
    // over what the found needs: how far away it is on the mean
    k = from;
    reach = 1.15 * size * min(h.most, kFarthest);
    m = SunMapFor(k, count, pos, reach);
    reach = min(reach, m.room);
    float radius = size * h.sum / h.found;
    h = (Hidden)0;
    [loop] for (int l = 0; l < kLooks; l++) {
        LookSun(m, Spread(l, kLooks, turn, reach), z, slope, size, h);
    }
    if (h.before == kLooks) {
        return 0.0;
    }
    radius = min(h.found > 0.0 ? size * h.sum / h.found : radius, reach);
    return SunDisc(m, k, count, pos, z, slope, size, radius, turn);
}

float SoftSun(float4 position, float3 pos, float3 n)
{
    float share;
    uint count = SunMapCount();
    uint box = SunEdges.y != 0.0 ? LevelAt(pos, count, share) : min(SunBoxAt(pos, share), count - 1u);
    float shift = DitherAt(position);
    // where one box passes into the next each pixel takes one of both: a mix would cost twice as much everywhere
    return SoftSunFrom(share > shift ? box : box + 1u, pos, n, shift);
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

// A lamp's light at a point: its map, the way there and the length of it, n: the normal of the face along the axes of the
// world, c: n times the way, the axes across the way, the side of a texel at the point, how slanting the light falls.
struct LampSight
{
    uint lamp;
    float3 to;
    float d;
    float3 n;
    float c;
    float3 right;
    float3 up;
    float texel;
    float lean;
};

// LookSun for a lamp of radius `size`: what is summed is how wide the light spreads past the found.
void LookLamp(LampSight s, float2 off, float size, inout Hidden h)
{
    uint face;
    float2 t;
    if (!LampTexel(s.lamp, s.to + s.right * off.x + s.up * off.y, face, t)) {
        return;
    }
    float ahead = Ahead(s.lamp, face, int2(t), LampAxes(s.lamp, face, s.n), s.c);
    float beside = length(off);
    if (ahead * s.d > Clear(size / s.d, s.texel, s.lean, beside)) {
        h.before++;
        float over = size * ahead / max(1.0 - ahead, 1e-3);
        if (beside <= over + s.texel) {
            h.sum += over;
            h.found += 1.0;
            h.most = max(h.most, over);
        }
    }
}

// The lit share of lamp `lamp`, a ball of radius `size` at `at`, at `pos` on a face with normal n.
float SoftLamp(uint lamp, float4 position, float3 pos, float3 n, float3 at, float size)
{
    LampSight s;
    s.lamp = lamp;
    s.to = pos - at;
    s.d = max(length(s.to), 1e-4);
    // a card is lit from behind too
    s.n = dot(n, s.to) > 0.0 ? -n : n;
    s.c = min(dot(s.n, s.to), -0.03 * s.d);
    float3 f = s.to / s.d;
    s.right = normalize(cross(abs(f.y) > 0.99 ? float3(0.0, 0.0, 1.0) : float3(0.0, 1.0, 0.0), f));
    s.up = cross(f, s.right);
    s.texel = 2.0 * s.d / Extras[lamp].z;
    if (HasCone(lamp)) {
        s.texel /= max(length(Cones[3u * lamp + 1u].xyz), 1e-6);
    }
    s.lean = s.d / -s.c;
    float shift = DitherAt(position);
    float turn = 6.2831853 * shift;
    // what stands nearer to the lamp than a quarter of the way casts no wider edge than from there
    float widest = min(3.0 * size, 0.25 * s.d);
    Hidden h = (Hidden)0;
    [loop] for (int i = 0; i <= kSeek; i++) {
        LookLamp(s, OnDisc(i, turn, SeekAt(i, shift, s.texel, widest)), size, h);
    }
    if (h.found == 0.0) {
        return 1.0;
    }
    if (h.before > kSeek) {
        return 0.0;
    }
    float radius = h.sum / h.found;
    float reach = 1.15 * min(h.most, widest);
    h = (Hidden)0;
    [loop] for (int l = 0; l < kLooks; l++) {
        LookLamp(s, Spread(l, kLooks, turn, reach), size, h);
    }
    if (h.before == kLooks) {
        return 0.0;
    }
    radius = h.found > 0.0 ? h.sum / h.found : radius;
    radius = clamp(radius, 0.75 * s.texel, max(widest, 0.75 * s.texel));
    float lit = 0.0;
    [loop] for (int j = 0; j < kDisc; j++) {
        float2 off = Spread(j, kDisc, turn, radius);
        uint face;
        float2 t;
        if (!LampTexel(lamp, s.to + s.right * off.x + s.up * off.y, face, t)) {
            lit += 1.0;
            continue;
        }
        t -= 0.5;
        int2 q = int2(floor(t));
        float2 w = t - float2(q);
        float3 m = LampAxes(lamp, face, s.n);
        float behind = Clear(size / s.d, s.texel, s.lean, length(off));
        for (int k = 0; k < 4; k++) {
            int2 c = int2(k & 1, k >> 1);
            float2 part = select(c == 0, 1.0 - w, w);
            lit += Ahead(lamp, face, q + c, m, s.c) * s.d > behind ? 0.0 : part.x * part.y;
        }
    }
    return lit / float(kDisc);
}

#endif
