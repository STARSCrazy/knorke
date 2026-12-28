// The depth of the opaque picture as a texture of its own, for programs that draw into the picture and test against the
// depth target at the same time.
Texture2D<float> Depth : register(t0, space2);
SamplerState DepthSampler : register(s0, space2);

float main(float4 position : SV_Position) : SV_Target0
{
    return Depth.Load(int3(position.xy, 0));
}
