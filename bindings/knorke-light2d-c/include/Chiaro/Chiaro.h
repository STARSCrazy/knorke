/*
 * knorke-light2d-c: altered copy of Chiaro's public header (Chiaro 0.5.3), plainly marked as such.
 * Origin: chiaro @ e8a149a, include/Chiaro/Chiaro.h (zlib license, notice below).
 * The library behind it is knorke_light2d.dll (Knorke Engine, ADR 0036), not Chiaro: only the subset that
 * Syndicate uses is implemented; every other CHI_Api entry is a stub returning false, NULL, 0 or a zeroed
 * struct. The list of implemented entries and the deviations are in bindings/knorke-light2d-c/README.md.
 *
 * Copyright (C) 2026 Manuel Voegele
 *
 * This software is provided 'as-is', without any express or implied
 * warranty.  In no event will the authors be held liable for any damages
 * arising from the use of this software.
 *
 * Permission is granted to anyone to use this software for any purpose,
 * including commercial applications, and to alter it and redistribute it
 * freely, subject to the following restrictions:
 *
 * 1. The origin of this software must not be misrepresented; you must not
 *    claim that you wrote the original software. If you use this software
 *    in a product, an acknowledgment in the product documentation would be
 *    appreciated but is not required.
 * 2. Altered source versions must be plainly marked as such, and must not be
 *    misrepresented as being the original software.
 * 3. This notice may not be removed or altered from any source distribution.
 */
/*
 * Chiaro - 2D/2.5D lighting, shadows and post-processing on the SDL3 GPU API.
 *
 * This is the public C API and the only exported ABI of the library.
 */
#ifndef CHIARO_H_
#define CHIARO_H_

#include <SDL3/SDL.h>

#if defined(CHI_STATIC)
#  define CHI_DECLSPEC
#elif defined(_WIN32) || defined(__CYGWIN__)
#  if defined(CHI_BUILDING_DLL)
#    define CHI_DECLSPEC __declspec(dllexport)
#  else
#    define CHI_DECLSPEC __declspec(dllimport)
#  endif
#elif defined(__GNUC__) && __GNUC__ >= 4
#  define CHI_DECLSPEC __attribute__((visibility("default")))
#else
#  define CHI_DECLSPEC
#endif

