// The cube of noise the clouds are cut from, as slices in one texture (scene3d_cloud_noise.frag.hlsl).
#ifndef KNORKE_SCENE3D_CLOUDS_HLSLI
#define KNORKE_SCENE3D_CLOUDS_HLSLI

static const int kCube = 64;  // texels a side
static const int kSlices = 8; // in a row of the texture
static const int kCell3 = kCube + 2;

#endif
