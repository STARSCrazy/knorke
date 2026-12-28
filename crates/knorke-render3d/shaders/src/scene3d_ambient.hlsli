// What the programs share that shade the opaque picture by its own depth (ambient occlusion, 3D-3 C10, contact
// shadows, capsule shadows): the frame's depth buffer, their uniform, a pixel's face and its neighbours on it.
#ifndef KNORKE_SCENE3D_AMBIENT_HLSLI
#define KNORKE_SCENE3D_AMBIENT_HLSLI

// The frame's depth buffer: near / view depth, 0 = nothing drawn.
Texture2D<float> Z : register(t0, space2);
SamplerState ZPoint : register(s0, space2);

// `OcclusionUniform` of knorke-render3d (look.rs).
cbuffer Occlusion : register(b0, space3)
{
    float4 Proj;  // cx, cy, focal, near (pixels), as ViewUniform
    float4 Reach; // radius (world units), strength, target width and height (pixels)
    float4 Shade; // the fog's colour as the picture shows it (linear, graded); w: 1 = fog on
    float4 Haze;  // the fog's start, end, the light left at the end; w: pixels per texel of the occlusion map (1 or 2)
    float4 Spare; // contact shadows: how far they reach (world units, 0 = off); y: how many capsules
                  // z: how thick things are taken to be in the occlusion (world units, 0 = endless); w: 1 = the second draw under fog
    float4 Bounce; // x: strength of the bounced light, 0 = off
};

// The depth buffer's value at pixel q; 0 where nothing is drawn and outside the picture.
float DepthAt(int2 q)
{
    if (q.x < 0 || q.y < 0 || q.x >= int(Reach.z) || q.y >= int(Reach.w)) {
        return 0.0;
    }
    return Z.Load(int3(q, 0));
}

// The four pixels that meet at the upper left corner of pixel q, in the order one fetch returns them (Gather):
// x = left of q, y = q itself, z = above q, w = above and left. `kAcross` and `kDown` are their places from q.
static const float4 kAcross = float4(-1.0, 0.0, 0.0, -1.0);
static const float4 kDown = float4(0.0, 0.0, -1.0, -1.0);

// 1 for those of the four pixels at q's corner that lie in the picture: the sampler repeats the picture's edge
// beyond it.
float4 Inside(int2 q)
{
    float2 at = float2(q);
    // the column and row before q, and q's own
    float2 before = step(1.0, at) * step(at, Reach.zw);
    float2 own = step(0.0, at) * step(at, Reach.zw - 1.0);
    return float4(before.x * own.y, own.x * own.y, own.x * before.y, before.x * before.y);
}

// The depth buffer's values of the four pixels at q's corner; 0 where nothing is drawn and outside the picture.
float4 DepthsAt(int2 q)
{
    return Z.GatherRed(ZPoint, float2(q) / Reach.zw) * Inside(q);
}

// The view depth to a value of the depth buffer; 0 for nothing.
float Deep(float d)
{
    return d > 0.0 ? Proj.w / d : 0.0;
}

// The share of the radius over which a round thing's normal is taken, so that its triangles do not show.
static const float kRound = 0.15;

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

