# runa-bin, version 6

runa-bin is what runa-cc compiles a Runa program to, what runa-rt runs and what runa-gdb debugs. It is JSON. Every task and every handler is a *function*: a flat list of *instructions* with stable ids, so a run's place is always a function and an instruction. Values are typed (Python's `None`, `bool`, `int`, `float`, `str`, `list`, `dict`, `tuple`, and Runa's own `ShResult`, `Job`, `Timer`, `Window`, `Skill`, `Failure`); instructions read *expressions*, trees runa-rt evaluates at once with the evaluator of `crates/runa-eval`, which runa-cc also uses to compute globals. The Rust types are in `crates/runa-bin`; this page is the contract they implement. [python-syntax.md](python-syntax.md) is the language this compiles.

Version 6 is version 5 with timers and calls to RollRook: the instructions `sleep`, `timer`, `cancel` and `rollrook`, the `timer` constant and the `timer` type. Nothing else differs, so a program that uses no timer and calls no RollRook is written as version 5, which runtimes that know only version 5 still run, and one that does either is written as version 6 (`RunaBin::version_needed`: anything whose `op` is `sleep`, `timer`, `cancel` or `rollrook`, or whose `type` is `timer`). `RunaBin::from_json` reads versions 5 and 6. Version 5 replaced versions 1 to 4 outright; no reader reads those.

## The file

