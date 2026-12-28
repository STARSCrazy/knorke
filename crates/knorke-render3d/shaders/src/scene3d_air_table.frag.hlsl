// The table of the sky (scene3d_air.hlsli) for one height of the eye and one of the sun.
#define SCENE3D_AIR b0, space3
#define SCENE3D_AIR_THROUGH t0
#define SCENE3D_AIR_THROUGH_S s0
#define SCENE3D_AIR_AGAIN t1
#define SCENE3D_AIR_AGAIN_S s1
#include "scene3d_air.hlsli"

float4 main(float4 position : SV_Position) : SV_Target0
{
    float3 n = SkyRay(floor(position.xy));
    // the table's sun stands ahead along x
    float level = length(ToSun.xz);
    float3 way = float3((n.x * ToSun.x - n.z * ToSun.z) / max(level, 1e-6), n.y,
                        (n.x * ToSun.z + n.z * ToSun.x) / max(level, 1e-6));
    if (level <= 1e-6) {
        way = n;
    }
    bool land = n.y < Horizon(AirEye.x);
    float far = Reach(AirEye.x, n.y);
    float3 left;
    float3 c = AirAlong(AirEye.x, way, far, 32, left);
    if (land) {
        float up = ((kEarth + AirEye.x) * ToSun.y + far * dot(way, ToSun.xyz)) / kEarth;
        c += left * AirGround.rgb * SunlightAt(0.0, up) * max(up, 0.0);
    }
    // stars drown in the light of the sky long before it is as bright as the day
    float dark = land ? 0.0 : dot(left, 1.0 / 3.0) * exp(-40.0 * dot(c, float3(0.2126, 0.7152, 0.0722)));
    return float4(c, dark);
}