#include <SDL3/SDL_begin_code.h>
#ifdef __cplusplus
extern "C" {
#endif

/*
 * Version of this header. While the major version is 0, the micro version is the ABI revision: it goes up with every
 * change to the layout of a public struct or to CHI_Api, so header and library of different revisions are told
 * apart. CHI_CreateContext(), CHI_GetApi() and CHI_LoadLibrary() refuse a header whose struct layouts or function
 * table the library does not share, and the error names the versions and what differs. 0.5.0 covered several
 * layouts under one number; 0.5.1 is the first revision that is checked; 0.5.2 added the shockwaves to CHI_Api;
 * 0.5.3 added CHI_SetTileCellLevels() to CHI_Api (and the flags CHI_OBSTACLE_COMPARE_CELLS and
 * CHI_LIGHT_INSIDE_OBSTACLE, which change no layout).
 */
#define CHI_MAJOR_VERSION 0
#define CHI_MINOR_VERSION 5
#define CHI_MICRO_VERSION 3
#define CHI_VERSION SDL_VERSIONNUM(CHI_MAJOR_VERSION, CHI_MINOR_VERSION, CHI_MICRO_VERSION)

/**
 * Get the version of Chiaro that is linked against your program.
 *
 * CHI_CreateContext() compares it with the CHI_VERSION your program was compiled with.
 *
 * \returns the version number, built with SDL_VERSIONNUM().
 *
 * \threadsafety It is safe to call this function from any thread.
 */
extern CHI_DECLSPEC int SDLCALL CHI_GetVersion(void);

/**
 * How the scene is mapped into the target.
 */
typedef enum CHI_ScaleMode
{
    CHI_SCALE_STRETCH = 0, /**< Fill the whole target, ignoring the aspect ratio. */
    CHI_SCALE_FIT = 1,     /**< Largest size that keeps the aspect ratio, centered. */
    CHI_SCALE_INTEGER = 2  /**< Largest whole-number factor, centered; falls back to FIT if the target is smaller than the scene. */
} CHI_ScaleMode;

/**
 * Filter used when the scene is scaled into the target.
 */
typedef enum CHI_Filter
{
    CHI_FILTER_NEAREST = 0, /**< Sharp pixels; use with CHI_SCALE_INTEGER for pixel art. */
    CHI_FILTER_LINEAR = 1   /**< Bilinear interpolation. */
} CHI_Filter;

/**
 * Color encoding of the scene texture.
 *
 * Scene textures in a *_SRGB format are always decoded by the hardware,
 * regardless of this setting.
 */
typedef enum CHI_ColorSpace
{
    CHI_COLORSPACE_SRGB = 0,  /**< Scene values are sRGB-encoded (typical for 8-bit textures). */
    CHI_COLORSPACE_LINEAR = 1 /**< Scene values are linear. */
} CHI_ColorSpace;

/**
 * Tonemapping of the output stage, applied after the exposure and bloom and before the colour grading, the
 * vignette, the sRGB encode and the overlay. The overlay and the letterbox are never tonemapped.
 */
typedef enum CHI_Tonemap
{
    CHI_TONEMAP_NONE = 0, /**< Hard clip to [0, 1] (default). */
    CHI_TONEMAP_SOFT = 1, /**< Linear up to the knee (CHI_OutputSettings::tonemap_knee), above it a soft shoulder towards 1 on
                               the brightest channel; the colour is scaled along, so hues survive. Values above
                               4 drift towards white. Recommended with glow. */
    CHI_TONEMAP_ACES = 2  /**< ACES approximation (Narkowicz 2015) per channel: filmic, darker mid-tones. */
} CHI_Tonemap;

/**
 * Where the colour of the glow buffer (CHI_SceneBuffers::glow) comes from.
 */
typedef enum CHI_GlowColor
{
    CHI_GLOW_COLOR_BUFFER = 0, /**< RGB of the glow buffer (default). */
    CHI_GLOW_COLOR_SCENE = 1   /**< Colour of the scene pixel; only A of the glow buffer counts. */
} CHI_GlowColor;

/**
 * A linear or sRGB colour, as the field that uses it says.
 */
typedef struct CHI_Color
{
    float r, g, b;
} CHI_Color;

/**
 * A vector in world units (x, y on the ground plane, z the height above it), or a direction.
 */
typedef struct CHI_Vec3
{
    float x, y, z;
} CHI_Vec3;

/** Full scene colour, (1, 1, 1). */
#ifdef __cplusplus
#define CHI_WHITE (CHI_Color{1.0f, 1.0f, 1.0f})
#else
#define CHI_WHITE ((CHI_Color){1.0f, 1.0f, 1.0f})
#endif

/**
 * Light height resolved per frame (CHI_LightDesc::height, default): 0 without a surface or material buffer,
 * 0.4 x radius with one (the rule of thumb for normal-mapped scenes).
 */
#define CHI_HEIGHT_AUTO (-1.0f)

/** Obstacle height for "infinitely tall" (CHI_ShapeDesc::height, CHI_TileGridDesc::height; default). */
#define CHI_HEIGHT_INFINITE (0.0f)

/**
 * Linear colour from an sRGB hex value 0xRRGGBB (the top byte is ignored), e.g. CHI_RGB(0xffaa55) for a colour
 * picked in an image editor. Pure; also in CHI_Api (RGB) for dynamic loading.
 */
static SDL_INLINE CHI_Color CHI_RGB(Uint32 srgb_hex)
{
    float c[3];
    int i;
    CHI_Color out;
    for (i = 0; i < 3; ++i) {
        const float v = (float)((srgb_hex >> (16 - 8 * i)) & 0xffu) / 255.0f;
        c[i] = v <= 0.04045f ? v / 12.92f : SDL_powf((v + 0.055f) / 1.055f, 2.4f);
    }
    out.r = c[0];
    out.g = c[1];
    out.b = c[2];
    return out;
}

/** Linear sRGB of the black body at `kelvin` (Kim et al. 2002 Planckian locus, 1667 ... 25000 K), Y = 1. */
static SDL_INLINE CHI_Color CHI_PlanckRGB_(float kelvin)
{
    const float t = kelvin < 1667.0f ? 1667.0f : kelvin > 25000.0f ? 25000.0f : kelvin;
    const float t1 = 1000.0f / t, t2 = t1 * t1, t3 = t2 * t1;
    const float x = t <= 4000.0f ? -0.2661239f * t3 - 0.2343589f * t2 + 0.8776956f * t1 + 0.179910f
                                 : -3.0258469f * t3 + 2.1070379f * t2 + 0.2226347f * t1 + 0.240390f;
    const float x2 = x * x, x3 = x2 * x;
    const float y = t <= 2222.0f   ? -1.1063814f * x3 - 1.34811020f * x2 + 2.18555832f * x - 0.20219683f
                    : t <= 4000.0f ? -0.9549476f * x3 - 1.37418593f * x2 + 2.09137015f * x - 0.16748867f
                                   : 3.0817580f * x3 - 5.8733867f * x2 + 3.75112997f * x - 0.37001483f;
    const float X = x / y, Z = (1.0f - x - y) / y;
    CHI_Color c;
    c.r = 3.2404542f * X - 1.5371385f - 0.4985314f * Z;
    c.g = -0.9692660f * X + 1.8760108f + 0.0415560f * Z;
    c.b = 0.0556434f * X - 0.2040259f + 1.0572252f * Z;
    return c;
}

/**
 * Linear colour of a black body at `kelvin` (1000 ... 40000; outside 1667 ... 25000 the nearest end of that range),
 * white-balanced so that 6500 K is neutral white, normalized to a brightest channel of 1, times `scale`.
 * 1800 K candle, 2700 K bulb, 4000 K neon, 6500 K daylight, 10000+ K blue sky. Pure; also in CHI_Api (Kelvin).
 */
static SDL_INLINE CHI_Color CHI_Kelvin(float kelvin, float scale)
{
    const CHI_Color w = CHI_PlanckRGB_(6500.0f);
    CHI_Color c = CHI_PlanckRGB_(kelvin);
    float m;
    c.r = c.r / w.r > 0.0f ? c.r / w.r : 0.0f;
    c.g = c.g / w.g > 0.0f ? c.g / w.g : 0.0f;
    c.b = c.b / w.b > 0.0f ? c.b / w.b : 0.0f;
    m = c.r > c.g ? c.r : c.g;
    m = m > c.b ? m : c.b;
    c.r = c.r / m * scale;
    c.g = c.g / m * scale;
    c.b = c.b / m * scale;
    return c;
}

/**
 * Describes a GPU texture passed to the library.
 *
 * SDL_GPU cannot report a texture's format or size, so the application
 * provides them. The texture stays owned by the application.
 */
typedef struct CHI_Texture
{
    SDL_GPUTexture *texture;       /**< An own SDL_GPU texture; NULL (and no renderer_texture) means "none" where a
                                        texture is optional. */
    SDL_Texture *renderer_texture; /**< Or a texture of a GPU renderer (SDL_CreateGPURenderer() on the context's
                                        device); format and size are read from it inside CHI_Render() and cached.
                                        Set `texture` or this, not both. An offscreen renderer's queued drawing is
                                        submitted by CHI_Render() itself (SDL_RenderPresent(), E82), before the
                                        application submits its command buffer; a renderer on a window is not
                                        touched (record Chiaro before that renderer presents). That present also
                                        paces: an offscreen renderer with vsync on (SDL_SetRenderVSync()) makes
                                        SDL simulate the vsync interval there, so CHI_Render() waits for it; keep
                                        vsync off on offscreen renderers and pace with the window. */
    SDL_GPUTextureFormat format;   /**< Only with `texture`: the format it was created with. */
    Uint32 width;                  /**< Only with `texture`: width in pixels. */
    Uint32 height;                 /**< Only with `texture`: height in pixels. */
} CHI_Texture;

/** A texture of a GPU renderer (CHI_Texture::renderer_texture); the lookup happens in CHI_Render(). */
extern CHI_DECLSPEC CHI_Texture SDLCALL CHI_FromRenderer(SDL_Texture *texture);
/** An own SDL_GPU texture. */
extern CHI_DECLSPEC CHI_Texture SDLCALL CHI_FromGPU(SDL_GPUTexture *texture, SDL_GPUTextureFormat format, Uint32 width,
                                                    Uint32 height);
/** A swapchain texture from SDL_AcquireGPUSwapchainTexture(); the format is the window's swapchain format. A NULL
 * swapchain (minimized window) gives a zeroed CHI_Texture. */
extern CHI_DECLSPEC CHI_Texture SDLCALL CHI_FromSwapchain(SDL_GPUDevice *device, SDL_Window *window,
                                                          SDL_GPUTexture *swapchain, Uint32 width, Uint32 height);

/**
 * Maps world coordinates to scene pixels:
 * scene = origin + x * x_axis + y * y_axis + z * z_axis.
 *
 * Lighting works in world space; the projection only decides where the world
 * lands in the scene texture. CHI_Frame::projection NULL is the identity:
 * one world unit per scene pixel, height without effect, i.e.
 * { {0, 0}, {1, 0}, {0, 1}, {0, 0} }.
 */
typedef struct CHI_Projection
{
    float origin[2];  /**< Scene pixel of the world origin. */
    float x_axis[2];  /**< Scene pixels per world unit along x. */
    float y_axis[2];  /**< Scene pixels per world unit along y; must not be collinear with x_axis. */
    float z_axis[2];  /**< Scene pixels per world unit of height; (0, 0) for top-down views. */
} CHI_Projection;

/**
 * The optional per-pixel buffers of a frame. A texture == NULL means none; a zeroed struct has none.
 */
typedef struct CHI_SceneBuffers
{
    CHI_Texture overlay;   /**< Optional (texture == NULL for none). Drawn unlit on top of the whole
                              target, e.g. a HUD. Premultiplied alpha: what SDL_Renderer produces
                              when it draws with SDL_BLENDMODE_BLEND into a target cleared to
                              transparent black. 8-bit UNORM overlays are blended in sRGB-encoded
                              space, *_SRGB and float overlays in linear space.
                              Needs SDL_GPU_TEXTUREUSAGE_SAMPLER. */
    CHI_Texture occlusion; /**< Optional (texture == NULL for none). Sprite-based shadow casters in
                              scene space: the texture is stretched over the whole scene and texels
                              with alpha >= 0.5 block light. Needs SDL_GPU_TEXTUREUSAGE_SAMPLER and a
                              sampleable color format. Every frame that passes it with a visible
                              shadow-casting light rebuilds the occlusion mask and the shadow distance
                              field. */
    CHI_Texture surface;   /**< Optional (texture == NULL for none). Height and surface normal of every
                              scene pixel, same size as the scene, 8-bit RGBA UNORM (not sRGB), needs
                              SDL_GPU_TEXTUREUSAGE_SAMPLER. Encoding per pixel: R height in steps of
                              CHI_SurfaceSettings::height_step; G, B world-space normal in the
                              shared normal codec (CHI_EncodeNormal(); (128, 128) is exactly up); a whole
                              pixel: CHI_SurfacePixel(). A >= 128 marks a pixel with an entry, any
                              other pixel is ground (height 0, normal up). Read unfiltered: draw it with
                              nearest sampling, filtered values break the packed bytes. */
    CHI_Texture material;  /**< Optional (texture == NULL for none). How a scene pixel reacts to light: detail
                              normal, specular highlight and metal. Same size as the scene, 8-bit RGBA UNORM
                              (R8G8B8A8 or B8G8R8A8, not sRGB), needs SDL_GPU_TEXTUREUSAGE_SAMPLER.
                              Encoding per pixel: R, G detail normal in the shared normal codec
                              (CHI_EncodeNormal(); (128, 128) is flat), in the tangent space of the
                              pixel's base surface (the surface buffer's normal, else the ground): x points
                              right on the screen, y up, z out of the surface, so an ordinary sprite normal
                              map works as is (CHI_ConvertNormalMap()). B = the quantized CHI_Material (Chiaro_bytes.h: CHI_MATERIAL_B(specular, metal,
                              gloss): bits 7..5 specular step (0..7, 0 = matte), bit 4 metal (the
                              highlight takes the scene colour instead of the light colour), bits 3..0
                              gloss step (0..15, Blinn-Phong exponent 2^(1 + gloss * 7/15), 2 ... 256));
                              a whole pixel: CHI_MaterialPixel(). A >= 128 marks a pixel with an entry;
                              any other pixel keeps its base normal and has no highlight. Read unfiltered:
                              draw it with nearest sampling, at any sprite scale. With it every pixel gets a
                              Lambert term, so lights need a height above the ground
                              (CHI_LightDesc::height, CHI_FrameStats::flat_lights). At light_resolution 1
                              detail normals and highlights are computed per light; below 1 they come from
                              the mean light direction per light texel (an approximation, see
                              CHI_FrameStats::material_mode and docs/INTEGRATION.md). */
    CHI_Texture glow;      /**< Optional (texture == NULL for none). Glow of every scene pixel, added unlit
                              as HDR light: colour * (A / 255) * CHI_GlowSettings::scale. Same size as the
                              scene, 8-bit RGBA (R8G8B8A8 or B8G8R8A8, UNORM or *_SRGB), needs
                              SDL_GPU_TEXTUREUSAGE_SAMPLER. RGB is the glow colour, encoded like the scene
                              (8-bit UNORM is decoded as sRGB under CHI_COLORSPACE_SRGB, *_SRGB formats are
                              decoded by the hardware); A is the strength. Read unfiltered (nearest). Lights,
                              shadows and the ambient light do not change it. */
    CHI_Texture medium;    /**< Optional (texture == NULL for none). The medium of every scene pixel: smoke, steam,
                              fog, dust. Same size as the scene, 8-bit RGBA UNORM (R8G8B8A8 or B8G8R8A8, not sRGB),
                              needs SDL_GPU_TEXTUREUSAGE_SAMPLER. Encoding per pixel: R top edge and G 255 - bottom
                              edge, both in steps of CHI_Settings::medium_height_step, B kind of medium * 16 (the
                              entry of the media table, CHI_SetMedium(); upper 4 bits), A density (0 = no medium,
                              255 = 1 = the medium's full extinction); a whole pixel: CHI_EncodeMediumPixel(). Drawn
                              with CHI_MediumBlendMode(): MAX for the colour, ADD for alpha, so overlapping clouds
                              keep the wider height span and the higher kind and add their densities (optical
                              depths add), saturating at 1. A particle typically adds 0.05 ... 0.3. Read
                              unfiltered. */
} CHI_SceneBuffers;

/** Chiaro-owned scene layers (CHI_Frame::layers, CHI_CreateRendererLayers()). */
typedef struct CHI_Layers CHI_Layers;

/**
 * Inputs and output of one CHI_Render() call (was CHI_RenderInfo in 0.3).
 *
 * Everything that changes per frame is here; a zeroed struct plus scene and target is a valid frame.
 */
typedef struct CHI_Frame
{
    CHI_Texture scene;                /**< Required. The rendered scene; needs SDL_GPU_TEXTUREUSAGE_SAMPLER. */
    CHI_Texture target;               /**< Required. Where the result goes; needs SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.
                                           Supported formats: R8G8B8A8_UNORM(_SRGB), B8G8R8A8_UNORM(_SRGB),
                                           R10G10B10A2_UNORM, R16G16B16A16_FLOAT. All targets are treated as
                                           SDR; HDR10 (ST 2084) swapchains are not supported yet. */
    CHI_Layers *layers;               /**< Optional chiaro-owned layers (CHI_CreateRendererLayers()) that fill
                                           scene and buffers in one field; NULL (default) for none. A non-empty
                                           `scene` or `buffers` entry overrides the layer of the same kind;
                                           `skip_layers` leaves kinds out for one frame. */
    CHI_SceneBuffers buffers;         /**< Optional buffers; zeroed for none. */
    const CHI_Projection *projection; /**< How world coordinates map onto the scene; NULL is the identity. Must
                                           have finite values and non-collinear x/y axes. Only read during the
                                           call. Camera pans keep the shadow cache, zoom rebuilds it. */
    double time;                      /**< Seconds, drives animated effects such as light flicker; must be
                                           finite. The library never reads a clock, so equal times give equal
                                           frames. */
    Uint32 skip_layers;               /**< CHI_LayerKind bits of `layers` to leave out of this frame (not
                                           CHI_LAYER_SCENE), e.g. CHI_LAYER_OCCLUSION while no sprite casts a
                                           shadow; 0 (default) uses every layer. Needs `layers`. An occlusion
                                           layer nothing drew into since CHI_BeginLayers() (CHI_SetLayerTarget(),
                                           a shadow-casting sprite, CHI_GetLayerRendererTexture()) or
                                           CHI_GetLayerColorTargets() is left out by itself. */
} CHI_Frame;

/**
 * Handle of a light owned by a context. id 0 is never a valid light; a zeroed
 * CHI_LightID is "no light". A struct, so a light and an obstacle cannot be mixed up.
 *
 * Handles stay valid until the light or its context is destroyed. A handle
 * of a destroyed light is rejected, even after its slot has been reused.
 */
typedef struct CHI_LightID
{
    Uint32 id; /**< Slot and generation; 0 is invalid. */
} CHI_LightID;

/**
 * Kinds of light.
 */
typedef enum CHI_LightType
{
    CHI_LIGHT_POINT = 0,      /**< Radiates in all directions up to `radius`. */
    CHI_LIGHT_SPOT = 1,       /**< Point light limited to a cone around `direction`. */
    CHI_LIGHT_DIRECTIONAL = 2, /**< Parallel light (sun, moon); lights the whole scene from one direction, shadowed by finite-height obstacles; with a surface or material buffer the normals shade it. */
    CHI_LIGHT_LINE = 3,       /**< Line light (neon tube, laser): the segment `position` +- `axis`. Reach is measured from
                                   the segment's nearest point; `source_radius` is the tube radius for soft shadows. */
    CHI_LIGHT_RECT = 4        /**< Area light (window, billboard): the rectangle `position` +- `axis` +- `half_width` across,
                                   emitting towards `direction` (or both ways with `two_sided`) as a Lambertian surface. */
} CHI_LightType;

/**
 * Handle of a light profile owned by a context (CHI_CreateProfile()). id 0 is "no profile": the light radiates
 * evenly (a spot still has its cone).
 *
 * A light profile is the relative luminous intensity of a luminaire over the polar angle from the light's
 * `direction` (0 = along it, 180 = against it) and the azimuth around it (C-planes, see
 * CHI_LightDesc::profile_rotation), normalized so that its brightest direction is 1. Several lights can share one.
 */
typedef struct CHI_ProfileID
{
    Uint32 id; /**< Slot and generation; 0 is no profile. */
} CHI_ProfileID;

/**
 * Ready-made parametric profiles for CHI_InitProfileShape(). Polar angles are measured from the light's direction;
 * point it down (0, 0, -1) for luminaires.
 *
 * HAT_LAMP (nadir 0.55) and LED_STREET (nadir 0.3) are deliberately darker straight below than towards their peak, as
 * the real luminaires are: their wide lobe makes up for the longer, flatter path to distant ground. Chiaro's falloff is
 * a smooth window, not 1/d^2, so in a game such a lamp leaves a dimmer spot right under itself and a brighter ring
 * around it. For an evenly lit pool under the lamp, take the preset and raise `nadir` to 0.85 ... 1 before
 * CHI_CreateProfile(); DOWNLIGHT has nadir 1.
 */
typedef enum CHI_ProfilePreset
{
    CHI_PROFILE_DOWNLIGHT = 0,  /**< Downlight or spot: brightest along the axis, soft edge, no light beyond 60 degrees. */
    CHI_PROFILE_HAT_LAMP = 1,   /**< Hat lamp with an opal cone under a reflector hat: rotationally symmetric, wide and
                                     strong to the side (peak at 72 degrees), cut off just above the horizontal (97);
                                     straight below 0.55 of the peak (nadir). */
    CHI_PROFILE_LED_STREET = 2  /**< LED street lamp with a flat disc: full cutoff (nothing above 84 degrees), batwing
                                     along the street (C0/C180, peak at 68), forward to the street (C90), little to
                                     the house side (C270); straight below 0.3 of the peak (nadir). */
} CHI_ProfilePreset;

/**
 * A parametric light profile. Initialize with CHI_InitProfileShape(). All angles in degrees.
 *
 * Intensity at polar angle g and azimuth c: a lobe exp(-((g - p) / spread_angle)^2 / 2) around the peak angle
 * p = lerp(peak_angle, peak_angle_c90, sin^2 c), lifted to at least `nadir` between the axis and the peak, faded out
 * towards `cutoff_angle`, times the azimuth gain (cosine-interpolated between the four values), then normalized so
 * the brightest direction is 1.
 */
typedef struct CHI_ProfileShape
{
    float peak_angle;      /**< Polar angle of the brightest direction in the C0-C180 plane, [0, 180]. */
    float peak_angle_c90;  /**< Polar angle of the brightest direction in the C90-C270 plane, [0, 180]. */
    float spread_angle;    /**< Width of the lobe around the peak, (0, 180]. */
    float nadir;           /**< Relative intensity between the axis and the peak, [0, 1]. */
    float cutoff_angle;    /**< No light at larger polar angles, (0, 180]. */
    float cutoff_fade_angle; /**< Width of the fade below cutoff_angle, [0, cutoff_angle]; 0 is a hard edge. */
    float gain[4];         /**< Relative intensity towards C0, C90, C180 and C270, each >= 0, at least one > 0. */
} CHI_ProfileShape;

/**
 * Handle of a light mask owned by a context (CHI_CreateMask(), CHI_CreateMaskFromPixels()). id 0 is "no mask".
 *
 * A light mask is a slide in front of a point or spot light: a square of colours the light passes through, like a
 * window cross, a grille or a gobo pattern. Each colour channel multiplies the light's colour; black blocks it,
 * white lets it through, a tint colours it (stained glass). Outside the square the light is blocked. Mask
 * coordinates are (u, v) in [-1, 1], u to the right, v up; the first row of a pixel mask is the top (v = +1).
 * Several lights can share one; see CHI_LightDesc::mask for how a light places it.
 */
typedef struct CHI_MaskID
{
    Uint32 id; /**< Slot and generation; 0 is no mask. */
} CHI_MaskID;

/** Ready-made window masks for CHI_InitMaskShape(). */
typedef enum CHI_MaskPreset
{
    CHI_MASK_WINDOW_CROSS = 0, /**< Window cross: 2 x 2 panes, an upright window (aspect 0.75). */
    CHI_MASK_WINDOW_HALL = 1,  /**< Industrial hall window: 4 x 3 panes with slim bars, wide (aspect 1.6). */
    CHI_MASK_BLINDS = 2        /**< Venetian blinds: ten horizontal slats. */
} CHI_MaskPreset;

/**
 * A parametric window mask: panes of glass between bars and an outer frame. Initialize with CHI_InitMaskShape().
 *
 * Widths are shares of the mask's width. `aspect` is the width / height of the opening the mask is made for, so the
 * horizontal bars and the frame's top and bottom are as wide in the world as the vertical ones: their share of the
 * height is the width share times `aspect`. Each pane is (1 - 2 frame_width - (columns - 1) bar_width) / columns of
 * the width, which must stay > 0 (likewise for the rows). Bindings: 36 bytes, 4-byte fields, no padding.
 */
typedef struct CHI_MaskShape
{
    Uint32 columns;    /**< Panes across (u), [1, 64]. */
    Uint32 rows;       /**< Panes up (v), [1, 64]. */
    float bar_width;   /**< Width of each bar between two panes, share of the mask width, [0, 1). */
    float frame_width; /**< Width of the outer frame, share of the mask width, [0, 0.5). */
    float aspect;      /**< Width / height of the opening, > 0 (0.75 for an upright window). */
    float softness;    /**< Blur of every edge, share of the mask width, [0, 0.5]; 0 is as sharp as the mask's 256
                            texels allow. */
    CHI_Color glass;   /**< Colour of the panes, linear RGB, each in [0, 1]; (1, 1, 1) is clear glass. */
} CHI_MaskShape;

/** How a light places its mask (CHI_LightDesc::mask_mode). */
typedef enum CHI_MaskMode
{
    CHI_MASK_PROJECTOR = 0, /**< The mask is a slide in front of the light: centred on `direction`, square in the
                                 light's view, its side edges `mask_angle` off the axis, turned by `mask_rotation`.
                                 It moves and turns with the light, also with a beacon animation. Nothing behind
                                 the light is lit. */
    CHI_MASK_WINDOW = 1     /**< The mask fills the world rectangle mask_center +- mask_u +- mask_v, a window
                                 opening. Only the side of its plane away from the light is lit, and only where the
                                 ray from the light passes through the rectangle; the window stays where it is
                                 when the light moves or turns. Shadow rays end at the window, so the light may sit
                                 inside an obstacle (a lamp in a hall) and shine out through the window. */
} CHI_MaskMode;

/** CHI_LightDesc::mask_angle: the spot's outer_angle, so the mask fills the cone; 45 degrees for a point light. */
#define CHI_MASK_ANGLE_AUTO 0.0f

/**
 * Handle of a light animation owned by a context (CHI_CreateAnimation()). id 0 is "no animation". Several lights
 * can share one; CHI_LightDesc::animation_offset shifts it per light.
 */
typedef struct CHI_AnimationID
{
    Uint32 id; /**< Slot and generation; 0 is no animation. */
} CHI_AnimationID;

/**
 * Kinds of light animation. Each gives a curve value w in [0, 1] over the light's local time
 * u = CHI_Frame::time + CHI_LightDesc::animation_offset - CHI_AnimationDesc::start, with the phase
 * p = frac(u / period).
 */
typedef enum CHI_AnimationType
{
    CHI_ANIMATION_PULSE = 0,   /**< Smooth pulse, w = (1 - cos(2 pi p)) / 2: warning lights, breathing glow. */
    CHI_ANIMATION_FLASH = 1,   /**< w = 1 during `count` flashes of duty * period each, starting every
                                    2 * duty * period from p = 0, else 0: blinkers, strobes, double flashes. */
    CHI_ANIMATION_BEACON = 2,  /**< Rotating beacon: w = 1; direction and profile turn by 360 * p degrees
                                    counter-clockwise about world z (seen from above). */
    CHI_ANIMATION_FIRE = 3,    /**< Fire: deterministic value noise with cells of `period` seconds, different
                                    for every light; dimmer moments take on `low_color`. */
    CHI_ANIMATION_ENVELOPE = 4 /**< Envelope: w rises linearly over `attack`, stays 1 for `hold`, falls as
                                    (1 - x)^2 over `decay`, then 0. period 0: once from `start` (0 before);
                                    period > 0: repeated. Explosions, muzzle flashes, lightning. */
} CHI_AnimationType;

/**
 * A light animation. Initialize with CHI_InitAnimationDesc(), which fills every field so each type is valid.
 *
 * The light is scaled by minimum + (1 - minimum) * w in intensity and by low_color + (1 - low_color) * w per
 * colour channel. Bindings: 56 bytes, a double at offset 0, then 4-byte fields, 4 bytes of tail padding.
 */
typedef struct CHI_AnimationDesc
{
    double start;           /**< Seconds of phase 0; for a one-shot envelope the trigger time. Finite. Default 0. */
    CHI_AnimationType type; /**< Kind of curve. */
    float period;           /**< Seconds of one cycle (beacon: one turn; fire: one noise cell), > 0. Envelope: 0
                                 plays once, otherwise >= attack + hold + decay. */
    float minimum;          /**< Intensity factor at w = 0, [0, 1]. */
    float low_color[3];     /**< Colour factor at w = 0, each >= 0; (1, 1, 1) keeps the colour. */
    float duty;             /**< Flash: share of the period one flash lasts, (0, 1]. */
    Uint32 count;           /**< Flash: flashes per period, >= 1 with (2 * count - 1) * duty <= 1. */
    float attack;           /**< Envelope: seconds to rise, >= 0. */
    float hold;             /**< Envelope: seconds at full, >= 0. */
    float decay;            /**< Envelope: seconds to fade, >= 0; attack + hold + decay > 0. */
} CHI_AnimationDesc;

/** What an animation does to one light at one time (CHI_SampleLightAnimation()). */
typedef struct CHI_AnimationSample
{
    float intensity; /**< Factor on the intensity. */
    float color[3];  /**< Factor on each colour channel. */
    float rotation;  /**< Degrees the direction and profile are turned about world z. */
} CHI_AnimationSample;

/** Bits of CHI_LightDesc::flags. Zero is the recommended behaviour; every bit opts out of or into something. */
#define CHI_LIGHT_NO_SHADOWS      (1u << 0) /**< Not occluded by obstacles (fill lights). Without the bit a light casts
                                                 shadows; directional lights only from obstacles with a finite height. */
#define CHI_LIGHT_DISABLED        (1u << 1) /**< Kept but not drawn. */
#define CHI_LIGHT_TWO_SIDED       (1u << 2) /**< Rect lights: emit from both sides instead of only towards `direction`.
                                                 Other types: an error (E52). */
#define CHI_LIGHT_SOFT_NEAR_FIELD (1u << 3) /**< Point and spot lights with source_size > 0: the receiver's Lambert term
                                                 treats the light as a sphere of source_size, n.v / sqrt(|v|^2 +
                                                 source_size^2) for the vector v to the light, instead of the cosine
                                                 toward its centre. A light hugging a wall then lights it with a soft
                                                 glow instead of a hard bright disc. Only surfaces with normals
                                                 (surface or material buffer) have a Lambert term; shadows are
                                                 unchanged. */
#define CHI_LIGHT_SHADOWS_DYNAMIC_ONLY (1u << 4) /**< Shadows only from obstacles with CHI_OBSTACLE_DYNAMIC
                                                      (characters, cars), not from static shapes, tile grids or the
                                                      occlusion layer: pool and fill lights (E53). */
#define CHI_LIGHT_SHADOWS_STATIC_ONLY  (1u << 5) /**< Shadows only from static shapes, tile grids and the occlusion
                                                      layer. Neither flag: every caster (default). Both, or either
                                                      with CHI_LIGHT_NO_SHADOWS: an error. A frame with a visible
                                                      filtered light builds one more mask and distance field per
                                                      filter in use (CHI_FrameStats::shadow_fields). */
#define CHI_LIGHT_INSIDE_OBSTACLE      (1u << 6) /**< Lamps in a wall, a lamp tile or on a mast: the light may stand
                                                      inside an obstacle. Each of its shadow rays ignores the piece
                                                      from the light to where the ray leaves that obstacle (measured
                                                      per pixel, at most 64 mask texels, with heights at the ray's
                                                      height); what lies beyond (the next wall, a house opposite)
                                                      still casts shadows. Without the bit the receiver rule makes a
                                                      light inside an obstacle light only that obstacle. The own
                                                      obstacle casts no shadow of this light, also not through the
                                                      back of a thin wall (a spot or a mask keeps the back dark); an
                                                      obstacle thicker than 64 mask texels lets no light out in that
                                                      direction. A light that stands free costs one field sample per
                                                      pixel more. Point, spot, line and rect lights with shadows; with
                                                      CHI_LIGHT_NO_SHADOWS or on a directional light: an error. */

/**
 * Description of a light. Fill it with CHI_InitLightDesc() or a constructor (CHI_PointLight() ...); a zeroed struct
 * is not valid.
 *
 * Lengths are world units (see CHI_Projection), angles degrees, colours linear RGB that may exceed 1 together with
 * `intensity` (HDR). Line and rect lights (area lights) use (x, y, height) as their centre and `radius`/`falloff`
 * as a point light does, measured from the emitter's nearest point; spot angles, profiles and masks do not apply to them.
 *
 * Bindings: 168 bytes, 42 four-byte fields (Uint32, float, enum or a handle), no padding, no bools; offsets in
 * docs/INTEGRATION.md "Other languages".
 */
typedef struct CHI_LightDesc
{
    CHI_LightType type;   /**< Kind of light. */
    Uint32 flags;         /**< CHI_LIGHT_* bits; other bits are rejected. */
    /* where */
    float x, y;           /**< World position on the ground plane. */
    float height;         /**< World units above the ground, >= 0, or CHI_HEIGHT_AUTO (default): 0 without a
                               surface or material buffer, 0.4 x radius with one, resolved every frame. With normals
                               the height decides how a light reaches a surface. */
    /* how much */
    CHI_Color color;      /**< Linear RGB, each >= 0. Default white. */
    float intensity;      /**< Multiplier, >= 0: 1 with ambient 0 lights the ground under the light to the scene
                               colour. Default 1. */
    float specular;       /**< Factor on this light's highlights in [0, 4]; 0 = diffuse light only (fill strips
                               along a wall foot on wet ground). The diffuse light does not change. Default 1. */
    float haze;           /**< Factor on how strongly this light appears in haze and media (CHI_HazeSettings,
                               CHI_LAYER_MEDIUM), in [0, 16]; 0 = the light does not appear in them and costs
                               nothing there. The ground lighting does not change. Default 1. */
    float radius;         /**< Reach in world units, > 0; not read by directional lights. Default 100. */
    float falloff;        /**< Exponent of the smooth falloff window, > 0. Default 2. */
    float source_size;    /**< Size of the light source, >= 0; 0 (default) gives hard shadows, larger values soft
                               penumbrae. Point, spot, line and rect lights: radius in world units (lines: the tube
                               radius). Directional lights: angular radius in degrees, at most 10 (the moon is
                               about 0.25). */
    float flicker;        /**< Amount of intensity flicker in [0, 1]. Default 0. */
    float flicker_speed;  /**< Flicker noise cycles per second, >= 0. Default 8. */
    /* which way: spot, directional, rect, profile axis */
    CHI_Vec3 direction;   /**< Spot and directional lights, lights with a `profile` (its axis) and rect lights (the
                               emitting side): any non-zero vector. A directional light shines along it; pointing
                               upwards (z > 0) it still adds its full colour to every pixel without a surface or
                               material buffer, and reaches only surfaces facing down with one. */
    float inner_angle;    /**< Spot: half angle of full intensity in degrees. Default 20. */
    float outer_angle;    /**< Spot: half angle of the cutoff in degrees, >= inner_angle and < 90. Default 30. */
    /* area: line and rect */
    CHI_Vec3 axis;        /**< Line and rect lights: half the emitter along its length, a non-zero world vector; the
                               emitter runs from centre - axis to centre + axis. A rect light's axis is made
                               perpendicular to `direction` when stored and must not be parallel to it.
                               Default (1, 0, 0). */
    float half_width;     /**< Rect lights: half the emitter across, along direction x axis; > 0. Default 0.5. */
    /* shaping */
    CHI_ProfileID profile;  /**< Light profile (CHI_CreateProfile()) of a point or spot light (not line or rect),
                                 aligned with `direction` (point it down for luminaires); scales the light by the
                                 profile value towards each pixel, a spot additionally by its cone. 0 (default):
                                 radiates evenly. Must be a live profile of the same context. */
    float profile_rotation; /**< Degrees the profile is turned about `direction`, from C0 towards C90; finite.
                                 Unturned, C0 is world +x made perpendicular to `direction` (+y if `direction`
                                 is almost along x) and C90 = C0 x direction; for a light pointing down, C0 is +x
                                 and C90 is +y. Default 0. */
    CHI_AnimationID animation; /**< Light animation (CHI_CreateAnimation()) evaluated every frame from the frame
                                    time; 0 (default): none. Must be a live animation of the same context. Applied
                                    before `flicker`. A beacon turns `direction` and `axis`. */
    float animation_offset; /**< Seconds added to the frame time for this light's animation, finite; lets lights
                                 that share an animation run out of step. Default 0. */
    /* mask: point and spot lights */
    CHI_MaskID mask;        /**< Light mask (CHI_CreateMask()) of a point or spot light (not line, rect or
                                 directional): the light only passes through it, times the mask colour. 0
                                 (default): none. Must be a live mask of the same context. */
    CHI_MaskMode mask_mode; /**< How the mask is placed: CHI_MASK_PROJECTOR (default) or CHI_MASK_WINDOW. */
    float mask_angle;       /**< Projector: degrees from `direction` to the mask's side edges, (0, 90), or
                                 CHI_MASK_ANGLE_AUTO (default: outer_angle of a spot, 45 for a point light). */
    float mask_rotation;    /**< Projector: degrees the mask is turned about `direction`, from C0 towards C90 (as
                                 profile_rotation); finite. Unturned, the mask's u runs along C0 and v along C90:
                                 for a light pointing down u is +x and v is +y. Default 0. */
    CHI_Vec3 mask_center;   /**< Window: world centre of the opening; finite. Default (0, 0, 1). */
    CHI_Vec3 mask_u;        /**< Window: world vector from the centre to the middle of the right edge (u = +1);
                                 non-zero. Default (0.5, 0, 0). */
    CHI_Vec3 mask_v;        /**< Window: world vector from the centre to the middle of the top edge (v = +1);
                                 non-zero and not parallel to mask_u. Default (0, 0, 0.5). */
} CHI_LightDesc;

/**
 * Handle of a shadow-casting obstacle owned by a context. 0 is never a valid
 * obstacle.
 *
 * Handles stay valid until the obstacle or its context is destroyed. A handle
 * of a destroyed obstacle is rejected, even after its slot has been reused.
 */
typedef struct CHI_ObstacleID
{
    Uint32 id; /**< Slot and generation; 0 is invalid. */
} CHI_ObstacleID;

/** Bits of CHI_ShapeDesc::flags and CHI_TileGridDesc::flags. Zero is the recommended behaviour. */
#define CHI_OBSTACLE_DYNAMIC          (1u << 0) /**< Moves every frame: not cached with the static geometry, so moving
                                                     it is cheap. Without the bit a change re-uploads all static
                                                     geometry. */
#define CHI_OBSTACLE_DISABLED         (1u << 1) /**< Kept but casts no shadows. */
#define CHI_OBSTACLE_FOOTPRINT_SHADOW (1u << 2) /**< Shapes only (tile grids reject it). Without the bit the receiver
                                                     rule keeps the ground inside the footprint lit, so the shadow
                                                     begins at the footprint's edge. With it the ground inside
                                                     receives the shape's own shadow: the part of the footprint whose
                                                     ray toward a light runs longer through the obstacle than the ray
                                                     away from it is shadowed, so the shadow starts at the middle of
                                                     the footprint, under the feet of a character. Use it for
                                                     characters, props and posts whose footprint is wider than the
                                                     sprite. Surface pixels with an entry (walls, roofs) are traced as
                                                     before. Overlapping obstacles: a texel of any footprint obstacle
                                                     follows this rule. */
#define CHI_OBSTACLE_COMPARE_CELLS    (1u << 3) /**< Tile grids only (shapes reject it). CHI_SetTileGrid() and
                                                     CHI_SetTileGrids() compare the new cells with the stored ones: if
                                                     everything but the cell bytes is equal (size, cell size, levels,
                                                     edge width, position, heights, opacity, flags and which channels
                                                     are given), only the changed cells are uploaded and the shadow
                                                     mask is redrawn around them, as after CHI_SetTileCells(); equal
                                                     cells change nothing. Otherwise the grid is replaced as without
                                                     the bit. For games that rebuild their cell channels from the map
                                                     every time something changes: one bit instead of finding the
                                                     changes. The local redraw may differ from a full rebuild by up to
                                                     2 of 255 in the image (distance field), so the bit is opt-in. */

/**
 * Kinds of shape.
 */
typedef enum CHI_ShapeType
{
    CHI_SHAPE_POLYGON = 0, /**< Simple polygon given by `vertices`; convex or concave, any winding. */
    CHI_SHAPE_CIRCLE = 1,  /**< Disc of `radius` around (x, y). */
    CHI_SHAPE_BOX = 2      /**< Rectangle `width` x `depth` centred on (x, y), turned by `rotation`. */
} CHI_ShapeType;

/**
 * A polygon, circle or box obstacle. Fill it with CHI_InitShapeDesc() or a constructor (CHI_BoxShape() ...). The
 * vertices are copied by the call.
 *
 * Obstacles live in world coordinates: the local shape (vertices, the disc, the box around its centre) is rotated by
 * `rotation` about the local origin and then moved to (x, y). Lengths in world units.
 *
 * Bindings: x64 56 bytes (`vertices` at 32), x86 52 (`vertices` at 32); no bools.
 */
typedef struct CHI_ShapeDesc
{
    CHI_ShapeType type;    /**< Kind of shape. */
    Uint32 flags;          /**< CHI_OBSTACLE_* bits; other bits are rejected. */
    float x, y;            /**< World position of the local origin. */
    float rotation;        /**< Degrees, counter-clockwise about (x, y). */
    float height;          /**< Top in world units above the ground; CHI_HEIGHT_INFINITE (0, default) means
                                infinitely tall. */
    float base_height;     /**< Bottom in world units, >= 0 and below a finite `height`. Default 0. */
    float opacity;         /**< Share of the light the obstacle stops each time a ray crosses it, [0, 1]: 1 (default)
                                casts a full shadow, 0.3 a light one, 0 none at all (then it is not an obstacle for
                                the receiver rule either). */
    const float *vertices; /**< Polygon: x,y pairs in local units; a simple polygon. */
    Uint32 vertex_count;   /**< Polygon: 3..4096. */
    float radius;          /**< Circle: > 0 (tessellated into 48 segments). Default 1. */
    float width, depth;    /**< Box: extent along local x and y, > 0. Default 1 x 1. */
} CHI_ShapeDesc;

/** Where and how an obstacle stands (CHI_MoveObstacles()): world position and degrees counter-clockwise. */
typedef struct CHI_Pose
{
    float x, y, rotation;
} CHI_Pose;

/**
 * Handle of an ambient zone owned by a context (CHI_CreateAmbientZone()). id 0 is "no zone".
 *
 * An ambient zone is an outline in world coordinates (box, circle or polygon, as obstacles) with its own ambient
 * light: inside it replaces CHI_Settings::ambient (a cellar darker than the street, a lit hall warmer than the night
 * outside). Point, spot, line, rect and directional lights add on top as everywhere.
 */
typedef struct CHI_AmbientZoneID
{
    Uint32 id; /**< Slot and generation; 0 is no zone. */
} CHI_AmbientZoneID;

/** Bits of CHI_AmbientZoneDesc::flags. Zero is the recommended behaviour. */
#define CHI_AMBIENT_ZONE_DISABLED (1u << 0) /**< Kept, but has no effect. */
#define CHI_AMBIENT_ZONE_RELATIVE (1u << 1) /**< `ambient` is a factor on CHI_Settings::ambient, per channel, so the
                                                 zone follows the time of day (0.25 = a quarter of the light
                                                 outside); without the bit it replaces the ambient with `ambient`. */

/**
 * An ambient zone. Fill it with CHI_InitAmbientZoneDesc() or a constructor (CHI_AmbientBox() ...); the vertices are
 * copied by the call. Geometry as CHI_ShapeDesc (same type, same field names), so the outline of a building
 * obstacle serves as a zone unchanged: the local shape is rotated by `rotation` about the local origin and moved to
 * (x, y).
 *
 * Per pixel the zone is evaluated at the world point the pixel shows (with a surface buffer at its height):
 * inside the outline its colour replaces the ambient; over `soft_edge` world units inside the outline it blends in,
 * from 0 at the outline to 1. Overlapping zones: the higher `priority` wins, at equal priority the later created
 * zone (CHI_SetAmbientZone() keeps a zone's place); in soft edges they blend in that order. With a surface buffer a
 * zone only reaches pixels whose height lies in [base_height, height); without one the span is ignored (debug
 * check CHI_WARN_AMBIENT_ZONE_HEIGHTS). Directional lights are lights, not ambient: a zone does not dim them.
 *
 * Bindings: x64 72 bytes (`vertices` at 48), x86 68 (`vertices` at 48); no bools.
 */
typedef struct CHI_AmbientZoneDesc
{
    CHI_ShapeType type;    /**< Kind of outline: CHI_SHAPE_POLYGON, CHI_SHAPE_CIRCLE or CHI_SHAPE_BOX. */
    Uint32 flags;          /**< CHI_AMBIENT_ZONE_* bits; other bits are rejected. */
    CHI_Color ambient;     /**< Replaces CHI_Settings::ambient inside, linear RGB, each >= 0 (HDR allowed); with
                                CHI_AMBIENT_ZONE_RELATIVE a factor on it. Default (1, 1, 1). */
    float soft_edge;       /**< Width of the soft edge inside the outline, world units >= 0: the zone fades in from
                                the outline over this distance. Default 0 (hard, for walls). */
    Sint32 priority;       /**< Higher wins where zones overlap; equal: the later created wins. Default 0. */
    float height;          /**< Top of the span, exclusive, world units; CHI_HEIGHT_INFINITE (0, default) is no top.
                                Use the ceiling height, so roof pixels stay outside. */
    float base_height;     /**< Bottom of the span, inclusive, >= 0 and below a finite `height`. Default 0. */
    float x, y;            /**< World position of the local origin. */
    float rotation;        /**< Degrees, counter-clockwise about (x, y). */
    const float *vertices; /**< Polygon: x,y pairs in local units, a simple polygon; copied by the call. */
    Uint32 vertex_count;   /**< Polygon: 3..64. */
    float radius;          /**< Circle: > 0 (exact, not tessellated). Default 1. */
    float width, depth;    /**< Box: extent along local x and y, > 0. Default 1 x 1. */
} CHI_AmbientZoneDesc;

/**
 * Handle of a pattern owned by a context (CHI_CreatePatterns()). id 0 is "no pattern".
 *
 * A pattern is a rectangle of a sheet (an image the game already has: a fence, a lattice, a window grille) whose
 * alpha says where light passes through an obstacle: alpha 0 passes, alpha 255 blocks, in between blocks that share.
 * Assign it to an obstacle with CHI_SetObstaclePattern() or to the cells of a tile grid with
 * CHI_SetTilePatternTable() and CHI_SetTilePatternCells().
 */
typedef struct CHI_PatternID
{
    Uint32 id; /**< Slot and generation; 0 is no pattern. */
} CHI_PatternID;

/**
 * One pattern of a CHI_CreatePatterns() batch: a rectangle of the sheet and how big one repeat is in the world.
 * Fill it with CHI_InitPatternDesc().
 *
 * The pattern is anchored in the world, not on the screen: along the outline of the obstacle (u) it repeats
 * seamlessly every `repeat_width` world units, over the height (v) every `repeat_height` units from the obstacle's
 * (or the cell's) bottom edge up; the top row of the rectangle is the top. Without a finite obstacle height there is
 * no ray height, and the column mean of the pattern at u applies. The opacity of a pattern pixel is
 * alpha / 255 x the obstacle's opacity (x the cell's cell_opacity).
 *
 * Bindings: x64 28 bytes (`rect` at 4, `repeat_width` at 20, `repeat_height` at 24), x86 28 (same offsets); no bools.
 */
typedef struct CHI_PatternDesc
{
    Uint32 flags;         /**< Reserved, must be 0 (other bits are rejected). */
    SDL_Rect rect;        /**< Pixels of the sheet, row 0 = top. Inside the sheet, 1..256 per side. Default (0, 0, 0, 0):
                               set it. */
    float repeat_width;   /**< World length of one repeat along the outline, > 0, finite. Default 1. */
    float repeat_height;  /**< World height of one repeat, > 0 and finite; 0 (default) stretches one repeat over the
                               obstacle's (or cell's) height span. */
} CHI_PatternDesc;

/** Bits of CHI_TileGridDesc::edges: the edges of a cell that carry its obstacle strip. */
#define CHI_EDGE_X_LOW  1u /**< local x low (column start) */
#define CHI_EDGE_X_HIGH 2u /**< local x high */
#define CHI_EDGE_Y_LOW  4u /**< local y low (row start) */
#define CHI_EDGE_Y_HIGH 8u /**< local y high */

/**
 * A grid of solid and empty cells, e.g. the walls of a tile map. Initialize with CHI_InitTileGridDesc().
 *
 * Cell (0, 0) has its corner at the local origin, which is rotated by `rotation` and moved to (x, y); cell (x, y)
 * spans [x, x + 1) * cell_size[0] by [y, y + 1) * cell_size[1] in local units. The per-cell channels hold
 * columns * rows bytes, row-major, and are copied by the call; NULL means the channel is not used.
 * CHI_SetTileCells() and CHI_SetTileCellLevels() change a rectangle of cells later; with CHI_OBSTACLE_COMPARE_CELLS
 * CHI_SetTileGrid() finds the changed cells itself.
 *
 * Bindings: x64 88 bytes (`solid` at 56), x86 68 (`solid` at 52); no bools.
 */
typedef struct CHI_TileGridDesc
{
    Uint32 flags;              /**< CHI_OBSTACLE_DYNAMIC, CHI_OBSTACLE_DISABLED, CHI_OBSTACLE_COMPARE_CELLS;
                                    CHI_OBSTACLE_FOOTPRINT_SHADOW and other bits are rejected. */
    float x, y;                /**< World position of cell (0, 0)'s corner. */
    float rotation;            /**< Degrees, counter-clockwise about (x, y). */
    float height;              /**< Top of every solid cell; CHI_HEIGHT_INFINITE (default) is infinitely tall. Not
                                    used with level_height > 0. */
    float base_height;         /**< Bottom of every solid cell, >= 0 and below a finite height. Not used with
                                    level_height > 0. Default 0. */
    float opacity;             /**< [0, 1], default 1; see CHI_ShapeDesc::opacity. */
    Uint32 columns;            /**< 1..4096. */
    Uint32 rows;               /**< 1..4096. */
    float cell_size[2];        /**< > 0, local units per cell. Default (1, 1). */
    float level_height;        /**< > 0: every solid cell has its own top, `solid value * level_height` (and bottom
                                    `base_levels value * level_height`); 0 (default): all cells use `height` and
                                    `base_height`. */
    float edge_width;          /**< With `edges`: width in local units of the strip that carries a cell's opacity,
                                    > 0 (wider than the cell covers all of it). Strips are at least one mask texel
                                    thick. Default 0. */
    const Uint8 *solid;        /**< Required. Non-zero = solid; with level_height > 0 also the top in levels. */
    const Uint8 *base_levels;  /**< Optional, needs level_height > 0: bottom of a solid cell in levels, below its top.
                                    Lets light pass under bridges and canopies. NULL: every cell starts at the
                                    ground. */
    const Uint8 *cell_opacity; /**< Optional: a cell's opacity is `value / 255 * opacity`. NULL: every cell has
                                    `opacity`. */
    const Uint8 *edges;        /**< Optional, needs edge_width > 0: CHI_EDGE_* bits of the edges that are obstacle;
                                    0 is the whole cell, values above 15 are rejected. A fence along a cell edge so
                                    stops light like a thin fence, and the cell's inside stays free. NULL: every cell
                                    is whole. */
} CHI_TileGridDesc;

/**
 * An effects context bound to one SDL_GPUDevice.
 *
 * Create with CHI_CreateContext(), destroy with CHI_DestroyContext(). A
 * context is not thread-safe; call all functions for one context from the
 * thread that uses its device.
 */
typedef struct CHI_Context CHI_Context;

/**
 * How the material buffer of a frame was applied (CHI_FrameStats::material_mode).
 */
typedef enum CHI_MaterialMode
{
    CHI_MATERIAL_MODE_NONE = 0,     /**< No material buffer. */
    CHI_MATERIAL_MODE_EXACT = 1,    /**< light_resolution 1: detail normals and highlights per light. */
    CHI_MATERIAL_MODE_DIRECTION = 2 /**< light_resolution < 1: from the mean light direction per light texel, an
                                         approximation with several lights (docs/INTEGRATION.md). */
} CHI_MaterialMode;

/**
 * Runtime statistics of a context.
 */
typedef struct CHI_FrameStats
{
    float cpu_record_ms;              /**< CPU time spent recording the last successful CHI_Render() call. */
    Uint32 passes;                    /**< Render passes recorded by the last successful CHI_Render() call. */
    Uint32 draw_calls;                /**< Draw calls recorded by the last successful CHI_Render() call. */
    Uint32 target_allocations;        /**< Intermediate targets (re)created since context creation. */
    Uint32 live_gpu_objects;          /**< GPU objects currently owned by the context. */
    Uint32 lights_drawn;              /**< Point, spot, line and rect lights drawn by the last successful CHI_Render() (after culling):
                                           persistent lights plus that render's frame lights, each light once; directional
                                           lights, lights outside the scene and unreachable or facing-away lights are not
                                           counted. Frame lights last one render, so a second CHI_Render() without a new
                                           CHI_SetFrameLights() counts only the persistent ones. */
    Uint32 shadow_lights;             /**< Visible point and spot lights with shadows in the last successful CHI_Render(). */
    Uint32 occluder_uploads;          /**< Uploads of static obstacle geometry and tile textures since context creation. */
    Uint32 shadow_field_texels;       /**< Shadow distance field texels recomputed by the last successful CHI_Render();
                                           0 if the field was reused or no shadow pass ran. */
    Uint32 bloom_levels;              /**< Bloom levels (half resolution and below) of the last successful CHI_Render();
                                           0 without bloom. */
    Uint32 flat_lights;               /**< Visible point and spot lights with height <= 0 in the last successful
                                           CHI_Render() with a surface or material buffer (0 without either): with
                                           per-pixel normals they only graze flat ground and leave it dark. Give them
                                           a height of about 0.3 to 0.5 x radius. The first such frame of a context
                                           also logs a warning (SDL_LOG_CATEGORY_APPLICATION). */
    CHI_MaterialMode material_mode;   /**< How the material buffer of the last successful CHI_Render() was applied;
                                           CHI_MATERIAL_MODE_NONE without one. */
    Uint32 auto_height_lights;        /**< Visible lights with height CHI_HEIGHT_AUTO in the last successful
                                           CHI_Render(). */
    float auto_height_scale;          /**< What CHI_HEIGHT_AUTO resolved to in the last successful CHI_Render(), as a
                                           factor on the radius: 0 without a surface or material buffer, 0.4 with one. */
    Uint32 warnings;                  /**< CHI_WARN_* bits the debug checks (CHI_SetDebugChecks()) found in the last
                                           successful CHI_Render(); 0 with the checks off. */
    Uint32 unreachable_lights;        /**< Enabled point/spot/line/rect lights in the last successful CHI_Render() that
                                           are too high to reach the ground (height >= radius without normals, or
                                           above every surface pixel with them) and so light nothing. */
    Uint32 thin_obstacles;            /**< Circle obstacles (CHI_PoleShape()) in the last successful CHI_Render()
                                           thinner than one occlusion mask texel (1 / shadow_resolution scene pixels
                                           across); they are widened to one texel so they still cast a shadow. */
    Uint32 facing_away_lights;        /**< One-sided rect lights in the last successful CHI_Render() whose emitting
                                           side faces away from everything within their reach (up to the highest
                                           surface), e.g. a panel facing the sky; they light nothing and are not
                                           drawn. */
    Uint32 shadow_fields;             /**< Shadow masks with distance fields the last successful CHI_Render() used:
                                           0 without a shadow pass, 1 for all casters, plus one for each shadow
                                           caster filter (CHI_LIGHT_SHADOWS_DYNAMIC_ONLY / _STATIC_ONLY) a visible
                                           light uses (E53). */
    Uint32 medium_lights;             /**< Lights the medium stage of the last successful CHI_Render() drew (haze > 0
                                           and haze or medium in reach); 0 without haze and medium. */
    Uint32 shaft_maps;                /**< Rows of the light shaft atlas the last successful CHI_Render() rendered. */
} CHI_FrameStats;

/** Bits of CHI_Settings::debug_checks (E69). Debug checks never change the image. */
#define CHI_DEBUG_LAYERS 0x1u        /**< layers and buffers: uncleared (stale) layers; on the GPU (one pass over the
                                          surface/material buffer, reported 3 frames late, E83/E89): half-alpha texels,
                                          blown-out highlights, medium pixels
                                          without a height span */