```json
{
  "format": "runa-bin",
  "version": 6,
  "compiler": "runa-cc 0.2.0",
  "sources": [ { "name": "main.runa", "hash": "sha256:…", "length": 412, "text": "…", "skills": [ … ] }, … ],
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
| `version` | `6` for a program that uses timers or calls RollRook, else `5` |
| `compiler` | the compiler that wrote it |
| `sources` | the files of the program, the entry first, then each module in the order first imported ([modules.md](modules.md)): the path from the cookbook root (the file name of a lone file, `null` for source from a string), `sha256:` and the SHA-256 of the UTF-8 bytes, the length in bytes, the text, and `skills`, the skills the file declares (left out when none): `[{"alias": "design", "path": "skills/frontend-design", "name": "frontend-design"}]`, `alias` the global that holds it, `path` its folder from the cookbook root (a dependency's after `@<dependency>/`), `name` its `SKILL.md`'s `name`, else its folder's. A *file index* is an index here |
| `globals` | the globals of every module, the entry's first, then each module's in the order of `sources`; a `GlobalId` is an index here |
| `rules` | the entry module's top-level `Rule`s, in order |
| `start` | the task `Start` names, a top-level task of the entry, or `null` |
| `handlers` | the handlers of every module, the entry's first, then each module's in the order of `sources`, each module's in the order written |
| `functions` | every task, then every handler; a `FunctionId` is an index here |
| `source_map` | debug information, one entry per function, in the same order; a runtime that only runs the program may ignore it |

A **span** everywhere is `{"start": {"line", "column", "offset"}, "end": {…}}`: lines and columns from 1, columns in characters (Unicode scalar values), byte offsets from 0, `end` just past the last character. A span is in the file of what holds it: a global's, a rule's or a handler's `file`, and for everything in a function and its source map, the function's `file`.

## Constants and types

A **constant** is a value fixed in the file: a global, a literal, a parameter's default. It is also the form a value takes whenever it crosses frames (an argument, a return value, a job's result, an inline defer's captured argument) and the natural form for a trace to log values in. It is tagged by `type`:

| `type` | Fields | Python |
|---|---|---|
| `none` | | `None` |
| `bool` | `value` | `True`, `False` |
| `int` | `value`, a 64-bit integer | `int` |
| `float` | `value`, a number, or the string `"inf"`, `"-inf"` or `"nan"` | `float` |
| `str` | `value` | `str` |
| `list` | `items`: constants | `list` |
| `tuple` | `items`: constants | `tuple` |
| `dict` | `entries`: `[[key, value], …]` in insertion order; keys `str`, `int` or `bool` | `dict` |
| `range` | `start`, `stop`, `step` (never 0) | `range(…)` |
| `skill` | `name`, `path` | a `Skill` |
| `sh_result` | `ok`, `out`, `code` (`-1` when the command did not exit on its own) | a `ShResult` |
| `job` | `id`, the run's id for the job | a `Job` |
| `timer` | `id`, the run's id for the timer | a `Timer` (version 6) |
| `window` | `id` (the window host's), `app`, `title` | a `Window` |
| `failure` | `failure` (the kind), `message`, `cause` (a failure constant, left out for none) | a `Failure` |

The failure kinds are `Failure`, `ValueError`, `TypeError`, `KeyError`, `IndexError` and `ZeroDivisionError`. `Failure` is the base: an `except Failure` catches every kind.

A **type** (`TypeSpec`), tagged by `type`, is what an annotation spells: `any`, `none`, `bool`, `int`, `float`, `str`, `list {item}`, `dict {key, value}`, `tuple {items}` (exactly these), `tuple_of {item}` (`tuple[T, ...]`), `union {options}`, `literal {values}` (constants), `range`, `sh_result`, `job {result}`, `timer` (version 6), `window`, `skill`, `failure {failure}`. A `bool` is an `int` and an `int` a `float`; `list` checks every item; `literal` compares values with `==`.

## Globals, rules, start and handlers

A global is `{"name", "value", "file", "span"}`, `value` a constant the compiler computed. A global never changes: reading it (`global` below) gives a fresh copy.

A rule is `{"text", "file", "span"}`, `text` an expression reading only globals of its module, `agent` and `prompt`, shown as text (as `do` shows its text) each time the rule is told.

A handler is `{"name", "event", "pattern", "function", "file", "span"}`. `name` is its `def`'s (after its module's name and a `.` for a module other than the entry), shown in the trace. `event` is `start`, `edit`, `command`, `prompt` or `idle`. `pattern` is the glob a path (`edit`; `*` within a directory, `**` across them) or a command (`command`; `*` anything) must match, the text a prompt must contain (`prompt`), or `null`. `function` is the handler's function, which begins by testing its `when=`, if it has one, and runs `decline` when it does not hold.

## Functions

```json
{
  "id": 1, "kind": "task", "name": "release.check", "module": "", "file": 0,
  "path": ["release", "check"], "parent": 0,
  "rules": [ … ],
  "param_count": 1,
  "params": [ { "name": "version", "type": { "type": "str" }, "default": null } ],
  "returns": { "type": "literal", "values": [ { "type": "str", "value": "tried" } ] },
  "doc": "Check the release.",
  "slot_count": 3,
  "regions": [ { "id": 0, "entry": 12, "end": 14 } ],
  "try_regions": [ { "start": 2, "end": 5, "clauses": [ { "kinds": ["ValueError"], "dest": 2, "target": 6 } ] } ],
  "instructions": [ { "id": 0, "op": "do", "text": { … } }, … ]
}
```

| Field | Is |
|---|---|
| `id` | its index in `functions` |
| `kind` | `task` or `handler` |
| `name` | a task's path joined by `.`, after its module's name and a `.` for a module other than the entry (`optimize.diagnose.diagnose`); a handler's `def` name, likewise |
| `module` | the module it is written in, as imports name it; `""` for the entry |
| `file` | the index in `sources` of its file |
| `path` | a task's names from the top level of its module down; empty for a handler |
| `parent` | the task this one is written in; `null` at the top level and for a handler |
| `rules` | a task's rules, in force from its start to its end, however it ends: for a task of a module other than the entry, that module's top-level rules first, then the task's own `Rule(…)`s |
| `param_count` | how many parameters it takes, the length of `params` |
| `params` | each parameter: its `name`, its annotated `type` (`null` when not annotated) and its `default` (a constant, `null` for none) |
| `returns` | the annotated return type; `null` when not annotated |
| `doc` | the docstring; `null` for none |
| `slot_count` | how many slots its frame holds |
| `regions` | its defer regions, by `RegionId` |
| `try_regions` | its try regions, innermost first ([Failures](#failures)) |
| `instructions` | its instructions; a frame begins at instruction 0 |

Tasks come first, module by module in the order of `sources`, each module's numbered breadth first in the order written (its top-level tasks, then the tasks inside them); handlers follow, in the order of `handlers`. Every call and `Async` was resolved by the compiler, so instructions name functions by id.

The instructions of a function are laid out as: the handler's `when=` and its `decline` (handlers only), the body, the body's `end`, then each defer region in the order its `defer` instruction is reached in the text, each ending in `defer_end`. An instruction's id is its index; ids are stable for given sources.

### Frames, slots and the heap

A frame is `slot_count` slots and a **heap** of the lists and dicts its slots refer to. The first `param_count` slots are the parameters. Every local of a task has one slot for the whole task, as Python scopes names; temporaries (a turn's answer inside an expression, a loop's cursor or counter, a comprehension's variables, an inline defer's captured arguments, a failure an `except` keeps) have slots of their own. A slot is unset until written; reading an unset slot raises `Failure`.

Within a frame, lists and dicts are shared as Python shares them: `a = xs; a.append(1)` changes `xs`. Between frames they are **copied**: a `call` or `spawn` gives the callee copies of its arguments, `return` gives the caller a copy of the value, a job's `result` is a copy, and a `defer` copies its captured slots. runa-eval's `Frame` (slots and heap) is serializable as it is, so a runtime persists frames with their heaps; `Evaluator::to_constant` and `from_constant` make the copies.

### Expressions

An **expression** is tagged by `kind`. runa-rt evaluates it with `runa_eval::Evaluator`, which gives Python 3.12's semantics for each operator, built-in and method listed in [python-syntax.md](python-syntax.md); everything the evaluator does is deterministic, so replaying a run re-evaluates it. Each failure an expression raises (a `KeyError`, a `TypeError`, a limit) is raised at the instruction that evaluates it.

| `kind` | Fields | Is |
|---|---|---|
| `const` | `value` | a constant |
| `slot` | `slot` | the slot's value |
| `global` | `global` | a fresh copy of a global |
| `prompt` | | the run's prompt, a `str`, `""` when none |
| `subject` | | in a handler's function, what set it off: the path edited (relative to the project), the command run, or the prompt; `""` for `start` and `idle` |
| `error` | | in a defer region, why the frame is ending: `""` when it ran out or returned, else the failure's message |
| `agent` | `field`: `model` or `harness` | a fact about the agent the run is in |
| `list`, `tuple` | `items` | a new list or tuple, items evaluated left to right |
| `dict` | `entries`: `[{key, value}]` | a new dict, key then value, left to right |
| `unary` | `op` (`neg`, `pos`, `not`), `operand` | |
| `binary` | `op` (`add`, `sub`, `mul`, `div`, `floor_div`, `mod`, `pow`), `left`, `right` | both evaluated, left first |
| `compare` | `left`, `comparisons`: `[{op, right}]`, `op` one of `eq` `ne` `lt` `le` `gt` `ge` `in` `not_in` `is` `is_not` | a chain, `a < b <= c`, stopping at the first that does not hold; `is` and `is_not` only ever against `None` |
| `and`, `or` | `operands` | the first false (`and`) or true (`or`) operand, else the last, evaluating no more than needed |
| `if` | `test`, `then`, `else` | only the branch taken is evaluated |
| `call` | `function`, `args`, `kwargs` (`[{name, value}]`, left out when empty) | a Python built-in (`len` `range` `str` `int` `float` `bool` `list` `dict` `tuple` `enumerate` `zip` `min` `max` `sum` `sorted` `reversed` `any` `all` `abs` `round` `repr`) or a failure kind (`Failure` `ValueError` `TypeError` `KeyError` `IndexError` `ZeroDivisionError`) called to make a failure |
| `isinstance` | `value`, `types`: type specs | whether the value is of one of the types |
| `method` | `receiver`, `method`, `args`, `kwargs` | a method of `str`, `list` or `dict` by its Python name, the receiver evaluated first; a method Runa does not list raises `TypeError` |
| `field` | `value`, `field` | `ok`, `out`, `code` of a `ShResult`; `result`, `error`, `done` of a `Job` (asked of the runtime; reading `result` of a failed job raises its failure); `app`, `title` of a `Window`; `message` of a `Failure` |
| `index` | `value`, `index` | an item of a `str`, `list` or `tuple` (negative from the end) or a key of a `dict` |
| `slice` | `value`, `lower`, `upper`, `step` (each left out for none) | |
| `format` | `parts`: `[{"text": "…"} \| {"field": {value, conversion, spec}}]`, `conversion` `r`, `s` or left out, `spec` parts again, left out for none | an f-string. A field with no spec and no conversion shows a value as `show` does (below) |
| `list_comp` | `element`, `generators` | a list comprehension, or a generator expression evaluated at once |
| `dict_comp` | `key`, `value`, `generators` | |

A **generator** is `{"target", "iterable", "conditions"}`: each item of the iterable goes into `target` (slots the compiler set aside for the comprehension), and the item is kept when every condition is true. Generators nest outermost first.

**Showing a value as text** (the text of `do`, `ask`'s question, `warn`, a rule, `sh`'s command, an f-string field with no spec): Python's `str()`, except `None` shows as `""`, a `Skill` as the runtime's description of it (runa-rt fills in, for example, "the skill frontend-design, at …/SKILL.md"; `Host::skill_text`), a `Job` as its result, and a `Window` as its description, "the window {title} of {app}". This is `Evaluator::show`.

A **target** is where a value goes, tagged by `kind`: `slot {slot}`; `index {value, index}`, an item of a list or a key of a dict, `value` and `index` evaluated after the value assigned; `unpack {targets}`, a sequence of exactly as many items, each into its target in order.

### Instructions

Every instruction is `{"id": n, "op": "<op>", …}`. Unless the table says otherwise it falls through to the next.

| `op` | Fields | Does |
|---|---|---|
| `do` | `text`, `on` | **yields**: hands the agent the text, shown as text, as its next step; with `on` (a `Window` or a `list[Window]`), gives the agent computer use on exactly those windows for the turn. Resumes at the next instruction when the agent ends its turn |
| `ask` | `form`, `question`, `options`, `among`, `on`, `dest` | **yields**: asks the agent; the typed answer goes to `dest`. `form` `yes` gives a `bool` (the reason kept in the trace), `text` a `str`, `list` a `list[str]`, `choice` a `str` that is one of `options` (a `list` or `tuple` of `str`; an answer that is none of them is asked again), `window` a `Window \| None` picked among `among` (a `list[Window]`; `null` for every window on screen), `windows` a `list[Window]`. Unanswered after three more turns, raises `Failure` |
| `sh` | `command`, `dest` | runs the command, shown as text, in the project without the agent (ten minutes at most) and keeps its `ShResult` in `dest`; a non-zero exit raises nothing |
| `windows` | `query`, `app`, `title`, `dest` | asks the window host, without the agent: `app` the app's windows front to back (`list[Window]`, `[]` when none), `window` the frontmost window of the app whose title contains `title` case-insensitively, or the frontmost with `title` `null` (`Window \| None`), `stage` the windows RollRook's stage manages in stage order (`list[Window]`). Where no window host is, raises `Failure("no window host here")` |
| `rollrook` | `call`, `args`, `dest` | asks RollRook on the machine of the run, without the agent, and keeps its answer in `dest` (dropped when `null`). `call` names the function of `rollrook` and `args` holds one value per parameter, in order, defaults filled in by the compiler: `notify` (`title`, `body`, `level`; gives `None`), `ask_user` (`question`, `choices`, `None` or a `list` or `tuple` of `str`; gives a `str`, one of `choices` when given, and raises `Failure("the user declined to answer")` when the user skips), `list_events` (`days`; a `list` of `dict[str, str]`), `list_mail` (`query`, `limit`, `unread`; a `list` of `dict[str, str]`), `read_mail` (`id`; a `dict[str, str]`). Where RollRook is not, raises `Failure("no RollRook here")`. Version 6 |
| `assign` | `target`, `value` | evaluates the value, then keeps it in the target |
| `eval` | `value` | evaluates the value for what it does (`items.append(x)`) and drops it |
| `print` | `values`, `sep` | writes one line to the run's trace and log: each value as Python's `str()` shows it (`None` as `None`), joined by `sep` (a `str` or `None`, `null` for `" "`), evaluated after the values. Never sent to the agent, and not a warning |
| `jump` | `target` | goes on at `target` |
| `branch` | `test`, `then`, `else` | goes on at `then` when the value is true by Python's truth, else at `else` |
| `iter_start` | `dest`, `iterable` | keeps a cursor over the value in `dest`: a `list` walked live by index, as Python does; a `tuple`, `str`, `range` or a `dict`'s keys from a snapshot. A value that is not iterable raises `TypeError` |
| `iter_next` | `iter`, `item`, `done` | a `for` loop's head: the cursor's next item goes into the target `item`, or, with none left, the run goes on at `done` |
| `round_start` | `counter` | keeps 0 in `counter` |
| `round` | `counter`, `max`, `done` | a `while` loop's head, before its condition: with `max` rounds begun, goes on at `done`; else counts one more round. Emitted only for a loop with `MaxRounds(n)` or whose condition or body holds a turn, a task call, `Async`, `Sh`, a window query, `Sleep`, `After`, `Every` or a call to RollRook (then `max` is 100) |
| `call` | `function`, `args`, `dest` | evaluates the arguments, one per parameter in order (the compiler filled in keywords and defaults), and pushes a frame for the task with copies of them in its first slots. When that frame ends, keeps a copy of what it returned in `dest` (`None` when it returned nothing) unless `dest` is `null`, and goes on; when it ends failed, raises its failure here |
| `spawn` | `function`, `args`, `dest` | evaluates the arguments and starts the task with copies of them as a job, beside this frame, in a subagent (in turn, as `call`, where no subagent can be); keeps the `Job` in `dest` when it is not `null`, and records it as one of the frame's jobs. A failed job does not fail this frame |
| `wait` | `jobs` | **yields** until the jobs (each value a `Job`), or with `null` every job the frame started, have ended |
| `sleep` | `seconds` | **yields**, with no turn of the agent, until `seconds` (an `int` or `float`, 0 or more) have passed, then goes on. Timers that come due meanwhile run on top of the frame. Seconds below 0 or not finite raise `ValueError`, a value that is not a number `TypeError`. Version 6 |
| `timer` | `function`, `args`, `seconds`, `every`, `dest` | evaluates the arguments, one per parameter in order, and the seconds, and sets a timer that runs the task with copies of them in the run's own agent, between its turns: once `seconds` from now, or, with `every`, every `seconds`, the first time `seconds` from now. Keeps the `Timer` in `dest` when it is not `null`, and goes on at once. Seconds below 0, not finite, or below 1 (`Op::TIMER_EVERY_MIN_SECONDS`) for `every` raise `ValueError`; a value that is not a number `TypeError`. Version 6 |
| `cancel` | `timer` | cancels the timer (a `Timer`, else `TypeError`): it runs no more, a firing already running finishing. A timer that has run out or was cancelled is left as it is. Version 6 |
| `return` | `value` | ends the frame as running out would, with the value (`null` for `None`) as what the caller's `call` keeps and a job's `result` |
| `warn` | `text` | records the text, shown as text, as a warning in the trace and shows it to the user; the run carries on, with no turn of the agent's |
| `raise` | `value`, `cause` | raises the failure `value` evaluates to (anything else raises `TypeError`), with `cause` (a `Failure` or `None`; left out for none) kept as its cause, shown in the trace |
| `end` | | the end of the body: ends the frame as running out |
| `defer` | `region`, `capture` | keeps the region with copies of the current values of the `capture` slots (empty for a block defer, which reads the frame's slots as they are when it runs) |
| `defer_end` | | the end of a defer region: goes on with the frame's ending |
| `decline` | | a handler whose `when=` does not hold: pops the frame with no defers, no rules and no trace of a run |

Only `do`, `ask`, `wait` and `sleep` yield; everything between two of them runs at once. How a runtime runs a timer's task, skips a firing that would overlap the last and keeps a run alive while timers are pending is [python-syntax.md](python-syntax.md#timers)'s and runa-rt's.

**Limits.** runa-rt bounds the work done between two yields to 1,000,000 evaluation steps (`Budget::BUDGET_STEPS`; the evaluator counts one per node it evaluates and one per item a built-in, method or comprehension walks, and runa-rt adds one per instruction run), a `str` to 10 MB and a `list`, `dict` or `tuple` to 100,000 items. Past any of them it raises `Failure("the program computed too long without a step")` (or the size's message), which a `try` can catch. `Budget::reset` is called at each yield.

### Failures

A failure is raised at an instruction: by `raise`, by an expression (a `KeyError`, a `TypeError`, a limit), by an unanswered `ask`, by a declined irreversible action (`Failure("the user declined: …")`), by a window closed before its turn, or by a `call` whose callee ended failed. Then:

1. **Try regions.** A try region is `{"start", "end", "clauses"}`: the instructions `[start, end)` it protects. Regions are listed innermost first. The runtime takes each region holding the instruction, in order, and in it the first clause that matches: a clause `{"kinds", "dest", "target"}` matches when `kinds` is `null` (every failure, as a `finally` uses) or names the failure's kind, or `Failure`. It keeps the failure in `dest` (when not `null`) and goes on at `target`. A region holding the instruction with no matching clause passes the failure to the next region.
2. **The frame ends failed** when no region catches it: its error is the failure's message, and it ends as below. Its caller's `call` then raises the same failure at the `call`, and so on up; the run ends failed when the start task or a handler ends failed. A job that ends failed records its failure, which `job.error` shows and reading `job.result` raises.

How the compiler uses regions: for `try: B except K as e: H else: E finally: F` it emits B, a jump to E, each H, E, then F on the normal path; a region over B with one clause per `except` (`dest` the slot of `e`, or a hidden slot); and, when there is a `finally`, a region over B, the handlers and E with one clause of `kinds` `null` whose target runs F again and then raises the kept failure. A `return`, `break` or `continue` leaving a `try` with a `finally` jumps to a copy of F placed after the statement, outside both regions, that then returns, breaks or continues. A bare `raise` in an `except` raises the slot that `except` kept.

### How a frame ends

A frame ends at `return`, `end`, or a failure no region catches. Then, in order:

1. Its result is kept for `return`, and its error is set: `""` for running out and `return`, the failure's message for a failure.
2. It waits, yielding, for every job it started that has not ended.
3. It runs its kept defers, the one kept last first. For each: the `capture` slots are given back the copies kept with it, and the run goes on at the region's `entry` until its `defer_end`. The region reads `error` as the frame's error. A failure escaping a region is recorded in the trace and the next region runs; a region's jobs are waited for at its `defer_end`. Try regions inside a defer region catch as anywhere else.
4. The task's rules are lifted and the frame is popped. A `call` that pushed it keeps its result, or raises its failure; a job it ran has ended, with its result or its failure.

Nothing in a region leaves it: the compiler refuses `raise` and `Fail` in a block defer outside a `try` inside it, and compiles a bare `return` in a block defer to a `jump` to the region's `defer_end`.

### Run arguments

`start`'s task takes its parameters from the launch, which gives text. A parameter with a `type` is parsed from that text (`int`, `float`, `bool` from `true`/`false`, JSON for `list`, `dict` and `tuple`, a union tried in order, a literal matched; `Evaluator::parse_argument`), a parse failure refusing the launch; one with no `type` stays `str`. A parameter with a `default` may be left out.

**Type checks.** A task's parameters with a `type` are checked as it begins (`Evaluator::check_type`), and its value against `returns` as it returns, each raising `TypeError` on a mismatch.

## How each construct lowers

| Runa | Instructions |
|---|---|
| `Do(t, on=w)` | `do` |
| `x = Ask(q)`, `AskText`, `AskList`, `AskChoice(q, options)`, `AskWindow(q, among=…)`, `AskWindows` | `ask` into a temporary, then `assign` (`yes`, `text`, `list`, `choice`, `window`, `windows`) |
| `x = Sh(c)` | `sh`, then `assign` |
| `GetWindows(a)`, `GetWindow(a, title=…)`, `StageWindows()` | `windows` (`app`, `window`, `stage`) |
| `Notify(…)`, `AskUser(…)`, `ListEvents(…)`, `ListMail(…)`, `ReadMail(…)` | `rollrook` (`notify`, `ask_user`, `list_events`, `list_mail`, `read_mail`); as a statement, `dest` `null` |
| `x = expr`, `x += v`, `a, b = …`, `d[k] = v` | `assign` |
| `items.append(x)` and other expression statements | `eval` |
| `print(…)` | `print` |
| `t(a, b=1)` / `x = t(a)` | `call` with `dest` `null` / a temporary |
| `Async(t, a)` / `j = Async(t, a)` | `spawn` |
| `Wait(j)` / `Wait()` | `wait` with those jobs / `null` |
| `Sleep(s)` | `sleep` |
| `After(s, t, a)` / `t1 = Every(s, t, a)` | `timer` with `every` `false` / `true`, `dest` `null` / a temporary then `assign` |
| `Cancel(t1)` | `cancel` |
| `if` … `elif` … `else` | each condition's branches, its body, `jump` to the end |
| `for x in v` | `iter_start`, head: `iter_next`, body, `jump` head |
| `while MaxRounds(n) and c` | `round_start`, head: `round`, c's branches, body, `jump` head |
| `while c` | as above with `max` 100 when the loop holds a step, else no counter: head: c's branches, body, `jump` head |
| `break` / `continue` | `jump` to the loop's exit / head, through any `finally` |
| `return v`, `Warn(t)`, `Fail(t)`, `raise e from c` | `return`, `warn`, `raise Failure(t)`, `raise` |
| `try` | the body, handlers, `else` and `finally` with try regions ([Failures](#failures)) |
| `Defer(f, *args)` | `assign` of each argument to a slot, `defer` capturing them, and a region calling `f` on them (`do`, `warn`, `print`, `sh` or `call`) |
| `@Defer def …` | `defer` capturing nothing, and a region holding the block's body |
| a handler's `when=` | its branches, `decline`, the body |

A condition holding no step is one `branch` on the whole expression. One holding a step lowers to branches, left to right, evaluating no more than needed (`a and b` takes `b`'s step only when `a` holds); each step goes into a temporary slot that the `branch` tests. In any other expression, each step (a turn, a task call, `Async`, `After`, `Every`, `Sh`, a window query), and each `and`, `or`, conditional or comprehension holding one, becomes its instructions into a temporary slot, in the order written, and the rest of the expression reads those slots. A comprehension holding `Async` lowers to loops of `iter_start`, `iter_next`, `spawn` and `assign`.

## The source map

`source_map.functions[f]` describes function `f`:

```json
{
  "function": 0,
  "span": …,
  "statements": [ { "id": 0, "kind": "assign", "span": …, "entries": [0] }, … ],
  "instructions": [ { "span": …, "statement": 0 }, … ],
  "locals": [ { "name": "version", "slot": 0, "type": "str", "from": 0, "to": 9 } ],
  "regions": [ { "region": 0, "span": … } ]
}
```

| Field | Is |
|---|---|
| `span` | the task or handler as written, body included |
| `statements` | every statement, by `StatementId`: its kind (`do`, `assign`, `if`, `elif`, `for`, `while`, `call`, `async`, `wait`, `sleep`, `timer` for `After` or `Every` as a statement, `cancel`, `break`, `continue`, `warn`, `fail`, `return`, `defer`, `condition` for a handler's `when=`, `end` for the end of a body or of a defer region, `print`, `raise`, `sh`, `expr`, `try`, `except`, `else`, `finally`, `rollrook` for a call to RollRook as a statement), its span (a block opener's first line only), and the instructions it begins at: its first, and for a loop its head too |
| `instructions` | one per instruction: its span (a turn, a call or a command inside a statement has its own; others their statement's) and its statement |
| `locals` | each named slot, with the type the compiler infers for it (`list[str]`, `Any` when it does not know) and the instructions `[from, to)` where its name reads it: the whole function, as Python scopes names |
| `regions` | the `Defer` each region came from |

## What runtime state refers to

A run's state needs no syntax tree: a stack of frames, each its function, `pc` (the next instruction, or the one it yields at), its `runa_eval::Frame` (slots and heap), its error and result, its kept defers with their captured copies, its jobs and its ending, plus the run's pending yield, handler queue, jobs and timers, and the hashes of `sources`. A state saved against one set of hashes is not resumed against another.

## How the debugger maps a run back

* **Line breakpoint** on line L of file F: `RunaBin::statements_on_file_line(F, L)` gives the statements beginning there (or, inside a multi-line text, covering it); the run stops when a frame's `pc` reaches one of their `entries`.
* **`ask` breakpoint**: stop before any `ask` instruction.
* **Event breakpoint**: stop at instruction 0 of the handler's function when a matching event queues it.
* **Watch**: `locals_at(pc)` maps a name to its slot; stop after an instruction that writes it. A watch expression is evaluated with runa-eval against the frame.
* **`step`**, **`next`**, **`finish`**: as before, by `is_statement_entry`.
* **`print`, `set`, `backtrace`**: `span_of(pc)` and `statement_of(pc)` give the line; `set` parses a Python literal into a constant and puts it in the slot with `from_constant`.
