// What the next frame's smooth surfaces mirror (Mirrored of scene3d_light.hlsli): the opaque picture at half its
// width and height, or in full what this frame's glass bends (scene3d_bend.frag.hlsl), and in alpha the view depth, 0 = nothing drawn.
Texture2D<float4> Picture : register(t0, space2);
SamplerState PicturePoint : register(s0, space2);
Texture2D<float> Z : register(t1, space2);
SamplerState ZPoint : register(s1, space2);

cbuffer Frame : register(b0, space3)
{
    float4 Size; // width and height of the picture, near plane, 1 = in full size
};

float4 main(float4 position : SV_Position) : SV_Target0
{
    int step = Size.w != 0.0 ? 1 : 2;
    int2 p = step * int2(position.xy);
    int2 last = int2(Size.xy) - 1;
    float3 c = 0.0;
    for (int k = 0; k < 4; k++) {
        c += Picture.Load(int3(min(p + (step - 1) * int2(k & 1, k >> 1), last), 0)).rgb;
    }
    float d = Z.Load(int3(min(p, last), 0));
    return float4(0.25 * c, d > 0.0 ? Size.z / d : 0.0);
}
