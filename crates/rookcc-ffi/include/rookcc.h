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

/*
 * Outline a RookLang program for a UI: the check report's fields as "format": "rookcc-outline",
 * "version": 1, with "program" holding its rules, globals, handlers, tasks and start, each statement
 * with its kind, span and blocks, every call with the path of the task it names (docs/outline.md).
 * The outline covers what parsed even when diagnostics refuse the program. Freed with rookcc_free.
 */
char *rookcc_outline(const uint8_t *source, size_t length);

/* Free a report returned by rookcc_check, rookcc_build or rookcc_outline; NULL is ignored. */
void rookcc_free(char *report);

/* The compiler's version, "rookcc <version>", a static string the caller does not free. */
const char *rookcc_version(void);

#ifdef __cplusplus
}
#endif

#endif
