# Language notes

What runa-cc decides where the Runa docs (the site's `runa/*.md` and `rook/docs/cawlang.md`) and today's parser (`server/roost/cawlang.py`, named for CawLang, as Runa was called before it was RookLang) are silent or disagree. Where they disagree, runa-cc follows the docs. `tests/fixtures/parity/differences.txt` lists every fixture on which runa-cc and cawlang.py decide differently because of a note here.

## Input

- **The input is Runa modules**: a cookbook, a directory of `.runa` files with a `cookbook.toml` that names it and its entry, or a lone `.runa` file, each file a module that imports others ([modules.md](modules.md)). A lone file with no imports is the bare program roost has kept as a cookbook's `source`, and compiles as before. runa-cc does not read Markdown. Files end in `.runa`; older lone programs end in `.rook`.
- A file is at most 100,000 characters, as cawlang.py counts them (characters, not bytes).
- `import` and `from` begin a statement only at the top level, and are not reserved: a variable may still be named `from`. cawlang.py knows neither.
- Columns are counted in characters, from 1; JSON spans also carry byte offsets.

## Defer

The docs say a defer holds no `defer`, `fail`, `stop`, `break` or `continue`. cawlang.py also refused `async`, `wait` and `return`. runa-cc follows the docs, read as "nothing in a defer leaves it":

- `async run` and `wait` are allowed in a defer. A job a defer starts is waited for as the defer region ends.
- A bare `return` is allowed and ends the defer, going on to the next one. `return <value>` is refused (RL0109): a defer cannot change its task's result.
- `break` and `continue` of a loop inside the defer are allowed; one that would leave the defer is refused (RL0108). `fail` and `defer` are refused anywhere in a defer; `warn` is allowed.
- A defer reads the variables in scope where it is written, with the values they had when the `defer` statement ran, as Go evaluates a deferred call's arguments. In `for b in list` / `defer do "Delete {b}."`, each defer deletes its own `b`. `error` is read as the defer runs: why the task ended.

## Names and scope

- **References are checked.** A `{name}` or `{name.field}` in any text, a reference value, and every `wait` name must resolve where it is written: to a variable set earlier in the same block or a block around it, in the same task or handler, then to a global of the module or one it imports by name, then to a built-in name: `prompt`, `error`, `agent`, or in a handler `subject`. `{module.global}` and `{a.b.global}` read a global of an imported module. cawlang.py left these to fail as the program ran.
- **Scope is Go's.** A top-level `let` declares a global of its module, read from every task and handler of the module, and of a module that imports it, and never written. A `let` in a task or handler declares a local, which may shadow a global of its name. A task does not see the locals of the task that runs it: values reach it as parameters.
- **Parameters**, Go-style: `task build(version)`, `task deploy(env, version)`. A task with none is written `task name` or `task name()`. Parameters are the callee's first locals; their kind is known only as the task runs, so a field read on one (`{version.out}`) is checked only against the fields any value has (`ok`, `out`, `code`, `result`, `error`).
- **Arguments**: `run build(version)`, `run deploy("prod", v)`, and `async run build(v)`. An argument is any value but a `run` or an `async run`, read before the task starts. A call gives exactly one argument per parameter (RL0119). Handlers take no parameters; a handler reads what set it off as the built-in `subject` (the path edited, the command run, or the prompt), which a task cannot read. `start` may name a task that takes parameters: their values are the run's arguments, given by whoever launches the run, and a run cannot start without a value for each.
- **The run's prompt**: every run has a prompt, the words it was started with: what the user first said to the session, the prompt a spawn or a launch gave, or what the debugger set before the run began; `""` when there were none. A program reads it as the built-in `prompt`, `{prompt}` in any text (a rule's included) and `prompt` as a value, in every task, handler and defer, of the entry and of every module alike. It is text, with no fields, and read-only: nothing in the language writes it. Where `start` inputs are values the launcher must give one by one, the prompt is free text the run always has, so a program that wants the user's request reads `prompt` rather than declaring a parameter for it. `let words = prompt` keeps it like any text; `if prompt is empty` tests whether the run was given one.
- **`prompt` may be shadowed**, unlike `error`, `agent` and `subject`: a global, variable, `for` variable or parameter named `prompt` is accepted, as programs written before it existed may have one, and hides the built-in where it is seen, with a warning (RL0906). A task named `prompt` hides nothing, as tasks are not read as values.
- **Return values**: `let r = run build(v)` keeps the value `build` returns, of whatever kind (a list stays a list, a command result keeps its fields), or empty text when it returns none. `let job = async run build(v)` keeps the job, and `job.result` is the value its task returned.
- The site's examples (`task.md`, `run.md`, `async.md`, `inspecting.md`, `return-warn-fail.md`) are written in this form, and `tests/site_examples.rs` checks each.
- A variable lasts from its `let` to the end of its block; a `let` inside an `if` body is gone after it. A second `let` of a name in an inner block shadows the outer one for that block; in the same block it replaces it.
- **Fields** are checked against the value's kind: a command result has `ok`, `out` and `code`; a job `result` and `error`; text, lists and answers have none. A job read with no field is its result; a value returned through `run` keeps the kind it had.
- `agent.model` and `agent.harness` are built in (the site's overview tests `agent.model`); the runtime supplies them. `agent` with no field, or another field, is refused. `agent.memory` and `agent.context`, for data to flow between the program and the agent, are planned.
- **Keywords are reserved**: no task, parameter, variable or global may be named one of the 35 keywords (`warn` among them, and `stop`, kept so its use is refused with a note), and no parameter, variable or global may be named `error`, `agent` or `subject` (one named `prompt` is warned of, above). cawlang.py accepted `let in = "1"`.
- Globals cannot be set twice, and a global's text names nothing: `{x}` in a global is refused (RL0118), as rook-caw never filled it in. A handler's pattern names nothing either (RL0117).
- Rules, top-level and task rules, may name globals, `agent` and `prompt`, filled in as the rule is told.

## Ending a task: return, warn and fail

- **`stop` is gone**, folded into `return`: a bare `return` ends the task or handler as running out does, and `return <value>` also gives a value. `stop` is refused (RL0024) with a note to use `return`.
- **`warn <text>`** records a warning in the trace and shows it to the user; the run carries on, with no turn of the agent's. It lowers to a `warn` instruction.
- **`fail <text>`** ends the task as failed; the text is its `error`, which the task that ran it reads.

## Values and conditions

- `for` over a value known not to be a list (text, a command result, an answer, a job) is refused (RL0112); cawlang.py left it to fail at run time.
- `is empty` tests text or a list; on a command result, an answer or a job it is refused (RL0116), with a hint to test `.out` or `.result`.
- `run` and `async run` are values only as the whole of a `let`; anywhere else (a `for`, a `return`, a condition, an argument) they are refused (RL0023).
- `ask list` and `ask text` in a condition are refused, as in cawlang.py.
- `while … max n` takes 1 to 10,000; the default is 100.

## Text

- The escapes are `\"`, `\\`, `\n`, `\t`, `\{` and `\}`, in one-line and triple-quoted text alike.
- A literal brace is written `\{` or `\}`. cawlang.py also took a raw `{{` or `}}` as one; runa-cc refuses it as a stray brace, as the docs mention only the escapes.
- `"""…"""` may open and close on one line; cawlang.py misread it. A triple-quoted text's first line is trimmed, its later lines lose the indentation they share, and blank lines at either end are dropped. Tokens may follow the closing quotes, as `while ask """…""" max 3`.
- A tab between tokens is whitespace; a tab in the indentation is refused (RL0002), and counts as two spaces for the rest of the line, so one tab does not set off a run of indentation faults.

## Warnings

runa-cc warns, without refusing, about a statement after `fail`, `return`, `break` or `continue` in the same block (RL0901), about `return <value>` in a handler, which nothing reads (RL0902), and about a global, variable or parameter named `prompt`, which hides the run's prompt (RL0906).

## Diagnostics

Every fault is reported, not only the first: a line that does not parse is reported and the next line is parsed; an `if`, `elif` or `while` whose condition does not parse still has its body checked; a `let` whose value does not parse still sets its name, so later reads of it are not reported too. Codes are listed in [diagnostics.md](diagnostics.md).

## Calling runa-cc from roost

Until there are Python bindings, roost can run `runa-cc build - --format json -o -` with a lone program's source on stdin (or `runa-cc build <dir> --format json -o -` for a cookbook it has written out), reading the runa-bin from stdout and the diagnostics report from stderr (or `runa-cc check - --format json` to check only), and map the first error's `span.start` onto `CawSyntaxError(line, column, message)` for its API, or return every diagnostic.
