// What the two mist programs share (`Mist` of look.rs): the frame's depth buffer, their uniform and the coarse map.
#ifndef KNORKE_SCENE3D_MIST_HLSLI
#define KNORKE_SCENE3D_MIST_HLSLI

// The frame's depth buffer: near / view depth, 0 = nothing drawn.
Texture2D<float> Z : register(t0, space2);
SamplerState ZPoint : register(s0, space2);

// `MistUniform` of knorke-render3d (look.rs).
cbuffer MistFrame : register(b0, space3)
{
    float4 MistProj; // cx, cy, focal, near (pixels), as ViewUniform
    float4 Thick;    // density at the floor per world unit, the floor's height, 1 / height of the mist, reach
    float4 Grain;    // target width and height (pixels), how much light goes on ahead (0..1), reach of the mist without banks
#ifdef SCENE3D_CLOUDS
    // `CloudUniform` of air.rs, which has only the first three rows in common; lengths in kilometres
    float4 CloudLayer; // height from, to, share of the sky, light lost per kilometre
    float4 CloudForm;  // 1 / size of the cube of noise, how far it has drifted (x, z)
    float4 CloudSun;   // to the light, unit vector
    float4 CloudLight; // its colour
    float4 CloudAbove; // light from the sky above
    float4 CloudBelow; // from around and below; the colour far ones fade to without air
#else
    float4 Glow;     // factors of the light from everywhere and of the lamps
    float4 Patches;  // how far the patches have drifted (in patches, from 0 to 256), how uneven they are (0 = even)
    float4 Patch;    // 1 / size of a patch
#endif
};

// Pixels of the picture a side of a texel of the map: mist is smooth, and so its cost hardly grows with the picture.
static const int kCoarse = 4;

// The pixel a texel of the map stands for.
int2 PixelOf(int2 texel)
{
    return min(texel * kCoarse + kCoarse / 2, int2(Grain.xy) - 1);
}

// The view depth of pixel q, where nothing is drawn as far as the mist reaches.
float DepthOf(int2 q)
{
    float d = Z.Load(int3(q, 0));
    return d > 0.0 ? min(MistProj.w / d, Thick.w) : Thick.w;
}

#endif
