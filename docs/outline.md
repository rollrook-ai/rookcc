# Outline

The outline is a program as a UI draws it: its rules, globals, handlers, tasks and `start`, every statement with its kind, its span and the blocks under it, every `run` and `async run` with the path of the task it names. The RollRook app draws its flow charts from it and underlines the diagnostics that come with it. Unlike `runa-cc ast`, which prints the compiler's own syntax tree for debugging, the outline's shape is a contract: a field is renamed, removed or given another meaning only with a new `version`, and fields may be added within one.

It comes from `runa-cc outline <file>`, `runa_cc_outline` in the C ABI (`crates/runa-cc-ffi/include/runa_cc.h`) and `outline(source)` in the WebAssembly module. The outline covers what parsed even when diagnostics refuse the program: a line that does not parse is left out, and the rest is there.

## Report

```json
{
  "format": "runa-cc-outline",
  "version": 1,
  "file": null,
  "ok": true,
  "error_count": 0,
  "warning_count": 0,
  "diagnostics": [],
  "program": { "rules": [], "globals": [], "handlers": [], "tasks": [], "start": null }
}
```

`file`, `ok`, the counts and `diagnostics` are those of the check report ([diagnostics.md](diagnostics.md)). A report the compiler could not make has `"ok": false` and `"internal_error"` instead of `program`.

## Spans

Every `span` is `{"start": {"line", "column", "offset"}, "end": {...}}`: lines and columns from 1, columns in characters, offsets in bytes from 0, `end` just past the stretch. A statement's span is its own line; a block opener's leaves out its body. Tasks and handlers also have `full_span`, body included.

## Program

| Field | Holds |
|---|---|
| `rules` | `[{text, span}]`: the top-level rules in order. |
| `globals` | `[{name, value, span}]`: each top-level `let`; `value` is a text or a list. |
| `handlers` | `[{event, pattern, condition, body, span, full_span}]`: `event` is `start`, `edit`, `command`, `prompt` or `idle`; `pattern` a text or `null`; `condition` a condition or `null`. |
| `tasks` | `[{name, path, params, rules, tasks, body, span, full_span}]`: `path` is the names from the top level down; `params` is `[{name, span}]`; `tasks` the tasks written inside it, in the same form; `body` leaves out its rules and tasks. |
| `start` | `{task, target, span}` or `null`: the first `start`, `target` the path of the top-level task it names or `null`. |

A **text** is `{text, refs, span}`: `text` with escapes resolved and references written back as `{name}` or `{name.field}`, `refs` the references `[{name, field, span}]` in order, `field` `null` for none. Built-in names (`error`, `subject`, `agent`) appear as references like any other.

A **call** is `{task, target, args, span}`: `task` as written, `target` the path of the task it resolves to from where it is written (that task's own tasks, then those around it, then the top level) or `null` when none, `args` the values given.

## Statements

Each statement is an object with `kind`, `span` and the fields of its kind. A body is a list of statements.

| `kind` | Fields |
|---|---|
| `do` | `text` |
| `let` | `name`, `value` (a value, `null` when it did not parse) |
| `if` | `branches`: `[{condition, body, span}]` for the `if` and each `elif`; `else`: `{body, span}` or `null` |
| `for` | `name`, `iterable` (a value), `body` |
| `while` | `condition`, `max` (as written, else 100), `max_span` (`null` for the default), `body` |
| `run`, `async` | `call` |
| `wait` | `names`: the jobs named, empty for every job |
| `break`, `continue` | none |
| `warn`, `fail` | `text` |
| `return` | `value` or `null` |
| `defer` | `body`, `is_inline` (written on the `defer` line, as `defer do` and `defer run`) |

## Values

| `kind` | Fields |
|---|---|
| `text` | `text`, `refs`, `span`, as a text |
| `list` | `items`: texts, `span` |
| `ref` | `name`, `field` (`null` for none), `span` |
| `ask` | `form` (`yes`, `list` or `text`), `question` (a text), `span` |
| `sh` | `command` (a text), `span` |
| `run` | `call`, `span`: what the task returns, as the value of a `let` |
| `async` | `call`, `span`: the job, as the value of a `let` |

## Conditions

| `kind` | Fields |
|---|---|
| `or`, `and` | `operands`: two or more conditions, `span` |
| `not` | `operand`, `span` |
| `literal` | `truth`, `span` |
| `value` | `value`, `span`: a value tested on its own (a question answered yes, a command that succeeded, text or a list not empty) |
| `empty` | `value`, `span` |
| `compare` | `op` (`equals`, `not_equals` or `contains`), `value`, `text`, `span` |

`tests/golden/outline/` holds the outline of a program using every construct, and of a refused one.
