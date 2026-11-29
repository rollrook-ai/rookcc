#ifndef RUNA_CC_H
#define RUNA_CC_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Check a Runa program: `length` bytes of UTF-8 at `source` (or NULL with length 0).
 * Returns the JSON report ({"format": "runa-cc-diagnostics", "version": 1, "ok", "error_count",
 * "warning_count", "diagnostics": [...]}) as a NUL-terminated UTF-8 string, which the caller frees
 * with runa_cc_free. Returns NULL only when the report cannot be made.
 */
char *runa_cc_check(const uint8_t *source, size_t length);

/*
 * Build a Runa program: the same report, with the compiled program under "runa_bin" when no
 * diagnostic refused it. Freed with runa_cc_free.
 */
char *runa_cc_build(const uint8_t *source, size_t length);

/*
 * Outline a Runa program for a UI: the check report's fields as "format": "runa-cc-outline",
 * "version": 1, with "program" holding its rules, globals, handlers, tasks and start, each statement
 * with its kind, span and blocks, every call with the path of the task it names (docs/outline.md).
 * The outline covers what parsed even when diagnostics refuse the program. Freed with runa_cc_free.
 */
char *runa_cc_outline(const uint8_t *source, size_t length);

/* Free a report returned by runa_cc_check, runa_cc_build or runa_cc_outline; NULL is ignored. */
void runa_cc_free(char *report);

/* The compiler's version, "runa-cc <version>", a static string the caller does not free. */
const char *runa_cc_version(void);

#ifdef __cplusplus
}
#endif

#endif
