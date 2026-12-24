// What shows through the sea: the opaque picture, and in alpha its view depth, 0 = nothing drawn.
Texture2D<float4> Picture : register(t0, space2);
SamplerState PicturePoint : register(s0, space2);
Texture2D<float> Z : register(t1, space2);
SamplerState ZPoint : register(s1, space2);

cbuffer Frame : register(b0, space3)
{
    float4 Size; // width and height of the picture, near plane
};

float4 main(float4 position : SV_Position) : SV_Target0
{
    int3 p = int3(position.xy, 0);
    float d = Z.Load(p);
    return float4(Picture.Load(p).rgb, d > 0.0 ? Size.z / d : 0.0);
}