#define CHI_DEBUG_LIGHTS 0x2u        /**< lights: flat lights with normals, lights that cannot reach the ground, rect
                                          lights facing away */
#define CHI_DEBUG_OBSTACLES 0x4u     /**< obstacles: poles thinner than one mask texel (widened), patterns that were
                                          destroyed while assigned, sheets without alpha */
#define CHI_DEBUG_ALL    0xffffffffu /**< every check, also those added later */

/** Bits of CHI_FrameStats::warnings. Each kind is also logged once per context (SDL_LOG_CATEGORY_APPLICATION). */
#define CHI_WARN_STALE_LAYERS       0x1u /**< CHI_Frame::layers rendered again without CHI_BeginLayers() or
                                              CHI_GetLayerColorTargets() since the last render (or never cleared) */
#define CHI_WARN_HALF_ALPHA         0x2u /**< surface texels with alpha 1..254 or material texels with alpha 1..191
                                              (filtered or blended maps; 3 frames late) */
#define CHI_WARN_FLAT_LIGHTS        0x4u /**< CHI_FrameStats::flat_lights > 0 */
#define CHI_WARN_UNREACHABLE_LIGHTS 0x8u /**< CHI_FrameStats::unreachable_lights > 0 */
#define CHI_WARN_THIN_OBSTACLES     0x10u /**< CHI_FrameStats::thin_obstacles > 0 */
#define CHI_WARN_BLOWN_OUT_HIGHLIGHTS 0x40u /**< material texels whose highlight peak is more than 33 x the diffuse
                                                light (above any energy-conserving material: specular_scale or a
                                                specular above 1; CHI_DEBUG_LAYERS, 3 frames late) */
#define CHI_WARN_FACING_AWAY_LIGHTS 0x20u /**< CHI_FrameStats::facing_away_lights > 0 (CHI_DEBUG_LIGHTS) */
#define CHI_WARN_FLAT_MEDIUM        0x80u /**< medium layer pixels with density > 0 whose top edge is not above the
                                               bottom edge (a cloud without extent; CHI_DEBUG_LAYERS, 3 frames late) */
#define CHI_WARN_AMBIENT_ZONE_HEIGHTS 0x100u /**< a visible ambient zone has a height span (base_height > 0 or a
                                                 finite height) in a frame without surface buffer, so the span is
                                                 ignored (CHI_DEBUG_LIGHTS) */
#define CHI_WARN_PATTERN_DESTROYED  0x200u /**< an active obstacle is still assigned a pattern that was destroyed; it
                                                acts as if it had none (CHI_DEBUG_OBSTACLES) */
#define CHI_WARN_PATTERN_NO_ALPHA   0x400u /**< CHI_CreatePatterns() got a sheet without an alpha channel, so every
                                                pattern in it is fully opaque (CHI_DEBUG_OBSTACLES; reported in the
                                                next frame, also logged when the patterns are created) */

/**
 * Create an effects context for a GPU device.
 *
 * The device stays owned by the application and must outlive the context.
 * All shaders are created here, so a context that was created successfully
 * can render on this device.
 *
 * The header version is checked here: a library whose major or minor version differs from the header the
 * program was compiled with (while the major version is 0) refuses to create a context, because struct layouts
 * may differ between such versions. Within a minor version the micro version is the ABI revision: the library
 * also refuses a header older than its last layout change (every 0.5.0 header) and a header newer than itself.
 *
 * \param device the GPU device to render with.
 * \param header_version pass CHI_VERSION.
 * \returns a new context or NULL on failure; call SDL_GetError() for details.
 *
 * \threadsafety Call on the thread that uses `device`.
 *
 * \sa CHI_DestroyContext
 */
extern CHI_DECLSPEC CHI_Context *SDLCALL CHI_CreateContext(SDL_GPUDevice *device, int header_version);

/**
 * Destroy a context and release every GPU object it owns.
 *
 * Streaming textures created from this context stay valid as objects but lose
 * their GPU resources; destroy them with CHI_DestroyStreamingTexture().
 *
 * \param context the context to destroy; NULL is ignored.
 *
 * \threadsafety Call on the thread that uses the context's device.
 */
extern CHI_DECLSPEC void SDLCALL CHI_DestroyContext(CHI_Context *context);

/** CHI_OutputSettings::flags. */
typedef enum CHI_OutputFlags
{
    CHI_OUTPUT_DITHER = 1u << 0 /**< Ordered dither of +-0.5 LSB before the quantization of an 8-bit target (E114). */
} CHI_OutputFlags;

/**
 * How the scene is put into the target: scaling, colour encoding, exposure, tonemapping, colour grading, the
 * vignette and the dither.
 *
 * Order in the output stage (E110): exposure, bloom, tonemap, clamp to [0, 1], tint and saturation (linear), sRGB
 * encode, contrast and vignette (display values), overlay. The overlay and the letterbox are never graded or
 * vignetted. With the defaults (saturation 1, contrast 1, tint white, vignette 0, flags 0) the image is bit-identical
 * to an output stage without these fields.
 */
typedef struct CHI_OutputSettings
{
    CHI_ScaleMode scale_mode;         /**< Default CHI_SCALE_FIT. */
    CHI_Filter filter;                /**< Filter for scaling the scene into the target. Default CHI_FILTER_LINEAR. */
    CHI_ColorSpace scene_color_space; /**< Encoding of the scene texture. Default CHI_COLORSPACE_SRGB. */
    CHI_Color letterbox;              /**< Target area not covered by the scene, sRGB display values in [0, 1].
                                           Default black. */
    float exposure_ev;                /**< Exposure in stops, [-16, 16]; 0 (default) is neutral, +1 doubles. */
    CHI_Tonemap tonemap;              /**< Default CHI_TONEMAP_NONE. */
    float tonemap_knee;               /**< Knee of CHI_TONEMAP_SOFT, [0.5, 0.95]: values up to it pass unchanged.
                                           Default 0.8. */
    float saturation;                 /**< Colour saturation, [0, 4]: each pixel is mixed with its luminance
                                           (Rec. 709 weights, linear) by this factor. 1 (default) unchanged, 0 grey,
                                           above 1 more colourful (channels clamp to [0, 1]). */
    float contrast;                   /**< Contrast of the display values, [0, 4]: the sRGB-encoded value v becomes
                                           (v - 0.5) * contrast + 0.5, clamped to [0, 1]. 1 (default) unchanged,
                                           0 flat mid-grey, 1.2 punchier. Brightness is exposure_ev. */
    CHI_Color tint;                   /**< Colour multiplier after tonemapping (white balance, colour cast), linear,
                                           each channel in [0, 16]; the result is clamped to 1. Default (1, 1, 1).
                                           CHI_Kelvin(3500, 1) warms, CHI_Kelvin(9000, 1) cools. Kelvin tints have
                                           a brightest channel of 1, so they also darken (luminance 0.66 at 3500 K,
                                           0.77 at 9000 K); compensate with about +0.6 / +0.4 exposure_ev or a
                                           `scale` above 1 (CHI_Kelvin(3500, 1.5)). */
    float vignette;                   /**< Strength of the vignette, [0, 1]: at full falloff the picture is mixed
                                           with vignette_color by this share. 0 (default) off. */
    float vignette_radius;            /**< Where the vignette starts: distance from the scene centre in units of half
                                           the shorter scene side, [0, 4]. 1 is the middle of the nearest edges, the
                                           corners of a 16:9 scene are at 2.04. Default 0.5. */
    float vignette_softness;          /**< Width of the transition from no vignette to full strength, same units,
                                           [0, 4] (smoothstep); 0 is a hard edge. Default 1.5: full strength at
                                           distance 2, about the corners of 16:9. */
    CHI_Color vignette_color;         /**< Colour of the vignette, linear RGB, each channel in [0, 1]. Default black;
                                           red with a pulsing `vignette` reads as damage. Mixed in display (sRGB)
                                           values, so the falloff looks even. */
    Uint32 flags;                     /**< CHI_OUTPUT_* bits. Default 0. CHI_OUTPUT_DITHER adds an ordered 8x8 Bayer
                                           offset of +-0.5 LSB to the scene before the 8-bit quantization (UNORM and
                                           sRGB targets with 8 bits per channel only; float and 10/16-bit targets
                                           are untouched). It removes the banding of slow gradients (vignette, haze,
                                           light falloff) at the price of a fixed pattern of one level. The letterbox
                                           and the overlay are not dithered. Unknown bits are rejected. */
} CHI_OutputSettings;

/**
 * Quality presets (E63): the resolution of the light buffer and of the occlusion mask relative to the scene.
 * Smaller is cheaper and softer. With a material buffer, a light resolution below 1 also switches to the
 * approximate direction mode (CHI_FrameStats::material_mode).
 */
typedef enum CHI_Quality
{
    CHI_QUALITY_EXACT = 0,  /**< light 1, shadow 1 (default): pixel-exact. */
    CHI_QUALITY_HIGH = 1,   /**< light 0.75, shadow 0.75. */
    CHI_QUALITY_MEDIUM = 2, /**< light 0.5, shadow 0.5. */
    CHI_QUALITY_LOW = 3,    /**< light 0.25, shadow 0.5. */
    CHI_QUALITY_CUSTOM = 4  /**< Expert: use CHI_QualitySettings::light_resolution and shadow_resolution. */
} CHI_Quality;

/** Rendering resolution: a preset, or CHI_QUALITY_CUSTOM with own values. */
typedef struct CHI_QualitySettings
{
    CHI_Quality preset;      /**< Default CHI_QUALITY_EXACT. */
    float light_resolution;  /**< Light buffer resolution relative to the scene, (0, 1]. Read only for
                                  CHI_QUALITY_CUSTOM; for a preset CHI_SetSettings() stores the preset's value, so
                                  CHI_GetSettings() always returns the resolution in use. */
    float shadow_resolution; /**< Occlusion mask resolution relative to the scene, (0, 1]; like light_resolution. */
    float medium_resolution; /**< Resolution of the haze and medium scattering buffer relative to the scene, (0, 1];
                                  like light_resolution. Presets: EXACT 0.5, HIGH 0.5, MEDIUM 0.5, LOW 0.25 (the
                                  number of samples also follows the preset, docs/INTEGRATION.md). */
    CHI_Filter medium_filter; /**< How composite scales the haze and medium scattering buffer up to the scene, for
                                   every preset (presets do not change it). CHI_FILTER_LINEAR (default): smooth,
                                   2 x 2 taps, edge-aware. CHI_FILTER_NEAREST: blocky, one whole scattering texel
                                   per pixel (steps of 1 / medium_resolution scene pixels), still edge-aware at roofs
                                   and cloud rims; a little cheaper, and fog in pixel art reads as coarse pixels. Zero is NEAREST:
                                   start from CHI_GetSettings, not from a zeroed or positional struct. */
} CHI_QualitySettings;

/** Interpretation of the surface buffer (CHI_SceneBuffers::surface). */
typedef struct CHI_SurfaceSettings
{
    float height_step; /**< World units per height step (the red channel holds heights 0 ... 255 * step), > 0.
                            Default 1. */
} CHI_SurfaceSettings;

/**
 * Interpretation of the material buffer (CHI_SceneBuffers::material): highlight strength and wet ground.
 *
 * Wet ground: on flat surfaces (base normal within ~18 degrees of up) the highlight becomes a streak toward the
 * viewer, like the reflection of a light on a wet street. `wetness` is the one-number entry point; it maps to
 * the three expert fields, each of which overrides the mapping when it is non-zero:
 * wet_stretch = 1 + 5 * wetness, wet_breakup = 0.65 * wetness, wet_ripple_size = 8 scene pixels in world units.
 */
