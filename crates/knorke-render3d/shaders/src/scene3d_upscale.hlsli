// What the two upscaling programs share (`Upscaler` of knorke-render3d).
//
// After FidelityFX Super Resolution 1.0 (ffx_fsr1.h), written anew for this renderer: EASU as a pixel program over
// twelve texels, RCAS held within its neighbours. Original notice:
//
// Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
// documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
// rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to
// permit persons to whom the Software is furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
// Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
// WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
// COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
// OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
#ifndef KNORKE_SCENE3D_UPSCALE_HLSLI
#define KNORKE_SCENE3D_UPSCALE_HLSLI

Texture2D<float4> Picture : register(t0, space2);
SamplerState PictureLinear : register(s0, space2);

cbuffer Upscale : register(b0, space3)
{
    float4 Size; // width and height of the picture, of the target (pixels)
    float4 How;  // how much is sharpened, 0..1
};

// The filters work on light as the eye sees it: on its root.
float3 Texel(int2 p, float2 size)
{
    p = clamp(p, 0, int2(size) - 1);
    return sqrt(max(Picture.Load(int3(p, 0)).rgb, 0.0));
}

#endif
