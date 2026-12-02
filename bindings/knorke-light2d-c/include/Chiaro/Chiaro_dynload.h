/*
 * knorke-light2d-c: altered copy of Chiaro's public header (Chiaro 0.5.3), plainly marked as such.
 * Origin: chiaro @ e8a149a, include/Chiaro/Chiaro_dynload.h (zlib license, notice below).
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
 * Chiaro - loading the library at run time.
 *
 * For programs that load the Chiaro library with SDL_LoadObject() instead of linking it. Header-only; the
 * program links SDL3 only:
 *
 *     const CHI_Api *chi = NULL;
 *     SDL_SharedObject *lib = CHI_LoadLibrary(NULL, &chi);   (NULL: CHI_LIBRARY_NAME)
 *     if (!lib) { SDL_Log("%s", SDL_GetError()); ... }
 *     CHI_Context *ctx = chi->CreateContext(device, CHI_VERSION);
 *     ...
 *     chi->DestroyContext(ctx);
 *     SDL_UnloadObject(lib);
 *
 * The structs and constants come from Chiaro.h as usual; only the functions are called through the table.
 * That includes the pixel encoders (chi->EncodeNormal, chi->ConvertNormalMap, ...), which need no context.
 */
#ifndef CHIARO_DYNLOAD_H_
#define CHIARO_DYNLOAD_H_

#include <Chiaro/Chiaro.h>

/* knorke-light2d-c: the default library is Knorke's, not Chiaro's (altered from the original). */
#if defined(_WIN32)
#  define CHI_LIBRARY_NAME "knorke_light2d.dll"
#elif defined(__APPLE__)
#  define CHI_LIBRARY_NAME "libknorke_light2d.dylib"
#else
#  define CHI_LIBRARY_NAME "libknorke_light2d.so"
#endif

/** The type of CHI_GetApi(), the only symbol a program has to look up. */
typedef const CHI_Api *(SDLCALL *CHI_GetApiFunc)(int header_version);

/**
 * Load the Chiaro library and fetch its function table.
 *
 * Fails, with nothing loaded, if the library is missing, has no CHI_GetApi(), or does not match the version of
 * Chiaro.h this program is compiled with. Besides the library's own check (CHI_GetApi()), the loader refuses a
 * library older than this header (an older ABI revision): a 0.5.0 library accepts every 0.5 header although its
 * structs and its shorter table may differ, so this check is the only one that catches it. After a successful load
 * every entry of this header's CHI_Api is present.
 *
 * \param path the library file; NULL loads CHI_LIBRARY_NAME.
 * \param api receives the table on success; it stays valid until the library is unloaded.
 * \returns the library for SDL_UnloadObject(), or NULL on failure; call SDL_GetError() for details.
 */
static inline SDL_SharedObject *CHI_LoadLibrary(const char *path, const CHI_Api **api)
{
    SDL_SharedObject *lib;
    CHI_GetApiFunc get_api;
    const CHI_Api *table;

    if (!api) {
        SDL_InvalidParamError("api");
        return NULL;
    }
    *api = NULL;
    lib = SDL_LoadObject(path ? path : CHI_LIBRARY_NAME);
    if (!lib) {
        return NULL;
    }
    get_api = (CHI_GetApiFunc)SDL_LoadFunction(lib, "CHI_GetApi");
    table = get_api ? get_api(CHI_VERSION) : NULL;
    if (!table) {
        SDL_UnloadObject(lib);
        return NULL;
    }
    if (SDL_VERSIONNUM_MAJOR(table->version) != CHI_MAJOR_VERSION ||
        SDL_VERSIONNUM_MINOR(table->version) != CHI_MINOR_VERSION ||
        SDL_VERSIONNUM_MICRO(table->version) < CHI_MICRO_VERSION) {
        SDL_SetError("Chiaro: %s is %d.%d.%d, older than Chiaro.h %d.%d.%d this program was compiled against: its "
                     "structs (CHI_Settings, CHI_LightDesc, ...) may be laid out differently and its CHI_Api table "
                     "is shorter; ship the library that belongs to the header",
                     path ? path : CHI_LIBRARY_NAME, SDL_VERSIONNUM_MAJOR(table->version),
                     SDL_VERSIONNUM_MINOR(table->version), SDL_VERSIONNUM_MICRO(table->version), CHI_MAJOR_VERSION,
                     CHI_MINOR_VERSION, CHI_MICRO_VERSION);
        SDL_UnloadObject(lib);
        return NULL;
    }
    *api = table;
    return lib;
}

/**
 * Whether the loaded library has the pattern obstacle functions (CHI_CreatePatterns() and the entries after it).
 *
 * CHI_Api carries no size and CHI_VERSION is the same for every 0.5 build, so a library from before the pattern
 * obstacles returns a shorter table: reading `api->CreatePatterns`, `SamplePattern` and the other pattern entries
 * from it reads past its end, and a NULL check does not help. Call this once after CHI_LoadLibrary() and touch no
 * pattern entry of the table unless it returns true; with an older library keep the scalar `opacity`.
 *
 * Since 0.5.1 redundant: CHI_LoadLibrary() refuses a library older than the header, so after a successful load this
 * returns true. Kept so that code written against 0.5.0 keeps compiling and working.
 *
 * \param lib the library returned by CHI_LoadLibrary().
 * \returns true if the library has the pattern entries.
 */
static inline bool CHI_LibraryHasPatterns(SDL_SharedObject *lib)
{
    return lib && SDL_LoadFunction(lib, "CHI_CreatePatterns") != NULL;
}

/**
 * Whether the loaded library has the CRT functions (CHI_SetCrt() and the entries InitCrtSettings, Crt, SetCrt, GetCrt
 * and SetCrtCurvature of the table).
 *
 * Like CHI_LibraryHasPatterns(): a 0.5 library from before the CRT returns a shorter table, so call this once after
 * CHI_LoadLibrary() and touch no CRT entry unless it returns true; with an older library the picture simply stays
 * without CRT. Since 0.5.1 redundant like CHI_LibraryHasPatterns(): true after every successful CHI_LoadLibrary().
 *
 * \param lib the library returned by CHI_LoadLibrary().
 * \returns true if the library has the CRT entries.
 */
static inline bool CHI_LibraryHasCrt(SDL_SharedObject *lib)
{
    return lib && SDL_LoadFunction(lib, "CHI_SetCrt") != NULL;
}

#endif /* CHIARO_DYNLOAD_H_ */