typedef struct CHI_MaterialSettings
{
    float specular_scale;  /**< Artistic HDR factor of the highlights, [0, 16]; 1 (default) is physically
                                plausible. A pixel's highlight is light colour * light specular * (specular / 7) *
                                specular_scale * N(e) * (n.h)^e, with `specular` the strength 0..7, e = 2^(1 +
                                gloss * 7/15) of the material pixel (gloss step 0..15) and the energy normalization
                                N(e) = (e + 2) / (8 (1 - 2^(-(e + 2) / 2))): summed over all light directions the
                                lobe gives pi, as the Lambert term, for every gloss (E49); metal: times the scene
                                colour. 0 switches the highlights off; detail normals stay. */
    float wetness;         /**< How wet flat ground looks, [0, 1]. 0 (default) dry: the round Blinn-Phong
                                highlight. Only pixels with CHI_MATERIAL_WET streak; the streak is divided by
                                sqrt(wet_stretch), so it is longer but not brighter in sum. */
    float wet_stretch;     /**< Expert, 0 or [1, 64]: the streak is this many times longer and sqrt(this) times
                                narrower than the round highlight. 0 (default) = derived from wetness. */
    float wet_breakup;     /**< Expert, [0, 1]: deterministic world-space noise that breaks the streaks into
                                horizontal ripple bands. 0 (default) = derived from wetness. */
    float wet_ripple_size; /**< Expert, >= 0: world units along the streak of one noise cell. 0 (default) =
                                derived: 8 scene pixels on the ground, 8 / sqrt(|det [x_axis y_axis]|) world
                                units of the frame's projection, so it is the same in metre and pixel worlds
                                (E90). Set it when the projection zooms and the ripples should stay fixed on the
                                ground. Was wet_scale in 0.3. */
} CHI_MaterialSettings;

/** Interpretation of the glow buffer (CHI_SceneBuffers::glow). */
typedef struct CHI_GlowSettings
{
    float scale;         /**< HDR factor, [0, 64]: a pixel glows with colour * (A / 255) * scale. Default 1. */
    CHI_GlowColor color; /**< Default CHI_GLOW_COLOR_BUFFER. */
} CHI_GlowSettings;

/**
 * Bloom (E28): the glow of bright HDR pixels spreads into their surroundings.
 *
 * Bloom runs at scene resolution between the composite and the output stage: bright parts of the exposed HDR
 * image are extracted at half resolution, blurred down a chain of halving levels and back up, and added to
 * the scene after the exposure and before tonemapping. The overlay is never bloomed. Bloom textures are
 * created by the first CHI_Render() with bloom and recreated only when the scene size or the level count
 * changes; disabling bloom keeps them for later.
 */
typedef struct CHI_BloomSettings
{
    Uint32 enabled;  /**< 0 (default): no bloom pass runs and no bloom texture is created; non-zero: on. */
    float threshold; /**< HDR brightness (brightest channel, after the exposure) from which a pixel glows.
                          [0, 64]. Default 1. */
    float knee;      /**< Soft transition below the threshold as a share of it, [0, 1]: from threshold * (1 - knee)
                          on a pixel starts to glow quadratically. 0 is a hard cut. Default 0.5. */
    float intensity; /**< Strength of the glow, [0, 8]: the share of the light above the threshold that is spread
                          out (the bloom is normalized, a larger radius spreads the same energy wider). Default 0.6. */
    float radius;    /**< Reach of the glow in scene pixels, [1, 256]. Picks the number of levels; limited by the
                          scene size (the smallest level keeps at least 8x8 texels). Default 16. */
} CHI_BloomSettings;

/** Number of entries of the media table (CHI_SetMedium(), CHI_GetMedium()). */
#define CHI_MEDIUM_COUNT 16u

/**
 * A kind of medium, an entry of the media table: what floats in the air and swallows or scatters light.
 * The medium layer (CHI_LAYER_MEDIUM) picks the entry per scene pixel.
 */
typedef struct CHI_MediumDesc
{
    CHI_Color color;  /**< Albedo, each channel in [0, 1]: the share of the extinguished light that scatters.
                           Soot is near 0 (swallows), steam near 1 (scatters). */
    float extinction; /**< Extinction per world unit at density 1, >= 0. */
    float anisotropy; /**< Henyey-Greenstein g of the phase function, [-0.9, 0.9]: > 0 scatters forward (bright when
                           looking toward a light through the medium, a light below a cloud seen from above), < 0
                           backward, 0 evenly in all directions. Presets 0.2 (soot) to 0.8 (steam). */
} CHI_MediumDesc;

/**
 * Presets of the media table (CHI_Medium()); a new context holds them in entries 0 to 4 and dust in 5 to 15.
 * Extinctions are per metre (tuned in a world of 1 world unit = 1 m, at a density sum of about 0.3 ... 1 in the
 * layer); scale them by the metres per world unit of another world (docs/INTEGRATION.md, "Media": values per preset
 * in metre and pixel worlds).
 */
typedef enum CHI_MediumPreset
{
    CHI_MEDIUM_DUST = 0,  /**< Brownish: albedo (0.55, 0.5, 0.42), extinction 0.5, anisotropy 0.5. */
    CHI_MEDIUM_SMOKE = 1, /**< Grey, albedo 0.35, extinction 1, anisotropy 0.3. */
    CHI_MEDIUM_SOOT = 2,  /**< Nearly black, albedo 0.05, extinction 2, anisotropy 0.2. */
    CHI_MEDIUM_STEAM = 3, /**< White, albedo 0.95, extinction 0.6, anisotropy 0.8. */
    CHI_MEDIUM_FOG = 4    /**< Light grey, albedo 0.9, extinction 0.6, anisotropy 0.7. */
} CHI_MediumPreset;

/**
 * Haze (global, no layer needed): light cones and shafts in the air. The extinction at height z above the ground
 * is density * exp(-z / H) with H = height_falloff.
 */
typedef struct CHI_HazeSettings
{
    Uint32 flags;         /**< CHI_HAZE_* bits; other bits are rejected. Default 0. */
    float density;        /**< Extinction per world unit at the ground, >= 0. 0 (default) = no haze, the frame is
                               unchanged. */
    float height_falloff; /**< World units of height in which the density falls to 1/e, >= 0. 0 (default) = derived:
                               50 scene pixels of height in the frame's projection (50 / |z axis|, in a top-down
                               projection 50 / length of x_axis), so haze always has a finite extent. */
    CHI_Color color;      /**< Albedo of the haze, each channel in [0, 1]. Default (0.9, 0.9, 0.9). */
    float anisotropy;     /**< Henyey-Greenstein g of the haze, [-0.9, 0.9] (see CHI_MediumDesc::anisotropy).
                               Default 0.6, forward scattering: light cones glow brighter where they point toward
                               the viewer. Seen from above this works both ways: the halo straight above a light
                               near the ground is about 10x brighter than with g = 0 (cos theta = 1), and a sun 37
                               degrees from overhead (cos theta = -0.8) lights the haze about 5.5x darker. 0 scatters
                               evenly in all directions. */
} CHI_HazeSettings;

#define CHI_HAZE_NO_SHAFTS 0x1u /**< CHI_HazeSettings::flags: no light shafts (obstacles cast no shadow into haze and media). */

/**
 * All settings of a context, grouped by topic. Read with CHI_GetSettings(), change, write back with
 * CHI_SetSettings(); the short setters (CHI_SetAmbient() ...) change one common setting in one call.
 *
 * Start from CHI_GetDefaultSettings() or CHI_GetSettings(); a zeroed struct is not valid. All values must be
 * finite and are checked, even where they currently have no effect (bloom values while bloom is disabled).
 */
typedef struct CHI_Settings
{
    CHI_Color ambient;            /**< Ambient light outside every ambient zone (CHI_CreateAmbientZone()), linear
                                       RGB, each >= 0 (HDR allowed). The default (1, 1, 1) leaves the scene as it
                                       is: without lights the output equals the scene. */
    CHI_QualitySettings quality;  /**< Default CHI_QUALITY_EXACT. */
    CHI_OutputSettings output;
    CHI_SurfaceSettings surface;
    CHI_MaterialSettings material;
    CHI_GlowSettings glow;
    CHI_BloomSettings bloom;      /**< Default disabled. */
    CHI_HazeSettings haze;        /**< Default density 0 (off). */
    float medium_height_step;     /**< World units per height step of the medium layer (CHI_LAYER_MEDIUM), >= 0.
                                       0 (default) = derived: 4 * surface.height_step. */
    Uint32 debug_checks;          /**< CHI_DEBUG_* bits: report likely mistakes in CHI_FrameStats::warnings and the
                                       log, never changing the image; default 0. The environment variable
                                       CHIARO_DEBUG=1 at context creation turns on CHI_DEBUG_ALL without changing
                                       this field. */
} CHI_Settings;

/**
 * Fill `out` with the settings of a new context.
 *
 * \param out receives the defaults; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_GetDefaultSettings(CHI_Settings *out);

/**
 * Read the settings of a context.
 *
 * \returns true on success or false on invalid input; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_GetSettings(const CHI_Context *context, CHI_Settings *out);

/**
 * Replace all settings of a context. Checked as a whole: on invalid input nothing changes.
 *
 * Setting unchanged values is cheap and invalidates nothing, so this may be called every frame.
 *
 * \returns true on success or false on invalid input; call SDL_GetError() for details (it names the field).
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetSettings(CHI_Context *context, const CHI_Settings *settings);

/**
 * Short setters (E55): each changes one common setting, exactly like CHI_GetSettings(), change the field,
 * CHI_SetSettings(): same validation (the error names the settings field), same cost, nothing changes on
 * failure. Use the struct for several fields at once and for expert fields.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetAmbient(CHI_Context *context, CHI_Color ambient);     /**< ambient */
extern CHI_DECLSPEC bool SDLCALL CHI_SetExposure(CHI_Context *context, float ev);             /**< output.exposure_ev */
extern CHI_DECLSPEC bool SDLCALL CHI_SetQuality(CHI_Context *context, CHI_Quality quality);   /**< quality.preset */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTonemap(CHI_Context *context, CHI_Tonemap tonemap);   /**< output.tonemap */
/** bloom.intensity; 0 disables bloom, any other value enables it with this intensity. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetBloom(CHI_Context *context, float intensity);
extern CHI_DECLSPEC bool SDLCALL CHI_SetHeightStep(CHI_Context *context, float world_units); /**< surface.height_step */
extern CHI_DECLSPEC bool SDLCALL CHI_SetWetness(CHI_Context *context, float wetness);       /**< material.wetness */
/** haze.density; 0 switches the haze off. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetHaze(CHI_Context *context, float density);
extern CHI_DECLSPEC bool SDLCALL CHI_SetDebugChecks(CHI_Context *context, Uint32 checks);   /**< debug_checks */
extern CHI_DECLSPEC bool SDLCALL CHI_SetSpecularScale(CHI_Context *context, float scale);   /**< material.specular_scale */
extern CHI_DECLSPEC bool SDLCALL CHI_SetGlowScale(CHI_Context *context, float scale);       /**< glow.scale */
/** output.scale_mode and output.filter. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetScaling(CHI_Context *context, CHI_ScaleMode mode, CHI_Filter filter);
extern CHI_DECLSPEC bool SDLCALL CHI_SetSaturation(CHI_Context *context, float saturation); /**< output.saturation */
extern CHI_DECLSPEC bool SDLCALL CHI_SetContrast(CHI_Context *context, float contrast);     /**< output.contrast */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTint(CHI_Context *context, CHI_Color tint);         /**< output.tint */
/** output.vignette and output.vignette_color; strength 0 switches the vignette off. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetVignette(CHI_Context *context, float strength, CHI_Color color);
/** output.flags (CHI_OUTPUT_*); 0 switches the dither off. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetOutputFlags(CHI_Context *context, Uint32 flags);

/* ---- CRT (E136, E137): scanlines, aperture grille and an optional curved screen in the output stage. */

/** CHI_CrtSettings::flags. */
typedef enum CHI_CrtFlags
{
    CHI_CRT_OVERLAY = 1u << 0 /**< The overlay (HUD) lies on the curved screen too: it is warped with the scene and not
                                   drawn outside it. Without the flag the overlay stays flat. Only with a bend
                                   (curvature or corner_radius > 0); no scanlines or mask on the overlay either way. */
} CHI_CrtFlags;

/** Presets of CHI_Crt(). None of them bends the screen: the bend is its own opt-in (CHI_SetCrtCurvature()). */
typedef enum CHI_CrtPreset
{
    CHI_CRT_OFF = 0,    /**< Everything off (default): the image is bit-identical to an output stage without CRT. */
    CHI_CRT_SUBTLE = 1, /**< Scanlines 0.3, no mask, brightness 1.15; flat. */
    CHI_CRT_ARCADE = 2  /**< Scanlines 0.55, mask 0.3, brightness 1.5; flat. */
} CHI_CrtPreset;

/**
 * The CRT look of the output stage, its own state next to CHI_Settings (CHI_SetCrt(), CHI_GetCrt()). 32 bytes on x86
 * and x64. Order (E137): bend (scene coordinate warped before it is read; outside the rounded screen the letterbox),
 * then exposure ... vignette as without CRT, then scanlines and mask multiplied on linear values with `brightness`,
 * then the dither. Every effect is independent: scanlines alone, the mask alone or the bend alone all work. The
 * letterbox stays flat, without scanlines or mask. With CHI_CRT_OFF (all strengths 0, brightness 1) the image is
 * bit-identical to an output stage without CRT and costs nothing but a uniform branch.
 */
typedef struct CHI_CrtSettings
{
    Uint32 flags;          /**< CHI_CRT_* bits; unknown bits are rejected. Default 0. */
    float curvature;       /**< Bend of the screen (barrel), [0, 1]; 0 (default) flat. At 1 the corners of the screen move in by
                                about 15 % of the half diagonal; 0.3 reads as a curved tube. */
    float corner_radius;   /**< Radius of the rounded screen corners in half shorter scene sides, [0, 1]; 0 (default)
                                square. One target pixel of antialiasing at the edge. */
    float scanlines;       /**< Strength of the dark lines between scene rows, [0, 1]; 0 (default) off. Fades out when a
                                scanline covers less than two target pixels (none at 1:1), so small upscales show no
                                moire. */
    float scanline_period; /**< Scene pixels per scanline, (0, 64]. Default 1: one line per scene row (pixel art). */
    float mask;            /**< Strength of the aperture grille (vertical R, G, B stripes in target pixels), [0, 1];
                                0 (default) off. */
    float mask_pitch;      /**< Target pixels per R, G, B triple, [2, 16]. Default 3. */
    float brightness;      /**< Linear factor against the darkening of scanlines and mask, [0.5, 4]. Default 1; acts
                                only while CRT is active (any strength above 0 or brightness not 1). */
} CHI_CrtSettings;

/**
 * Fill CRT settings with CHI_CRT_OFF (the state of a new context).
 *
 * \param settings the struct to fill; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitCrtSettings(CHI_CrtSettings *settings);

/**
 * CRT settings of a preset (see CHI_CrtPreset); combine with CHI_SetCrtCurvature() for a curved screen. No context
 * needed, safe on any thread.
 *
 * \returns the preset, or CHI_CRT_OFF with the SDL error set for an unknown value.
 */
extern CHI_DECLSPEC CHI_CrtSettings SDLCALL CHI_Crt(CHI_CrtPreset preset);

/**
 * Replace the CRT settings of a context. Every field is checked (finite, in its range, no unknown flag); on invalid
 * input nothing changes and the error names the field ("CHI_SetCrt: mask_pitch must be in [2, 16] (got 1)"). Cheap,
 * may be called every frame.
 *
 * \returns true on success or false on invalid input; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetCrt(CHI_Context *context, const CHI_CrtSettings *settings);

/**
 * Read the CRT settings of a context.
 *
 * \returns true on success or false on invalid input; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_GetCrt(const CHI_Context *context, CHI_CrtSettings *out);

/**
 * Short setter for the bent screen: CHI_GetCrt(), change curvature and corner_radius, CHI_SetCrt(); same validation,
 * nothing changes on failure. 0, 0 switches the bend off. Independent of scanlines and mask: `CHI_SetCrtCurvature(ctx,
 * 0.3f, 0.08f)` alone gives a curved screen without lines.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetCrtCurvature(CHI_Context *context, float curvature, float corner_radius);

/* ---- Shockwaves (E140 to E144): the pressure ring of an explosion bends the picture and can light the ground. */

/** Most shockwaves per frame (CHI_SetFrameShockwaves()). */
#define CHI_MAX_SHOCKWAVES 16

/**
 * One shockwave in one frame: a ring of `radius` around the ground point (x, y) whose band of `width` pushes the
 * picture radially (the distortion) and, with `light_intensity` above 0, glows on the ground (the ring light). Fill
 * it with CHI_ExplosionShockwave() (one number for the size of the blast), CHI_Shockwave() (duration, reach and
 * strength by hand) or CHI_InitShockwaveDesc() and the fields; give the list of a frame to CHI_SetFrameShockwaves().
 * 40 bytes on x86 and x64.
 *
 * Distortion (output stage, E142): a scene pixel whose ground point (the projection inverted at height 0) lies at the
 * distance d from (x, y) shows the scene moved outward by strength * P(s) along the world direction away from (x, y),
 * mapped to the screen by the projection (an ellipse in isometric views), with s = (d - radius) / (width / 2) and the
 * band profile P(s) = (1 + cos(pi s)) / 2 for |s| < 1, else 0. Several waves add up. The overlay (HUD) and the
 * letterbox never move.
 * Ring light (light buffer, E143): light * light_intensity * P(t) added to the light of every pixel, t the distance of
 * its world point (surface buffer height, else the ground) from the ring circle on the ground in half widths, so the
 * glow is a flat torus of light around the ring. No shadows, not in haze or media, no highlights.
 */
typedef struct CHI_ShockwaveDesc
{
    Uint32 flags;          /**< Reserved, must be 0. */
    float x, y;            /**< Ground point of the explosion, world units. */
    float radius;          /**< Current radius of the ring (centre of the band), world units, >= 0. Default 0. */
    float width;           /**< Width of the whole band (inner to outer edge), world units, > 0. Default 1. */
    float strength;        /**< Largest displacement (at the centre of the band) in world units; positive pushes the
                                picture outward, negative inward, 0 (default) no distortion. Above width / pi the
                                band folds (pixels repeat); CHI_Shockwave() keeps it below. */
    CHI_Color light;       /**< Colour of the ring light, linear, each channel >= 0. Default CHI_Kelvin(2000, 1), the
                                orange of a fire ball. */
    float light_intensity; /**< Brightness of the ring light at the centre of the band, >= 0, a dimensionless multiplier
                                like CHI_LightDesc::intensity; 0 (default) no ring light, no draw. */
} CHI_ShockwaveDesc;

/**
 * Fill a shockwave desc with the defaults: no distortion, no ring light, width 1, light CHI_Kelvin(2000, 1).
 *
 * \param desc the desc to fill; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitShockwaveDesc(CHI_ShockwaveDesc *desc);

/**
 * The shockwave of an explosion of size `power` at (x, y), `age` seconds after it went off: the beginner path, one
 * number decides how far the ring travels, how long it lives, how strongly it bends the picture and how bright and
 * hot its light is. Fills the whole desc through CHI_Shockwave() with (p = power, at most 4; E141):
 *
 *     max_radius      = reach * p                       (reach is the final radius of power 1)
 *     duration        = 0.6 s * sqrt(p)                 (big rings travel further, and faster)
 *     strength        = 0.1 * reach * S(p)              S(p) = (1 - e^-p) / (1 - e^-1): S(1) = 1, never above 1.58
 *     light_intensity = 4 * S(p)
 *     light           = CHI_Kelvin(1800 + 1200 * S(p), 1) (small blasts deep orange, large ones yellower)
 *
 * so power 0.4 / 1 / 1.8 (a grenade, a car, a fuel tank) give rings of 0.4 / 1 / 1.8 reach lasting 0.38 / 0.6 /
 * 0.8 s. Distortion and light saturate: a blast of power 4 bends and shines only 1.6 times as strongly as power 1, it
 * is mainly bigger. power <= 0, age < 0 and age >= the duration give a wave without effect (keep passing it or drop it).
 *
 * \param desc the desc to fill; NULL is ignored and returns NULL.
 * \param x, y ground point of the explosion, world units.
 * \param age seconds since the explosion (CHI_Frame::time minus its start).
 * \param power size of the explosion, 1 = the reference blast of `reach`; clamped to 4.
 * \param reach final ring radius of a power 1 explosion, world units (e.g. 4 for metres, 120 for a pixel world).
 * \returns `desc`.
 */
extern CHI_DECLSPEC CHI_ShockwaveDesc *SDLCALL CHI_ExplosionShockwave(CHI_ShockwaveDesc *desc, float x, float y,
                                                                     float age, float power, float reach);

/**
 * The shockwave `age` seconds into its life of `duration` seconds (E141), with everything set by hand. With
 * t = age / duration in [0, 1):
 *
 *     radius          = max_radius * (1 - (1 - t)^3)     (fast at first, then slowing down)
 *     width           = max_radius * (0.2 + 0.2 t)       (the band thickens as it travels)
 *     fade            = min(1, t / 0.05) * (1 - t)^1.5   (no pop at the start, gone at the end)
 *     strength        = strength * fade, at most 0.28 * width in size so the band never folds
 *     light_intensity = light_intensity * fade
 *
 * light is CHI_Kelvin(2000, 1); set desc->light afterwards for another colour. t outside [0, 1) (also a duration
 * <= 0) gives a wave without effect: strength and light_intensity 0.
 *
 * \param desc the desc to fill; NULL is ignored and returns NULL.
 * \param max_radius radius at the end of the wave, world units, >= 0.
 * \param strength largest displacement at full strength, world units (see CHI_ShockwaveDesc::strength).
 * \param light_intensity ring light at full strength; 0 for none.
 * \returns `desc`.
 */
extern CHI_DECLSPEC CHI_ShockwaveDesc *SDLCALL CHI_Shockwave(CHI_ShockwaveDesc *desc, float x, float y, float age,
                                                            float duration, float max_radius, float strength,
                                                            float light_intensity);

/**
 * The shockwaves of the next CHI_Render() only, like CHI_SetFrameLights(): replaces the previous list, count 0 (waves
 * may then be NULL) clears it. At most CHI_MAX_SHOCKWAVES. Validated all or nothing; the error names the element
 * and the field ("CHI_SetFrameShockwaves: waves[2]: width must be finite and > 0 (got 0)"). A failed render keeps the
 * list; a second render in the same frame needs it set again. Without waves (or with waves that have no effect or
 * are out of view) the frame is bit-identical to one without this feature and costs nothing; waves with distortion
 * cost a uniform loop in the output pass, waves with ring light one pass and one instanced draw in the light buffer
 * (CHI_FrameStats::passes and draw_calls grow by one).
 *
 * \returns true on success or false on invalid input (nothing changes); call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetFrameShockwaves(CHI_Context *context, const CHI_ShockwaveDesc *waves,
                                                        Uint32 count);

/**
 * Fill a medium with a preset (see CHI_MediumPreset). No context needed, safe on any thread.
 *
 * \returns the preset, or CHI_MEDIUM_DUST with the SDL error set for an unknown value.
 */
extern CHI_DECLSPEC CHI_MediumDesc SDLCALL CHI_Medium(CHI_MediumPreset preset);

