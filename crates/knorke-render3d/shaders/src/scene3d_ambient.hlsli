// What the two ambient occlusion programs share (3D-3 C10): the frame's depth buffer and their uniform.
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
    float4 Fog;   // start, end, the light left at the end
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

#endif
