# Outline

The outline is a program as a UI draws it: its rules, globals, handlers, tasks and `start`, every statement with its kind, its span and the blocks under it, every `run` and `async run` with the path of the task it names. The RollRook app draws its flow charts from it and underlines the diagnostics that come with it. Unlike `runa-cc ast`, which prints the compiler's own syntax tree for debugging, the outline's shape is a contract: a field is renamed, removed or given another meaning only with a new `version`, and fields may be added within one.

Version 1, the outline of one program, comes from `runa-cc outline -` (source on stdin), `runa_cc_outline` in the C ABI (`crates/runa-cc-ffi/include/runa_cc.h`) and `outline(source)` in the WebAssembly module. Version 2, the outline of a cookbook file by file ([below](#cookbooks)), comes from `runa-cc outline <dir>` or `runa-cc outline <file>` (a lone module and what it imports), `runa_cc_outline_cookbook` and `outline_cookbook(cookbook)`. The outline covers what parsed even when diagnostics refuse the program: a line that does not parse is left out, and the rest is there.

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
  "program": { "rules": [], "globals": [], "handlers": [], "tasks": [], "start": null },
  "builtins": [ { "name": "prompt", "fields": [], "handler_only": false, "shadowable": true, "summary": "The words the run was started with: …" }, … ]
}
```

`file`, `ok`, the counts and `diagnostics` are those of the check report ([diagnostics.md](diagnostics.md)), each diagnostic with its `file`. A report the compiler could not make has `"ok": false` and `"internal_error"` instead of `program`.

`builtins` lists the names every program reads without declaring them, in this order: `prompt`, `error`, `agent` and `subject`, each with the `fields` it is read by (`agent`'s `model` and `harness`; empty for a name read whole), whether only a handler reads it (`handler_only`), whether a global, variable or parameter may take its name and hide it (`shadowable`, only `prompt`, with warning RL0906), and a sentence on what it holds (`summary`). An editor completes these inside `{` and as values, shows the summary on hover, and treats a reference to one that no global, variable or parameter of its name hides as built in, with nothing to go to. The cookbook outline carries the same list.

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

A **text** is `{text, refs, span}`: `text` with escapes resolved and references written back as `{name}`, `{name.field}` or `{a.b.name}`, `refs` the references `[{name, field, span}]` in order, `field` `null` for none. A reference of three names or more, `{a.b.name}`, also has `module`, the names before the last joined by `.`, and `name` the last; `{diag.threshold}` is `name` `diag`, `field` `threshold`, whether `diag` is a variable or a module, as the module's `imports` tell. Built-in names (`prompt`, `error`, `subject`, `agent`) appear as references like any other; `builtins` says which they are.

A **call** is `{task, target, args, span}`: `task` as written, module names included (`diag.check`), `target` the path of the task it resolves to from where it is written (that task's own tasks, then those around it, then the top level, then a task the module imports by name; for `diag.check`, the top-level task of the module bound as `diag`) or `null` when none, `args` the values given. In a cookbook's outline a call also has `target_file`, the path of the file that task is in, or `null`.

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
| `ref` | `name`, `field` (`null` for none), `span`; `module` for three names or more, as a reference |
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

## Cookbooks

```json
{
  "format": "runa-cc-outline",
  "version": 2,
  "entry": "main.runa",
  "ok": true,
  "error_count": 0,
  "warning_count": 0,
  "diagnostics": [],
  "files": {
    "main.runa": {
      "module": "main",
      "imports": [
        { "module": "optimize.diagnose", "names": null, "as": "diag", "relative": 0, "span": …, "resolved": "optimize/diagnose.runa" },
        { "module": "", "names": [ { "name": "helpers", "as": null, "span": …, "resolved": "helpers.runa" } ], "as": null, "relative": 1, "span": …, "resolved": null }
      ],
      "skills": [
        { "alias": "design", "path": "./skills/frontend-design", "span": …, "resolved": "skills/frontend-design", "name": "frontend-design" }
      ],
      "rules": [], "globals": [], "handlers": [], "tasks": [ … ], "start": { … }
    },
    "optimize/diagnose.runa": { "module": "optimize.diagnose", "imports": [], "skills": [], … }
  },
  "start": { "task": "main", "target": ["main"], "span": … },
  "skills": [ { "path": "skills/frontend-design", "name": "frontend-design" } ],
  "builtins": [ … ]
}
```

`files` holds every file checked, by its path (a dependency's as `@<name>/<path>`): each is the version-1 `program` of that file with `module`, the name imports name it by, and `imports`, in the order written. An import is `{module, names, as, relative, span, resolved}`: `module` the names after its dots joined by `.` (empty for `from . import`), `names` the `[{name, as, span, resolved}]` of a `from` import or `null` for `import`, `as` the alias of `import … as` or `null`, `relative` the number of dots (0 for an absolute import), `resolved` the path of the module imported or imported from, `null` for a package or a module not found; a name's `resolved` is the file of the module it is, or of the module whose task or global it is, or `null`. `skills` are the skills the file references, in the order written: `alias` the name its text knows the skill by, `path` the folder as written, `span` where the path is written, `resolved` the skill's folder named as files are (from the cookbook root, a dependency's after `@<name>/`), `null` when it names no folder holding a `SKILL.md`, and `name` the skill's name, its `SKILL.md`'s `name`, else its folder's. `start` is the entry's. The top-level `skills` lists every folder the cookbook's own modules reference, each once, in the order first referenced: the skills installing the cookbook installs, as `npx cookbooks` does.

`tests/golden/outline/` holds the outline of a program using every construct, and of a refused one.