/**
 * Change an entry of the media table. A new context holds CHI_Medium() of every preset in entries 0 to 4 and
 * dust in 5 to 15. Takes effect with the next CHI_Render().
 *
 * \param index entry, below CHI_MEDIUM_COUNT.
 * \returns true on success or false on invalid input (nothing changes); call SDL_GetError(), it names the field.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetMedium(CHI_Context *context, Uint32 index, const CHI_MediumDesc *medium);

/**
 * Read an entry of the media table.
 *
 * \returns true on success or false on invalid input; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_GetMedium(const CHI_Context *context, Uint32 index, CHI_MediumDesc *out);
/**
 * quality.light_resolution, (0, 1]: switches quality.preset to CHI_QUALITY_CUSTOM and keeps the shadow resolution in
 * use (a preset's value stays). Lower values light at a fraction of the scene resolution (faster, softer).
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetLightResolution(CHI_Context *context, float resolution);

/**
 * Record the effects pipeline into an application command buffer.
 *
 * The library never submits the command buffer and never acquires a
 * swapchain texture; the application does both. Call this outside of any
 * render, copy or compute pass. On failure nothing is recorded.
 *
 * \param context the context.
 * \param cmdbuf a command buffer acquired from the context's device.
 * \param frame scene, target, optional buffers, projection and time.
 * \returns true on success or false on failure; call SDL_GetError() for details.
 *
 * \threadsafety Call on the thread that uses the context's device.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_Render(CHI_Context *context, SDL_GPUCommandBuffer *cmdbuf,
                                            const CHI_Frame *frame);

/**
 * Render one frame straight into a window, for programs without their own command buffer: acquires a command
 * buffer, waits for the swapchain texture, records CHI_Render() into it with that texture as the target and
 * submits. The only function of the library that acquires or submits.
 *
 * The window must be claimed for the context's device (SDL_ClaimWindowForGPUDevice()). A minimized or hidden
 * window has no swapchain texture: then nothing is recorded, the empty command buffer is submitted and the call
 * returns true. Programs that also draw with SDL_GPU use CHI_Render() with their own command buffer.
 *
 * \param context the context.
 * \param window a window claimed for the context's device.
 * \param frame the frame; its `target` is ignored (the swapchain texture is used).
 *
 * \returns true on success or when the window had nothing to show, false on failure; call SDL_GetError().
 *
 * \threadsafety Call on the thread that uses the context's device.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_RenderToWindow(CHI_Context *context, SDL_Window *window, const CHI_Frame *frame);

/**
 * Read the runtime statistics of a context.
 *
 * \param context the context.
 * \param stats receives the statistics.
 * \returns true on success or false on invalid input; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_GetFrameStats(const CHI_Context *context, CHI_FrameStats *stats);

/**
 * Fill a shape description with the defaults: position (0, 0), no rotation, flags 0 (static, enabled),
 * CHI_HEIGHT_INFINITE, opacity 1, no vertices, radius 1, box 1 x 1.
 *
 * \param desc the description to fill; NULL is ignored.
 * \param type the kind of shape.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitShapeDesc(CHI_ShapeDesc *desc, CHI_ShapeType type);

/**
 * Fill a tile grid description with the defaults: like CHI_InitShapeDesc() for the common fields, cell size (1, 1),
 * no cells and no optional channels.
 *
 * \param desc the description to fill; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitTileGridDesc(CHI_TileGridDesc *desc);

/* ---- Shape constructors (E46): fill `desc` completely (CHI_InitShapeDesc() plus the arguments) and return it, so
 * they nest into CHI_CreateShape(). No validation (CHI_CreateShape() names the bad field); NULL returns NULL. */

/** A box `width` x `depth` centred on (x, y), up to `height` (CHI_HEIGHT_INFINITE for walls). */
extern CHI_DECLSPEC CHI_ShapeDesc *SDLCALL CHI_BoxShape(CHI_ShapeDesc *desc, float x, float y, float width,
                                                        float depth, float height);

/** A disc of `radius` around (x, y), up to `height`. */
extern CHI_DECLSPEC CHI_ShapeDesc *SDLCALL CHI_CircleShape(CHI_ShapeDesc *desc, float x, float y, float radius,
                                                           float height);

/**
 * A thin static post, mast or lamp pole: a disc of `radius` around (x, y), up to `height` (E50). The same as
 * CHI_CircleShape() and named for the use: model masts, posts and fences as shapes (or tile grid `edges`), never as
 * whole tile cells. Minimum thickness: one occlusion mask texel, 1 / shadow_resolution scene pixels across; a thinner
 * pole is widened to that in the mask and counted in CHI_FrameStats::thin_obstacles (debug check
 * CHI_DEBUG_OBSTACLES).
 */
extern CHI_DECLSPEC CHI_ShapeDesc *SDLCALL CHI_PoleShape(CHI_ShapeDesc *desc, float x, float y, float radius,
                                                         float height);

/** A polygon of `count` x,y pairs in world units (x, y stay 0), up to `height`. The pointer is stored in the desc and
 * read by CHI_CreateShape(); it must stay valid until then. */
extern CHI_DECLSPEC CHI_ShapeDesc *SDLCALL CHI_PolygonShape(CHI_ShapeDesc *desc, const float *xy, Uint32 count,
                                                            float height);

/**
 * Fill a light description with the defaults for a light type: position (0, 0), height CHI_HEIGHT_AUTO, white,
 * intensity 1,
 * radius 100, falloff 2, spot angles 20/30 degrees, no flicker, shadows on (flags 0), source_size 0, no profile,
 * no animation. Point and spot lights point along +x, directional and rect lights straight down (0, 0, -1). Line
 * and rect lights get axis (1, 0, 0) and half_width 0.5 (a 2 x 1 panel facing down), one-sided.
 *
 * CHI_HEIGHT_AUTO resolves every frame: 0 without a surface or material buffer (what flat scenes need), 0.4 x radius
 * with one, so normal-mapped flat ground is lit (CHI_FrameStats::auto_height_lights and auto_height_scale). An
 * explicit height 0 with normals leaves flat ground dark (CHI_FrameStats::flat_lights).
 *
 * \param desc the description to fill; NULL is ignored.
 * \param type the kind of light.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitLightDesc(CHI_LightDesc *desc, CHI_LightType type);

/* ---- Light constructors (E38) -------------------------------------------------------------------------------
 * Each fills `desc` completely (CHI_InitLightDesc() of its type plus the arguments) and returns it, so a call nests
 * into CHI_CreateLight(): CHI_CreateLight(fx, CHI_PointLight(&d, x, y, radius, color, intensity)). They do not
 * validate; an invalid value fails in CHI_CreateLight()/CHI_SetLight() with the field name. NULL `desc` returns NULL
 * (which CHI_CreateLight() rejects). Pure functions, safe on any thread. */

/** A point light at (x, y), height CHI_HEIGHT_AUTO. */
extern CHI_DECLSPEC CHI_LightDesc *SDLCALL CHI_PointLight(CHI_LightDesc *desc, float x, float y, float radius,
                                                          CHI_Color color, float intensity);

/** A spot light at (x, y, height) shining along `direction`, half angle `outer_angle` (degrees, < 90); the full
 * intensity reaches to inner_angle = outer_angle * 2 / 3 (change it afterwards for a harder or softer edge). */
extern CHI_DECLSPEC CHI_LightDesc *SDLCALL CHI_SpotLight(CHI_LightDesc *desc, float x, float y, float height,
                                                         CHI_Vec3 direction, float outer_angle, float radius,
                                                         CHI_Color color, float intensity);

/** A line light (neon tube) from `a` to `b` (world units, z the height): centre (a + b) / 2, axis (b - a) / 2. */
extern CHI_DECLSPEC CHI_LightDesc *SDLCALL CHI_LineLight(CHI_LightDesc *desc, CHI_Vec3 a, CHI_Vec3 b, float radius,
                                                         CHI_Color color, float intensity);

/** A rect light (window, billboard) centred on `center` that emits only into the half space `facing` points to
 * (CHI_LIGHT_TWO_SIDED for both); `half_length` is half the panel along its length, `half_width` half across. */
extern CHI_DECLSPEC CHI_LightDesc *SDLCALL CHI_RectLight(CHI_LightDesc *desc, CHI_Vec3 center, CHI_Vec3 facing,
                                                         CHI_Vec3 half_length, float half_width, float radius,
                                                         CHI_Color color, float intensity);

/** A directional light by angles in degrees: `azimuth` is where the light comes from, 0 = from +x, counter-clockwise
 * seen from above (90 = from +y); `elevation` above the horizon, 90 = straight down. Source size 0.25 degrees (the
 * sun's angular radius). direction = -(cos e cos a, cos e sin a, sin e). */
extern CHI_DECLSPEC CHI_LightDesc *SDLCALL CHI_SunLight(CHI_LightDesc *desc, float azimuth, float elevation,
                                                        CHI_Color color, float intensity);

/** CHI_SunLight() with a cool moonlight tint (0.75, 0.85, 1) and source size 0.5 degrees (soft night shadows). */
extern CHI_DECLSPEC CHI_LightDesc *SDLCALL CHI_MoonLight(CHI_LightDesc *desc, float azimuth, float elevation,
                                                         float intensity);

/**
 * Create a light owned by the context.
 *
 * \param context the context.
 * \param desc the light; initialize it with CHI_InitLightDesc().
 * \returns a light handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_LightID SDLCALL CHI_CreateLight(CHI_Context *context, const CHI_LightDesc *desc);

/**
 * Replace all parameters of a light. Invalid descriptions leave the light unchanged.
 *
 * \returns true on success or false on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetLight(CHI_Context *context, CHI_LightID light, const CHI_LightDesc *desc);

/**
 * Read the parameters of a light.
 *
 * \returns true on success or false for an invalid handle; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_GetLight(const CHI_Context *context, CHI_LightID light, CHI_LightDesc *out);

/**
 * Move a light (world units). The fast path for lights that move every frame; nothing else changes.
 *
 * \param height world units above the ground, or CHI_HEIGHT_AUTO.
 * \returns true on success or false on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_MoveLight(CHI_Context *context, CHI_LightID light, float x, float y,
                                               float height);

/**
 * Destroy a light. The handle becomes invalid; lights also end with their context.
 *
 * \returns true on success or false for an invalid handle; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyLight(CHI_Context *context, CHI_LightID light);

/**
 * Fill a profile shape with a preset (see CHI_ProfilePreset); an unknown preset gives CHI_PROFILE_DOWNLIGHT.
 *
 * \param shape the shape to fill; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitProfileShape(CHI_ProfileShape *shape, CHI_ProfilePreset preset);

/**
 * Create a light profile from a parametric shape.
 *
 * Profiles are tables of 181 polar (1 degree) x 72 azimuth (5 degrees) values, interpolated bilinearly. At most
 * 128 profiles of a context are alive at once.
 *
 * \param shape the shape; start from CHI_InitProfileShape().
 * \returns a profile handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_ProfileID SDLCALL CHI_CreateProfile(CHI_Context *context, const CHI_ProfileShape *shape);

/**
 * Create a light profile from an IES LM-63 file in memory (1986 to 2019, type C photometry).
 *
 * TILT=NONE and TILT=INCLUDE are read (the tilt data is ignored); all horizontal symmetries (one angle, 0-90,
 * 0-180, 90-270, 0-360) are expanded. Absolute values do not matter: the profile is normalized to its brightest
 * direction. Directions the file does not cover (e.g. above 90 degrees) get no light. The 0 degree vertical angle
 * is the light's `direction`, horizontal 0 is C0.
 *
 * \param data the file contents; no terminating zero needed. Only read during the call.
 * \param size bytes of data.
 * \returns a profile handle, or one with id 0 on failure; call SDL_GetError() for the reason and line.
 */
extern CHI_DECLSPEC CHI_ProfileID SDLCALL CHI_CreateProfileFromIES(CHI_Context *context, const void *data,
                                                                   size_t size);

/**
 * Create a light profile from a EULUMDAT (.ldt) file in memory, like CHI_CreateProfileFromIES(). All symmetries
 * (Isym 0 to 4) are expanded; decimal commas are accepted.
 *
 * \returns a profile handle, or one with id 0 on failure; call SDL_GetError() for the reason and line.
 */
extern CHI_DECLSPEC CHI_ProfileID SDLCALL CHI_CreateProfileFromEULUMDAT(CHI_Context *context, const void *data,
                                                                        size_t size);

/**
 * Destroy a light profile. Fails while a light of the context still uses it (set the lights' profile to 0 or
 * destroy them first); profiles also end with their context.
 *
 * \returns true on success or false for an invalid or used handle; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyProfile(CHI_Context *context, CHI_ProfileID profile);

/**
 * Sample a profile on the CPU exactly as the lights do (bilinear in the table).
 *
 * \param polar_angle degrees from the light's direction, clamped to [0, 180].
 * \param azimuth degrees from C0 towards C90, any finite value (periodic).
 * \param out receives the relative intensity in [0, 1].
 * \returns true on success or false for an invalid handle or argument; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SampleProfile(const CHI_Context *context, CHI_ProfileID profile, float polar_angle,
                                                   float azimuth, float *out);

/**
 * Fill a window mask shape with a preset (see CHI_MaskPreset); an unknown preset gives CHI_MASK_WINDOW_CROSS.
 *
 * \param shape the shape to fill.
 * \param preset the preset.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitMaskShape(CHI_MaskShape *shape, CHI_MaskPreset preset);

/**
 * Create a light mask from a parametric window shape.
 *
 * Masks are stored as 256 x 256 sRGB texels and sampled bilinearly; at most 64 masks of a context are alive at once.
 *
 * \param shape the shape; start from CHI_InitMaskShape().
 * \returns a mask handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_MaskID SDLCALL CHI_CreateMask(CHI_Context *context, const CHI_MaskShape *shape);

/**
 * Create a light mask from pixels: a gobo, a grille, a stained-glass window.
 *
 * The pixels are RGBA8 (bytes R, G, B, A in memory), sRGB-encoded like CHI_RGB(); each channel is the share of
 * that light colour passed through, alpha is ignored. The first row is the top of the mask (v = +1). Any size from
 * 1 x 1 to 4096 x 4096 is resampled to 256 x 256 (averaged in linear light when shrinking, bilinear when growing),
 * so a mask is always square in mask coordinates; the light's placement gives it its aspect.
 *
 * \param width pixel columns, [1, 4096].
 * \param height pixel rows, [1, 4096].
 * \param pixels width x height RGBA8 pixels, read during the call.
 * \param pitch bytes from one row to the next, >= 4 * width.
 * \returns a mask handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_MaskID SDLCALL CHI_CreateMaskFromPixels(CHI_Context *context, Uint32 width, Uint32 height,
                                                                const void *pixels, int pitch);

/**
 * Destroy a light mask. Fails while a light of the context still uses it (set the lights' mask to 0 or destroy
 * them first); masks also end with their context.
 *
 * \returns true on success; false for 0, a destroyed mask, a mask of another context or one in use.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyMask(CHI_Context *context, CHI_MaskID mask);

/**
 * Sample a mask on the CPU as the lights do: bilinear in linear light between the 256 x 256 texels, 0 outside
 * [-1, 1] (the GPU filter's 8-bit weights can differ by about 1 / 256 of a texel step).
 *
 * \param u, v mask coordinates, finite; u to the right, v up.
 * \param out receives the linear colour factor.
 * \returns true on success.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SampleMask(const CHI_Context *context, CHI_MaskID mask, float u, float v,
                                                CHI_Color *out);

/* ---- Ambient zones (CHI_AmbientZoneDesc): rooms, cellars and halls with their own ambient light. */

/**
 * Fill an ambient zone desc with the defaults: ambient (1, 1, 1), flags 0, hard edge (soft_edge 0), priority 0, no
 * height span (CHI_HEIGHT_INFINITE, base_height 0), position (0, 0), no rotation, no vertices, radius 1, box 1 x 1.
 *
 * \param desc the desc to fill; NULL is ignored.
 * \param type the kind of outline.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitAmbientZoneDesc(CHI_AmbientZoneDesc *desc, CHI_ShapeType type);

/* Zone constructors: fill `desc` completely (CHI_InitAmbientZoneDesc() plus the arguments) and return it, so they
 * nest into CHI_CreateAmbientZone(). No validation (CHI_CreateAmbientZone() names the bad field); NULL returns NULL. */

/** A box `width` x `depth` centred on (x, y) with the ambient light `ambient`. */
extern CHI_DECLSPEC CHI_AmbientZoneDesc *SDLCALL CHI_AmbientBox(CHI_AmbientZoneDesc *desc, float x, float y,
                                                                float width, float depth, CHI_Color ambient);
/** A disc of `radius` around (x, y) with the ambient light `ambient`. */
extern CHI_DECLSPEC CHI_AmbientZoneDesc *SDLCALL CHI_AmbientCircle(CHI_AmbientZoneDesc *desc, float x, float y,
                                                                   float radius, CHI_Color ambient);
/** A polygon of `count` x,y pairs in world units (x, y stay 0). The pointer is stored in the desc and read (and
 * copied) by CHI_CreateAmbientZone(); it must stay valid until then. */
extern CHI_DECLSPEC CHI_AmbientZoneDesc *SDLCALL CHI_AmbientPolygon(CHI_AmbientZoneDesc *desc, const float *xy,
                                                                    Uint32 count, CHI_Color ambient);

/**
 * Create an ambient zone. At most 4096 zones of a context are alive at once.
 *
 * \param desc the zone; start from CHI_InitAmbientZoneDesc() or a constructor.
 * \returns a zone handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_AmbientZoneID SDLCALL CHI_CreateAmbientZone(CHI_Context *context,
                                                                    const CHI_AmbientZoneDesc *desc);
/**
 * Replace a zone's desc (colour, outline, span, priority); its place among the zones of equal priority stays.
 * Cheap (CPU only), also every frame.
 *
 * \returns true on success; false (nothing changed) for an invalid desc or handle.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetAmbientZone(CHI_Context *context, CHI_AmbientZoneID zone,
                                                    const CHI_AmbientZoneDesc *desc);
/**
 * Destroy an ambient zone; zones also end with their context.
 *
 * \returns true on success; false for 0, a destroyed zone or a zone of another context.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyAmbientZone(CHI_Context *context, CHI_AmbientZoneID zone);
/** Creates `count` zones, all or nothing (as CHI_CreateLights()); out[i] receives the handle of descs[i]; `out` may
 * be NULL. */
extern CHI_DECLSPEC bool SDLCALL CHI_CreateAmbientZones(CHI_Context *context, const CHI_AmbientZoneDesc *descs,
                                                        Uint32 count, CHI_AmbientZoneID *out);
/** Replaces the descs of `count` zones, all or nothing. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetAmbientZones(CHI_Context *context, const CHI_AmbientZoneID *ids,
                                                     const CHI_AmbientZoneDesc *descs, Uint32 count);
/** Destroys `count` zones, all or nothing; a handle may appear only once. */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyAmbientZones(CHI_Context *context, const CHI_AmbientZoneID *ids,
                                                         Uint32 count);
/**
 * The ambient light at a world point as the renderer computes it: the zones folded over the current
 * CHI_Settings::ambient, with the height span always checked (as for a pixel with a surface buffer), without any
 * light. For tinting unlit sprites and overlays to match the room they stand in.
 *
 * \param x, y, z world position, finite (z = height above the ground).
 * \param out receives the linear ambient colour.
 * \returns true on success.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SampleAmbient(const CHI_Context *context, float x, float y, float z,
                                                   CHI_Color *out);

/* ---- Patterns (CHI_PatternDesc): fences, lattices and grilles that light passes through. */

/**
 * Fill a pattern desc with the defaults: flags 0, rect (0, 0, 0, 0) (set it), repeat_width 1, repeat_height 0
 * (stretch over the height span).
 *
 * \param desc the desc to fill; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitPatternDesc(CHI_PatternDesc *desc);

/**
 * Create patterns from one sheet. The alpha of the rectangles is copied during the call (the pixels may be freed or
 * overwritten afterwards); only alpha counts. A format without alpha makes every pixel opaque and sets the debug
 * check CHI_WARN_PATTERN_NO_ALPHA. At most 4096 patterns of a context are alive at once, and all of them together
 * take at most 4096 x 3840 atlas texels (the rest of the 4096 x 4096 atlas holds their column means); when the
 * atlas is full the call fails and says so. Call it again for another sheet.
 *
 * All or nothing: one bad desc changes nothing, `out` stays unchanged, and the error names it ("descs[3]: ...").
 *
 * \param width, height the sheet in pixels, [1, 4096].
 * \param pixels the sheet, height rows of `pitch` bytes, read during the call.
 * \param pitch bytes from one row to the next, at least width x the bytes of a pixel.
 * \param format the pixel format of the sheet (any SDL format with whole bytes per pixel).
 * \param descs `count` rectangles of the sheet and their world size; each rect is at most 256 x 256 pixels.
 * \param out receives the handle of descs[i] in out[i]; may be NULL.
 * \returns true on success; call SDL_GetError() for details otherwise.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_CreatePatterns(CHI_Context *context, Uint32 width, Uint32 height,
                                                    const void *pixels, int pitch, SDL_PixelFormat format,
                                                    const CHI_PatternDesc *descs, Uint32 count, CHI_PatternID *out);
/**
 * Destroy patterns, all or nothing; a handle may appear only once. Obstacles that still use a pattern act as if they
 * had none (their plain opacity) and the debug check CHI_WARN_PATTERN_DESTROYED reports it; patterns also end with
 * their context.
 *
 * \returns true on success; false (nothing destroyed) for 0, a destroyed pattern or one of another context.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyPatterns(CHI_Context *context, const CHI_PatternID *ids, Uint32 count);
/**
 * Sample a pattern on the CPU as the shadows do: nearest texel, the fraction of u and v (in repeats, also negative)
 * picks the texel, v 0 is the bottom row. The ray has a height, so the pattern is read at (u, v).
 *
 * \param u, v position in repeats, finite.
 * \param out_alpha receives the alpha, [0, 1] (1 blocks the light).
 * \returns true on success.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SamplePattern(const CHI_Context *context, CHI_PatternID pattern, float u, float v,
                                                   float *out_alpha);

/**
 * Give an obstacle (a shape or a whole tile grid) a pattern; id 0 removes it. The pattern must be alive; a polygon
 * with a pattern has at most 64 corners (also when CHI_SetShape() replaces it). For a tile grid it applies to every
 * cell the pattern table of CHI_SetTilePatternTable() does not name. The shadow is redrawn around the obstacle in the
 * next frame; the opacity of the obstacle stays the multiplier.
 *
 * \returns true on success; false (nothing changed) for an invalid handle or pattern.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetObstaclePattern(CHI_Context *context, CHI_ObstacleID obstacle,
                                                        CHI_PatternID pattern);
/** Sets the patterns of `count` obstacles, all or nothing; an obstacle may appear only once. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetObstaclePatterns(CHI_Context *context, const CHI_ObstacleID *obstacles,
                                                         const CHI_PatternID *patterns, Uint32 count);
/**
 * Set the pattern table of a tile grid: `count` (at most 255) patterns, each alive or id 0 for none. The cells'
 * indices stay (CHI_SetTilePatternCells()); an index beyond the new table acts like none. Redraws the whole grid.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTilePatternTable(CHI_Context *context, CHI_ObstacleID grid,
                                                         const CHI_PatternID *table, Uint32 count);
/**
 * Set which table entry each cell of a rectangle uses: cells.w * cells.h bytes, row-major; 0 = the grid's own pattern
 * (CHI_SetObstaclePattern(), or none), k = table[k - 1]. An index above the table size is an error and changes
 * nothing. Only the cells' rectangle is redrawn. The indices are dropped when CHI_SetTileGrid() gives the grid
 * another size (columns or rows); table and grid pattern stay.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTilePatternCells(CHI_Context *context, CHI_ObstacleID grid, SDL_Rect cells,
                                                         const Uint8 *indices);

/**
 * Fill an animation desc with the defaults of a type; every field is filled, so the desc is valid for every type
 * (see CHI_AnimationType). An unknown type gives CHI_ANIMATION_PULSE.
 *
 * \param desc the desc to fill; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitAnimationDesc(CHI_AnimationDesc *desc, CHI_AnimationType type);

/**
 * Create a light animation. Lights refer to it through CHI_LightDesc::animation; it is evaluated on the CPU every
 * CHI_Render() from CHI_Frame::time (no clock, equal times give equal frames) and changes only the colour,
 * intensity and direction of each light, so it costs no GPU work.
 *
 * \param desc the desc; start from CHI_InitAnimationDesc(). Only read during the call.
 * \returns an animation handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_AnimationID SDLCALL CHI_CreateAnimation(CHI_Context *context, const CHI_AnimationDesc *desc);

/**
 * Replace an animation's desc; every light using it follows from the next CHI_Render(). Setting `start` to the
 * current time retriggers a one-shot envelope (an explosion).
 *
 * \returns true on success or false for an invalid handle or desc (nothing changes); call SDL_GetError().
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetAnimation(CHI_Context *context, CHI_AnimationID animation,
                                                  const CHI_AnimationDesc *desc);

/**
 * Read an animation's desc.
 *
 * \returns true on success or false for an invalid handle; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_GetAnimation(const CHI_Context *context, CHI_AnimationID animation,
                                                  CHI_AnimationDesc *out);

/**
 * Destroy a light animation. Fails while a light of the context still uses it (set the lights' animation to 0 or
 * destroy them first); animations also end with their context.
 *
 * \returns true on success or false for an invalid or used handle; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyAnimation(CHI_Context *context, CHI_AnimationID animation);

/**
 * What a light's animation does to it at `time`, exactly as CHI_Render() applies it (before `flicker`). A light
 * without animation gives intensity 1, colour (1, 1, 1) and rotation 0.
 *
 * \param time seconds, like CHI_Frame::time; must be finite.
 * \returns true on success or false for an invalid handle or argument; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SampleLightAnimation(const CHI_Context *context, CHI_LightID light, double time,
                                                          CHI_AnimationSample *out);


/**
 * A top-down projection: the camera position lands at the scene center and one world unit spans `zoom` scene
 * pixels.
 */
