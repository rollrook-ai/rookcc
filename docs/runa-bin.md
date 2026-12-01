# runa-bin, version 4

runa-bin is what runa-cc compiles a Runa program to, what runa-rt runs and what runa-gdb debugs. It is JSON. Where the old runtime walked the parsed program by AST paths, a runa-bin is a control-flow graph: every task and every handler is a *function*, a flat list of *instructions* with stable ids, and a run's place is always a function and an instruction. The Rust types are in `crates/runa-bin`; this page is the contract they implement.

## The file

```json
{
  "format": "runa-bin",
  "version": 2,
  "compiler": "runa-cc 0.1.0",
  "sources": [ { "name": "main.runa", "hash": "sha256:…", "length": 412, "text": "…" }, … ],
  "globals": [ … ],
  "rules": [ … ],
  "start": { "function": 0, "span": … },
  "handlers": [ … ],
  "functions": [ … ],
  "source_map": { "functions": [ … ] }
}
```

| Field | Is |
|---|---|
| `format` | always `"runa-bin"` |
| `version` | `4` for a program whose modules reference skills ([below](#version-4)), else `3` for one that reads the run's prompt ([below](#version-3)), else `2`. A change an older reader would misread bumps it; `RunaBin::from_json` reads versions 1 to 4 and refuses any other |
| `compiler` | the compiler that wrote it |
| `sources` | the files of the program, the entry first, then each module in the order first imported ([modules.md](modules.md)): each file's path from the cookbook root (the file name of a lone file, `null` for source from a string), `sha256:` and the SHA-256 of its UTF-8 bytes, its length in bytes, and the text itself, so a debugger can show lines without fetching the cookbook, and, from version 4, the skills it references (`skills`, left out when none). A *file index* is an index here |
| `globals` | the top-level `let`s of every module, the entry's first, then each module's in the order of `sources`; a `GlobalId` is an index here |
| `rules` | the entry module's top-level `rule`s, in order |
| `start` | the task `start` names, a task of the entry, or `null`; its parameters are the run's arguments, given at launch and put in slots `0..param_count` of its frame, in order |
| `handlers` | the `on` handlers of every module, the entry's first, then each module's in the order of `sources`, each module's in the order written |
| `functions` | every task and handler; a `FunctionId` is an index here |
| `source_map` | debug information, one entry per function, in the same order; a runtime that only runs the program may ignore it |

A **span** everywhere is `{"start": {"line", "column", "offset"}, "end": {…}}`: lines and columns from 1, columns counted in characters (Unicode scalar values), byte offsets from 0, `end` just past the last character. A span is in the file of what holds it: a global's, a rule's or a handler's `file`, and for everything in a function and its source map, the function's `file`.

## Globals, rules, start and handlers

A global is `{"name", "value", "file", "span"}` with `value` either `{"kind": "text", "text": "…"}` or `{"kind": "list", "items": ["…"]}`. A global's text is fixed: it names no variable.

A rule is `{"text": <template>, "file", "span"}`. Its template reads only globals of its module, `agent` and `prompt` (below), and is filled in each time the rule is told.

A handler is `{"event", "pattern", "function", "file", "span"}`. `event` is `start`, `edit`, `command`, `prompt` or `idle`. `pattern` is the glob a path (`edit`, `*` within a directory, `**` across them) or a command (`command`, `*` anything) must match, the text a prompt must contain (`prompt`), or `null`. `function` is the handler's function, which begins by testing the handler's `if`, if it has one.

## Functions

```json
{
  "id": 1, "kind": "task", "name": "release.check", "module": "", "file": 0,
  "path": ["release", "check"],
  "parent": 0, "rules": [ … ], "param_count": 1, "slot_count": 3,
  "regions": [ { "id": 0, "entry": 12, "end": 14 } ],
  "instructions": [ { "id": 0, "op": "do", "text": [ … ] }, … ]
}
```

| Field | Is |
|---|---|
| `id` | its index in `functions` |
| `kind` | `task` or `handler` |
| `name` | a task's path joined by `.`, after its module's name and a `.` for a module other than the entry (`optimize.diagnose.diagnose`); a handler's `on`, event and quoted pattern |
| `module` | the module it is written in, as imports name it (`optimize.diagnose`, `runa_authoring.edit`); `""` for the entry |
| `file` | the index in `sources` of the file it is written in |
| `path` | a task's names from the top level of its module down; empty for a handler |
| `parent` | the task this one is written in; `null` at the top level and for a handler |
| `rules` | a task's rules, in force from its start to its end, however it ends: for a task of a module other than the entry, that module's top-level rules first, then the task's own |
| `param_count` | how many parameters the task takes; a call puts its arguments in slots `0..param_count`, in order; 0 for a handler |
| `slot_count` | how many slots its frame holds |
| `regions` | its defer regions, by `RegionId` |
| `instructions` | its instructions; a frame begins at instruction 0 |

Tasks come first, module by module in the order of `sources`, each module's numbered breadth first in the order written: its top-level tasks, then the tasks inside them, and so on. Handlers follow, in the order of `handlers`. Every `run` and `async run` was resolved by the compiler (the innermost task around it first, outward, then the top level of its module, then the names its module imports), so instructions name functions by id and the runtime never looks up a task by name.

The instructions of a function are laid out as: the handler's condition and its `decline` (handlers only), the body, the body's `end`, then each defer region in the order its `defer` is written, each ending in `defer_end`. An instruction's id is its index; ids are stable for given sources, so a stored `(function, instruction)` stays valid as long as every hash in `sources` is unchanged.

### Slots

A frame is an array of `slot_count` slots. The first `param_count` slots are the task's parameters. The compiler gives every `let`, every `for` variable, and every temporary (the answer of an `ask` or the result of a `sh` inside a condition, a loop's cursor or counter) a slot of its own; names are resolved at compile time and appear only in the source map. A slot holds one of:

| Value | Written by | Shown as text |
|---|---|---|
| text | `let`, `ask text`, `iter_next` | itself |
| list of text | `let`, `ask list` | items joined by `, ` |
| answer (yes or no) | `ask` | `yes` or `no` |
| command result `{ok, out, code}` | `sh` | `out` |
| job | `spawn` | the job's `result` |
| any of these | a parameter, or `call` with `dest`: the value a task returned | as that value is |
| cursor, counter | `iter_start`, `round_start` | not shown |

Each frame also keeps an **error**: empty when the frame begins, set to the callee's error after each `call`, and, while the frame ends, why it ended (empty for running out or `return`; the reason for `fail`; the message for a runtime error).

### Operands and templates

An **operand** is a value an instruction reads:

| Operand | Reads |
|---|---|
| `{"kind": "text", "text": <template>}` | the template, filled in |
| `{"kind": "list", "items": [<template>, …]}` | a list, each item filled in |
| `{"kind": "slot", "slot": n}` | the slot's value |
| `{"kind": "slot", "slot": n, "field": f}` | a field: `ok` (an answer), `out`, `code` of a command result; `result` (the returned value), `error` of a job |
| `{"kind": "global", "global": n}` | a global |
| `{"kind": "error"}` | the frame's error |
| `{"kind": "subject"}` | in a handler, what set it off: the path edited (relative to the project), the command run, or the prompt; empty for `start` and `idle` |
| `{"kind": "agent", "field": "model" \| "harness"}` | a fact about the agent the run is in, from the harness |
| `{"kind": "prompt"}` | the run's prompt: the words it was started with, `""` when none; read anywhere, in a version-3 or later runa-bin only |

A **template** is an array of parts, each `{"text": "…"}`, kept as written (escapes already resolved), or `{"ref": <operand>}`, shown as text by the table above. Filling a template never needs the agent.

### Tests

A `branch` tests one of these, none of which needs the agent:

| Test | Holds when |
|---|---|
| `{"test": "truthy", "value"}` | an answer is yes, a command result is `ok`, text or a list is not empty, a job's result is not empty |
| `{"test": "empty", "value"}` | text or a list is empty |
| `{"test": "equals", "value", "text"}` | the value shown as text equals the filled template |
| `{"test": "not_equals", "value", "text"}` | it does not |
| `{"test": "contains", "value", "text"}` | the value shown as text contains the template's text, or, for a list, one of its items does |

## Instructions

Every instruction is `{"id": n, "op": "<op>", …operands}`. Unless the table says otherwise it falls through to the next.

| `op` | Operands | Does |
|---|---|---|
| `do` | `text` | **yields**: hands the agent the filled text as its next step; the run resumes at the next instruction when the agent ends its turn |
| `ask` | `form` (`yes`, `list`, `text`), `question`, `dest` | **yields**: asks the agent; the answer, with its reason kept in the trace, goes to `dest` and the run resumes at the next instruction. Unanswered after three more turns, the frame ends with an error |
| `sh` | `command`, `dest` | runs the filled command in the project without the agent (ten minutes at most) and keeps `{ok, out, code}` in `dest` |
| `let` | `dest`, `value` | keeps the operand's value in `dest` |
| `jump` | `target` | goes on at `target` |
| `branch` | `test`, `then`, `else` | goes on at `then` when the test holds, else at `else` |
| `iter_start` | `dest`, `list` | keeps a cursor over the list in `dest`; a value that is not a list ends the frame with an error |
| `iter_next` | `iter`, `item`, `done` | a `for` loop's head: the cursor's next item goes to `item`, or, with none left, the run goes on at `done` |
| `round_start` | `counter` | keeps 0 in `counter` |
| `round` | `counter`, `max`, `done` | a `while` loop's head, before its condition: with `max` rounds begun, goes on at `done`; else counts one more round |
| `call` | `function`, `args`, `dest` | reads the argument operands, pushes a frame for the task with them in its first slots; when it has ended, sets this frame's error to its error, keeps the value it returned in `dest` (empty text for none) when `dest` is not `null`, and goes on at the next instruction |
| `spawn` | `function`, `args`, `dest` | reads the arguments and starts the task with them as a job, beside this frame, in a subagent (in turn, as `call`, where no subagent can be); keeps the job in `dest` when it is not `null`, and records it as one of the frame's jobs |
| `wait` | `jobs` | **yields** until the jobs in those slots, or with `null` every job the frame started, are done |
| `return` | `value` | ends the frame as running out would, with the operand's value, of whatever kind, as what the `call` keeps in its `dest` and a job's `result`; `null` for none |
| `warn` | `text` | records the filled text as a warning in the trace and shows it to the user; the run carries on, with no turn of the agent's |
| `fail` | `reason` | ends the frame with the filled reason as its error |
| `end` | | the end of the body: ends the frame as running out |
| `defer` | `region`, `capture` | keeps the region with the current values of the `capture` slots |
| `defer_end` | | the end of a defer region: goes on with the frame's ending (below) |
| `decline` | | a handler whose condition does not hold: pops the frame with no defers, no rules and no trace of a run |

Only `do`, `ask` and `wait` yield to the agent; everything between two of them runs at once. A runtime should bound the instructions it runs without a yield (rook-caw used 1,000) and end the run with an error past it.

### How a frame ends

A frame ends at `return`, `fail`, `end` or a runtime error. Then, in order:

1. Its error is set (empty for running out and `return`; the reason for `fail`; the message for a runtime error), and its result for `return`.
2. It waits, yielding, for every job it started that is not done.
3. It runs its kept defers, the one kept last first. For each: the `capture` slots are given back the values kept with it, and the run goes on at the region's `entry` until its `defer_end`. A region that errs is left for the next one; its jobs are waited for at its `defer_end`.
4. The task's own rules are lifted, and the frame is popped. A `call` that pushed it reads its error; a job it ran is done, with its result and error.

`fail` never appears inside a region, and every jump in a region stays inside it: the compiler compiles a bare `return` in a defer to a `jump` to the region's `defer_end`.

## How each construct lowers

| Runa | Instructions |
|---|---|
| `do "…"` | `do` |
| `let x = "…"`, `[…]`, `y`, `y.f` | `let` into a new slot |
| `let x = ask …` / `sh …` | `ask` / `sh` straight into x's slot |
| `let j = async run t(a)` | `spawn` with `args` and `dest` |
| `async run t(a)` | `spawn` with `dest: null` |
| `run t(a, b)` | the arguments' `ask` or `sh` if any, `call` with `args` and `dest: null` |
| `let r = run t(a)` | `call` with `dest` |
| `wait a b` / `wait` | `wait` with those slots / `null` |
| `if c` … `elif d` … `else` … | c's branches, its body, `jump` to the end; d's branches, its body, `jump`; the else body |
| `for x in v` | v's `ask` if it is one, `iter_start`, head: `iter_next`, body, `jump` head |
| `while c max n` | `round_start`, head: `round`, c's branches, body, `jump` head |
| `break` / `continue` | `jump` to the loop's exit / head |
| `warn "…"`, `fail "…"`, `return [v]` | `warn`, `fail`, `return` |
| `defer …` | `defer`, and a region after the body's `end` |
| task end | `end` |
| `on e "p" if c` | c's branches, `decline`, body, `end` |

Conditions lower to branches, left to right, testing no more than needed: `a and b` asks `b` only when `a` holds, `a or b` only when it does not, `not a` swaps the targets, `true` and `false` are `jump`s. An `ask` or a `sh` in a condition is an `ask` or a `sh` into a temporary slot, followed by the `branch` that tests it.

## The source map

`source_map.functions[f]` describes function `f`:

```json
{
  "function": 0,
  "span": …,
  "statements": [ { "id": 0, "kind": "let", "span": …, "entries": [0] }, … ],
  "instructions": [ { "span": …, "statement": 0 }, … ],
  "locals": [ { "name": "version", "slot": 0, "kind": "text", "from": 1, "to": 9 } ],
  "regions": [ { "region": 0, "span": … } ]
}
```

| Field | Is |
|---|---|
| `span` | the task or handler as written, body included |
| `statements` | every statement, by `StatementId`: its keyword (`do`, `let`, `if`, `elif`, `for`, `while`, `run`, `async`, `wait`, `break`, `continue`, `warn`, `fail`, `return`, `defer`, `condition` for a handler's `if`, `end` for the end of a body or of a defer region), its span (a block opener's first line only), and the instructions it begins at: its first, and for a loop its head too |
| `instructions` | one per instruction: its span (an `ask` or a `sh` inside a statement has its own; others their statement's) and its statement |
| `locals` | each named slot and the instructions `[from, to)` where its name reads it, parameters first, of kind `any`; a name set twice is two entries, and the later `from` wins |
| `regions` | the `defer` each region came from |

## What runtime state refers to

A run's state needs no AST: it is a stack of frames, each

```json
{ "function": 1, "pc": 7, "slots": [ … ], "error": "", "result": null,
  "defers": [ { "region": 0, "values": { "1": "api" } } ], "jobs": ["j1"], "ending": null }
```

with `pc` the next instruction (or, while yielding, the one it yields at), `ending` set once the frame is ending (and to which defer it has got), plus the run's pending yield, its handler queue and its jobs, and the hashes of the `sources` of the runa-bin it runs. A state saved against one set of hashes is not resumed against another.

## How the debugger maps a run back

* **Line breakpoint** on line L of file F: `RunaBin::statements_on_file_line(F, L)` gives the statements beginning there in the functions of that file (or, inside a multi-line text, covering it); the run stops when a frame's `pc` reaches one of their `entries`. `SourceMap::statements_on_line(L)` looks in every file, as for a program of one.
* **`ask` breakpoint**: stop before any `ask` instruction.
* **Event breakpoint** (`on edit "…"`): stop at instruction 0 of the handler's function when a matching event queues it.
* **Watch**: `locals_at(pc)` maps a name to its slot; stop after an instruction that writes it.
* **`step`**: run until any frame's `pc` is a statement entry (`is_statement_entry`), entering calls.
* **`next`**: the same, but only in the current frame or one below it in the stack.
* **`finish`**: run until the current frame is popped.
* **`print`, `set`, `backtrace`**: frames give `(function, pc)`; `span_of(pc)` and `statement_of(pc)` give the line, in the function's `file`, `locals_at(pc)` the names.

## Version 4

Version 4 is version 3 with each source's `skills`, the skills the file references ([modules.md](modules.md#skills)), in the order written: `[{"alias": "design", "path": "skills/anthropic/skills/frontend-design", "name": "frontend-design"}]`. `alias` is the name the file's text knows the skill by, `path` the skill's folder from the cookbook root (a dependency's after `@<dependency>/`), and `name` the skill's name, its `SKILL.md`'s `name` else its folder's, which the agent has it installed under. runa-cc writes version 4 only for a program that references a skill, so a reader of version 3 still runs every other one; a version-3 or older runa-bin holding `skills` is refused as not holding together. `RunaBin::skill_of(file, alias)` finds a file's skill.

## Version 3

Version 3 is version 2 with one more operand, `{"kind": "prompt"}`, the run's prompt. runa-cc writes the oldest version that holds the program: 3 when a rule or an instruction reads `prompt`, else 2, so a runtime that reads version 2 still runs every program that does not read it, and refuses one that does with a version error rather than misreading it. A version-2 runa-bin holding the operand is refused as not holding together. `RunaBin::reads_prompt` tells whether a program reads it, which a runtime uses to tell the agent the prompt itself when the program does not.

## Version 1

Version 1 is a program of one file: `source`, one `{"name", "hash", "length", "text"}`, in place of `sources`, and no `file` or `module` anywhere. `RunaBin::from_json` reads it as version 2: `source` as the one entry of `sources`, `file` 0 on every global, rule, handler and function, and `module` `""` on every function, so a runtime holds one shape. runa-cc writes version 2, 3 or 4 only, a lone file with one source.
