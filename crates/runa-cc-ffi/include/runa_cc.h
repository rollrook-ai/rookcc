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
 * "version": 3, with "program" holding its docstring, rules, globals, handlers, tasks and Start, each
 * statement with its kind, span and blocks, every call with the path of the task it names, and the
 * types the compiler knows (docs/outline.md).
 * The outline covers what parsed even when diagnostics refuse the program. Freed with runa_cc_free.
 */
char *runa_cc_outline(const uint8_t *source, size_t length);

/*
 * Check every module of a cookbook: `length` bytes of UTF-8 JSON at `cookbook`,
 * {"files": {"cookbook.toml": "...", "main.runa": "...", "optimize/diagnose.runa": "..."},
 *  "dependencies": {"<name>": {"files": {...}, "dependencies": {...}}}} (docs/modules.md).
 * Returns the report runa_cc_check does, its "file" the entry's and each diagnostic with the "file"
 * it is in; a cookbook that is not such JSON gives "ok": false and "internal_error". Freed with
 * runa_cc_free.
 */
char *runa_cc_check_cookbook(const uint8_t *cookbook, size_t length);

/*
 * Build a cookbook's program, its entry and what it imports: the report runa_cc_build does, with
 * the runa-bin, version 5, under "runa_bin" when no diagnostic refused it. Freed with runa_cc_free.
 */
char *runa_cc_build_cookbook(const uint8_t *cookbook, size_t length);

/*
 * Outline every file of a cookbook: "format": "runa-cc-outline", "version": 4, "entry", the check
 * report's counts and "diagnostics", "files" with the outline of each file by its path, each with
 * its "module", "imports" and "skills", and "start" and "skills" (docs/outline.md). Freed with
 * runa_cc_free.
 */
char *runa_cc_outline_cookbook(const uint8_t *cookbook, size_t length);

/* Free a report returned by any function above; NULL is ignored. */
void runa_cc_free(char *report);

/* The compiler's version, "runa-cc <version>", a static string the caller does not free. */
const char *runa_cc_version(void);

#ifdef __cplusplus
}
#endif

#endif