extern CHI_DECLSPEC CHI_Projection SDLCALL CHI_OrthoProjection(float camera_x, float camera_y, float zoom,
                                                               Uint32 scene_width, Uint32 scene_height);

/**
 * A 2:1 isometric (dimetric) projection.
 *
 * The camera's ground point (z = 0) lands at the scene center. One world unit along x spans (zoom, zoom / 2)
 * scene pixels, along y (-zoom, zoom / 2), and one unit of height (0, -zoom * height_scale).
 */
extern CHI_DECLSPEC CHI_Projection SDLCALL CHI_IsoProjection(float camera_x, float camera_y, float zoom,
                                                             float height_scale, Uint32 scene_width,
                                                             Uint32 scene_height);

/**
 * A GPU texture fed from CPU pixels, for software-rendered scenes.
 */
typedef struct CHI_StreamingTexture CHI_StreamingTexture;

/**
 * Create a streaming texture (SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM).
 *
 * The application owns the result and destroys it with
 * CHI_DestroyStreamingTexture(), before or after the context. If the context
 * is destroyed first, the texture loses its GPU resources and further updates
 * fail.
 *
 * \param context the context.
 * \param width width in pixels, non-zero.
 * \param height height in pixels, non-zero.
 * \returns a new streaming texture or NULL on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_StreamingTexture *SDLCALL CHI_CreateStreamingTexture(CHI_Context *context, Uint32 width,
                                                                             Uint32 height);

/**
 * Record an upload of CPU pixels into the streaming texture.
 *
 * The pixels are copied immediately; the buffer can be reused when the call
 * returns. Call this outside of any render, copy or compute pass, before the
 * CHI_Render() that uses the texture.
 *
 * \param texture the streaming texture.
 * \param cmdbuf a command buffer of the context's device.
 * \param pixels width * height pixels in SDL_PIXELFORMAT_RGBA32 byte order.
 * \param pitch bytes between the starts of two rows; at least width * 4.
 * \returns true on success or false on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_UploadStreamingTexture(CHI_StreamingTexture *texture,
                                                            SDL_GPUCommandBuffer *cmdbuf, const void *pixels,
                                                            int pitch);

/**
 * The GPU texture of a streaming texture, for use as CHI_Frame::scene or as a buffer.
 *
 * \returns the texture, or a zeroed CHI_Texture for NULL or a texture whose context is gone; call
 *          SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_Texture SDLCALL CHI_FromStream(const CHI_StreamingTexture *texture);

/**
 * Destroy a streaming texture.
 *
 * \param texture the texture; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_DestroyStreamingTexture(CHI_StreamingTexture *texture);

/* ---- Layers (E66): chiaro-owned scene buffers ----------------------------------------------------------------- */

/** The layers of a CHI_Layers object; bit values, combined for CHI_CreateRendererLayers() and friends. */
typedef enum CHI_LayerKind
{
    CHI_LAYER_SCENE = 1u << 0,     /**< The scene colour; always created. Cleared to opaque black. */
    CHI_LAYER_SURFACE = 1u << 1,   /**< Height and world normal (CHI_SceneBuffers::surface); cleared to 0. */
    CHI_LAYER_MATERIAL = 1u << 2,  /**< Detail normal and material (CHI_SceneBuffers::material); cleared to 0. */
    CHI_LAYER_GLOW = 1u << 3,      /**< Self-lighting (CHI_SceneBuffers::glow); cleared to 0. */
    CHI_LAYER_OCCLUSION = 1u << 4, /**< Sprite shadow casters (CHI_SceneBuffers::occlusion); cleared to 0. */
    CHI_LAYER_OVERLAY = 1u << 5,   /**< Unlit HUD drawn over the result (CHI_SceneBuffers::overlay); cleared to 0. */
    CHI_LAYER_MEDIUM = 1u << 6     /**< Density, height span and kind of medium (CHI_SceneBuffers::medium); cleared to 0
                                        (no medium). Drawn with CHI_DrawMedium(), CHI_MediumBlendMode(). */
} CHI_LayerKind;

#define CHI_LAYER_ALL 0x7Fu /**< Every layer kind. */

/**
 * Layers on an SDL_Renderer that uses the GPU driver on the context's device (SDL_CreateGPURenderer()).
 *
 * Every layer is a render-target SDL_Texture of width x height in SDL_PIXELFORMAT_RGBA32 (UNORM), so packed bytes stay
 * exact. Map layers (surface, material, glow, occlusion) use SDL_SCALEMODE_NEAREST and SDL_BLENDMODE_NONE; scene
 * and overlay SDL_SCALEMODE_LINEAR and SDL_BLENDMODE_BLEND. A renderer with the output colourspace
 * SDL_COLORSPACE_SRGB_LINEAR makes every 8-bit target sRGB: then surface and material layers fail with a message
 * naming the colourspace (use CHI_CreateGPULayers() or an SRGB renderer). The medium layer is a map layer too
 * (NEAREST, NONE) and packed like surface and material.
 *
 * \param context the context; the layers are usable only with it.
 * \param renderer a GPU renderer on the context's device.
 * \param width width in scene pixels, 1 ... 16384.
 * \param height height in scene pixels, 1 ... 16384.
 * \param kinds CHI_LayerKind bits; CHI_LAYER_SCENE is always added.
 * \returns the layers or NULL on failure; call SDL_GetError().
 */
extern CHI_DECLSPEC CHI_Layers *SDLCALL CHI_CreateRendererLayers(CHI_Context *context, SDL_Renderer *renderer,
                                                                 Uint32 width, Uint32 height, Uint32 kinds);

/**
 * Layers as SDL_GPU textures with SDL_GPU_TEXTUREUSAGE_COLOR_TARGET | SAMPLER, all SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM,
 * for programs that draw with SDL_GPU; CHI_GetLayerColorTargets() gives the render pass targets.
 */
extern CHI_DECLSPEC CHI_Layers *SDLCALL CHI_CreateGPULayers(CHI_Context *context, Uint32 width, Uint32 height,
                                                            Uint32 kinds);

/** Destroy layers and their textures; NULL is ignored. Call before the renderer (renderer layers) is destroyed. */
extern CHI_DECLSPEC void SDLCALL CHI_DestroyLayers(CHI_Layers *layers);

/** Recreate every layer at width x height (contents are lost). On failure the old layers stay. */
extern CHI_DECLSPEC bool SDLCALL CHI_ResizeLayers(CHI_Layers *layers, Uint32 width, Uint32 height);

/**
 * Renderer layers: remember the current render target, clear every layer to its empty value (CHI_LayerKind) and
 * make the scene layer the render target. GPU layers: an error (the clear is in CHI_GetLayerColorTargets()).
 */
extern CHI_DECLSPEC bool SDLCALL CHI_BeginLayers(CHI_Layers *layers);

/** Renderer layers: restore the render target that was set before CHI_BeginLayers(). */
extern CHI_DECLSPEC bool SDLCALL CHI_EndLayers(CHI_Layers *layers);

/** Renderer layers: make one layer the render target, to draw your own pass into it. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetLayerTarget(CHI_Layers *layers, CHI_LayerKind kind);

/** The SDL_Texture of a renderer layer; NULL for GPU layers or a kind that was not created. */
extern CHI_DECLSPEC SDL_Texture *SDLCALL CHI_GetLayerRendererTexture(const CHI_Layers *layers, CHI_LayerKind kind);

/** A layer as a CHI_Texture (CHI_FromRenderer() or CHI_FromGPU()); zeroed for a kind that was not created. */
extern CHI_DECLSPEC CHI_Texture SDLCALL CHI_GetLayerTexture(const CHI_Layers *layers, CHI_LayerKind kind);

/**
 * GPU layers: colour target infos for the created layers among `kinds`, in CHI_LayerKind bit order, with
 * SDL_GPU_LOADOP_CLEAR, the layer's empty value as clear colour and SDL_GPU_STOREOP_STORE.
 *
 * \returns the number of infos written (at most `max`), 0 on failure (renderer layers, NULL); call SDL_GetError().
 */
extern CHI_DECLSPEC Uint32 SDLCALL CHI_GetLayerColorTargets(const CHI_Layers *layers, Uint32 kinds,
                                                            SDL_GPUColorTargetInfo *out, Uint32 max);

/**
 * Create a polygon or circle obstacle owned by the context.
 *
 * Invalid shapes (for example a self-intersecting polygon) are rejected.
 *
 * \returns an obstacle handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_ObstacleID SDLCALL CHI_CreateShape(CHI_Context *context, const CHI_ShapeDesc *desc);

/**
 * Create a tile grid obstacle owned by the context.
 *
 * \returns an obstacle handle, or one with id 0 on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC CHI_ObstacleID SDLCALL CHI_CreateTileGrid(CHI_Context *context, const CHI_TileGridDesc *desc);

/**
 * Replace all parameters of an obstacle with a shape. Invalid descriptions leave the obstacle unchanged.
 *
 * \returns true on success or false on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetShape(CHI_Context *context, CHI_ObstacleID obstacle, const CHI_ShapeDesc *desc);

/**
 * Replace all parameters of an obstacle with a tile grid. Invalid descriptions leave the obstacle unchanged.
 *
 * Uploads the whole grid again; CHI_SetTileCells() and CHI_SetTileCellLevels() are cheaper for a few cells. With
 * CHI_OBSTACLE_COMPARE_CELLS in desc->flags a desc that differs from the stored grid only in cell bytes changes just
 * those cells (see the flag).
 *
 * The pattern assignment stays (grid pattern, table, and the per-cell indices of CHI_SetTilePatternCells()), except
 * that a grid with a different number of columns or rows loses its per-cell indices (table and grid pattern stay).
 *
 * \returns true on success or false on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTileGrid(CHI_Context *context, CHI_ObstacleID obstacle,
                                                 const CHI_TileGridDesc *desc);

/**
 * Change a rectangle of cells of a tile grid, e.g. a door that opens or a wall that falls, without sending the whole
 * grid again.
 *
 * Every non-NULL channel holds cells.w * cells.h bytes, row-major (row y of the rectangle at y * cells.w), with the
 * meaning and limits of the same channel in CHI_TileGridDesc; NULL leaves the channel unchanged. A channel the grid
 * was created without starts with its default (opacity 255, edges 0) in the other cells; `edges` needs an
 * edge_width > 0. The base levels stay: with base_levels, every non-zero `solid` value must lie above the cell's
 * base (to change top and base together use CHI_SetTileCellLevels()). Only the changed cells are uploaded, and the
 * shadow mask is redrawn around them only. The rest of the grid description (size, levels, edge width, common)
 * changes with CHI_SetTileGrid().
 *
 * \param cells the cells to change; must be non-empty and inside the grid.
 * \returns true on success or false (with nothing changed) for an invalid handle, rectangle or value; call
 *          SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTileCells(CHI_Context *context, CHI_ObstacleID grid, SDL_Rect cells,
                                                  const Uint8 *solid, const Uint8 *cell_opacity, const Uint8 *edges);

/**
 * Change the top and bottom levels of a rectangle of cells of a tile grid in one call, e.g. the upper half of a wall
 * that is blown away (top 12 -> 4, bottom 8 -> 0) or a bridge that is built over a street.
 *
 * `solid` and `base_levels` hold cells.w * cells.h bytes each, row-major, with the meaning of the same channels in
 * CHI_TileGridDesc; NULL leaves a channel unchanged. Both are checked together: in every cell with a non-zero top the
 * bottom (new or kept) must lie below the top (new or kept); empty cells take any bottom. A grid created without
 * base_levels gets the channel (0 in the other cells), which needs level_height > 0. Like CHI_SetTileCells() only the
 * changed cells are uploaded and the shadow mask is redrawn around them only; opacity and edges change with
 * CHI_SetTileCells(), pattern indices with CHI_SetTilePatternCells().
 *
 * \param cells the cells to change; must be non-empty and inside the grid.
 * \returns true on success (also with both channels NULL, which changes nothing) or false (with nothing changed) for
 *          an invalid handle, rectangle or value; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTileCellLevels(CHI_Context *context, CHI_ObstacleID grid, SDL_Rect cells,
                                                       const Uint8 *solid, const Uint8 *base_levels);

/**
 * Move and rotate an obstacle (world units, degrees counter-clockwise).
 *
 * Cheap for dynamic obstacles; for static ones it re-uploads all static geometry.
 *
 * \returns true on success or false on failure; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_MoveObstacle(CHI_Context *context, CHI_ObstacleID obstacle, float x, float y,
                                                  float rotation);

/**
 * Destroy an obstacle. The handle becomes invalid; obstacles also end with their context.
 *
 * \returns true on success or false for an invalid handle; call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyObstacle(CHI_Context *context, CHI_ObstacleID obstacle);

/* ---- Batches: one call for many lights or obstacles. All or nothing: every element is checked first, and one bad
 * element (or an unknown handle) changes nothing; the error names it, e.g. "Chiaro: descs[3]: ...". count 0 does
 * nothing and succeeds; the arrays may then be NULL. Same result as `count` single calls in order. */

/**
 * Creates `count` lights; out[i] receives the handle of descs[i]. `out` may be NULL when the handles are not needed
 * (lights that live as long as the context).
 */
extern CHI_DECLSPEC bool SDLCALL CHI_CreateLights(CHI_Context *context, const CHI_LightDesc *descs, Uint32 count,
                                                  CHI_LightID *out);
/** Replaces the descs of `count` lights. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetLights(CHI_Context *context, const CHI_LightID *ids,
                                               const CHI_LightDesc *descs, Uint32 count);
/** Moves `count` lights: x, y and height (z, or CHI_HEIGHT_AUTO) per light, as CHI_MoveLight(). */
extern CHI_DECLSPEC bool SDLCALL CHI_MoveLights(CHI_Context *context, const CHI_LightID *ids,
                                                const CHI_Vec3 *positions, Uint32 count);
/** Destroys `count` lights; a handle may appear only once. */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyLights(CHI_Context *context, const CHI_LightID *ids, Uint32 count);
/**
 * Lights for the next CHI_Render() only, without handles: replaces the previous list (count 0 clears it). For lights
 * that change every frame (projectiles, muzzle flashes, a game that rebuilds its light list): no create, update or
 * destroy, and no allocation once the pool has grown to the largest count. They are drawn after the persistent lights,
 * in list order; a stable order keeps the shadow cache warm. Validated all or nothing like the batches; at most 4096
 * per frame. A failed render keeps the list for the next attempt; a second render in the same frame (a screenshot
 * target) needs the list set again.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetFrameLights(CHI_Context *context, const CHI_LightDesc *descs, Uint32 count);
/**
 * Creates `count` shapes; out[i] receives the handle of descs[i]. `out` may be NULL when the handles are not needed
 * (static level geometry that lives as long as the context).
 */
extern CHI_DECLSPEC bool SDLCALL CHI_CreateShapes(CHI_Context *context, const CHI_ShapeDesc *descs, Uint32 count,
                                                  CHI_ObstacleID *out);
/** Replaces the descs of `count` obstacles with shapes. */
extern CHI_DECLSPEC bool SDLCALL CHI_SetShapes(CHI_Context *context, const CHI_ObstacleID *ids,
                                               const CHI_ShapeDesc *descs, Uint32 count);
/** Creates `count` tile grids; out[i] receives the handle of descs[i]; `out` may be NULL. */
extern CHI_DECLSPEC bool SDLCALL CHI_CreateTileGrids(CHI_Context *context, const CHI_TileGridDesc *descs,
                                                     Uint32 count, CHI_ObstacleID *out);
/** Replaces the descs of `count` obstacles with tile grids (each uploads its whole grid; see CHI_SetTileCells()). */
extern CHI_DECLSPEC bool SDLCALL CHI_SetTileGrids(CHI_Context *context, const CHI_ObstacleID *ids,
                                                  const CHI_TileGridDesc *descs, Uint32 count);
/** Moves and turns `count` obstacles (shapes or tile grids), as CHI_MoveObstacle(). */
extern CHI_DECLSPEC bool SDLCALL CHI_MoveObstacles(CHI_Context *context, const CHI_ObstacleID *ids,
                                                   const CHI_Pose *poses, Uint32 count);
/** Destroys `count` obstacles; a handle may appear only once. */
extern CHI_DECLSPEC bool SDLCALL CHI_DestroyObstacles(CHI_Context *context, const CHI_ObstacleID *ids, Uint32 count);

/* ---- Pixel encoders for the surface and material buffers ------------------------------------------------------
 * CPU helpers, usually called once per sprite at load time. They need no context and no GPU and are safe to call
 * from any thread. The C++ helpers in Chiaro.hpp (chiaro::EncodeNormal, chiaro::surface, chiaro::material) forward
 * to them. */

/**
 * Encode a normal of the upper hemisphere into the two bytes of the shared normal codec (octahedral fold of the
 * hemisphere onto a square), as the surface buffer (G, B) and the material buffer (R, G) store it.
 *
 * (128, 128) is exactly (0, 0, 1). Within one degree of the input; a normal below the horizon is clamped to z = 0.
 * Zero-length, non-finite or straight-down input gives the up normal.
 *
 * \param normal any non-zero vector (normalized here); NULL gives the up normal.
 * \param out receives the two bytes; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_EncodeNormal(const float normal[3], Uint8 out[2]);

/**
 * Decode two bytes of the shared normal codec, as the library reads them.
 *
 * \param out receives a unit vector; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_DecodeNormal(Uint8 x, Uint8 y, float out[3]);

/**
 * A material (E65): how strongly and how sharply a pixel reflects the lights. Fill it from a preset
 * (CHI_GetMaterialPreset()) or by hand; encode with CHI_MaterialPixel() or CHI_MaterialColor().
 *
 * Quantization: the material buffer stores specular in 8 steps (0..7) and gloss in 16 (0..15). Step k of specular
 * covers [(k - 0.5) / 7, (k + 0.5) / 7): round half up; values outside [0, 1] are clamped, NaN is 0. Gloss
 * likewise with 15. The byte layout is in Chiaro_bytes.h (expert, not needed for normal use).
 */
typedef struct CHI_Material
{
    float specular; /**< Highlight strength [0, 1]; 0 = matte. */
    float gloss;    /**< [0, 1]: 0 broad (Blinn-Phong exponent 2) ... 1 mirror-sharp (256); exponent
                         2^(1 + 7 * step / 15) of the quantized step. */
    Uint32 flags;   /**< CHI_MATERIAL_METAL, CHI_MATERIAL_WET; other bits are reserved and ignored by the encoders.
                         Default 0. */
} CHI_Material;

#define CHI_MATERIAL_METAL (1u << 0) /**< CHI_Material::flags: the highlight takes the scene colour. */
#define CHI_MATERIAL_WET   (1u << 1) /**< CHI_Material::flags: wet (paving, puddles). Only wet pixels get the
                                          streak of CHI_MaterialSettings::wetness; dry glossy pixels (glass roofs)
                                          keep a round highlight. Encoded in the material A byte (Chiaro_bytes.h). */

/** Material presets; (specular, gloss) in the comments. */
typedef enum CHI_MaterialPreset
{
    CHI_MATERIAL_MATTE = 0,          /**< 0, 0: cloth, earth, plaster. */
    CHI_MATERIAL_SATIN = 1,          /**< 0.3, 0.4: painted wood, skin. */
    CHI_MATERIAL_PLASTIC = 2,        /**< 0.6, 0.6. */
    CHI_MATERIAL_GLASS = 3,          /**< 0.9, 0.95: windows. */
    CHI_MATERIAL_METAL_DULL = 4,     /**< 0.6, 0.5, metal. */
    CHI_MATERIAL_METAL_POLISHED = 5, /**< 1, 0.9, metal. */
    CHI_MATERIAL_ASPHALT_DRY = 6,    /**< 0.15, 0.3. */
    CHI_MATERIAL_ASPHALT_WET = 7,    /**< 0.55, 1, wet (bytes: specular 4, gloss 15; under the energy
                                          normalization at wetness 0.8 as bright as 0.3's (1.75, 0, 15)). */
    CHI_MATERIAL_PUDDLE = 8,         /**< 1, 1, wet. */
    CHI_MATERIAL_PRESET_COUNT = 9
} CHI_MaterialPreset;

/**
 * The material of a preset.
 *
 * \returns the preset, or the matte material with the SDL error set for an unknown value.
 */
extern CHI_DECLSPEC CHI_Material SDLCALL CHI_GetMaterialPreset(CHI_MaterialPreset preset);

/* Pixel encoders (E65): static inline here, so a call per pixel costs nothing; programs that load the library
   at run time get the same code through CHI_Api::MaterialPixel ... SurfaceColor. A Uint32 pixel is in
   SDL_PIXELFORMAT_RGBA32 byte order (R first in memory) on any CPU. */

/** Internal: four bytes as one SDL_PIXELFORMAT_RGBA32 pixel. */
static SDL_INLINE Uint32 CHI_PackRGBA_(Uint8 r, Uint8 g, Uint8 b, Uint8 a)
{
#if SDL_BYTEORDER == SDL_BIG_ENDIAN
    return ((Uint32)r << 24) | ((Uint32)g << 16) | ((Uint32)b << 8) | (Uint32)a;
#else
    return (Uint32)r | ((Uint32)g << 8) | ((Uint32)b << 16) | ((Uint32)a << 24);
#endif
}

/** Internal: a value in [0, 1] as a step 0 ... steps, round half up; NaN is 0. */
static SDL_INLINE unsigned CHI_QuantizeUnit_(float v, unsigned steps)
{
    if (!(v > 0.0f)) {
        return 0u;
    }
    if (v >= 1.0f) {
        return steps;
    }
    return (unsigned)(v * (float)steps + 0.5f);
}

/** Internal: the normal codec of CHI_EncodeNormal() (bit-identical) into two bytes. */
static SDL_INLINE void CHI_NormalBytes_(float x, float y, float z, Uint8 *out)
{
    float len, sum, px, py;
    long qx, qy;
    out[0] = out[1] = 128;
    len = SDL_sqrtf(x * x + y * y + z * z);
    if (!(len > 0.0f) || !(len <= 3.402823466e+38f)) {
        return; /* zero, NaN or infinite: up */
    }
    x /= len;
    y /= len;
    z /= len;
    if (z < 0.0f) {
        z = 0.0f;
    }
    sum = SDL_fabsf(x) + SDL_fabsf(y) + z;
    if (!(sum > 0.0f)) {
        return;
    }
    px = x / sum;
    py = y / sum;
    qx = SDL_lroundf((px + py) * 127.0f) + 128;
    qy = SDL_lroundf((px - py) * 127.0f) + 128;
    out[0] = (Uint8)(qx < 1 ? 1 : (qx > 255 ? 255 : qx));
    out[1] = (Uint8)(qy < 1 ? 1 : (qy > 255 ? 255 : qy));
}

/** Internal: the B byte of a material pixel. */
static SDL_INLINE Uint8 CHI_MaterialByte_(CHI_Material m)
{
    return (Uint8)((CHI_QuantizeUnit_(m.specular, 7u) << 5) | ((m.flags & CHI_MATERIAL_METAL) ? 0x10u : 0u) |
                   CHI_QuantizeUnit_(m.gloss, 15u));
}

