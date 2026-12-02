/*
 * knorke-light2d-c: altered copy of Chiaro's public header (Chiaro 0.5.3), plainly marked as such.
 * Origin: chiaro @ e8a149a, include/Chiaro/Chiaro_bytes.h (zlib license, notice below).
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
 * Chiaro_bytes.h — expert header: the byte layout of the surface and material buffers (E65).
 *
 * Not needed for normal use: CHI_MaterialPixel(), CHI_SurfacePixel() and the layers encode pixels for you. Use it
 * when you build buffer bytes yourself (shaders, palettes, compile-time tables).
 *
 * Material pixel: R, G detail normal (CHI_EncodeNormal()), B = CHI_MATERIAL_B(specular, metal, gloss),
 * A >= 128 an entry: 255 dry, 192..254 wet (CHI_MATERIAL_WET; the encoders write CHI_MATERIAL_A_WET), 128..191
 * dry; below 128 none. Draw material bytes unblended (layers and sprites do) so A survives.
 * Surface pixel: R height in steps of CHI_SurfaceSettings::height_step, G, B world-space normal, A >= 128 an entry.
 */
#ifndef CHIARO_BYTES_H_
#define CHIARO_BYTES_H_

#include <Chiaro/Chiaro.h>

/** Bit layout of the B byte of CHI_SceneBuffers::material. */
#define CHI_MATERIAL_A_WET          224u  /**< A of a wet entry written by the encoders (any 192..254 is wet) */
#define CHI_MATERIAL_SPECULAR_SHIFT 5     /**< bits 7..5: specular step 0..7 (0 = matte) */
#define CHI_MATERIAL_SPECULAR_MASK  0xE0u /**< the specular bits */
#define CHI_MATERIAL_METAL_BIT      0x10u /**< bit 4: metal (CHI_MATERIAL_METAL in CHI_Material::flags) */
#define CHI_MATERIAL_GLOSS_MASK     0x0Fu /**< bits 3..0: gloss step 0..15, Blinn-Phong exponent 2^(1 + gloss * 7/15) */
/** The B byte: specular step 0..7, metal 0/1, gloss step 0..15 (out-of-range bits are masked off). */
#define CHI_MATERIAL_B(specular, metal, gloss) \
    ((Uint8)(((((unsigned)(specular)) & 7u) << CHI_MATERIAL_SPECULAR_SHIFT) | ((metal) ? CHI_MATERIAL_METAL_BIT : 0u) | \
             (((unsigned)(gloss)) & CHI_MATERIAL_GLOSS_MASK)))
/** Both bytes of the normal (0, 0, 1): (CHI_NORMAL_FLAT, CHI_NORMAL_FLAT) decodes to exactly up / flat. */
#define CHI_NORMAL_FLAT 128

#endif /* CHIARO_BYTES_H_ */
