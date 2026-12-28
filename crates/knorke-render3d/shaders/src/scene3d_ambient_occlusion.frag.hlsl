// Ambient occlusion (3D-3 C10), first of two passes: how much of the light around it each opaque pixel is shut off
// from, out of the frame's depth buffer alone. After "Practical Real-Time Strategies for Accurate Indirect
// Occlusion" (Jimenez et al. 2016, GTAO): the pixel looks along one line across the picture, both ways, for the
// surface that rises highest above its own face within the radius (its horizon). The plane through that line and
// the eye cuts a half disc out of the half sphere of directions the face takes light from; the horizons shut a
// part of it, and the formula below gives that part's share of the light a matte face takes through the disc. The
// line turns with the pixel's place in a 4 x 4 block, sixteen directions in all; scene3d_ambient_shade.frag takes
// the mean of a block. A half disc carries the more light the less it leans against the face, which is its say in
// that mean. The face's normal comes from the depth of the pixel's neighbours, so the programs that drew the
// picture need no second target for it.
//
// With a thickness (Spare.z) a thing shuts only the part of the disc between what the picture shows of it and that far
// behind, so a pole lets the light in past it. The parts of the samples may overlap, so the disc is cut into 32 sectors
// that take equal light, a bit for each that is shut (after Therrien et al. 2023, visibility bitmask).
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_ambient.hlsli"

static const int kSteps = 4;
static const float kQuarterTurn = 1.5707963;
// Of its view depth a pixel looks at most this share around itself, however large the radius is: four steps across
// half the picture would miss the creases and hit whatever hangs before the eye.
static const float kNear = 0.25;
static const float kFlat = 0.1;
// nothing shut, full say
static const float4 kOpen = float4(0.0, 1.0, 0.0, 0.0);

// How high the point at v from c stands above the face at c with the normal n, as the sine of its angle above the face:
// 0 = level with the face or below it, 1 = straight above it, up to 2 = folded back over the face. Measured in the
// half disc through the point itself and the line to the eye (`view`): the pixel lies a little off the line the
// samples follow, and in that line's disc a point of the face itself would seem to stand above it. `far` is how far away it is.
float Height(float3 v, float3 n, float3 view, out float far)
{
    far = 0.0;
    float above = dot(v, n);
    // the point's part across the line to the eye
    float3 w = v - view * dot(v, view);
    float across = length(w);
    if (above <= 0.0 || across <= 0.0) {
        return 0.0;
    }
    // the point and the normal in that disc: towards the eye, across
    float2 at = float2(dot(v, view), across);
    float2 up = float2(dot(n, view), dot(n, w) / across);
    far = length(at);
    float sine = min(above / (far * length(up)), 1.0);
    // a round thing out of flat triangles has faint hollows along its edges: what rises that little does not count
    sine = saturate((sine - kFlat) / (1.0 - kFlat));
    // beyond the normal's part in the disc the point folds back over the face
    return at.y * up.x < at.x * up.y ? 2.0 - sine : sine;
}

// The heights of what pixel q shows (x) and of its back (y), the thickness behind it. From half the radius to the radius
// both fade to 0.
float2 Rise(float3 c, float3 n, float3 view, int2 q, float radius)
{
    float z = Deep(DepthAt(q));
    if (z <= 0.0) {
        return 0.0;
    }
    float far, beyond;
    float front = Height(Place(q, z) - c, n, view, far);
    float back = Spare.z > 0.0 ? Height(Place(q, z + Spare.z) - c, n, view, beyond) : 0.0;
    return float2(front, min(back, front)) * saturate(2.0 - 2.0 * far / radius);
}

// Heights as angles above the face in the disc, which ends at the line to the eye, `most` above the face.
float2 Angles(float2 high, float2 most)
{
    float2 rise = asin(min(high, 2.0 - high));
    rise = lerp(rise, 2.0 * kQuarterTurn - rise, step(1.0, high));
    return min(rise, most);
}