/** Internal: the R byte of a surface pixel, round(height / step) clamped to 0 ... 255; NaN is 0. */
static SDL_INLINE Uint8 CHI_HeightByte_(float height, float height_step)
{
    float q = SDL_roundf(height / height_step);
    return (Uint8)(q > 0.0f ? (q < 255.0f ? q : 255.0f) : 0.0f);
}

/**
 * One material buffer pixel (CHI_SceneBuffers::material): R, G the detail normal, B the quantized material, A 255
 * (dry) or 224 (CHI_MATERIAL_WET).
 *
 * \param material the material (CHI_GetMaterialPreset() or by hand).
 * \param normal three floats, detail normal in tangent space (x screen-right, y screen-up, z out of the surface),
 *               normalized here; NULL is flat.
 * \returns the pixel in SDL_PIXELFORMAT_RGBA32 byte order.
 */
static SDL_INLINE Uint32 CHI_MaterialPixel(CHI_Material material, const float *normal)
{
    Uint8 n[2] = {128, 128};
    if (normal) {
        CHI_NormalBytes_(normal[0], normal[1], normal[2], n);
    }
    return CHI_PackRGBA_(n[0], n[1], CHI_MaterialByte_(material), (material.flags & CHI_MATERIAL_WET) ? 224 : 255);
}

/**
 * One surface buffer pixel (CHI_SceneBuffers::surface): R the height in steps, G, B the world-space normal, A 255.
 *
 * \param height world units above the ground; rounded to whole steps and clamped to 0 ... 255 steps.
 * \param height_step world units per step, CHI_SurfaceSettings::height_step (> 0).
 * \param normal world-space normal, normalized here; (0, 0, 0) is up.
 * \returns the pixel in SDL_PIXELFORMAT_RGBA32 byte order.
 */
static SDL_INLINE Uint32 CHI_SurfacePixel(float height, float height_step, CHI_Vec3 normal)
{
    Uint8 n[2];
    CHI_NormalBytes_(normal.x, normal.y, normal.z, n);
    return CHI_PackRGBA_(CHI_HeightByte_(height, height_step), n[0], n[1], 255);
}

/** CHI_MaterialPixel() with a flat normal as a vertex colour (bytes / 255) for SDL_RenderGeometry(). */
static SDL_INLINE SDL_FColor CHI_MaterialColor(CHI_Material material)
{
    SDL_FColor c;
    c.r = 128.0f / 255.0f;
    c.g = 128.0f / 255.0f;
    c.b = (float)CHI_MaterialByte_(material) / 255.0f;
    c.a = (material.flags & CHI_MATERIAL_WET) ? 224.0f / 255.0f : 1.0f;
    return c;
}

/**
 * CHI_SurfacePixel() as a vertex colour (bytes / 255) for SDL_RenderGeometry(). Height is linear across a planar
 * face, so one colour per vertex encodes a wall or a roof when drawn into an UNORM target.
 */
static SDL_INLINE SDL_FColor CHI_SurfaceColor(float height, float height_step, CHI_Vec3 normal)
{
    SDL_FColor c;
    Uint8 n[2];
    CHI_NormalBytes_(normal.x, normal.y, normal.z, n);
    c.r = (float)CHI_HeightByte_(height, height_step) / 255.0f;
    c.g = (float)n[0] / 255.0f;
    c.b = (float)n[1] / 255.0f;
    c.a = 1.0f;
    return c;
}

/**
 * One medium buffer pixel (CHI_SceneBuffers::medium): R the top edge, G 255 - the bottom edge, B the kind of
 * medium * 16, A the density.
 *
 * \param density 0 ... 1, clamped (NaN is 0); CHI_MediumDraw::density.
 * \param bottom lower edge in world units, rounded to whole steps and clamped to 0 ... 255 steps (NaN is 0).
 * \param top upper edge in world units, rounded and clamped like `bottom`.
 * \param medium entry of the media table, below CHI_MEDIUM_COUNT; anything else gives 0 and an error.
 * \param height_step world units per step, CHI_Settings::medium_height_step (> 0, the context's resolved value).
 * \returns the pixel in SDL_PIXELFORMAT_RGBA32 byte order, or 0 for an invalid `medium`; call SDL_GetError().
 */
static SDL_INLINE Uint32 CHI_EncodeMediumPixel(float density, float bottom, float top, Uint32 medium,
                                               float height_step)
{
    if (medium >= CHI_MEDIUM_COUNT) {
        SDL_SetError("Chiaro: CHI_EncodeMediumPixel: medium %u must be below CHI_MEDIUM_COUNT (%u)", (unsigned)medium,
                     (unsigned)CHI_MEDIUM_COUNT);
        return 0u;
    }
    return CHI_PackRGBA_(CHI_HeightByte_(top, height_step), (Uint8)(255u - CHI_HeightByte_(bottom, height_step)),
                         (Uint8)(medium * 16u), (Uint8)CHI_QuantizeUnit_(density, 255u));
}

/**
 * The blend mode of medium sources: SDL_ComposeCustomBlendMode() with ONE, ONE and SDL_BLENDOPERATION_MAXIMUM for
 * the colour (heights and kind) and ONE, ONE and SDL_BLENDOPERATION_ADD for alpha (density; the UNORM target
 * saturates the sum at 1). CHI_DrawMedium() sets it itself. A program that draws its own particles into the
 * medium layer with an SDL_Renderer sets it on its source textures (SDL_SetTextureBlendMode()) or as the draw blend
 * mode of untextured geometry; the blend mode of the layer texture does not act while drawing into it.
 */
static SDL_INLINE SDL_BlendMode CHI_MediumBlendMode(void)
{
    return SDL_ComposeCustomBlendMode(SDL_BLENDFACTOR_ONE, SDL_BLENDFACTOR_ONE, SDL_BLENDOPERATION_MAXIMUM,
                                      SDL_BLENDFACTOR_ONE, SDL_BLENDFACTOR_ONE, SDL_BLENDOPERATION_ADD);
}

/** Bits of CHI_NormalMapOptions::flags. */
#define CHI_NORMALMAP_GREEN_DOWN 1u /**< the normal map has y pointing down (DirectX style) */
#define CHI_NORMALMAP_FLIP_X     2u /**< mirror the pixels horizontally and negate x */
#define CHI_NORMALMAP_FLIP_Y     4u /**< mirror the pixels vertically and negate y */

/**
 * How CHI_ConvertNormalMap() turns a normal map into material pixels. Initialize with CHI_InitNormalMapOptions().
 *
 * The maps hold one byte per pixel, width * height, tightly packed, in source orientation like the normal map.
 */
typedef struct CHI_NormalMapOptions
{
    Uint32 flags;               /**< CHI_NORMALMAP_* bits; other bits are rejected. Default 0. */
    CHI_Material material;      /**< Constant material. Default CHI_MATERIAL_MATTE. */
    const Uint8 *specular_map;  /**< Optional: 0..255 mapped linearly to the 8 specular steps; replaces
                                     material.specular. */
    const Uint8 *gloss_map;     /**< Optional: 0..255 mapped linearly to the 16 gloss steps; replaces material.gloss. */
    const Uint8 *metal_map;     /**< Optional: metal from 128 upwards; replaces CHI_MATERIAL_METAL. */
    const Uint8 *alpha_rgba;    /**< Optional alpha source, width x height RGBA in source orientation (e.g. the colour sprite);
                                     NULL takes the alpha of the normal map. */
    int alpha_pitch;            /**< Bytes per row of alpha_rgba, >= width * 4. */
} CHI_NormalMapOptions;

/**
 * Fill normal map options with the defaults: no flags, CHI_MATERIAL_MATTE, no maps, no alpha source.
 *
 * \param options the options to fill; NULL is ignored.
 */
extern CHI_DECLSPEC void SDLCALL CHI_InitNormalMapOptions(CHI_NormalMapOptions *options);

/**
 * Convert an ordinary RGBA normal map (`rgb / 255 * 2 - 1`, bytes centred on 128, so (128, 128, 255) is exactly
 * flat) into material buffer pixels (CHI_MaterialPixel()).
 *
 * Pixels whose alpha (from options->alpha_rgba or the normal map) is below 128 become (0, 0, 0, 0), all others get
 * A = 255, so sprite edges are never blended. Flips apply to the output; the inputs stay in source orientation.
 *
 * \param normal_rgba width x height RGBA pixels.
 * \param width width in pixels, 1 ... 65536.
 * \param height height in pixels, 1 ... 65536.
 * \param pitch bytes per row of normal_rgba, >= width * 4.
 * \param options NULL for the defaults (CHI_InitNormalMapOptions()).
 * \param out_rgba receives width * height * 4 bytes, tightly packed.
 * \returns true on success or false on invalid input (nothing is written); call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_ConvertNormalMap(const Uint8 *normal_rgba, Uint32 width, Uint32 height,
                                                      int pitch, const CHI_NormalMapOptions *options, Uint8 *out_rgba);

/* ---- Sprites (E67): colour and maps drawn together ------------------------------------------------------------ */

/** Bits of CHI_SpriteDesc::flags. */
#define CHI_SPRITE_GREEN_DOWN   (1u << 0) /**< the normal map has y pointing down (DirectX style) */
#define CHI_SPRITE_STANDING     (1u << 1) /**< writes a surface entry: an upright face toward the viewer (scene +y),
                                               height rising from the bottom edge; needs CHI_LAYER_SURFACE */
#define CHI_SPRITE_CASTS_SHADOW (1u << 2) /**< writes its alpha shape into the occlusion layer; needs
                                               CHI_LAYER_OCCLUSION */

/**
 * What a sprite is made of. Initialize with CHI_InitSpriteDesc(). The surfaces are read during CHI_CreateSprite()
 * only and may be freed afterwards; any SDL pixel format, all of the size of `color`.
 */
typedef struct CHI_SpriteDesc
{
    SDL_Surface *color;        /**< Required. The colour, drawn into the scene layer with SDL_BLENDMODE_BLEND. */
    SDL_Surface *normal_map;   /**< Optional. RGB = n * 0.5 + 0.5, green up unless CHI_SPRITE_GREEN_DOWN; needs
                                    CHI_LAYER_MATERIAL. Default NULL. */
    SDL_Surface *specular_map; /**< Optional greyscale (R is read): scales material.specular per pixel, 255 = 1.
                                    Default NULL. */
    CHI_Material material;     /**< Constant material. Default CHI_MATERIAL_MATTE. A sprite without normal map gets a
                                    material entry (flat normal) only when the material is not matte or a specular
                                    map is given; otherwise it writes no material texels. */
    Uint32 flags;              /**< CHI_SPRITE_* bits; other bits are rejected. Default 0. */
    float height;              /**< CHI_SPRITE_STANDING only: world units the sprite's full pixel height stands for,
                                    >= 0; 0 = its pixel height. Default 0. */
} CHI_SpriteDesc;

/** A sprite: textures for the colour and each map, owned by the layers it was created with. */
typedef struct CHI_Sprite CHI_Sprite;

/** One draw of CHI_DrawSprites(). */
typedef struct CHI_SpriteDraw
{
    CHI_Sprite *sprite; /**< Required; created with the layers it is drawn into. */
    SDL_FRect src;      /**< Part of the sprite in sprite pixels; w or h <= 0 = the whole sprite. */
    SDL_FRect dst;      /**< Where it goes, in scene pixels. */
    Uint32 flip;        /**< SDL_FlipMode bits. Mirrored normals are converted at create time, so flips stay exact. */
} CHI_SpriteDraw;

/** Fill a sprite desc with the defaults: no surfaces, CHI_MATERIAL_MATTE, no flags, height 0. NULL is ignored. */
extern CHI_DECLSPEC void SDLCALL CHI_InitSpriteDesc(CHI_SpriteDesc *desc);

/**
 * Create a sprite for `layers`: converts the maps once (CHI_ConvertNormalMap(), with the colour's alpha as the
 * shape) and uploads them once. A map whose layer the layers lack is an error naming the layer. Renderer layers
 * get SDL_Textures on their renderer (maps nearest), GPU layers get SDL_GPU textures with
 * SDL_GPU_TEXTUREUSAGE_SAMPLER (draw them yourself, CHI_GetSpriteTexture()). STANDING heights use the context's
 * CHI_SurfaceSettings::height_step at create time.
 *
 * \returns the sprite or NULL on failure; call SDL_GetError(). Freed with CHI_DestroySprite() or its layers.
 */
extern CHI_DECLSPEC CHI_Sprite *SDLCALL CHI_CreateSprite(CHI_Layers *layers, const CHI_SpriteDesc *desc);

/** Destroy a sprite; NULL is ignored. Sprites still alive are destroyed with their layers. */
extern CHI_DECLSPEC void SDLCALL CHI_DestroySprite(CHI_Sprite *sprite);

/**
 * Renderer layers: draw the colour into the scene layer and each map into its layer, same rect (nearest for maps),
 * then restore the render target that was set before the call.
 *
 * \param src part of the sprite in sprite pixels; NULL = the whole sprite.
 * \param dst where it goes in scene pixels; NULL = the whole layer.
 * \param flip SDL_FlipMode bits.
 * \returns false on failure (GPU layers, a sprite of other layers); call SDL_GetError().
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawSprite(CHI_Layers *layers, CHI_Sprite *sprite, const SDL_FRect *src,
                                                const SDL_FRect *dst, Uint32 flip);

/**
 * Batch form of CHI_DrawSprite(): the same image as `count` single draws, but the render target changes at most
 * once per layer (all colours in order, then each map layer in order). All draws are validated first; one invalid
 * draw draws nothing and the error names its index. count 0 succeeds with draws NULL.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawSprites(CHI_Layers *layers, const CHI_SpriteDraw *draws, Uint32 count);

/**
 * The texture of one part of a sprite: CHI_LAYER_SCENE the colour, CHI_LAYER_MATERIAL / SURFACE / OCCLUSION the
 * converted map (unflipped). Renderer layers give CHI_FromRenderer() textures, GPU layers CHI_FromGPU() textures in
 * SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM. Zeroed for a part the sprite does not have.
 */
extern CHI_DECLSPEC CHI_Texture SDLCALL CHI_GetSpriteTexture(const CHI_Sprite *sprite, CHI_LayerKind kind);

/* ---- Surface drawing helpers (E68): geometry into the surface layer --------------------------------------------
 * Between CHI_BeginLayers() and CHI_EndLayers() every helper call is queued in call order and the queue is drawn as
 * one draw call (E81): mix boxes, walls, floors and quads in painter's order (far first) at the cost of a batch.
 * The queue is drawn before anything else writes the surface layer (CHI_SetLayerTarget(), sprites with a surface
 * map, CHI_GetLayerRendererTexture() of the surface layer) and at CHI_EndLayers(), whose result reports a drawing
 * failure. Outside Begin/End each call draws at once. The render target is never changed by a helper. */

/** An upright box of CHI_DrawSurfaceBoxes() and CHI_BuildSurfaceGeometry(), axis-aligned in world units. */
typedef struct CHI_SurfaceBox
{
    float x, y;   /**< Centre of the footprint. */
    float width;  /**< Extent along world x, > 0. */
    float depth;  /**< Extent along world y, > 0. */
    float height; /**< Top above the ground (the box stands on z = 0), >= 0. */
} CHI_SurfaceBox;

/**
 * Set the projection the surface helpers draw with (world units to layer pixels); NULL = the identity. It is also
 * the frame's projection when CHI_Frame::layers is these layers and CHI_Frame::projection is NULL.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_SetLayerProjection(CHI_Layers *layers, const CHI_Projection *projection);

/**
 * Renderer layers with CHI_LAYER_SURFACE: draw the faces of a box that face the viewer (scene +y) plus its roof
 * into the surface layer, with the exact height and normal per pixel (CHI_SurfacePixel(), the context's
 * height_step); queued between Begin and End (see above). Centred at x, y; width along world x, depth along y.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawSurfaceBox(CHI_Layers *layers, float x, float y, float width, float depth,
                                                    float height);

/** Batch form of CHI_DrawSurfaceBox(): the same pixels, in array order. All boxes are validated first. */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawSurfaceBoxes(CHI_Layers *layers, const CHI_SurfaceBox *boxes, Uint32 count);

/**
 * A vertical wall on the foot line a-b (x, y in world units, z the foot height at each end) up to `top`, normal
 * horizontal and perpendicular to a-b on the viewer's side. top must be >= a.z and b.z, a and b distinct.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawSurfaceWall(CHI_Layers *layers, CHI_Vec3 a, CHI_Vec3 b, float top);

/** A flat convex polygon at `height`, normal up; `xy` holds count (>= 3) x, y pairs in world units. */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawSurfaceFloor(CHI_Layers *layers, const float *xy, Uint32 count,
                                                      float height);

/**
 * Any planar quad (world units, z = height >= 0). The normal follows the winding: corners counter-clockwise seen
 * from the side the normal points to. Quads that are not planar (more than 1 % of their size) are rejected.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawSurfaceQuad(CHI_Layers *layers, const CHI_Vec3 corners[4]);

/**
 * The geometry of CHI_DrawSurfaceBoxes() for programs with their own pipeline (GPU layers): positions in layer
 * pixels, colours = the encoded surface pixel (draw unblended, no texture). At most 3 quads per box; each quad is
 * 4 vertices and 6 indices (0 1 2 0 2 3, offset by the quad's first vertex).
 *
 * \param projection NULL = the identity.
 * \param height_step CHI_SurfaceSettings::height_step, > 0.
 * \param vertices receives 4 * quads vertices; may be NULL when max_quads is 0.
 * \param indices receives 6 * quads indices; may be NULL when max_quads is 0.
 * \param max_quads capacity of the arrays in quads.
 * \param out_quads receives the number of quads needed (also when they do not fit).
 * \returns false when the quads do not fit (nothing written) or on invalid input; call SDL_GetError().
 */
extern CHI_DECLSPEC bool SDLCALL CHI_BuildSurfaceGeometry(const CHI_Projection *projection, float height_step,
                                                          const CHI_SurfaceBox *boxes, Uint32 count,
                                                          SDL_Vertex *vertices, int *indices, Uint32 max_quads,
                                                          Uint32 *out_quads);

/* ---- Medium drawing: clouds into the medium layer --------------------------------------------------------------
 * Renderer layers: between CHI_BeginLayers() and CHI_EndLayers() the draws are queued in call order and drawn at
 * CHI_EndLayers() (and before CHI_SetLayerTarget() of the medium layer hands it over), like the surface helpers
 * (E81). GPU layers: Chiaro records and submits its own pass at once, on top of the clear of the
 * CHI_GetLayerColorTargets() pass of this frame, so submit that command buffer first. Both use CHI_MediumBlendMode()
 * (heights and kind MAX, density added), which makes the order irrelevant. Neither changes the render target of
 * the application. */

/** One cloud of CHI_DrawMedium() and CHI_DrawMediums(). */
typedef struct CHI_MediumDraw
{
    CHI_Texture *texture; /**< Shape of the cloud as a volume: at shape alpha a the density is `density` * a and
                               the slab shrinks toward its middle (bottom + top) / 2 to the share
                               sqrt(1 - (1 - a)^2) of its thickness, so a round puff is round in height too
                               (alpha = 1 - r over the radius r = 0 ... 1 gives a spherical slab); where a is 0
                               or the slab, rounded to height steps, has no step left nothing is drawn. NULL is
                               the full rectangle at constant thickness. Renderer layers take a CHI_FromRenderer()
                               texture of the layers' renderer (queued: keep the SDL_Texture alive until
                               CHI_EndLayers(); its blend mode is set to
                               CHI_MediumBlendMode() while it is drawn), GPU layers a CHI_FromGPU() texture with
                               SDL_GPU_TEXTUREUSAGE_SAMPLER, sampled linearly. The colour is ignored. */
    SDL_FRect rect;       /**< Where the cloud is, in scene pixels; w, h >= 0. */
    float density;        /**< 0 ... 1; the value of the cloud before the shape (CHI_EncodeMediumPixel()). Densities
                               of overlapping clouds add up (saturating at 1 = the medium's extinction); a
                               particle of a puff cloud typically has 0.05 ... 0.3. */
    float bottom, top;    /**< Lower and upper edge in world units, >= 0 and finite, in the middle of a shaped
                               cloud; rounded to steps of CHI_Settings::medium_height_step (resolved by the
                               context), 255 steps at most. */
    Uint32 medium;        /**< Entry of the media table, below CHI_MEDIUM_COUNT. */
} CHI_MediumDraw;

/**
 * Draw one cloud into the medium layer (CHI_LAYER_MEDIUM) with CHI_MediumBlendMode(): where clouds overlap their
 * densities add up (saturating at 1) and the wider height span and the higher kind of medium win.
 *
 * \param layers layers created with CHI_LAYER_MEDIUM.
 * \param draw the cloud.
 * \returns false when called outside the window above (renderer layers outside CHI_BeginLayers() and
 *          CHI_EndLayers(), GPU layers before CHI_GetLayerColorTargets() of this frame), when the layers have no
 *          medium layer, or for an invalid cloud; the error names the field. Nothing is drawn then.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawMedium(CHI_Layers *layers, const CHI_MediumDraw *draw);

/** Batch form of CHI_DrawMedium(): the same pixels; all clouds are validated first. */
extern CHI_DECLSPEC bool SDLCALL CHI_DrawMediums(CHI_Layers *layers, const CHI_MediumDraw *draws, Uint32 count);

/**
 * Fill `draw` with a cloud placed in the world (E112): a disc of `radius` around the ground point (x, y), between
 * the heights `bottom` and `top`. `rect` is the bounding box of that disc projected at the middle height
 * m = (bottom + top) / 2: centred on the scene point of (x, y, m), half width radius * sqrt(x_axis[0]^2 +
 * y_axis[0]^2), half height radius * sqrt(x_axis[1]^2 + y_axis[1]^2). Top-down that is a square of 2 * radius
 * world units; in CHI_IsoProjection() a box twice as wide as high. The medium stage places a layer pixel at the
 * middle height of its slab, so the cloud lands on the disc in the world. No context, no validation:
 * CHI_DrawMedium() checks the result and names the field (bottom must be >= 0).
 *
 * \param draw the cloud to fill.
 * \param projection the projection in use: CHI_Frame::projection, or the layers' projection (CHI_SetLayerProjection())
 *                   if that is NULL. NULL here is the identity, not the layers' projection.
 * \param x, y centre on the ground, world units.
 * \param radius ground radius, world units, >= 0.
 * \param bottom, top lower and upper edge, world units (CHI_MediumDraw::bottom, top).
 * \param density CHI_MediumDraw::density.
 * \param medium CHI_MediumDraw::medium.
 * \param shape CHI_MediumDraw::texture; NULL is the full rectangle.
 * \returns `draw` (NULL when `draw` is NULL).
 */
extern CHI_DECLSPEC CHI_MediumDraw *SDLCALL CHI_MediumCloud(CHI_MediumDraw *draw, const CHI_Projection *projection,
                                                            float x, float y, float radius, float bottom, float top,
                                                            float density, Uint32 medium, CHI_Texture *shape);

/* ---- Surface sprites: the surface map of a pre-drawn sprite (load time, CPU) ----------------------------------- */

/** Kinds of face of CHI_SurfaceFace. */
typedef enum CHI_FaceKind
{
    CHI_FACE_FLAT = 0,    /**< Flat at `height`, normal up: floors, roofs. */
    CHI_FACE_FACADE = 1,  /**< Vertical, facing `azimuth`; height measured from the foot line. */
    CHI_FACE_STANDING = 2 /**< Vertical, facing the viewer (the world direction the projection maps onto scene +y):
                               figures, posts; height measured from the foot line. */
} CHI_FaceKind;

/** One face of a sprite for CHI_EncodeSurfaceSprite(). */
typedef struct CHI_SurfaceFace
{
    CHI_FaceKind kind; /**< Kind of face. */
    float height;      /**< CHI_FACE_FLAT: world units above the ground, >= 0. */
    float azimuth;     /**< CHI_FACE_FACADE: degrees counter-clockwise from world +x of the direction the facade faces
                            (its normal), finite. */
} CHI_SurfaceFace;

