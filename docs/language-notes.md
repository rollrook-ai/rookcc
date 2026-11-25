# Language notes

What rookcc decides where the RookLang docs (the site's `rooklang/*.md` and `rook/docs/cawlang.md`) and today's parser (`server/roost/cawlang.py`) are silent or disagree. Where they disagree, rookcc follows the docs. `tests/fixtures/parity/differences.txt` lists every fixture on which rookcc and cawlang.py decide differently because of a note here.

## Input

- **The input is the bare program**, the text a playbook keeps as its `source`: roost stores a playbook's name, description and skills as fields of their own, and `source` holds only RookLang (`server/roost/playbooks.py`). rookcc does not read Markdown. Files conventionally end in `.rook`.
- A program is at most 100,000 characters, as cawlang.py counts them (characters, not bytes).
- Columns are counted in characters, from 1; JSON spans also carry byte offsets.

## Defer

The docs say a defer holds no `defer`, `fail`, `stop`, `break` or `continue`. cawlang.py also refused `async`, `wait` and `return`. rookcc follows the docs, read as "nothing in a defer leaves it":

- `async run` and `wait` are allowed in a defer. A job a defer starts is waited for as the defer region ends.
- A bare `return` is allowed and ends the defer, going on to the next one. `return <value>` is refused (RL0109): a defer cannot change its task's result.
- `break` and `continue` of a loop inside the defer are allowed; one that would leave the defer is refused (RL0108). `stop`, `fail` and `defer` are refused anywhere in a defer.
- A defer reads the variables in scope where it is written, with the values they had when it was kept. In `for b in list` / `defer do "Delete {b}."`, each defer deletes its own `b`. `error` is read as the defer runs: why the task ended.

## Names and scope

- **References are checked.** A `{name}` or `{name.field}` in any text, a reference value, and every `wait` name must resolve where it is written: to a variable set earlier in the same block or a block around it, in the same task or handler, then to a constant, then to `error` or `agent`. cawlang.py left these to fail as the program ran.
- **A task reads only its own variables** and the program's constants, as rook-caw's runtime does (its lookup stops at the task's frame). The example on the site's `inspecting.md` reads `{version}`, set by the task that runs `build`, inside `build`; rookcc refuses it. The page should pass the version some other way, or the language should decide to let a task read its caller's variables.
- A variable lasts from its `let` to the end of its block; a `let` inside an `if` body is gone after it. A second `let` of a name in an inner block shadows the outer one for that block; in the same block it replaces it.
- **Fields** are checked against the value's kind: a command result has `ok`, `out` and `code`; a job `result` and `error`; text, lists and answers have none. A job read with no field is its result.
- `agent.model` and `agent.harness` are built in (the site's overview tests `agent.model`); the runtime supplies them. `agent` with no field, or another field, is refused.
- **Keywords are reserved**: no task, variable or constant may be named one of the 34 keywords, and no variable or constant may be named `error` or `agent`. cawlang.py accepted `let in = "1"`.
- Constants cannot be set twice, and a constant's text names nothing: `{x}` in a constant is refused (RL0118), as rook-caw never filled it in. A handler's pattern names nothing either (RL0117).
- Rules, top-level and task rules, may name constants and `agent`, filled in as the rule is told.

## Values and conditions

- `for` over a value known not to be a list (text, a command result, an answer, a job) is refused (RL0112); cawlang.py left it to fail at run time.
- `is empty` tests text or a list; on a command result, an answer or a job it is refused (RL0116), with a hint to test `.out` or `.result`.
- `async run` is a value only as the whole of a `let`; anywhere else (a `for`, a `return`, a condition) it is refused (RL0023).
- `ask list` and `ask text` in a condition are refused, as in cawlang.py.
- `while … max n` takes 1 to 10,000; the default is 100.

## Text

- The escapes are `\"`, `\\`, `\n`, `\t`, `\{` and `\}`, in one-line and triple-quoted text alike.
- A literal brace is written `\{` or `\}`. cawlang.py also took a raw `{{` or `}}` as one; rookcc refuses it as a stray brace, as the docs mention only the escapes.
- `"""…"""` may open and close on one line; cawlang.py misread it. A triple-quoted text's first line is trimmed, its later lines lose the indentation they share, and blank lines at either end are dropped. Tokens may follow the closing quotes, as `while ask """…""" max 3`.
- A tab between tokens is whitespace; a tab in the indentation is refused (RL0002), and counts as two spaces for the rest of the line, so one tab does not set off a run of indentation faults.

## Warnings

rookcc warns, without refusing, about a statement after `stop`, `fail`, `return`, `break` or `continue` in the same block (RL0901), and about `return <value>` in a handler, which nothing reads (RL0902).

## Diagnostics

Every fault is reported, not only the first: a line that does not parse is reported and the next line is parsed; an `if`, `elif` or `while` whose condition does not parse still has its body checked; a `let` whose value does not parse still sets its name, so later reads of it are not reported too. Codes are listed in [diagnostics.md](diagnostics.md).

## Calling rookcc from roost

Until there are Python bindings, roost can run `rookcc build - --format json -o -` with the source on stdin, reading the rookbin from stdout and the diagnostics report from stderr (or `rookcc check - --format json` to check only), and map the first error's `span.start` onto `CawSyntaxError(line, column, message)` for its API, or return every diagnostic.