// The sectors between two shares of the disc's light, each rounded up or down by chance.
uint Sectors(float from, float to, float chance)
{
    uint2 edge = uint2(clamp(ceil(32.0 * float2(from, to) - chance), 0.0, 32.0));
    uint below = edge.x < 32u ? (1u << edge.x) - 1u : ~0u;
    return (edge.y < 32u ? (1u << edge.y) - 1u : ~0u) & ~below;
}

// x: the share of the light that is shut off along the pixel's line; y: the say of that line in the mean of a block;
// z: the pixel's view depth.
float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 texel = int2(position.xy);
    int2 p = Haze.w != 0.0 ? texel * 2 : texel;
    // the pixel with its neighbours to the left and above, and with those to the right and below
    float4 before = DepthsAt(p), after = DepthsAt(p + 1);
    float z = Deep(before.y);
    if (z <= 0.0) {
        return kOpen;
    }
    float4 unshut = float4(kOpen.xy, z, 0.0);
    // the radius in pixels; under one nothing rises within it
    float radius = min(Reach.x, kNear * z);
    float reach = Proj.z * radius / z;
    if (reach < 1.0) {
        return unshut;
    }
    float3 c = Place(p, z);
    float3 n;
    if (!FaceNormal(p, before, after, c, reach, n)) {
        return unshut;
    }
    uint k = kBayer4[texel.y & 3][texel.x & 3];
    float turn = (float(k) + 0.5) * (3.14159265 / 16.0);
    float2 along = float2(cos(turn), sin(turn));
    // The half disc: `view` and `side` span its plane, `side` square to `view` towards the line's far end. The
    // normal's part in that plane has the length `lean` and stands at the angle `tilt` from `view` towards `side`.
    float3 view = -normalize(c);
    float3 ahead = float3(along.x, -along.y, 0.0);
    float3 side = normalize(ahead - view * dot(ahead, view));
    float2 up = float2(dot(n, view), dot(n, side));
    float lean = length(up);
    if (lean < 0.001) {
        // the disc lies in the face: no light through it, no say
        return float4(0.0, 0.0, z, 0.0);
    }
    up /= lean;
    float tilt = asin(clamp(up.y, -1.0, 1.0));
    // where in its step each sample lies: another even spread over the sixteen pixels
    float first = frac((float(k) + 0.5) * 0.618034);
    float2 most = float2(tilt, -tilt) + kQuarterTurn;
    float open = up.x + tilt * up.y;
    float say = lean * open / kQuarterTurn;
    // the horizons ahead and behind
    float2 high = 0.0;
    uint shades = 0u;
    float chance = frac((float(k) + 0.5) * 0.7548777);
    for (int s = 0; s < kSteps; s++) {
        // close steps near the pixel, where a horizon is steep; at least a pixel away
        float t = (float(s) + first) / float(kSteps);
        int2 o = int2(round(along * max(t * t * reach, 1.0)));
        float2 before_it = Rise(c, n, view, p + o, radius);
        float2 behind = Rise(c, n, view, p - o, radius);
        if (Spare.z > 0.0) {
            // front and back as shares of the disc's light, counted from the face ahead to the face behind
            float2 a = Angles(before_it, most.x), b = Angles(behind, most.y);
            float2 sa = sin(a), sb = sin(b);
            a = (0.5 * up.x * sa * sa + 0.25 * up.y * (2.0 * a - sin(2.0 * a))) / open;
            b = 1.0 - (0.5 * up.x * sb * sb - 0.25 * up.y * (2.0 * b - sin(2.0 * b))) / open;
            shades |= Sectors(a.y, a.x, chance) | Sectors(b.x, b.y, chance);
        }
        high = max(high, float2(before_it.x, behind.x));
    }
    if (Spare.z > 0.0) {
        return float4(float(countbits(shades)) / 32.0, say, z, 0.0);
    }
    float2 rise = Angles(high, most);
    // The light through the disc: the integral of cos(a - tilt) |sin a| over the angle a from `view`, between the
    // horizons. `shut` is the part below them, `open` all of it.
    float2 sine = sin(rise);
    float2 lune = 2.0 * rise - sin(2.0 * rise);
    float shut = 0.5 * up.x * dot(sine, sine) + 0.25 * up.y * (lune.x - lune.y);
    return float4(saturate(shut / open), say, z, 0.0);
}
