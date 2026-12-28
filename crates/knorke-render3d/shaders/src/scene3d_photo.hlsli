// Photos (`Texture::as_photo` of knorke-scene3d) as hardware textures: renderer/photos.rs. Without SCENE3D_PHOTOS a
// program finds none and reads every texture from the pool. Comes before scene3d_texel.hlsli, which it tells its place.
#ifndef KNORKE_SCENE3D_PHOTO_HLSLI
#define KNORKE_SCENE3D_PHOTO_HLSLI

// `Photo` of knorke-scene3d.
static const uint kPhotoColor = 0u;
static const uint kPhotoNormal = 1u;
static const uint kPhotoData = 2u;

#ifdef SCENE3D_PHOTOS
// The arrays: per kind four, of 512, 1024, 2048 and 4096 texels a side. What the other programs bind first comes
// after them.
#define SCENE3D_SUN_MAP t12
#define SCENE3D_CUBE_MAP t13
#define SCENE3D_LAST t14
#define SCENE3D_INFOS t15
#define SCENE3D_POOL t16
#define SCENE3D_SRGB t17
#define SCENE3D_PROBE t18
#define SCENE3D_MANY t19
Texture2DArray<float4> Colors0 : register(t0, space2);
Texture2DArray<float4> Colors1 : register(t1, space2);
Texture2DArray<float4> Colors2 : register(t2, space2);
Texture2DArray<float4> Colors3 : register(t3, space2);
Texture2DArray<float4> Normals0 : register(t4, space2);
Texture2DArray<float4> Normals1 : register(t5, space2);
Texture2DArray<float4> Normals2 : register(t6, space2);
Texture2DArray<float4> Normals3 : register(t7, space2);
// numbers lie in two layers: red and green, then blue and alpha
Texture2DArray<float4> Data0 : register(t8, space2);
Texture2DArray<float4> Data1 : register(t9, space2);
Texture2DArray<float4> Data2 : register(t10, space2);
Texture2DArray<float4> Data3 : register(t11, space2);
SamplerState PhotoRepeat : register(s0, space2);
SamplerState PhotoClamp : register(s1, space2);

#define PHOTO_READ(a, b, c, d, how) \
    [branch] switch ((place >> 10) & 3u) { \
    case 0u: return a.how; \
    case 1u: return b.how; \
    case 2u: return c.how; \
    default: return d.how; \
    }

float4 PhotoColor(uint place, SamplerState edge, float3 at, float2 dx, float2 dy)
{
    PHOTO_READ(Colors0, Colors1, Colors2, Colors3, SampleGrad(edge, at, dx, dy))
}

float4 PhotoNormal(uint place, SamplerState edge, float3 at, float2 dx, float2 dy)
{
    PHOTO_READ(Normals0, Normals1, Normals2, Normals3, SampleGrad(edge, at, dx, dy))
}

float4 PhotoData(uint place, SamplerState edge, float3 at, float2 dx, float2 dy)
{
    PHOTO_READ(Data0, Data1, Data2, Data3, SampleGrad(edge, at, dx, dy))
}

float4 PhotoDataLevel(uint place, float3 at, float level)
{
    PHOTO_READ(Data0, Data1, Data2, Data3, SampleLevel(PhotoRepeat, at, level))
}
#endif

// Whether `place` (PlaceOf in scene3d_texel.hlsli) is that of a photo of `kind`: 1, kind (2 bits), array of that kind
// (2), layer (10); 0 = in the pool alone, or not there yet.
bool IsPhoto(uint place, uint kind)
{
#ifdef SCENE3D_PHOTOS
    return (place >> 12) == (4u | kind);
#else
    return false;
#endif
}

// Reads a photo of `kind` at `uv`, which changes by dx and dy to the next pixels: linear colour, the normal (x, y and z
// from -1 on) or the numbers. False if there is none.
bool PhotoAt(uint place, uint kind, float2 uv, bool repeat, float2 dx, float2 dy, out float4 c)
{
    c = 0.0;
#ifdef SCENE3D_PHOTOS
    if (!IsPhoto(place, kind)) {
        return false;
    }
    float3 at = float3(uv, float(place & 0x3ffu));
    if (kind == kPhotoColor) {
        if (repeat) {
            c = PhotoColor(place, PhotoRepeat, at, dx, dy);
        } else {
            c = PhotoColor(place, PhotoClamp, at, dx, dy);
        }
    } else if (kind == kPhotoNormal) {
        c.xy = PhotoNormal(place, PhotoRepeat, at, dx, dy).xy * 2.0 - 1.0;
        c.z = sqrt(saturate(1.0 - dot(c.xy, c.xy)));
    } else {
        at.z *= 2.0;
        c.rg = PhotoData(place, PhotoRepeat, at, dx, dy).rg;
        at.z += 1.0;
        c.ba = PhotoData(place, PhotoRepeat, at, dx, dy).rg;
    }
    return true;
#else
    return false;
#endif
}

#endif
