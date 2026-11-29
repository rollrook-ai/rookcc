# Diagnostics

Every diagnostic carries a stable code: `RL00xx` for what does not parse, `RL01xx` for what parses but does not hold together, `RL09xx` for warnings, which do not refuse a program. A code is never renumbered or reused; a new fault gets the next free number in its range.

| Code | Severity | Means |
|---|---|---|
| `RL0001` | error | The source is longer than a program may be. |
| `RL0002` | error | A tab in a line's indentation. |
| `RL0003` | error | A text with no closing quote. |
| `RL0004` | error | A backslash before a character that is not an escape. |
| `RL0005` | error | A brace in text that does not name a variable. |
| `RL0006` | error | A character that begins no token. |
| `RL0007` | error | A top-level statement that does not start at the left margin. |
| `RL0008` | error | A line indented unlike the lines before it in its block. |
| `RL0009` | error | A body under a statement that takes none. |
| `RL0010` | error | A block opener with no body under it. |
| `RL0011` | error | A token missing, or of the wrong kind. |
| `RL0012` | error | Tokens after a statement's end. |
| `RL0013` | error | A statement that does not belong at the top level. |
| `RL0014` | error | A word that begins no statement. |
| `RL0015` | error | An event `on` does not know. |
| `RL0016` | error | `elif` or `else` with no `if` before it. |
| `RL0017` | error | A `while` limit out of range. |
| `RL0018` | error | `ask list` or `ask text` used as a condition. |
| `RL0019` | error | A word where a value belongs. |
| `RL0020` | error | A `rule` or a `task` outside the top level and the first level of a task. |
| `RL0021` | error | A `defer` followed by what it cannot run on its line. |
| `RL0022` | error | A pattern after an event that takes none. |
| `RL0023` | error | `run` or `async run` where a value belongs, outside a `let`. |
| `RL0024` | error | `stop`, which `return` has replaced. |
| `RL0101` | error | Two tasks of one name at one level. |
| `RL0102` | error | A task inside a task named as a task already seen there. |
| `RL0103` | error | More than one `start`. |
| `RL0104` | error | A `start` naming no top-level task. |
| `RL0105` | error | A `run` or `async run` naming no task seen from it. |
| `RL0106` | error | A task with rules and tasks but no statement. |
| `RL0107` | error | `break` or `continue` outside a loop. |
| `RL0108` | error | A statement a defer cannot hold. |
| `RL0109` | error | A `return` with a value inside a defer. |
| `RL0110` | error | A reference to a name no variable or global has here. |
| `RL0111` | error | A field the value does not have. |
| `RL0112` | error | `for` over a value that is not a list. |
| `RL0113` | error | `wait` on a name that does not hold a job. |
| `RL0114` | error | Two globals of one name. |
| `RL0115` | error | A keyword or a built-in name used as a name. |
| `RL0116` | error | `is empty` on a value that is not text or a list. |
| `RL0117` | error | A reference inside a handler's pattern. |
| `RL0118` | error | A reference inside a global. |
| `RL0119` | error | A call that gives a task more or fewer arguments than it has parameters. |
| `RL0120` | retired | Was a `start` naming a task that takes parameters; such a task now takes the run's arguments. No longer reported, and not reused. |
| `RL0121` | error | Two parameters of one name. |
| `RL0901` | warning | A statement that can never run. |
| `RL0902` | warning | A `return` with a value in a handler, which nothing reads. |

## Formats

Human output, on stderr, follows rustc: `error[RL0110]: message`, the file, line and column, the source line with carets under the span and an optional label, then `= note:` lines, and a summary. JSON output (`--format json`, `runa_cc_check`, the WebAssembly module) is:

```json
{
  "format": "runa-cc-diagnostics",
  "version": 1,
  "file": "release.runa",
  "ok": false,
  "error_count": 1,
  "warning_count": 0,
  "diagnostics": [
    {
      "code": "RL0110",
      "severity": "error",
      "message": "no variable or global named vrsion here",
      "span": { "start": { "line": 6, "column": 21, "offset": 142 }, "end": { "line": 6, "column": 29, "offset": 150 } },
      "label": "not set here",
      "notes": ["did you mean version?"]
    }
  ]
}
```

A build's report through the C ABI and the WebAssembly module also carries `"runa_bin"` when `ok` is true.
