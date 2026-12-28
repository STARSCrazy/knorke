// The look pass (3D-3 C6): the end of the CPU renderer's frame after shading, one pixel each, drawn with
// scene3d_backdrop.vert from the finished linear picture into the host's target. With a palette (shade.rs
// shade_rows): the sRGB value plus the Bayer dither, rounded, to the nearest palette entry (knorke_scene3d Palette,
// its tables in a buffer); pure black stays undithered with lighting. Outlines (post.rs apply_outlines): a pixel is a
// rim where a neighbour is empty or much farther, or, to the right and below, where the normals crease at about the
// same depth; it takes the outline colour, mixed in sRGB with the pixel's own output, then the palette entry again.
// Changed pixels are written as the linear value of their sRGB code, which the 16-bit float target keeps to the
// code; the others pass through unchanged.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "storage.hlsli"

// The shaded picture and the opaque surfaces (OpaqueOut.surface: face normal, view depth, 0 = nothing drawn).
Texture2D<float4> Picture : register(t0, space2);
Texture2D<float4> Surface : register(t1, space2);

// The words of `palette_table` (knorke-render3d look.rs): the packed colours, then the index of each 6-bit cell
// (bytes), then one bit per cell where a palette colour lies.
struct PaletteWords
{
    uint4 w;
};

STORAGE_BUFFER(PaletteWords, PaletteTable, t2, space2);

// `PixelUniform` of knorke-render3d (look.rs).
cbuffer Pixel : register(b0, space3)
{
    uint4 On;       // x: quantize to the palette, y: dither, z: lighting (black stays black), w: outlines
    float4 Params;  // dither strength, outline depth, outline normal, outline mix (0..1)
    float4 Outline; // outline colour (sRGB, 0..255); w: palette size (uint bits)
};

static const uint kCells = 256u;          // first word of the cell indices
static const uint kExact = 256u + 65536u; // first word of the cell bits

uint Word(uint i)
{
    return STORAGE_LOAD(PaletteWords, PaletteTable, i >> 2u).w[i & 3u];
}

uint3 Entry(uint i)
{
    uint p = Word(i);
    return uint3(p & 0xffu, (p >> 8u) & 0xffu, (p >> 16u) & 0xffu);
}

// Palette::nearest: a palette colour to its first index, any other to its cell's entry.
uint3 Nearest(uint3 c)
{
    uint k = ((c.r >> 2u) * 64u + (c.g >> 2u)) * 64u + (c.b >> 2u);
    if (((Word(kExact + (k >> 5u)) >> (k & 31u)) & 1u) != 0u) {
        uint packed = c.r | (c.g << 8u) | (c.b << 16u);
        uint n = asuint(Outline.w);
        for (uint i = 0u; i < n; i++) {
            if (Word(i) == packed) {
                return Entry(i);
            }
        }
    }
    return Entry((Word(kCells + (k >> 2u)) >> ((k & 3u) * 8u)) & 0xffu);
}

// knorke_math::linear_to_srgb on the 0..255 scale, clamped (the CPU's encode table follows this curve).
float3 Encode(float3 c)
{
    float3 s;
    [unroll] for (uint k = 0u; k < 3u; k++) {
        float v = c[k];
        s[k] = v <= 0.0031308 ? v * 12.92 : 1.055 * pow(v, 1.0 / 2.4) - 0.055;
    }
    return clamp(s * 255.0, 0.0, 255.0);
}

// knorke_math::srgb_to_linear of an sRGB code.
float3 Decode(uint3 code)
{
    float3 l;
    [unroll] for (uint k = 0u; k < 3u; k++) {
        float c = float(code[k]) / 255.0;
        l[k] = c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
    }
    return l;
}

uint3 Rounded(float3 s)
{
    return uint3(clamp(float3(RoundAway(s.r), RoundAway(s.g), RoundAway(s.b)), 0.0, 255.0));
}

// Normal and view depth of pixel q, 0 = nothing; the sign of the depth and the length of the normal are for others
// (Opaque, Shining, Board).
float4 SurfaceAt(int2 q)
{
    float4 s = Surface.Load(int3(q, 0));
    float mark = dot(s.xyz, s.xyz);
    return float4(s.xyz * (mark > 2.0 ? 0.5 : mark < 0.5 ? 2.0 : 1.0), abs(s.w));
}

// apply_outlines' test of one neighbour of a pixel at depth z with normal n.
bool Rim(int2 q, float z, float3 n, bool later)
{
    float4 s = SurfaceAt(q);
    precise float far = z * (1.0 + Params.y);
    if (s.w == 0.0 || s.w > far) {
        return true;
    }
    precise float d = n.x * s.x + n.y * s.y + n.z * s.z;
    precise float near = z * Params.y;
    return later && d < Params.z && abs(s.w - z) < near;
}

bool Edge(int2 p)
{
    float4 s = SurfaceAt(p);
    if (s.w == 0.0) {
        return false;
    }
    uint w, h;
    Picture.GetDimensions(w, h);
    bool hit = false;
    hit = hit || (p.x > 0 && Rim(p - int2(1, 0), s.w, s.xyz, false));
    hit = hit || (p.x + 1 < int(w) && Rim(p + int2(1, 0), s.w, s.xyz, true));
    hit = hit || (p.y > 0 && Rim(p - int2(0, 1), s.w, s.xyz, false));
    hit = hit || (p.y + 1 < int(h) && Rim(p + int2(0, 1), s.w, s.xyz, true));
    return hit;
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float3 c = Picture.Load(int3(p, 0)).rgb;
    bool changed = false;
    uint3 px = uint3(0u, 0u, 0u);
    if (On.x != 0u) {
        float3 s = Encode(c);
        bool black = On.z != 0u && all(c <= 0.0);
        float d = 0.0;
        if (On.y != 0u && !black) {
            d = (float(kBayer4[p.y & 3][p.x & 3]) + 0.5) / 16.0 - 0.5;
        }
        precise float3 v = s + d * Params.x;
        px = Nearest(Rounded(v));
        changed = true;
    }
    if (On.w != 0u && Edge(p)) {
        uint3 rgb = uint3(Outline.rgb);
        if (Params.w < 1.0) {
            float3 own = float3(changed ? px : Rounded(Encode(c)));
            precise float3 m = own + (Outline.rgb - own) * Params.w;
            rgb = Rounded(m);
        }
        px = On.x != 0u ? Nearest(rgb) : rgb;
        changed = true;
    }
    return float4(changed ? Decode(px) : c, 1.0);
}