// The normal of the face at pixel p, which shows the point c, towards the eye; false where nothing beside it tells.
// `before` and `after` are the depths around it (DepthsAt of p and p + 1), `reach` the radius in pixels that matters.
bool FaceNormal(int2 p, float4 before, float4 after, float3 c, float reach, out float3 n)
{
    n = 0.0;
    float z = c.z;
    int2 ex = int2(1, 0);
    int2 ey = int2(0, 1);
    float zl = Deep(before.x), zr = Deep(after.z);
    float zu = Deep(before.z), zd = Deep(after.x);
    if ((zl <= 0.0 && zr <= 0.0) || (zu <= 0.0 && zd <= 0.0)) {
        return false;
    }
    // to the right and down across the face; their cross product faces the eye
    float3 dx = Before(zl, zr, z) ? c - Place(p - ex, zl) : Place(p + ex, zr) - c;
    float3 dy = Before(zu, zd, z) ? c - Place(p - ey, zu) : Place(p + ey, zd) - c;
    n = cross(dx, dy);
    float len = length(n);
    if (len <= 0.0) {
        return false;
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
    return true;
}

// The 4 x 4 pixels from two before the pixel to one after it, as four blocks of 2 x 2: the pixel whose corner each
// block meets at, from the pixel.
static const int2 kBlocks[4] = { int2(-1, -1), int2(1, -1), int2(-1, 1), int2(1, 1) };

// How the depth buffer's value changes a pixel along one axis, across the face of a pixel of value d. The value
// changes evenly across a flat face; of the neighbours before and after, the nearer in depth lies on the face.
// 0 = nothing drawn there.
float Slope(float before, float after, float d)
{
    if (before <= 0.0 || after <= 0.0) {
        return before > 0.0 ? d - before : after > 0.0 ? after - d : 0.0;
    }
    return abs(after - d) < abs(d - before) ? after - d : d - before;
}

// Which of the 4 x 4 pixels around p (kBlocks) lie on its face: 1, else 0. face: the depth buffer's value of p itself
// and how it changes a pixel to the right and down across that face; false where nothing is drawn.
bool OnFace(int2 p, out float3 face, out float4 on[4])
{
    float4 depth[4];
    for (int b = 0; b < 4; b++) {
        depth[b] = DepthsAt(p + kBlocks[b]);
        on[b] = 0.0;
    }
    // the pixel itself is the upper left of the last block
    float d = depth[3].w;
    face = float3(d, 0.0, 0.0);
    if (d <= 0.0) {
        return false;
    }
    float gx = Slope(depth[2].z, depth[3].z, d);
    float gy = Slope(depth[1].x, depth[3].x, d);
    face.yz = float2(gx, gy);
    for (int f = 0; f < 4; f++) {
        float2 corner = float2(kBlocks[f]);
        // within 1 % of where the face lies there (the pixel itself always is)
        float4 there = d + gx * (corner.x + kAcross) + gy * (corner.y + kDown);
        on[f] = step(abs(depth[f] - there), 0.01 * d) * float4(depth[f] > 0.0);
    }
    return true;
}

// How much texels of a smaller map count for a pixel by their depth: `there` is the depth buffer's value where the
// pixel's face (value d) goes on to, z the view depth the texel was taken at. Where every texel missed the pixel's face, as
// beside a wire, those next to it in depth stand in.
float4 SameFace(float4 z, float4 there, float d)
{
    float4 off = abs(Proj.w / max(z, Proj.w) - there) / (0.01 * d);
    return step(1e-6, z) * select(off <= 1.0, 1.0, 1e-4 / (1.0 + off * off));
}

#ifdef SCENE3D_SHUT
// r: the share of the light shut off along each pixel's line; g: the say of that line in the mean; b, at half the size:
// the view depth of the pixel the texel was taken at.
Texture2D<float4> Shut : register(SCENE3D_SHUT, space2);
SamplerState ShutPoint : register(SCENE3D_SHUT_POINT, space2);

// The share of the light around that pixel p is shut off from: the mean of the 4 x 4 pixels around it, one of each of
// the sixteen directions of scene3d_ambient_occlusion.frag and each by its say, leaving out those on another surface. `face` and `on` as from OnFace. At half the
// size the same with the 4 x 4 texels around.
float ShutOff(int2 p, float3 face, float4 on[4])
{
    float shut = 0.0, say = 0.0;
    if (Haze.w > 1.0) {
        int2 t = p >> 1;
        float2 size = ceil(0.5 * Reach.zw);
        for (int h = 0; h < 4; h++) {
            int2 corner = t + 1 + kBlocks[h];
            float2 at = float2(corner) / size;
            float4 z = Shut.GatherBlue(ShutPoint, at);
            float2 way = float2(2 * corner - p);
            float4 there = face.x + face.y * (way.x + 2.0 * kAcross) + face.z * (way.y + 2.0 * kDown);
            float4 weight = SameFace(z, there, face.x) * Shut.GatherGreen(ShutPoint, at);
            shut += dot(weight, Shut.GatherRed(ShutPoint, at));
            say += dot(weight, 1.0);
        }
        return say > 0.0 ? Reach.y * shut / say : 0.0;
    }
    for (int b = 0; b < 4; b++) {
        float2 uv = float2(p + kBlocks[b]) / Reach.zw;
        float4 weight = on[b] * Shut.GatherGreen(ShutPoint, uv);
        shut += dot(weight, Shut.GatherRed(ShutPoint, uv));
        say += dot(weight, 1.0);
    }
    return say > 0.0 ? Reach.y * shut / say : 0.0;
}
#endif

// The fog's share of the picture's colour at a depth buffer value d.
float FogShare(float d)
{
    float z = Proj.w / d;
    return Shade.w != 0.0 ? saturate((z - Haze.x) / (Haze.y - Haze.x)) * (1.0 - Haze.z) : 0.0;
}

#endif
