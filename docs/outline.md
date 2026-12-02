# Outline

The outline is a program as a UI draws it: its docstring, rules, globals, handlers, tasks and `Start`, every statement with its kind, its span and the blocks under it, every task call with the path of the task it names, each value as text with the names it reads, and the types the compiler knows. The RollRook app draws its flow charts from it and underlines the diagnostics that come with it; editors complete and explain names from it. Unlike `runa-cc ast`, which prints the compiler's own syntax tree for debugging, the outline's shape is a contract: a field is renamed, removed or given another meaning only with a new `version`, and fields may be added within one.

Version 3, the outline of one program, comes from `runa-cc outline -` (source on stdin), `runa_cc_outline` in the C ABI (`crates/runa-cc-ffi/include/runa_cc.h`) and `outline(source)` in the WebAssembly module. Version 4, the outline of a cookbook file by file ([below](#cookbooks)), comes from `runa-cc outline <dir>` or `runa-cc outline <file>`, `runa_cc_outline_cookbook` and `outline_cookbook(cookbook)`. Versions 1 and 2 were the outlines of Runa's old syntax; a reader of them refuses versions 3 and 4 by their `version`. The outline covers what parsed even when diagnostics refuse the program: a statement that does not parse is left out, and the rest is there.

## Report

```json
{
  "format": "runa-cc-outline",
  "version": 3,
  "file": null,
  "ok": true,
  "error_count": 0,
  "warning_count": 0,
  "diagnostics": [],
  "program": { "doc": null, "rules": [], "globals": [], "handlers": [], "tasks": [], "start": null },
  "builtins": [ { "name": "prompt", "origin": "implicit", "fields": [], "handler_only": false, "shadowable": true, "signature": "", "summary": "…" }, … ]
}
```

`file`, `ok`, the counts and `diagnostics` are those of the check report ([diagnostics.md](diagnostics.md)). A report the compiler could not make has `"ok": false` and `"internal_error"` instead of `program`.

`builtins` lists every name a program reads without defining it: the implicit values `prompt`, `error`, `agent` and `subject` (`origin` `implicit`), the names of `runa` (`runa`), the names of `rollrook` (`rollrook`), Python's built-ins Runa has (`python`) and the names of `typing` Runa reads (`typing`). Each has the `fields` it is read by (`agent`'s `model` and `harness`), whether only a handler reads it (`handler_only`, `subject`), whether a global, variable or parameter may take its name and hide it (`shadowable`, only `prompt`, with warning RL0906), its `signature` for a function, and a `summary`. An editor completes these and shows the signature and summary on hover. A name of `runa`, `rollrook` or `typing` is read only where the module imports it.

## Spans

Every `span` is `{"start": {"line", "column", "offset"}, "end": {...}}`: lines and columns from 1, columns in characters, offsets in bytes from 0, `end` just past the stretch. A statement's span is its first line, through the `:` of a block opener. Tasks and handlers also have `full_span`, from the decorator or `def` to the end of the last line of the body.

## Program

| Field | Holds |
|---|---|
| `doc` | the module's docstring, or `null`. |
| `rules` | `[{text, span}]`: the top-level `Rule(…)`s in order, `text` a value. |
| `globals` | `[{name, annotation, type, value, constant, span}]`: each top-level assignment; `annotation` as written or `null`, `type` the type the compiler computed, `value` the value as written, `constant` the value the compiler computed (a runa-bin constant, [runa-bin.md](runa-bin.md#constants-and-types)) or `null` when it could not. |
| `handlers` | `[{name, event, pattern, condition, doc, body, decorator_span, span, full_span}]`: `name` the `def`'s, `event` `start`, `edit`, `command`, `prompt` or `idle`, `pattern` a string or `null`, `condition` the `when=` value or `null`. |
| `tasks` | `[{name, path, doc, params, returns, return_type, signature, rules, tasks, locals, body, span, full_span}]`: `path` the names from the top level down; `params` `[{name, annotation, type, default, span}]` (`annotation` and `default` as written, `type` `Any` when not annotated); `returns` the return annotation as written or `null`; `return_type` the type it spells, `Any` when none; `signature` as an editor shows it, `def build(version: str = "1.0") -> str`; `rules` its `Rule(…)`s; `tasks` the tasks written inside it, in the same form; `locals` `[{name, type}]`, each local but the parameters with the type the compiler infers; `body` the statements, its rules and inner tasks left out. |
| `start` | `{task, target, span}` or `null`: the first `Start`, `target` the path of the top-level task it names or `null`. |

## Values

A value is tagged by `kind`:

| `kind` | Fields |
|---|---|
| `text` | `text`, `is_fstring`, `refs`, `span`: a string, or an f-string with each field written back as `{source}` (`{ratio:.1%}`, `{name!r}`) and literal braces doubled; `refs` the names its fields read |
| `ask` | `form` (`yes`, `text`, `list`, `choice`, `window`, `windows`), `question` (a value), `options`, `among`, `on` (values or `null`), `span`: an agent turn that asks |
| `sh` | `command`, `span` |
| `windows` | `query` (`app`, `window`, `stage`), `app`, `title`, `span` |
| `rollrook` | `call` (`notify`, `ask_user`, `list_events`, `list_mail`, `read_mail`), `args` (`[{name, value}]`, each argument given, by its parameter's name, in the order of the parameters; those left to their defaults are left out), `span`: a call to RollRook |
| `call` | `call`, `span`: a task called for its value |
| `async` | `call`, `span`: `Async(task, …)`, the job |
| `timer` | `every` (`true` for `Every`, `false` for `After`), `seconds` (a value), `call` (the task it runs and its arguments), `span`: the timer |
| `expr` | `source`, `refs`, `span`: any other expression, as written, with the names it reads |

A **reference** is `{name, field, span}` and, for a dotted name of three or more, `module`: `x` is `{name: "x", field: null}`, `job.result` is `{name: "job", field: "result"}`, `diag.THRESHOLD` is `{name: "diag", field: "THRESHOLD"}` whether `diag` is a variable or a module (the file's `imports` tell), and `a.b.G` is `{module: "a", name: "b", field: "G"}`. A comprehension's own variables are left out of its references. Built-in values (`prompt`, `error`, `subject`, `agent`) appear like any other; `builtins` says which they are.

A **call** is `{task, target, args, keywords, span}`: `task` as written, module names included (`diag.check`), `target` the path of the task it resolves to from where it is written (that task's inner tasks, then those around it, then the module's top level, then a task the module imports by name; for `diag.check`, the top-level task of the module bound as `diag`) or `null` when none, `args` the positional values and `keywords` `[{name, value}]`. In a cookbook's outline a call also has `target_file`, the file of the task it resolves to, or `null`.

## Statements

Each statement is an object with `kind`, `span` and the fields of its kind.

| `kind` | Fields |
|---|---|
| `do` | `text` (a value), `on` (a value or `null`) |
| `assign` | `target` (as written), `names` (the names it binds), `annotation` (or `null`), `op` (`+`, `-`, … for an augmented assignment, `null` for `=`), `value` |
| `expr` | `value`: any other expression evaluated for what it does, as `items.append(x)` or `Sh("…")` |
| `if` | `branches`: `[{condition, body, span}]` for the `if` and each `elif`; `else`: `{body, span}` or `null` |
| `for` | `target`, `names`, `iterable`, `body` |
| `while` | `condition` (with `MaxRounds` left out; `null` when nothing is left), `max` (as written, 100 for a loop with a step, `null` for one that only computes), `max_span` (where `MaxRounds` is written, or `null`), `body` |
| `call`, `async` | `call`: a task called, or started by `Async`, as a statement |
| `wait` | `jobs`: the values given, empty for every job |
| `timer` | `every`, `seconds`, `call`: `After` or `Every` as a statement |
| `sleep` | `seconds` |
| `cancel` | `timer` (a value) |
| `break`, `continue`, `pass` | none |
| `warn`, `fail` | `text` |
| `print` | `values` |
| `raise` | `value`, `cause` (values or `null`) |
| `return` | `value` or `null` |
| `try` | `body`, `handlers` (`[{kinds, name, body, span}]`, `kinds` as written, empty for a bare `except:`), `else`, `finally` (`{body, span}` or `null`) |
| `defer` | `body`, `is_inline` (`Defer(callable, …)`, whose body is the one call it keeps), `name` (a `@Defer` block's name, `null` for the inline form) |

## Cookbooks

```json
{
  "format": "runa-cc-outline",
  "version": 4,
  "entry": "main.runa",
  "ok": true,
  "error_count": 0,
  "warning_count": 0,
  "diagnostics": [],
  "files": {
    "main.runa": {
      "module": "main",
      "imports": [
        { "module": "runa", "names": [ { "name": "Do", "as": null, "span": …, "resolved": null } ], "as": null, "relative": 0, "span": …, "resolved": null },
        { "module": "optimize.diagnose", "names": null, "as": "diag", "relative": 0, "span": …, "resolved": "optimize/diagnose.runa" }
      ],
      "skills": [
        { "alias": "design", "path": "./skills/frontend-design", "span": …, "resolved": "skills/frontend-design", "name": "frontend-design" }
      ],
      "doc": null, "rules": [], "globals": [], "handlers": [], "tasks": [ … ], "start": { … }
    }
  },
  "start": { "task": "main", "target": ["main"], "span": … },
  "skills": [ { "path": "skills/frontend-design", "name": "frontend-design" } ],
  "builtins": [ … ]
}
```

`files` holds every file checked, by its path (a dependency's as `@<name>/<path>`): each is the version-3 `program` of that file with `module`, the name imports name it by, `imports` in the order written, and `skills`. An import is `{module, names, as, relative, span, resolved}`: `module` the names after its dots joined by `.` (empty for `from . import`), `names` the `[{name, as, span, resolved}]` of a `from` import or `null` for `import`, `as` the alias of `import … as` or `null`, `relative` the number of dots, `resolved` the path of the module imported or imported from, `null` for `runa`, `typing`, a package or a module not found; a name's `resolved` is the file of the module it is, or of the module whose task or global it is, or `null`. `skills` are the skills the file declares (`name = Skill("./path")`), in the order written: `alias` the global that holds it, `path` the folder as written, `span` where the path is written, `resolved` the folder from the cookbook root (a dependency's after `@<name>/`), `null` when it names no folder holding a `SKILL.md`, and `name` its `SKILL.md`'s `name`, else its folder's. The top-level `start` is the entry's, and the top-level `skills` lists every folder the cookbook's own modules declare, each once, in the order first declared: what installing the cookbook installs.

`tests/golden/outline/` holds the outline of a program using most constructs, and of a refused one; `tests/golden/cookbooks/` a cookbook's.
