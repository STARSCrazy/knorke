// The flare, second and third pass: a Gauss blur along one axis, as wide in any picture.
#include "scene3d_flare.hlsli"

static const int kSide = 14;
// Standard deviation as a share of the picture's height, and how many of it the taps go; there the curve is set down to
// 0, else a strong glow would end in a square.
static const float kWide = 0.03;
static const float kEnd = 3.3;

float4 main(float4 position : SV_Position) : SV_Target0
{
    float2 size = FromSize();
    float2 stride = Along.xy * kWide * kEnd * size.y / float(kSide);
    float3 sum = 0.0;
    float say = 0.0;
    for (int k = -kSide; k <= kSide; k++) {
        float t = kEnd * float(k) / float(kSide);
        float w = exp(-0.5 * t * t) - exp(-0.5 * kEnd * kEnd);
        sum += w * From.SampleLevel(FromLinear, (position.xy + float(k) * stride) / size, 0).rgb;
        say += w;
    }
    return float4(sum / say, 1.0);
}
