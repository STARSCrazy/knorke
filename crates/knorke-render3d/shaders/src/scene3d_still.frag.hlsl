// The pictures of a still (still.rs): each is added to the sum as it is, then the sum is divided by their number.
Texture2D<float4> Picture : register(t0, space2);

cbuffer Still : register(b0, space3)
{
    float4 Count; // x: what to divide by
};

float4 main(float4 position : SV_Position) : SV_Target0
{
    return Picture.Load(int3(int2(position.xy), 0)) / Count.x;
}
