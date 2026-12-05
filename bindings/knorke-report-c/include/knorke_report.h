/* knorke_report.h - C interface of knorke-report (Knorke, ADR 0039).
 *
 * A problem report taken while a game runs: the screenshot, marked areas with notes, the
 * player's text and meta data go into <dir>/<id>/ (screenshot.png, marked.png, report.md),
 * and one line into <dir>/issues.md, the list of all reports. Ids count up from 0001.
 * Strings are UTF-8 and end with 0. The game keeps window, pause and input. */
#ifndef KNORKE_REPORT_H
#define KNORKE_REPORT_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define KR_API_VERSION 1

/* A marked area of the screenshot, in its pixels; note may be null. */
typedef struct kr_mark {
	int32_t x, y, w, h;
	const char *note;
} kr_mark;

uint32_t kr_api_version(void);

/* Writes one report. text, meta and date may be null; meta holds meta_count name/value
 * pairs (2 * meta_count strings). rgba: width * height pixels of 4 bytes, rows from the top;
 * null for no screenshot. date: what the list shows (the game's clock, e.g. "2026-12-05
 * 14:30"). folder_out (may be null): the new folder, cut to folder_cap bytes with the 0.
 * Returns the id (1 .. 9999), or 0 on an error; kr_last_error tells why. */
int32_t kr_write_report(const char *dir, const char *text, const kr_mark *marks, uint32_t mark_count,
                        const char *const *meta, uint32_t meta_count, const uint8_t *rgba, uint32_t width,
                        uint32_t height, const char *date, char *folder_out, uint32_t folder_cap);

/* The error of the last failed call on this thread ("knorke.report.<...>: text"), or "". The
 * text stays valid until the next call on this thread. */
const char *kr_last_error(void);

#ifdef __cplusplus
}
#endif

#endif /* KNORKE_REPORT_H */
