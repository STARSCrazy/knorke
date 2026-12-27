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
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_ambient.hlsli"

static const int kSteps = 4;
static const float kQuarterTurn = 1.5707963;
// Of its view depth a pixel looks at most this share around itself, however large the radius is: four steps across
// half the picture would miss the creases and hit whatever hangs before the eye.
static const float kNear = 0.25;
static const float kFlat = 0.1;
// The share of the radius over which a round thing's normal is taken, so that its triangles do not show.
static const float kRound = 0.15;
// nothing shut, full say
static const float4 kOpen = float4(0.0, 1.0, 0.0, 0.0);

// The point pixel q shows at view depth z, in view space: x right, y up, z into the picture.
float3 Place(int2 q, float z)
{
    return float3((float(q.x) + 0.5 - Proj.x) / Proj.z, (Proj.y - float(q.y) - 0.5) / Proj.z, 1.0) * z;
}

// Of the neighbours before and after a pixel of depth z, at depths a and b, the one that lies on the pixel's face is
// the nearer in depth: true for the one before.
bool Before(float a, float b, float z)
{
    return a > 0.0 && (b <= 0.0 || abs(a - z) < abs(b - z));
}

// How high pixel q's point stands above the face at c with the normal n, as the sine of its angle above the face:
// 0 = level with the face or below it, 1 = straight above it, up to 2 = folded back over the face. Measured in the
// half disc through the point itself and the line to the eye (`view`): the pixel lies a little off the line the
// samples follow, and in that line's disc a point of the face itself would seem to stand above it. From half the
// radius to the radius the height fades to 0.
float Rise(float3 c, float3 n, float3 view, int2 q, float radius)
{
    float z = Deep(DepthAt(q));
    if (z <= 0.0) {
        return 0.0;
    }
    float3 v = Place(q, z) - c;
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
    float far = length(at);
    float sine = min(above / (far * length(up)), 1.0);
    // a round thing out of flat triangles has faint hollows along its edges: what rises that little does not count
    sine = saturate((sine - kFlat) / (1.0 - kFlat));
    // beyond the normal's part in the disc the point folds back over the face
    return (at.y * up.x < at.x * up.y ? 2.0 - sine : sine) * saturate(2.0 - 2.0 * far / radius);
}

// The way from c, a point of a face with the normal n, to what pixel q shows, one long; 0 where that is another thing
// or lies behind an edge or a crease: too far from where q would see the face if it went on flat. A round thing bends
// away from there only a little.
float3 Along(int2 q, float3 c, float3 n)
{
    float z = Deep(DepthAt(q));
    float3 ray = Place(q, 1.0);
    float flat = dot(c, n) / dot(ray, n);
    if (z <= 0.0 || !(flat > 0.0)) {
        return 0.0;
    }
    float3 way = ray * z - c;
    float off = length(ray) * abs(z - flat) / length(ray * flat - c);
    return normalize(way) * saturate(2.0 - 4.0 * off);
}

// x: the share of the light that is shut off along the pixel's line; y: the say of that line in the mean of a block.
float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    // the pixel with its neighbours to the left and above, and with those to the right and below
    float4 before = DepthsAt(p), after = DepthsAt(p + 1);
    float z = Deep(before.y);
    if (z <= 0.0) {
        return kOpen;
    }
    // the radius in pixels; under one nothing rises within it
    float radius = min(Reach.x, kNear * z);
    float reach = Proj.z * radius / z;
    if (reach < 1.0) {
        return kOpen;
    }
    float3 c = Place(p, z);
    int2 ex = int2(1, 0);
    int2 ey = int2(0, 1);
    float zl = Deep(before.x), zr = Deep(after.z);
    float zu = Deep(before.z), zd = Deep(after.x);
    if ((zl <= 0.0 && zr <= 0.0) || (zu <= 0.0 && zd <= 0.0)) {
        return kOpen;
    }
    // to the right and down across the face; their cross product faces the eye
    float3 dx = Before(zl, zr, z) ? c - Place(p - ex, zl) : Place(p + ex, zr) - c;
    float3 dy = Before(zu, zd, z) ? c - Place(p - ey, zu) : Place(p + ey, zd) - c;
    float3 n = cross(dx, dy);
    float len = length(n);
    if (len <= 0.0) {
        return kOpen;
    }
    n /= len;
    // Closer by first: seen from a single triangle's face, what counts as an edge would change from one triangle to the
    // next, and the shade would get their ragged outline.
    float own = 0.05;
    for (int closer = 4; closer >= 0; closer -= 2) {
        int w = int(kRound * reach) >> closer;
        if (w > 1) {
            // each side by itself: beside a strand of hair the other one still tells how the cheek bends
            dx = own * normalize(dx) + Along(p + ex * w, c, n) - Along(p - ex * w, c, n);
            dy = own * normalize(dy) + Along(p + ey * w, c, n) - Along(p - ey * w, c, n);
            n = normalize(cross(dx, dy));
            own = 0.5;
        }
    }
    uint k = kBayer4[p.y & 3][p.x & 3];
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
        return 0.0;
    }
    up /= lean;
    float tilt = asin(clamp(up.y, -1.0, 1.0));
    // where in its step each sample lies: another even spread over the sixteen pixels
    float first = frac((float(k) + 0.5) * 0.618034);
    // the horizons ahead and behind
    float2 high = 0.0;
    for (int s = 0; s < kSteps; s++) {
        // close steps near the pixel, where a horizon is steep; at least a pixel away
        float t = (float(s) + first) / float(kSteps);
        int2 o = int2(round(along * max(t * t * reach, 1.0)));
        high.x = max(high.x, Rise(c, n, view, p + o, radius));
        high.y = max(high.y, Rise(c, n, view, p - o, radius));
    }
    // as angles above the face in the disc, which ends at `view`
    float2 rise = asin(min(high, 2.0 - high));
    rise = lerp(rise, 2.0 * kQuarterTurn - rise, step(1.0, high));
    rise = min(rise, float2(tilt, -tilt) + kQuarterTurn);
    // The light through the disc: the integral of cos(a - tilt) |sin a| over the angle a from `view`, between the
    // horizons. `shut` is the part below them, `open` all of it.
    float2 sine = sin(rise);
    float2 lune = 2.0 * rise - sin(2.0 * rise);
    float shut = 0.5 * up.x * dot(sine, sine) + 0.25 * up.y * (lune.x - lune.y);
    float open = up.x + tilt * up.y;
    return float4(saturate(shut / open), lean * open / kQuarterTurn, 0.0, 0.0);
}