/**
 * The alpha shape of a sprite and the line where its vertical faces meet the ground, in sprite pixels.
 *
 * Bindings: x64 40 bytes (`width` at 8), x86 32 (`width` at 4).
 */
typedef struct CHI_SpriteShape
{
    const Uint8 *rgba; /**< Required. RGBA pixels (any order with A last); alpha < 128 is outside the sprite. */
    Uint32 width;      /**< Pixels, > 0. */
    Uint32 height;     /**< Pixels, > 0. */
    int pitch;         /**< Bytes per row, >= width * 4. */
    float foot_x0, foot_y0; /**< Start of the foot line (sprite pixels). */
    float foot_x1, foot_y1; /**< End of the foot line; vertical faces rise from it along the projection's -z_axis. */
} CHI_SpriteShape;

/**
 * Encode the surface map of a sprite (CHI_SceneBuffers::surface pixels, CHI_SurfacePixel()) from its alpha shape,
 * once at load time: a building with two facades and a roof, a standing figure. The sprite is assumed to map 1:1
 * to scene pixels under `projection`; encode again after a zoom change. Simple upright figures need no call:
 * CHI_SPRITE_STANDING sprites do this themselves.
 *
 * \param shape the alpha shape and foot line.
 * \param faces `face_count` faces, >= 1.
 * \param face_ids NULL: every pixel inside the shape is faces[0]; otherwise width * height bytes, row-major, the
 *                 index into `faces` per pixel, 255 for no entry.
 * \param projection the scene projection (its z_axis turns pixel offsets into heights); NULL = the identity, in
 *                   which vertical faces have height 0.
 * \param height_step CHI_SurfaceSettings::height_step, > 0.
 * \param out_rgba receives width * height * 4 bytes, tightly packed; pixels outside the shape or with id 255 get
 *                 (0, 0, 0, 0).
 * \returns true on success or false on invalid input (nothing is written); call SDL_GetError() for details.
 */
extern CHI_DECLSPEC bool SDLCALL CHI_EncodeSurfaceSprite(const CHI_SpriteShape *shape, const CHI_SurfaceFace *faces,
                                                         Uint32 face_count, const Uint8 *face_ids,
                                                         const CHI_Projection *projection, float height_step,
                                                         Uint8 *out_rgba);

/**
 * All functions of this header as one table, for programs that load the library at run time (see
 * Chiaro_dynload.h). Fields follow the order of the declarations above (header-inline helpers included).
 */
typedef struct CHI_Api
{
    int version; /**< CHI_VERSION of the library. */
    int (SDLCALL *GetVersion)(void);
    CHI_Color (SDLCALL *RGB)(Uint32 srgb_hex);                 /**< CHI_RGB() */
    CHI_Color (SDLCALL *Kelvin)(float kelvin, float scale);    /**< CHI_Kelvin() */
    CHI_Texture (SDLCALL *FromRenderer)(SDL_Texture *texture);
    CHI_Texture (SDLCALL *FromGPU)(SDL_GPUTexture *texture, SDL_GPUTextureFormat format, Uint32 width, Uint32 height);
    CHI_Texture (SDLCALL *FromSwapchain)(SDL_GPUDevice *device, SDL_Window *window, SDL_GPUTexture *swapchain, Uint32 width, Uint32 height);
    CHI_Context * (SDLCALL *CreateContext)(SDL_GPUDevice *device, int header_version);
    void (SDLCALL *DestroyContext)(CHI_Context *context);
    void (SDLCALL *GetDefaultSettings)(CHI_Settings *out);
    bool (SDLCALL *GetSettings)(const CHI_Context *context, CHI_Settings *out);
    bool (SDLCALL *SetSettings)(CHI_Context *context, const CHI_Settings *settings);
    bool (SDLCALL *SetAmbient)(CHI_Context *context, CHI_Color ambient);
    bool (SDLCALL *SetExposure)(CHI_Context *context, float ev);
    bool (SDLCALL *SetQuality)(CHI_Context *context, CHI_Quality quality);
    bool (SDLCALL *SetTonemap)(CHI_Context *context, CHI_Tonemap tonemap);
    bool (SDLCALL *SetBloom)(CHI_Context *context, float intensity);
    bool (SDLCALL *SetHeightStep)(CHI_Context *context, float world_units);
    bool (SDLCALL *SetWetness)(CHI_Context *context, float wetness);
    bool (SDLCALL *SetDebugChecks)(CHI_Context *context, Uint32 checks);
    bool (SDLCALL *SetSpecularScale)(CHI_Context *context, float scale);
    bool (SDLCALL *SetGlowScale)(CHI_Context *context, float scale);
    bool (SDLCALL *SetScaling)(CHI_Context *context, CHI_ScaleMode mode, CHI_Filter filter);
    bool (SDLCALL *SetLightResolution)(CHI_Context *context, float resolution);
    bool (SDLCALL *Render)(CHI_Context *context, SDL_GPUCommandBuffer *cmdbuf, const CHI_Frame *frame);
    bool (SDLCALL *RenderToWindow)(CHI_Context *context, SDL_Window *window, const CHI_Frame *frame);
    bool (SDLCALL *GetFrameStats)(const CHI_Context *context, CHI_FrameStats *stats);
    void (SDLCALL *InitShapeDesc)(CHI_ShapeDesc *desc, CHI_ShapeType type);
    void (SDLCALL *InitTileGridDesc)(CHI_TileGridDesc *desc);
    CHI_ShapeDesc * (SDLCALL *BoxShape)(CHI_ShapeDesc *desc, float x, float y, float width, float depth, float height);
    CHI_ShapeDesc * (SDLCALL *CircleShape)(CHI_ShapeDesc *desc, float x, float y, float radius, float height);
    CHI_ShapeDesc * (SDLCALL *PoleShape)(CHI_ShapeDesc *desc, float x, float y, float radius, float height);
    CHI_ShapeDesc * (SDLCALL *PolygonShape)(CHI_ShapeDesc *desc, const float *xy, Uint32 count, float height);
    void (SDLCALL *InitLightDesc)(CHI_LightDesc *desc, CHI_LightType type);
    CHI_LightDesc * (SDLCALL *PointLight)(CHI_LightDesc *desc, float x, float y, float radius, CHI_Color color, float intensity);
    CHI_LightDesc * (SDLCALL *SpotLight)(CHI_LightDesc *desc, float x, float y, float height, CHI_Vec3 direction, float outer_angle, float radius, CHI_Color color, float intensity);
    CHI_LightDesc * (SDLCALL *LineLight)(CHI_LightDesc *desc, CHI_Vec3 a, CHI_Vec3 b, float radius, CHI_Color color, float intensity);
    CHI_LightDesc * (SDLCALL *RectLight)(CHI_LightDesc *desc, CHI_Vec3 center, CHI_Vec3 facing, CHI_Vec3 half_length, float half_width, float radius, CHI_Color color, float intensity);
    CHI_LightDesc * (SDLCALL *SunLight)(CHI_LightDesc *desc, float azimuth, float elevation, CHI_Color color, float intensity);
    CHI_LightDesc * (SDLCALL *MoonLight)(CHI_LightDesc *desc, float azimuth, float elevation, float intensity);
    CHI_LightID (SDLCALL *CreateLight)(CHI_Context *context, const CHI_LightDesc *desc);
    bool (SDLCALL *SetLight)(CHI_Context *context, CHI_LightID light, const CHI_LightDesc *desc);
    bool (SDLCALL *GetLight)(const CHI_Context *context, CHI_LightID light, CHI_LightDesc *out);
    bool (SDLCALL *MoveLight)(CHI_Context *context, CHI_LightID light, float x, float y, float height);
    bool (SDLCALL *DestroyLight)(CHI_Context *context, CHI_LightID light);
    void (SDLCALL *InitProfileShape)(CHI_ProfileShape *shape, CHI_ProfilePreset preset);
    CHI_ProfileID (SDLCALL *CreateProfile)(CHI_Context *context, const CHI_ProfileShape *shape);
    CHI_ProfileID (SDLCALL *CreateProfileFromIES)(CHI_Context *context, const void *data, size_t size);
    CHI_ProfileID (SDLCALL *CreateProfileFromEULUMDAT)(CHI_Context *context, const void *data, size_t size);
    bool (SDLCALL *DestroyProfile)(CHI_Context *context, CHI_ProfileID profile);
    bool (SDLCALL *SampleProfile)(const CHI_Context *context, CHI_ProfileID profile, float polar_angle, float azimuth, float *out);
    void (SDLCALL *InitAnimationDesc)(CHI_AnimationDesc *desc, CHI_AnimationType type);
    CHI_AnimationID (SDLCALL *CreateAnimation)(CHI_Context *context, const CHI_AnimationDesc *desc);
    bool (SDLCALL *SetAnimation)(CHI_Context *context, CHI_AnimationID animation, const CHI_AnimationDesc *desc);
    bool (SDLCALL *GetAnimation)(const CHI_Context *context, CHI_AnimationID animation, CHI_AnimationDesc *out);
    bool (SDLCALL *DestroyAnimation)(CHI_Context *context, CHI_AnimationID animation);
    bool (SDLCALL *SampleLightAnimation)(const CHI_Context *context, CHI_LightID light, double time, CHI_AnimationSample *out);
    CHI_Projection (SDLCALL *OrthoProjection)(float camera_x, float camera_y, float zoom, Uint32 scene_width, Uint32 scene_height);
    CHI_Projection (SDLCALL *IsoProjection)(float camera_x, float camera_y, float zoom, float height_scale, Uint32 scene_width, Uint32 scene_height);
    CHI_StreamingTexture * (SDLCALL *CreateStreamingTexture)(CHI_Context *context, Uint32 width, Uint32 height);
    bool (SDLCALL *UploadStreamingTexture)(CHI_StreamingTexture *texture, SDL_GPUCommandBuffer *cmdbuf, const void *pixels, int pitch);
    CHI_Texture (SDLCALL *FromStream)(const CHI_StreamingTexture *texture);
    void (SDLCALL *DestroyStreamingTexture)(CHI_StreamingTexture *texture);
    CHI_Layers * (SDLCALL *CreateRendererLayers)(CHI_Context *context, SDL_Renderer *renderer, Uint32 width, Uint32 height, Uint32 kinds);
    CHI_Layers * (SDLCALL *CreateGPULayers)(CHI_Context *context, Uint32 width, Uint32 height, Uint32 kinds);
    void (SDLCALL *DestroyLayers)(CHI_Layers *layers);
    bool (SDLCALL *ResizeLayers)(CHI_Layers *layers, Uint32 width, Uint32 height);
    bool (SDLCALL *BeginLayers)(CHI_Layers *layers);
    bool (SDLCALL *EndLayers)(CHI_Layers *layers);
    bool (SDLCALL *SetLayerTarget)(CHI_Layers *layers, CHI_LayerKind kind);
    SDL_Texture * (SDLCALL *GetLayerRendererTexture)(const CHI_Layers *layers, CHI_LayerKind kind);
    CHI_Texture (SDLCALL *GetLayerTexture)(const CHI_Layers *layers, CHI_LayerKind kind);
    Uint32 (SDLCALL *GetLayerColorTargets)(const CHI_Layers *layers, Uint32 kinds, SDL_GPUColorTargetInfo *out, Uint32 max);
    CHI_ObstacleID (SDLCALL *CreateShape)(CHI_Context *context, const CHI_ShapeDesc *desc);
    CHI_ObstacleID (SDLCALL *CreateTileGrid)(CHI_Context *context, const CHI_TileGridDesc *desc);
    bool (SDLCALL *SetShape)(CHI_Context *context, CHI_ObstacleID obstacle, const CHI_ShapeDesc *desc);
    bool (SDLCALL *SetTileGrid)(CHI_Context *context, CHI_ObstacleID obstacle, const CHI_TileGridDesc *desc);
    bool (SDLCALL *SetTileCells)(CHI_Context *context, CHI_ObstacleID grid, SDL_Rect cells, const Uint8 *solid, const Uint8 *cell_opacity, const Uint8 *edges);
    bool (SDLCALL *MoveObstacle)(CHI_Context *context, CHI_ObstacleID obstacle, float x, float y, float rotation);
    bool (SDLCALL *DestroyObstacle)(CHI_Context *context, CHI_ObstacleID obstacle);
    bool (SDLCALL *CreateLights)(CHI_Context *context, const CHI_LightDesc *descs, Uint32 count, CHI_LightID *out);
    bool (SDLCALL *SetLights)(CHI_Context *context, const CHI_LightID *ids, const CHI_LightDesc *descs, Uint32 count);
    bool (SDLCALL *MoveLights)(CHI_Context *context, const CHI_LightID *ids, const CHI_Vec3 *positions, Uint32 count);
    bool (SDLCALL *DestroyLights)(CHI_Context *context, const CHI_LightID *ids, Uint32 count);
    bool (SDLCALL *SetFrameLights)(CHI_Context *context, const CHI_LightDesc *descs, Uint32 count);
    bool (SDLCALL *CreateShapes)(CHI_Context *context, const CHI_ShapeDesc *descs, Uint32 count, CHI_ObstacleID *out);
    bool (SDLCALL *SetShapes)(CHI_Context *context, const CHI_ObstacleID *ids, const CHI_ShapeDesc *descs, Uint32 count);
    bool (SDLCALL *CreateTileGrids)(CHI_Context *context, const CHI_TileGridDesc *descs, Uint32 count, CHI_ObstacleID *out);
    bool (SDLCALL *SetTileGrids)(CHI_Context *context, const CHI_ObstacleID *ids, const CHI_TileGridDesc *descs, Uint32 count);
    bool (SDLCALL *MoveObstacles)(CHI_Context *context, const CHI_ObstacleID *ids, const CHI_Pose *poses, Uint32 count);
    bool (SDLCALL *DestroyObstacles)(CHI_Context *context, const CHI_ObstacleID *ids, Uint32 count);
    void (SDLCALL *EncodeNormal)(const float normal[3], Uint8 out[2]);
    void (SDLCALL *DecodeNormal)(Uint8 x, Uint8 y, float out[3]);
    CHI_Material (SDLCALL *GetMaterialPreset)(CHI_MaterialPreset preset);
    Uint32 (SDLCALL *MaterialPixel)(CHI_Material material, const float *normal);         /**< CHI_MaterialPixel() */
    Uint32 (SDLCALL *SurfacePixel)(float height, float height_step, CHI_Vec3 normal);     /**< CHI_SurfacePixel() */
    SDL_FColor (SDLCALL *MaterialColor)(CHI_Material material);                           /**< CHI_MaterialColor() */
    SDL_FColor (SDLCALL *SurfaceColor)(float height, float height_step, CHI_Vec3 normal); /**< CHI_SurfaceColor() */
    void (SDLCALL *InitNormalMapOptions)(CHI_NormalMapOptions *options);
    bool (SDLCALL *ConvertNormalMap)(const Uint8 *normal_rgba, Uint32 width, Uint32 height, int pitch, const CHI_NormalMapOptions *options, Uint8 *out_rgba);
    void (SDLCALL *InitSpriteDesc)(CHI_SpriteDesc *desc);
    CHI_Sprite * (SDLCALL *CreateSprite)(CHI_Layers *layers, const CHI_SpriteDesc *desc);
    void (SDLCALL *DestroySprite)(CHI_Sprite *sprite);
    bool (SDLCALL *DrawSprite)(CHI_Layers *layers, CHI_Sprite *sprite, const SDL_FRect *src, const SDL_FRect *dst, Uint32 flip);
    bool (SDLCALL *DrawSprites)(CHI_Layers *layers, const CHI_SpriteDraw *draws, Uint32 count);
    CHI_Texture (SDLCALL *GetSpriteTexture)(const CHI_Sprite *sprite, CHI_LayerKind kind);
    bool (SDLCALL *SetLayerProjection)(CHI_Layers *layers, const CHI_Projection *projection);
    bool (SDLCALL *DrawSurfaceBox)(CHI_Layers *layers, float x, float y, float width, float depth, float height);
    bool (SDLCALL *DrawSurfaceBoxes)(CHI_Layers *layers, const CHI_SurfaceBox *boxes, Uint32 count);
    bool (SDLCALL *DrawSurfaceWall)(CHI_Layers *layers, CHI_Vec3 a, CHI_Vec3 b, float top);
    bool (SDLCALL *DrawSurfaceFloor)(CHI_Layers *layers, const float *xy, Uint32 count, float height);
    bool (SDLCALL *DrawSurfaceQuad)(CHI_Layers *layers, const CHI_Vec3 corners[4]);
    bool (SDLCALL *BuildSurfaceGeometry)(const CHI_Projection *projection, float height_step, const CHI_SurfaceBox *boxes, Uint32 count, SDL_Vertex *vertices, int *indices, Uint32 max_quads, Uint32 *out_quads);
    bool (SDLCALL *EncodeSurfaceSprite)(const CHI_SpriteShape *shape, const CHI_SurfaceFace *faces, Uint32 face_count, const Uint8 *face_ids, const CHI_Projection *projection, float height_step, Uint8 *out_rgba);
    bool (SDLCALL *SetHaze)(CHI_Context *context, float density);
    CHI_MediumDesc (SDLCALL *Medium)(CHI_MediumPreset preset);
    bool (SDLCALL *SetMedium)(CHI_Context *context, Uint32 index, const CHI_MediumDesc *medium);
    bool (SDLCALL *GetMedium)(const CHI_Context *context, Uint32 index, CHI_MediumDesc *out);
    Uint32 (SDLCALL *EncodeMediumPixel)(float density, float bottom, float top, Uint32 medium, float height_step); /**< CHI_EncodeMediumPixel() */
    SDL_BlendMode (SDLCALL *MediumBlendMode)(void);                                                                 /**< CHI_MediumBlendMode() */
    bool (SDLCALL *DrawMedium)(CHI_Layers *layers, const CHI_MediumDraw *draw);
    bool (SDLCALL *DrawMediums)(CHI_Layers *layers, const CHI_MediumDraw *draws, Uint32 count);
    bool (SDLCALL *SetSaturation)(CHI_Context *context, float saturation);
    bool (SDLCALL *SetContrast)(CHI_Context *context, float contrast);
    bool (SDLCALL *SetTint)(CHI_Context *context, CHI_Color tint);
    bool (SDLCALL *SetVignette)(CHI_Context *context, float strength, CHI_Color color);
    CHI_MediumDraw * (SDLCALL *MediumCloud)(CHI_MediumDraw *draw, const CHI_Projection *projection, float x, float y, float radius, float bottom, float top, float density, Uint32 medium, CHI_Texture *shape);
    bool (SDLCALL *SetOutputFlags)(CHI_Context *context, Uint32 flags);
    void (SDLCALL *InitMaskShape)(CHI_MaskShape *shape, CHI_MaskPreset preset);
    CHI_MaskID (SDLCALL *CreateMask)(CHI_Context *context, const CHI_MaskShape *shape);
    CHI_MaskID (SDLCALL *CreateMaskFromPixels)(CHI_Context *context, Uint32 width, Uint32 height, const void *pixels, int pitch);
    bool (SDLCALL *DestroyMask)(CHI_Context *context, CHI_MaskID mask);
    bool (SDLCALL *SampleMask)(const CHI_Context *context, CHI_MaskID mask, float u, float v, CHI_Color *out);
    void (SDLCALL *InitAmbientZoneDesc)(CHI_AmbientZoneDesc *desc, CHI_ShapeType type);
    CHI_AmbientZoneDesc * (SDLCALL *AmbientBox)(CHI_AmbientZoneDesc *desc, float x, float y, float width, float depth, CHI_Color ambient);
    CHI_AmbientZoneDesc * (SDLCALL *AmbientCircle)(CHI_AmbientZoneDesc *desc, float x, float y, float radius, CHI_Color ambient);
    CHI_AmbientZoneDesc * (SDLCALL *AmbientPolygon)(CHI_AmbientZoneDesc *desc, const float *xy, Uint32 count, CHI_Color ambient);
    CHI_AmbientZoneID (SDLCALL *CreateAmbientZone)(CHI_Context *context, const CHI_AmbientZoneDesc *desc);
    bool (SDLCALL *SetAmbientZone)(CHI_Context *context, CHI_AmbientZoneID zone, const CHI_AmbientZoneDesc *desc);
    bool (SDLCALL *DestroyAmbientZone)(CHI_Context *context, CHI_AmbientZoneID zone);
    bool (SDLCALL *CreateAmbientZones)(CHI_Context *context, const CHI_AmbientZoneDesc *descs, Uint32 count, CHI_AmbientZoneID *out);
    bool (SDLCALL *SetAmbientZones)(CHI_Context *context, const CHI_AmbientZoneID *ids, const CHI_AmbientZoneDesc *descs, Uint32 count);
    bool (SDLCALL *DestroyAmbientZones)(CHI_Context *context, const CHI_AmbientZoneID *ids, Uint32 count);
    bool (SDLCALL *SampleAmbient)(const CHI_Context *context, float x, float y, float z, CHI_Color *out);
    void (SDLCALL *InitPatternDesc)(CHI_PatternDesc *desc);
    bool (SDLCALL *CreatePatterns)(CHI_Context *context, Uint32 width, Uint32 height, const void *pixels, int pitch, SDL_PixelFormat format, const CHI_PatternDesc *descs, Uint32 count, CHI_PatternID *out);
    bool (SDLCALL *DestroyPatterns)(CHI_Context *context, const CHI_PatternID *ids, Uint32 count);
    bool (SDLCALL *SamplePattern)(const CHI_Context *context, CHI_PatternID pattern, float u, float v, float *out_alpha);
    bool (SDLCALL *SetObstaclePattern)(CHI_Context *context, CHI_ObstacleID obstacle, CHI_PatternID pattern);
    bool (SDLCALL *SetObstaclePatterns)(CHI_Context *context, const CHI_ObstacleID *obstacles, const CHI_PatternID *patterns, Uint32 count);
    bool (SDLCALL *SetTilePatternTable)(CHI_Context *context, CHI_ObstacleID grid, const CHI_PatternID *table, Uint32 count);
    bool (SDLCALL *SetTilePatternCells)(CHI_Context *context, CHI_ObstacleID grid, SDL_Rect cells, const Uint8 *indices);
    void (SDLCALL *InitCrtSettings)(CHI_CrtSettings *settings);
    CHI_CrtSettings (SDLCALL *Crt)(CHI_CrtPreset preset);
    bool (SDLCALL *SetCrt)(CHI_Context *context, const CHI_CrtSettings *settings);
    bool (SDLCALL *GetCrt)(const CHI_Context *context, CHI_CrtSettings *out);
    bool (SDLCALL *SetCrtCurvature)(CHI_Context *context, float curvature, float corner_radius);
    void (SDLCALL *InitShockwaveDesc)(CHI_ShockwaveDesc *desc);
    CHI_ShockwaveDesc * (SDLCALL *ExplosionShockwave)(CHI_ShockwaveDesc *desc, float x, float y, float age, float power, float reach);
    CHI_ShockwaveDesc * (SDLCALL *Shockwave)(CHI_ShockwaveDesc *desc, float x, float y, float age, float duration, float max_radius, float strength, float light_intensity);
    bool (SDLCALL *SetFrameShockwaves)(CHI_Context *context, const CHI_ShockwaveDesc *waves, Uint32 count);
    bool (SDLCALL *SetTileCellLevels)(CHI_Context *context, CHI_ObstacleID grid, SDL_Rect cells, const Uint8 *solid, const Uint8 *base_levels);
} CHI_Api;

/**
 * Get the function table.
 *
 * \param header_version CHI_VERSION; a different major or (before 1.0) minor version is rejected, and so is an ABI
 *                       revision (micro version) the library does not share, as in CHI_CreateContext().
 * \returns the table, valid while the library is loaded, or NULL on a version mismatch; call SDL_GetError().
 */
extern CHI_DECLSPEC const CHI_Api *SDLCALL CHI_GetApi(int header_version);

#ifdef __cplusplus
}
#endif
#include <SDL3/SDL_close_code.h>

#endif /* CHIARO_H_ */
