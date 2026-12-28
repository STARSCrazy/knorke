// The flare, second and third pass: a Gauss blur along one axis, as wide in any picture.
#include "scene3d_flare.hlsli"

// Standard deviation as a share of the picture's height, and how many of it the taps go; there the curve is set down to
// 0, else a strong glow would end in a square.
static const float kWide = 0.03;
static const float kEnd = 3.3;

// What a texel `off` away counts; never 0, by which main would divide.
float Share(float off, float wide)
{
    float t = off / wide;
    return max(exp(-0.5 * t * t) - exp(-0.5 * kEnd * kEnd), 1e-6);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    float2 size = FromSize();
    float wide = kWide * size.y;
    int last = int(kEnd * wide);
    float3 sum = 0.0;
    float say = 0.0;
    // every texel counts, however large the picture is; a tap between two takes both, each for its share
    for (int k = -last; k <= last; k += 2) {
        float a = Share(float(k), wide), b = Share(float(k + 1), wide);
        float off = float(k) + b / (a + b);
        sum += (a + b) * From.SampleLevel(FromLinear, (position.xy + off * Along.xy) / size, 0).rgb;
        say += a + b;
    }
    return float4(sum / say, 1.0);
}
