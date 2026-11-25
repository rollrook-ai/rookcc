#ifndef ROOKCC_H
#define ROOKCC_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Check a RookLang program: `length` bytes of UTF-8 at `source` (or NULL with length 0).
 * Returns the JSON report ({"format": "rookcc-diagnostics", "version": 1, "ok", "error_count",
 * "warning_count", "diagnostics": [...]}) as a NUL-terminated UTF-8 string, which the caller frees
 * with rookcc_free. Returns NULL only when the report cannot be made.
 */
char *rookcc_check(const uint8_t *source, size_t length);

/*
 * Build a RookLang program: the same report, with the compiled program under "rookbin" when no
 * diagnostic refused it. Freed with rookcc_free.
 */
char *rookcc_build(const uint8_t *source, size_t length);

/* Free a report returned by rookcc_check or rookcc_build; NULL is ignored. */
void rookcc_free(char *report);

/* The compiler's version, "rookcc <version>", a static string the caller does not free. */
const char *rookcc_version(void);

#ifdef __cplusplus
}
#endif

#endif
