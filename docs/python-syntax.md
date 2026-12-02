# Runa in Python's syntax

Status: the language's design, approved and implemented in runa-cc (version 1 of the Python syntax, runa-bin 5); runa-rt implements the runtime side from [runa-bin.md](runa-bin.md). It maps every construct of Runa's earlier syntax onto a Python-shaped surface, defines the subset of everyday Python that Runa supports and what each part means in Runa, adds skills and windows, lists what stays refused, says what this needs from runa-bin and runa-rt, and ends with bye-world rewritten (`crates/runa-cc/tests/fixtures/bye-world`, which compiles clean) and the decisions taken on the questions it left open. [grammar.md](grammar.md) is the grammar, [diagnostics.md](diagnostics.md) the codes (where a code this page proposed was taken, it gives the number used), and [language-notes.md](language-notes.md) what runa-cc decides where this page is silent.

## What stays and what changes

Runa keeps its compiler, runa-cc, its runtime, runa-rt, its debugger, runa-gdb, and the runa-bin format. A program is never run by Python. The surface becomes Python's, and so does everyday computation: ints, floats, dicts, indexing, string methods, comprehensions, `try`/`except` and type annotations, all evaluated by runa-rt.

> **This is no longer a surface change only.** Today's runa-bin and runa-rt know five value kinds, all text-like, and conditions over text. The subset below needs a real expression evaluator in runa-rt and typed values in runa-bin. It also changes the failure model: a failed call now fails its caller unless caught, where today the caller goes on. [What runa-bin and runa-rt need](#what-runa-bin-and-runa-rt-need) lists every change. Any earlier plan that said "runa-bin and runa-rt stay unchanged" no longer holds.

Four principles.

1. **Every Runa module is valid Python 3.12 syntax**, so editors, highlighters, `black`/`ruff format` and Python language servers work on `.runa` files opened as Python. Where Runa needs something Python lacks (a loop limit, a handler's condition, a defer), it is a call or a decorator of a built-in. runa-cc keeps its own parser and never runs CPython.
2. **Runa is a subset of Python, with Runa's meaning where they differ.** What is outside the subset is refused by name, with what to write instead ([Not supported](#not-supported)). Where Python reading and Runa meaning differ, the draft says so under **Python reads it as**.
3. **PascalCase names are Runa's, imported from `runa` or, for RollRook's, from `rollrook`; lowercase names are Python's built-ins or the cookbook's own.** A PascalCase call is either the agent's turn (`Do`, `Ask`…), the runtime's work outside the program (`Sh`, windows, RollRook's calls), or a declaration the compiler reads (`Rule`, `Skill`, `Start`, `Defer`…). Everything lowercase is plain computation that runa-rt evaluates at once.
4. **Only the agent is non-deterministic.** Everything that is not an agent turn, a command, a window query or a call to RollRook evaluates deterministically in runa-rt, so a run replays and forks exactly as it does today. That is why `random`, `time`, `datetime`, file I/O and arbitrary imports stay out: use `Sh` or ask the agent.

```python
from runa import Ask, Do, GetWindows, Sh
import runa as R            # then R.Do(…), R.GetWindows(…)
from typing import Literal, Optional
```

A Runa name used without being imported is refused: `Do is not imported here; add it to "from runa import …"`. Python's built-ins (`len`, `range`…) need no import, as in Python. `from runa import *` is refused, with the names the module uses in the note. No cookbook module or dependency may be named `runa`, `rollrook` or `typing`.

## Names at a glance

| From | Names | Agent turn? |
|---|---|---|
| `runa`: agent turns | `Do`, `Ask`, `AskText`, `AskList`, `AskChoice`, `AskWindow`, `AskWindows` | **yes**, one turn each |
| `runa`: jobs | `Async` (starts a subagent), `Wait` (yields until jobs end) | `Wait` yields; the job's own turns are its subagent's |
| `runa`: timers | `Sleep` (yields for a time), `After`, `Every` (run a task later), `Cancel` | no; the task a timer runs takes this agent's turns |
| `runa`: outside the program, no agent | `Sh`, `GetWindows`, `GetWindow`, `StageWindows` | no |
| `runa`: notes and failure | `Warn`, `Fail`, `Failure` | no |
| `runa`: declarations | `Rule`, `Skill`, `Start`, `Defer`, `MaxRounds` | no |
| `runa`: handler decorators | `OnStart`, `OnEdit`, `OnCommand`, `OnPrompt`, `OnIdle` | no |
| `runa`: types | `Window`, `Job`, `ShResult`, `Timer`, `Skill`, `Failure` | — |
| `rollrook`: RollRook on the machine of the run ([RollRook](#rollrook)) | `Notify`, `AskUser`, `ListEvents`, `ListMail`, `ReadMail` | no; `AskUser` waits on the user |
| Python built-ins, no import | `range` `len` `str` `int` `float` `bool` `list` `dict` `tuple` `enumerate` `zip` `min` `max` `sum` `sorted` `reversed` `any` `all` `abs` `round` `print` `isinstance` | no, evaluated by runa-rt |
| Python exceptions, no import | `ValueError` `TypeError` `KeyError` `IndexError` `ZeroDivisionError` | no |
| `typing` | `List` `Dict` `Tuple` `Optional` `Union` `Literal` `Any` | — |
| built-in values, lowercase, never imported | `prompt`, `error`, `agent`, `subject` | no |

## Lexical

| Construct | Today | New |
|---|---|---|
| comment | `# …` | unchanged |
| block | indentation, no colon | `:` then indentation; any consistent width of spaces, 4 recommended; a tab in indentation is still refused (RL0002) |
| names | letters, digits, `_`, `-` (`task review-pr-42`) | Python identifiers, so `review_pr_42`; a cookbook's own name keeps `-` and is imported with `_`, as today |
| reserved | 35 Runa keywords (`text`, `list`, `max`, `start`, `wait`…) | Python's keywords and soft keywords; `error`, `agent`, `subject`. `text`, `start`, `wait`, `empty`, `contains` become ordinary names. Binding a name that is imported or a Python built-in (`list = …`, `Do = …`) is refused (RL0122 / RL0115) |
| literals | text, lists of text, `true`/`false`; numbers only after `max` | `"…"` `'…'` `"""…"""` `f"…"` `r"…"`, ints, floats, `True`, `False`, `None`, lists, dicts, tuples |

### Text and interpolation

```python
# today
do "Tag release {version} and push the tag."

# new
Do(f"Tag release {version} and push the tag.")
```

- **Only f-strings interpolate.** In a plain string, braces are literal and need no escape, so shell, JSON and Python snippets in `Sh("…")` stay as written. A plain string holding `{name}` where `name` is a variable in scope gets a warning (proposed RL0907, "this text is not an f-string; {version} is not filled in").
- **Inside an f-string's braces**, any deterministic expression is allowed (as before Python 3.12, it cannot hold the f-string's own quote character; use the other one): `{len(files)}`, `{job.result}`, `{diag.threshold}`, `{", ".join(ids)}`, plus `!r`/`!s` and the format-spec mini-language for `str`, `int` and `float` (`{ratio:.1%}`). An agent turn, a task call, `Sh`, a window query or a call to RollRook inside braces is refused (proposed RL0031, "this would be a hidden step; keep it in a variable first"). Values are shown as Python's `str()` shows them, except: `None` shows as `""`, a window as its description, a skill as its reference ([Skills](#skills)), and a job as its result.
- **Literal braces in an f-string** are `{{` and `}}`. The escapes `\{` and `\}` are gone. Other escapes are Python's.
- **Triple-quoted text is dedented**, as today: first line trimmed, shared indentation removed, blank lines at either end dropped. *Python reads it as* text with its indentation kept. bye-world's heredoc relies on the dedent to put its `EOF` at column 0. A text that must keep its indentation goes in a plain one-line string with `\n`, or open question 6 adds a way.
- `"a" "b"` concatenation, `+` and `str.format` all work as in Python. `%`-formatting of text is refused (proposed RL0048, "use an f-string").

## Values, operators and built-ins

### The value types

| Type | Written | Notes |
|---|---|---|
| `str` | `"…"`, f-strings | |
| `int` | `32`, `-1`, `1_000` | 64-bit; overflow raises `ValueError`, Python does not (proposed limit) |
| `float` | `0.5`, `1e3` | IEEE double; `nan`/`inf` never come from literals |
| `bool` | `True`, `False` | |
| `None` | `None` | |
| `list[T]` | `[…]` | mutable |
| `dict[K, V]` | `{"k": v}` | keys are `str`, `int` or `bool`; insertion-ordered, as Python's |
| `tuple[…]` | `(a, b)`, `a, b` | immutable; from unpacking, `zip`, `enumerate`, `dict.items` |
| `ShResult` | `Sh(…)` | `.ok: bool`, `.out: str`, `.code: int`; true when `.ok` |
| `Job[T]` | `Async(…)` | `.result: T`, `.error: str`, `.done: bool` |
| `Timer` | `After(…)`, `Every(…)` | no fields; `Cancel(timer)` stops it |
| `Window` | window functions | `.app: str`, `.title: str` |
| `Skill` | `Skill(…)` | no fields |
| `Failure` | caught by `except` | `.message: str`; `str(failure)` is the message |

Today an answer to `ask` is its own kind. Now `Ask` gives a `bool`, and the reason stays in the trace, where the debugger shows it, as today. Today `ask text` and `ask list` give text and a list of text; `AskText` and `AskList` give `str` and `list[str]`.

Truth is Python's: `0`, `0.0`, `""`, `[]`, `{}`, `()` and `None` are false. A `ShResult` is true when `.ok`, as `if sh "…"` held on exit 0 today. A `Window` is always true; an absent window is `None`. A `Job` in a condition is refused (RL0116), with "test job.done, job.error or job.result".

### Operators

All evaluated by runa-rt, as Python evaluates them: `+ - * / // % **` on numbers; `+` and `*` on `str`, `list` and `tuple`; `== != < <= > >=`, chained (`0 < n <= limit`); `in` / `not in` on `str` (substring), `list`/`tuple` (an equal item) and `dict` (a key); `and`, `or`, `not`, short-circuiting; `x if c else y`; `is None` / `is not None` only (other uses of `is` are refused, proposed RL0040); indexing and slicing, negative indices included, on `str`, `list`, `tuple`, and indexing on `dict`. A wrong index raises `IndexError`, a missing key `KeyError`, `/ 0` `ZeroDivisionError`, and `"a" + 1` `TypeError` (refused at compile time when the types are known).

**`in` on a list changes meaning.** Today `list contains t` holds when one item *contains* `t`. Now `t in list` is Python's: an equal item. The old test is `any(t in item for item in items)`.

### Python built-ins

| Built-in | Supported | Notes |
|---|---|---|
| `len(x)` | `str`, `list`, `dict`, `tuple` | |
| `range(stop)`, `range(start, stop[, step])` | yes | iterated lazily; `list(range(…))` makes a list |
| `str(x)`, `int(x)`, `float(x)`, `bool(x)` | yes | `int("3 apples")` raises `ValueError`; `int(x, base)` too |
| `list(x)`, `dict(x)`, `tuple(x)` | from an iterable / pairs / `**`-free keywords | `dict(a=1)` allowed |
| `enumerate(x[, start])`, `zip(a, b, …)` | yes | `zip(…, strict=True)` too |
| `min`, `max` | of an iterable or of several arguments, `default=` | no `key=` (no function values) |
| `sum(x[, start])` | numbers | |
| `sorted(x, reverse=…)`, `reversed(x)` | yes | no `key=`; sort a list of tuples to sort by a field |
| `any(x)`, `all(x)` | yes | |
| `abs(x)`, `round(x[, n])` | yes | `round` is Python's banker's rounding |
| `isinstance(x, T)` | `T` one of the types above, or a tuple of them | narrows the type for the checker |
| `print(*values, sep=…)` | yes | writes a line to the run's trace and log, shown in RollRook's run view and by `runa-gdb`; never sent to the agent, and not a warning (`Warn` is). `file=`, `end=`, `flush=` refused |

**Methods.**

| On | Methods |
|---|---|
| `str` | `split`, `rsplit`, `splitlines`, `join`, `strip`, `lstrip`, `rstrip`, `lower`, `upper`, `title`, `startswith`, `endswith`, `replace`, `find`, `count`, `format`, `removeprefix`, `removesuffix`, `isdigit` |
| `list` | `append`, `extend`, `insert`, `pop`, `remove`, `index`, `count`, `copy`, `sort(reverse=…)`, `reverse`, `clear` |
| `dict` | `get`, `keys`, `values`, `items`, `pop`, `update`, `setdefault`, `copy`, `clear` |

A method not listed is refused at compile time when the receiver's type is known (proposed RL0049, "str has no method capitalize in Runa"), and raises `TypeError` at run time otherwise.

**Comprehensions.** List and dict comprehensions, with any number of `for` and `if` clauses, are allowed. A generator expression is allowed only as the sole argument of `any`, `all`, `sum`, `min`, `max`, `sorted`, `list`, `tuple`, `dict` or `str.join`, where it is evaluated at once. A comprehension holds deterministic expressions only: an agent turn, a task call, `Sh`, a window query or a call to RollRook inside one is refused (proposed RL0051, "write a for loop, so each step shows in the trace").

**Limits on deterministic work** (proposed). runa-rt bounds the work done between two yields to 1,000,000 evaluation steps (today 1,000 instructions), a value to 10 MB and a list or dict to 100,000 items. Past any of them the task fails with `Failure("the program computed too long without a step")`, which a `try` can catch.

## Typing

Annotations are optional. runa-cc checks them, and also infers types where it can, so an unannotated program is still checked against the built-ins' signatures. It is not mypy. There are no user-defined generics, protocols or `TypedDict`, and anything it cannot know is `Any` and checked at run time.

```python
from typing import Literal, Optional

candidates: int = 32

def verify(lead_id: str) -> Literal["dropped", "kept"]:
    …

def pick(chats: list[Window]) -> Optional[Window]:
    …
```

- **Allowed spellings:** `str`, `int`, `float`, `bool`, `None`, `list[T]`, `dict[K, V]`, `tuple[A, B]`, `tuple[T, ...]`, `T | None`, `A | B`; from `typing`: `List`, `Dict`, `Tuple`, `Optional`, `Union`, `Literal`, `Any`; from `runa`: `Window`, `Job[T]`, `ShResult`, `Skill`, `Failure`. Any other `typing` name (`Callable`, `Protocol`, `TypeVar`, `TypedDict`…) is refused (proposed RL0052).
- **Where annotations go:** parameters, `-> return`, an assignment's target (`kept: list[str] = AskList(…)`) and globals.
- **What the built-ins return:**

| Call | Type |
|---|---|
| `Ask(…)` | `bool` |
| `AskText(…)` | `str` |
| `AskList(…)` | `list[str]` |
| `AskChoice(question, options)` | `Literal[…]` of the options when they are known before the run, else `str` |
| `AskWindow(…)`, `GetWindow(…)` | `Window \| None` |
| `AskWindows(…)`, `GetWindows(…)`, `StageWindows()` | `list[Window]` |
| `Sh(…)` | `ShResult` |
| `AskUser(question)` | `str`; with `choices=`, a `Literal[…]` of them when they are known before the run |
| `ListEvents(…)`, `ListMail(…)` | `list[dict[str, str]]` |
| `ReadMail(id)` | `dict[str, str]` |
| `Async(task, …)` | `Job[R]`, `R` the task's return type |
| `After(seconds, task, …)`, `Every(seconds, task, …)` | `Timer` |
| `Skill(…)` | `Skill` |
| `Do`, `Warn`, `Wait`, `Sleep`, `Cancel`, `Rule`, `Notify`, `print` | `None` |
| `Fail` | never returns |
| a task with no `return value` | `None` (today, empty text) |

- **What is checked statically:** arguments against parameter annotations and built-in signatures; operators and methods against known types (`len(AskText(…)) + "x"` is refused); fields; a `Literal` compared with a text it can never equal (a warning, proposed RL0910); `Optional` narrowing, so `Do(…, on=GetWindow("Mail"))` is refused until `None` is ruled out (`if inbox is None: Fail(…)`); return types on every path. Type faults are proposed RL0053.
- **What is checked at run time:** a task's annotated parameters on entry and its annotated return on exit, a `TypeError` on mismatch. `Any` values meet the operators' own checks. The agent's answers have the declared types of their `Ask` form and nothing narrower: `count = int(AskText("How many?"))` raises `ValueError` when the agent writes "three". `def f() -> Literal["a", "b"]: return AskText(…)` is refused statically, because `str` is not `Literal["a", "b"]`; test and narrow first (open question 4 proposes typed asks).
- **The run's arguments:** `Start`'s task takes its parameters from the launch, which gives text. An annotated parameter is parsed from that text (`int`, `float`, `bool`, JSON for `list` and `dict`), a parse failure refusing the launch; an unannotated one stays `str`. A parameter with a default may be left out at launch.

## Module level

### Imports

The forms keep their meaning ([modules.md](modules.md)); only the line is Python's.

```python
import prepare
import optimize.diagnose as diag
from deliver import deliver, write_report as report
from .helpers import retry
from ..shared import notes
import runa_authoring.edit
```

`diag.diagnose(x)` replaces `run diag.diagnose(x)`; `diag.threshold` reads a global. A module may import `runa`, `rollrook`, `typing` and the cookbook's modules and dependencies, nothing else. `import os`, `import json`, `import random` are refused (RL0126), with "Runa imports only runa, rollrook, typing and the cookbook's modules; os is a Python library, which Runa does not run; use Sh, or ask the agent". Imports stay top-level only (RL0025). Cycles, packages, relative imports and double bindings are checked as today.

### Globals

```python
# today
let candidates = "32"

# new
candidates = 32
lanes = ["api", "web"]
retries = {"lint": 1, "test": 3}
banner = f"bye-world, {len(lanes)} lanes"
design = Skill("./skills/frontend-design")
```

A top-level assignment declares a **global constant**. runa-cc evaluates it at compile time from literals, operators, Python built-ins, f-strings and other globals, its module's or imported. It emits the value into runa-bin, refusing a cycle between globals (RL0135) and anything that needs the run (an agent turn, `Sh`, a window, a call to RollRook, `prompt`; RL0136). Today's ban on `{x}` in a global (RL0118) is lifted, because the compiler now orders globals. A global is frozen: assigning it twice (RL0114), `global` statements, and mutating it (`lanes.append(…)`, `retries["x"] = 1`; RL0137) are refused. *Python reads it as* a mutable module variable.

### Rules

```python
Rule("Never tag on a dirty tree.")            # top level: session-wide, or the module's tasks

def release():
    Rule(f"Run every test in {repo} first.")  # task rule: while release runs
    …
```

`Rule(text)` keeps today's meaning. In a task, `Rule`s and inner `def`s come before the first other statement (after an optional docstring), proposed RL0032. Today a rule anywhere at a task's first level holds from the start, and *Python would read* a later `Rule` as starting there.

### Tasks

```python
# today
task tag(version)
  do "Tag the release as {version}."

task release
  let notes = run changelog("2.4")
  run tag("2.4")

# new
def tag(version: str) -> None:
    Do(f"Tag the release as {version}.")

def release():
    notes = changelog("2.4")
    tag("2.4")
```

- `def` replaces `task`; a call replaces `run`. Every `def` is a task, with its own frame, rules, defers and trace entry, including one that only computes. Keyword arguments and **default values** are allowed. A default must be a constant expression, as a global's is, and a mutable default (`[]`, `{}`) is refused (proposed RL0033), so Python's shared-default trap cannot happen. `*args`, `**kwargs`, `/` and `*` markers are refused (RL0033).
- **Values cross frames as copies.** Arguments, return values, a job's result and an inline `Defer`'s arguments are copied, so a task that appends to a list it was given does not change its caller's list. Within a task, assignment shares, as in Python (`a = xs; a.append(1)` changes `xs`). *Python reads* a call as sharing the list. See open question 2.
- **Where a task call or an agent turn may stand:** anywhere a value is read except inside an f-string's braces, a comprehension, a global, a default, or a `when=` (for task calls). Evaluation is left to right, each turn a step in the trace. Today `run` was allowed only as a statement or a whole `let`.
- **Inner tasks:** a `def` at the first level of a task, before its first step. A `def` nested deeper is refused (RL0020). An inner task sees its own parameters and locals and the module's globals, not the enclosing task's locals. Reading one is refused (RL0110, note "an inner task is not a closure; pass it as an argument"). *Python reads* a nested `def` as a closure; only a block `@Defer` is one.
- A docstring opening a module or a task is documentation for the outline, never sent to the agent. A bare string statement anywhere else is refused (proposed RL0034, "this text does nothing; did you mean Do(\"…\")?").
- Task names are not values: `f = build` is refused, except as the first argument of `Async` and `Defer`.

### Start

```python
# today
start release

# new
Start(release)
```

`Start(task)` stands at the top level of the entry module only (RL0124), names a top-level task of the entry (RL0104) and appears at most once (RL0103). The task's parameters take the run's arguments ([Typing](#typing)). `if __name__ == "__main__":` is refused (proposed RL0035, "modules run nothing as they load; write Start(main)").

### Handlers

```python
# today
on edit "src/**"
  do "Run the tests."
on edit "**" if not (subject contains "research/" or subject contains "data/")
  do "You changed {subject}; put it back."
on idle
  do "Tell the user what is left."

# new
@OnEdit("src/**")
def test_on_edit():
    Do("Run the tests.")

@OnEdit("**", when=not subject.startswith(("research/", "data/")))
def stay_in_lane():
    Do(f"You changed {subject}; put it back.")

@OnIdle
def wrap_up():
    Do("Tell the user what is left.")
```

| Today | New |
|---|---|
| `on start` | `@OnStart` |
| `on edit "<glob>"` | `@OnEdit("<glob>")`, pattern required |
| `on command "<glob>"` | `@OnCommand("<glob>")`, pattern required |
| `on prompt` / `on prompt "<glob>"` | `@OnPrompt` / `@OnPrompt("<glob>")` |
| `on idle` | `@OnIdle` |
| `… if <condition>` | `when=<condition>` on any of them (`@OnIdle(when=…)`) |

A handler is a top-level `def` with no parameters; its name shows in the trace. It reads what set it off as `subject` (`str`). It cannot be called, imported or passed to `Async`. Its pattern is a plain string (RL0117). `when=` is a condition tested each time the event happens; when it does not hold, the handler declines and leaves no trace, defers or rules, as today. *Python reads* `when=` as evaluated once, when the decorator is applied; it is Runa's one lazily evaluated argument. `subject` is allowed only in a handler's `when=` and body. `return value` in a handler is still warned of (RL0902).

## Statements

### Agent turns: Do and the asks

| Today | New | Gives |
|---|---|---|
| `do "…"` | `Do("…")` | `None`; one turn |
| `ask "…"` | `Ask("…")` | `bool`, its reason in the trace |
| `ask text "…"` | `AskText("…")` | `str` |
| `ask list "…"` | `AskList("…")` | `list[str]` |

Each is **one turn of the agent**, taken between its turns. *Python reads them as* calls that return at once. All take `on=` with windows ([Windows](#windows)). `Ask`, `AskText`, `AskList` as a bare statement are refused (proposed RL0036, "the answer is not used; did you mean Do(\"…\")?"). `AskText`/`AskList` may now stand in a condition, with Python truth ("non-empty"), but get a warning (proposed RL0911, "this tests whether the answer is empty, not yes or no; use Ask"), as today they were refused (RL0018, retired). An answer missing after three more turns raises `Failure`, catchable.

### Sh

```python
log = Sh("git log --oneline")                 # ShResult
if Sh("test -s site/index.html"):             # true on exit 0
if "modified" in Sh("git status").out:
lines = Sh("git ls-files").out.splitlines()   # now possible
```

`Sh` runs the command without the agent, for ten minutes at most, and does not raise on a non-zero exit: test `.ok`. It is deterministic in the sense that matters for replay: its result is recorded in the trace and replayed from there, as today.

### Assignment and scope

```python
found = AskText("…")
found = found.strip()          # reassignment
count += 1                     # augmented
first, rest = parts[0], parts[1:]
for index, name in enumerate(names):
results["lint"] = Sh("make lint").ok
```

- Plain, augmented, tuple-unpacking (`a, b = …`, nested, no `*rest`) and subscript assignment (`xs[0] = …`, `d[k] = …`) are allowed. Chained assignment (`a = b = …`) and `:=` are refused (proposed RL0037).
- **Scope is Python's: a variable belongs to the whole task.** Today a `let` lasts to the end of its block. Now a name assigned anywhere in a `def` is local to the whole `def`, and reading it on a path where it may be unset is refused (proposed RL0038, "found may be unset here: it is set only inside the if on line 4").
- A local named as a global hides the global for the whole task, as in Python. A `for` variable may not be read after its loop (proposed RL0039).
- `prompt` may be bound, with RL0906; `error`, `agent`, `subject` may not (RL0115).

### Conditions

| Today | New |
|---|---|
| `a and b`, `a or b`, `not a`, `(…)` | same, short-circuiting left to right |
| `true`, `false` | `True`, `False` |
| `if ask "…"` | `if Ask("…"):` |
| `if tests.ok` | `if tests.ok:` |
| `if sh "…"` | `if Sh("…"):` |
| `x is empty` / `not x is empty` | `not x` / `x` (or `len(x) == 0`) |
| `x == "…"`, `x != "…"` | same; now any values, compared as Python compares them, so `"32" == 32` is `False` |
| `x contains "…"` (text) | `"…" in x` |
| `x contains "…"` (list) | `any("…" in item for item in x)`; `"…" in x` is an equal item |
| `sh "…" contains "…"` | `"…" in Sh("…").out` |

A condition holding an agent turn lowers as today: the turn, then the branch. A condition holding only computation is evaluated at once.

### if, for, while, break, continue, pass

```python
if Ask("Do all the tests pass?"):
    Do("Open a pull request.")
elif Ask("Are the failures flaky?"):
    Do("Re-run the failing tests.")
else:
    Do("Fix the failing tests.")

for index, file in enumerate(AskList("Which files changed?"), start=1):
    if file.startswith("vendor/"):
        continue
    if "migrations/" in file:
        break
    Do(f"Review {file} ({index}).")
```

`for` walks any iterable: `list`, `tuple`, `str`, `dict` (its keys), `range`, `enumerate`, `zip`, `dict.items()`. A value known not to be iterable is refused (RL0112). `pass` is allowed. `else` on `for`/`while` is refused (proposed RL0041).

**while and its limit.**

```python
# today
while ask "Is any test still failing?" max 5
while ask "…"                      # 100 at most

# new
while MaxRounds(5) and Ask("Is any test still failing?"):
while Ask("…"):                    # 100 at most
while pending:                     # pure computation: no round limit, the step budget instead
```

`MaxRounds(n)`, 1 ≤ `n` ≤ 10,000 (RL0017), may stand only as the first operand of the `and` that is a `while`'s condition (proposed RL0042). Coming first, it counts the round before the condition is asked, exactly as the `round` instruction does today. A `while` whose condition or body holds an agent turn, a task call or `Sh` keeps today's default of 100 rounds. One that only computes is bounded by the step budget instead, so ordinary loops (`while queue:`) need no limit. *Python reads* a `while` as able to run forever; in Runa it never can.

### return, Warn, Fail, print

```python
if Ask("Is this version already released?"):
    return
if Ask("Were any tests skipped?"):
    Warn("some tests were skipped")
if not Ask("Do the tests pass?"):
    Fail("the tests failed")       # same as: raise Failure("the tests failed")
print(f"{len(kept)} events kept")
```

`return` and `return value` are unchanged. `Warn(text)` notes a warning shown to the user. `print(…)` notes an ordinary line in the trace. Neither reaches the agent. `Fail(text)` is `raise Failure(text)`. A statement after `return`, `raise`, `Fail`, `break` or `continue` is warned of (RL0901).

### Failure: try, except, finally, raise

Today Runa has no exceptions. A task ends failed by `fail`, a runtime error or an unanswered ask, and **its caller goes on**: runa-rt's `call` copies the callee's error into the caller's frame and continues at the next statement, where the caller may read `error`. So today a failed `gather` does not stop bye-world's `main`, and `main`'s defer sees `error` as `""` when `main` runs out.

Python's syntax makes every reader expect propagation, and `try`/`except` only makes sense with it, so the draft **changes the model** to Python's:

- **A failure propagates.** `Fail`, `raise`, an unanswered ask, a declined irreversible action, a runtime error (`KeyError`, step budget, a closed window) end the current task. Its kept defers run, last kept first, then its caller fails with the same failure, and so on up, until a `try` catches it or the run ends failed.
- **Failures are one family.** `Failure` (from `runa`) is the base. `ValueError`, `TypeError`, `KeyError`, `IndexError` and `ZeroDivisionError` are its kinds, raised by the evaluator. `raise Failure("…")` and `raise ValueError("…")` are allowed. `raise` alone re-raises in an `except`. `raise X from failure` keeps the cause, shown in the trace.

```python
try:
    verdict = verify(lead_id)
except Failure as failure:
    Warn(f"could not verify {lead_id}: {failure}")
    continue
else:
    Do(f"Add {lead_id} as a {verdict} event.")
finally:
    print(f"checked {lead_id}")
```

- `except Failure as name`, `except KeyError`, `except (KeyError, IndexError) as name`, `else` and `finally` all work as in Python. A bare `except:` and `except Exception` / `BaseException` are refused (proposed RL0043, "catch Failure, or the kind you expect"). An `except` that only does `pass` gets a warning (proposed RL0912).
- `finally` runs as its block is left, however it is left, before the task's defers. `return` in a `finally` is refused, as Python warns of it.
- **Defer and finally:** `Defer` belongs to the task and runs as the task ends. `finally` belongs to a block. Both stay.
- **Jobs:** a failed job does not fail the task that started it. `Wait(job)` returns when it ends, `job.error` is its message (`""` when it succeeded), and reading `job.result` of a failed job raises its failure, as a Python future's `.result()` does. A task that ends with unfinished jobs waits for them first, as today.
- **`error`** stays only inside a defer: why its task is ending, a `str`, `""` when it ran out or returned. Outside a defer it is refused (proposed RL0045, "catch it: try … except Failure as failure"). Today's "the caller reads `error` after a failed call" has no equivalent: catch the failure.

### Defer

```python
# today
defer do "Delete the branch tmp-release."
defer run keep_a_page()
defer
  let stopped = sh "kill $(cat server.pid)"
  if not stopped.ok
    warn "the server did not stop: {stopped.out}"
for b in branches
  defer do "Delete {b}."

# new
Defer(Do, "Delete the branch tmp-release.")
Defer(keep_a_page)

@Defer
def stop_server():
    stopped = Sh("kill $(cat server.pid)")
    if not stopped.ok:
        Warn(f"the server did not stop: {stopped.out}")

for b in branches:
    Defer(Do, f"Delete {b}.")
```

- **Inline:** `Defer(callable, *args, **kwargs)` keeps a call of `Do`, `Warn`, `print`, `Sh` or a task, its arguments read now, as `atexit.register` reads them. `Defer(Do("…"))` is refused (proposed RL0044, "this does it now; write Defer(Do, \"…\")").
- **Block:** a parameterless `def` decorated `@Defer`, at any depth in a task, kept when its `def` line is reached. It is a closure: it reads the task's variables **as they are when it runs**, as a Python closure does. Today defers read values as of the `defer` line; with reassignment now allowed, the draft follows Python. The loop case above uses the inline form and keeps each `b`.
- **Order:** as the task ends, after its jobs are waited for, **last kept first**, as Go and `ExitStack` run them. The site's example that keeps "Delete the branch" then "Tell the user" tells the user first.
- **What a defer may hold:** `Fail`/`raise` that would leave it, a nested `Defer`, and `return value` are refused (RL0108, RL0109). A bare `return` ends this defer. `try`/`except` inside it is fine. A failure escaping a defer is recorded and the next defer runs, as today. `{error}` in an inline `Defer`'s arguments is refused (RL0045, "read when the Defer line runs; use a block @Defer").

### Async and Wait

```python
# today
let tests = async run tests("web-app")
wait tests
do "Tests say: {tests.result}"

# new
tests_job = Async(tests, "web-app")
Wait(tests_job)
Do(f"Tests say: {tests_job.result}")
```

`Async(task, *args, **kwargs)` starts the task in a subagent and gives a `Job[R]`. `Async(tests("web-app"))` is refused (RL0044, "this runs tests now; write Async(tests, \"web-app\")"). `Wait(a, b)` waits for those jobs and `Wait()` for every job the task started (RL0113 on a non-job). `async def`, `await`, `async for` and `async with` are refused (proposed RL0046, "a job is a separate agent: Async(task, …), then Wait(job)"). *Python reads* `async` as cooperative tasks in one thread, which Runa's jobs are not.

### Timers

```python
from runa import After, Ask, Cancel, Do, Every, Sh, Sleep, Start, Timer

def watch(pr: int):
    poll: Timer = Every(300, check_ci, pr)
    After(3600, remind, f"PR {pr} has waited an hour for review.")
    Do(f"Open PR {pr} and say what it changes.")
    Sleep(90)
    Do(f"Read the first review comments on PR {pr}.")
    if Ask(f"Is PR {pr} merged?"):
        Cancel(poll)

def check_ci(pr: int):
    if not Sh(f"gh pr checks {pr}"):
        Do(f"The CI of PR {pr} failed; find out why and fix it.")

def remind(text: str):
    Do(text)

Start(watch)
```

- **`Sleep(seconds)`** waits at least that long, then the task goes on: no turn of the agent's, and nothing is told it. `seconds` is an `int` or `float` of 0 or more. A timer that comes due while the task sleeps still runs.
- **`After(seconds, task, *args, **kwargs)`** runs `task(*args, **kwargs)` once, `seconds` from now, and gives a `Timer`. **`Every(seconds, task, *args, **kwargs)`** runs it every `seconds`, the first time `seconds` from now, until it is cancelled; its interval is at least 1 second. The arguments are evaluated and copied when the timer is set, as `Async`'s are.
- **Where the task runs:** in the run's own agent, the session's, even when the timer was set inside a job, between its turns, as a handler does. When it comes due it is queued and runs before the program's next instruction: if the agent is in a turn, as that turn ends; while the program sleeps, or has nothing left to do, at once. A timer's task takes the agent's turns like any task and may set or cancel timers itself.
- **No overlap:** two firings of one timer never run at once. One that comes due while the timer's last firing is still queued or running is skipped, and the trace says so. An `Every` that missed several periods runs once and keeps its schedule: it is next due at the first period boundary after now.
- **`Cancel(timer)`** stops a timer. Cancelling one that has run out or was cancelled already does nothing, and a firing already running finishes.
- **Lifetime:** a timer outlives the task that set it. A run ends when its start task has returned and no timer is pending, every `After` having run and every `Every` cancelled; or when a failure no `try` catches fails it, a timer's task included, as a handler's does; or when it is stopped (`runa-rt run stop`). `Wait()` waits for jobs only, never for timers.
- **Checks:** a timer names a task the way `Async` does. `After(5, check("ci"))` is refused (RL0044, "this runs check now; write After(5, check, …)"), as is `After(check, 5)` (RL0140, the seconds come first). The task must be one the module can call, with arguments that fit it (RL0105, RL0119); a handler is not run by a timer (RL0105). The seconds must be a number (RL0140), and when they are written as a constant, a literal or a global, 0 or more, at least 1 for `Every` (RL0141). `Cancel` takes a `Timer` (RL0139). `After` and `Every` may stand wherever `Async` may but in a comprehension: not in an f-string's braces (RL0031), a comprehension (RL0051), a handler's `when=` (RL0031) or a global (RL0136); `Sleep` and `Cancel` stand only as statements. A `while` loop whose body sleeps or sets a timer is bounded as one with a step is.
- **At run time** seconds below 0, not finite, or below 1 for `Every` raise `ValueError`; seconds that are not a number raise `TypeError`, as does `Cancel` of what is not a `Timer`. A `Timer` shows as `Timer('t1')`.

*Python reads* `After` and `Every` as `threading.Timer` and `sched` do, but nothing here runs beside the task: a timer's task waits for the agent to be between turns, and so does the task that set it while the timer's task runs.

### Built-in values

| Today | New | Type |
|---|---|---|
| `prompt` | `prompt` | `str`, the words the run was started with |
| `error` | `error`, inside a defer only | `str` |
| `agent.model`, `agent.harness` | same | `str` |
| `subject` | `subject`, in a handler | `str` |

## Skills

```python
# today: cookbook.toml
[skills]
frontend-design = { path = "skills/skills/skills/frontend-design" }
# and in text
do "Read @frontend-design, then write site/index.html."

# new
from runa import Do, Skill

design = Skill("./skills/skills/skills/frontend-design")

def build():
    Do(f"Read {design}, then write site/index.html.")
```

- `Skill(path)` is a global's value only (RL0138), so every skill is known at compile time. Its path is a plain string relative to the module's file.
- **runa-cc checks it.** After `..` and symlinks are resolved, the path must be a directory inside the cookbook (or inside the dependency, for a dependency's module) holding a `SKILL.md`. Otherwise it is refused (RL0131 no such folder, RL0132 no `SKILL.md`, RL0133 outside the cookbook). The skill's name is its front matter's `name:`. A `SKILL.md` without a name gives a warning (proposed RL0908), and the folder's name is used.
- **A skill is a value.** `{design}` in an f-string names it to the agent (runa-rt fills in, for example, "the skill frontend-design, at …/SKILL.md"). It can be imported from another module (`from build import design`), shared by a dependency, passed to a task and kept in a list.
- **`cookbook.toml` has no `[skills]`.** A `[skills]` table is refused (RL0134, "declare skills in a module: name = Skill(\"./path\")"). `[cookbook]` and `[dependencies]` are unchanged.
- **`@name` in text is plain text.** The draft does not keep it, for four reasons. Only `{design}` is checked, so a missing or renamed skill fails at compile time instead of mid-run. With `[skills]` gone, nothing resolves `@frontend-design` to a folder. `@` is common in ordinary text (`@types/node`, emails, handles, `HEAD@{1}`), and keeping it special would need escaping. And there should be one spelling. An `@word` matching a skill declared in the module, or a `SKILL.md` folder of the cookbook, gets a warning (proposed RL0909, "@frontend-design is plain text; write {design} in an f-string").

## Windows

Runa only **selects** windows and hands them to the agent; the agent decides every click and key through its harness's computer use.

| Function | Gives | Turn? |
|---|---|---|
| `GetWindows(app)` | `list[Window]`: the app's windows, front to back; `[]` when none | no |
| `GetWindow(app, title=…)` | `Window \| None`: the frontmost window of the app whose title contains `title`, case-insensitive; without `title`, the frontmost | no |
| `StageWindows()` | `list[Window]`: the windows RollRook's stage manages, in stage order | no |
| `AskWindow(question, among=…)` | `Window \| None`: the one the agent picks, reason in the trace; `None` when it says none fits | **yes** |
| `AskWindows(question, among=…)` | `list[Window]`: those the agent picks | **yes** |

```python
from runa import Ask, AskWindow, Do, Fail, GetWindow, GetWindows, StageWindows

def reply_to_alice() -> None:
    chats = GetWindows("WeChat")
    if not chats:
        Fail("WeChat has no window open")
    alice = AskWindow("Which is the chat with Alice?", among=chats)
    if alice is None:
        Fail("no chat with Alice is open")
    Do("Read the latest messages and type a short reply, but do not send it.", on=alice)
    if Ask("Does the reply answer what she asked?", on=alice):
        Do("Send the reply.", on=alice)

def file_invoice() -> None:
    inbox = GetWindow("Mail", title="Inbox")
    sheet = GetWindow("Numbers", title="Invoices")
    if inbox is None or sheet is None:
        Fail("open Mail's inbox and the Invoices sheet first")
    Do("Copy the amount of the newest invoice email into the next empty row.", on=[inbox, sheet])

def tidy_stage() -> None:
    for window in StageWindows():
        if window.app == "Preview":
            continue
        Do(f"Close any dialog left open in {window}.", on=window)
```

- `app` is the name the Dock shows, or a bundle id. `among=` takes a list of windows; left out, every window on screen.
- `on=` (on `Do`, `Ask`, `AskText`, `AskList`, `AskWindow`, `AskWindows`) takes a `Window` or a `list[Window]` and gives the agent computer use on exactly those for that turn. Without it, a step has no computer use, as today. `Window | None` must be narrowed before `on=` (RL0053).
- A window is a handle, not a snapshot. `.app` and `.title` are as they were when it was selected. One closed before its turn raises `Failure` naming it. Windows compare equal when they are the same window, so `window in chats` works.
- **Irreversible actions are confirmed by the user at run time** in RollRook: sending, deleting, paying, submitting. A refusal raises `Failure("the user declined: …")`. The language has no way to skip the confirmation.
- Window functions need RollRook on the machine of the run. Elsewhere they raise `Failure("no window host here")`; the compiler accepts them anywhere.
- *Python reads* `AskWindow` like `GetWindow`. It is an agent turn, and every `on=` step acts on the user's real screen.

## RollRook

`rollrook` is the second built-in module: what RollRook, on the Mac of the run, does for a program without the agent. It tells the user something, asks the user, and reads their mail and calendars, read-only. Its names are imported like `runa`'s (`from rollrook import Notify, AskUser`, or `import rollrook`, then `rollrook.Notify(…)`), and only so: no file of a cookbook is `rollrook`, and `from rollrook import *` is refused.

| Function | Gives | Waits on |
|---|---|---|
| `Notify(title, body="", level="info")` | `None`: posts a notification in RollRook; `level` is `"info"`, `"warning"` or `"error"` | nothing |
| `AskUser(question, choices=None)` | `str`: the user's answer in RollRook; with `choices` (a `list[str]`), one of them | **the user**, however long |
| `ListEvents(days=1)` | `list[dict[str, str]]`: the events of the calendars RollRook may read, from the start of today for `days` days (1 to 366), by start | nothing |
| `ListMail(query=None, limit=20, unread=False)` | `list[dict[str, str]]`: the messages RollRook may read, newest first, at most `limit` (1 to 200), those whose subject, sender or opening holds `query`, only unread ones with `unread=True`; junk and trash left out | nothing |
| `ReadMail(id)` | `dict[str, str]`: one message whole, by the `id` a `ListMail` record gives | nothing |

Every record is a `dict[str, str]`, so it is typed without a type of its own: a missing field raises `KeyError`, and `.get` reads one that may be empty. Times are ISO 8601 in the Mac's time zone with its offset (`2026-12-02T09:30:00+08:00`), and an all-day event's `start` and `end` are its first and last days (`2026-12-02`).

| Record | Fields |
|---|---|
| an event, of `ListEvents` | `id`, `title`, `start`, `end`, `location`, `calendar`, `notes` |
| a message, of `ListMail` | `id`, `account`, `from` (`Name <address>`), `subject`, `date`, `snippet` |
| a message, of `ReadMail` | `id`, `account`, `from`, `to`, `cc` (addresses joined by `, `), `subject`, `date`, `body` (its plain text) |

```python
from runa import Do, Failure, Start
from rollrook import AskUser, ListEvents, ListMail, Notify, ReadMail

def morning() -> None:
    for event in ListEvents():
        print(event["start"], event["title"])
    unread = ListMail(unread=True, limit=5)
    if not unread:
        Notify("Inbox clear")
        return
    first = ReadMail(unread[0]["id"])
    tone = AskUser(f"Reply to {first['from']} how?", choices=["short", "warm", "skip"])
    if tone == "skip":
        return
    Do(f"Draft a {tone} reply to this mail, but do not send it: {first['body']}")
    Notify("Draft ready", first["subject"], level="info")

Start(morning)
```

- **No agent turn.** A call to RollRook is work outside the program, like `Sh` and the window queries: it is refused in f-string braces (RL0031), in comprehensions (RL0051) and in globals (RL0136), and a `while` loop holding one counts its rounds. `Notify` stands only as a statement.
- **`AskUser` waits on the user, not the agent.** RollRook shows the question with the run's cookbook, as buttons for `choices` or a text field, and the run goes on with the answer, however long the user takes. A user who skips the question raises `Failure("the user declined to answer")`; stopping the run takes the question back. `AskUser("…", choices=["a", "b"])` is typed `Literal["a", "b"]` when the choices are known before the run, as `AskChoice` is.
- **Arguments** go by position or keyword, as in Python, and are checked against these types; a `level` literal that is none of the three is refused (RL0053).
- **RollRook on the machine of the run.** Elsewhere, and while RollRook is not running, each call raises `Failure("no RollRook here")`, which a `try` can catch; the compiler accepts them anywhere. What RollRook may read is what the user allowed it in its settings: an account held back there is not seen.
- **Replay and fork** give each call the answer the run's log recorded, in order, and ask RollRook nothing, so a fork past an `AskUser` does not ask the user again.
- *Python reads* `AskUser` like `input()`, but the answer comes from RollRook, never from a terminal.

## Not supported

Each is refused by name, with what to write instead. Codes marked new are proposals that continue today's ranges. Codes tied only to the old syntax (RL0018, RL0021, RL0024) retire and are not reused.

| Python | Message and hint | Code |
|---|---|---|
| `class`, `dataclasses` | Runa has no classes; use a dict, or a tuple | new RL0047 |
| `lambda`, functions as values, `key=` | Runa has no function values; sort tuples, or write a loop | new RL0047 |
| generators, `yield`, a generator expression outside the calls listed | return a list; use a comprehension | new RL0047 |
| `set`, `frozenset`, set literals and comprehensions | not yet; use a dict's keys or a list | new RL0048 |
| `with` | Runa has no context managers; `try … finally`, or `Defer` | new RL0047 |
| `async`/`await` | `Async(task, …)`, `Wait(job)` | RL0046 |
| `global`, `nonlocal` | globals are constants; pass values and return results | new RL0047 |
| `del`, `assert`, `match`, `:=`, chained `=`, starred unpacking, `exec`, `eval` | named one by one, each with its alternative (`assert` → `if not …: Fail(…)`, `del d[k]` → `d.pop(k)`) | RL0037 / new RL0047 |
| bare `except:`, `except Exception` | catch `Failure` or a kind of it | RL0043 |
| `open`, `input`, `map`, `filter`, `getattr`, `setattr`, `type`, `id`, `hash`, `iter`, `next`, `hex`, `chr`, `ord` and other built-ins not listed | "not a Runa built-in"; read files with `Sh`, use comprehensions | new RL0049 |
| methods not listed, dunder names | "str has no method … in Runa" | RL0049 |
| `%`-formatting of text, bytes, complex | use an f-string | RL0048 |
| imports other than `runa`, `rollrook`, `typing` and the cookbook's modules | Runa does not run Python libraries; use `Sh` or the agent | RL0126 |
| `from runa import *`, `from typing import *` | name what you use | new RL0050 |
| decorators other than `OnStart`…`OnIdle` and `Defer` | named | new RL0050 |
| `*args`, `**kwargs`, mutable defaults, `/`, `*` markers | | RL0033 |
| `typing` names not listed | | RL0052 |
| `for … else`, `while … else` | | RL0041 |
| `is` except `is None` / `is not None` | use `==` | RL0040 |
| `if __name__ == "__main__":` | write `Start(main)` | RL0035 |
| `;` between statements | one statement a line | new RL0050 |
| an agent turn, task call, `Sh`, window query or call to RollRook in an f-string or a comprehension | keep it in a variable / write a for loop | RL0031 / RL0051 |

A file that uses any of these is refused, never half-compiled, and every fault is reported, as today.

## What runa-bin and runa-rt need

Earlier the surface could change alone. With this subset it cannot. The changes:

| Part | Today | Needed |
|---|---|---|
| **values** | text, list of text, answer, command result, job; JSON-encoded | `None`, `bool`, `int`, `float`, `str`, `list`, `dict`, `tuple`, `ShResult`, `Job`, `Window`, `Skill`, `Failure`, encoded in runa-bin (globals, constants), in the trace and in the debugger's protocol. The answer kind goes (`Ask` gives `bool`; the reason stays in the trace) |
| **operands and tests** | text templates, references, five fixed tests (`holds`, `empty`, `equals`, `not_equals`, `contains`) | an **expression**: a small tree, or stack bytecode, of literals, slots, operators, built-in calls, methods, indexing, slicing, comprehensions and f-strings, that runa-rt evaluates. A `branch` tests any expression's truth |
| **instructions** | `do ask sh let jump branch iter_start iter_next round_start round call spawn wait return warn fail end defer defer_end decline` | add `assign` to targets (slot, index, field, unpacking), `print`, `raise`, `windows` (`GetWindows`/`GetWindow`/`StageWindows`), `rollrook` (the calls of [RollRook](#rollrook)); `ask` gains forms `window`/`windows` and `among`; `do`/`ask` gain `on`; `iter_start` takes any iterable; `round` is emitted only for loops with a turn, a call or `Sh`; `call`/`spawn` take keyword arguments and defaults |
| **failure** | `fail` ends the frame; the caller copies its error and **goes on** | **propagation**: a frame ending failed fails its caller after its defers run; a function gets **handler regions** (try range → except entries matched by failure kind, `else`, `finally` regions run on every exit); `error` is read only in defer regions |
| **defers** | capture slots at the `defer` line | inline defers capture their evaluated arguments; block defers read live slots (no capture) |
| **runa-rt** | runs instructions; nothing computes but `sh` and text filling | a deterministic **evaluator** with the step budget and size limits; Python semantics for every listed built-in, method and operator (banker's rounding, floor division, negative indices, insertion-ordered dicts, `str()` of floats); typed run arguments; runtime type checks of annotated parameters and returns; a host client for RollRook, its windows and its calls |
| **trace, replay, fork** | each instruction and answer logged | unchanged in principle, because evaluation is deterministic and replay re-evaluates. Values grow, so the trace logs slot writes as typed values |
| **runa-gdb** | shows and sets text values | shows typed values, evaluates watch expressions with the same evaluator, and sets a variable from a Python literal |
| **runa-cc** | parser, scope checker, lowering | a Python-subset parser with Python's tokenizer rules; a type checker with inference and narrowing; constant evaluation of globals; lowering of expressions, exception regions and comprehensions |
| **outline** | tasks, rules, handlers, calls | add skills, handler names, docstrings, annotated signatures and inferred types for editors |
| **runa-bin version** | 3 (4 with skills) | 5; nothing reads both shapes, given no backward compatibility |

runa-cc and runa-rt must evaluate globals identically, so the evaluator lives in one Rust crate both link: `crates/runa-eval`, beside `runa-bin` in the runa-cc workspace.

## bye-world, rewritten

`cookbook.toml`, without `[skills]`:

```toml
[cookbook]
name = "bye-world"
version = "0.1.0"
description = "Build bye-world, a timeline of the math problems frontier AI labs have helped close, each checked against its primary source."
entry = "main.runa"
```

`main.runa`:

```python
# bye-world: a timeline of the math problems frontier AI labs have helped close, each card a goodbye to "open".

from runa import AskText, Defer, Do, Fail, OnEdit, OnIdle, Rule, Start, Warn
from research import gather
from verify import verify_all
from build import build, try_page, keep_a_page

OWN_PATHS = ("research/", "data/", "site/", ".bye-world/", "report.md")

Rule("Every claim on the page comes from a source you opened yourself: a paper, an arXiv preprint, the lab's own post or the problem's own record. A news story or a social media post is a lead, never a source.")
Rule("Say what the AI did and no more: solved, improved a bound, solved competition problems, formalized a proof, or found an answer already in the literature. When the record is disputed, say so.")
Rule(f"Write only {', '.join(OWN_PATHS)} in this project.")


@OnEdit("**", when=not any(path in subject for path in OWN_PATHS))
def stay_in_lane():
    Do(f"You changed {subject}, which bye-world does not write. Put it back as it was.")


@OnIdle
def point_to_page():
    Do("Tell the user, in two lines, that the timeline is at site/index.html and what report.md says was kept and dropped.")


def main() -> None:
    Defer(keep_a_page)

    @Defer
    def write_report():
        Do(f"Write report.md: the scope, every event kept with its kind, every lead dropped and why, whether the page was tried in a browser, and, if the run failed, why: {error}")

    scope = AskText(f"What should the timeline cover, from the user's words: {prompt}? Give the years, the labs and the fields in one line, or 'every lab, every field, from December 2023 to today' when the words name none.")
    gather(scope)
    kept = verify_all(scope)
    if not kept:
        Fail("no event survived verification")
    build(scope)
    if try_page() == "skipped":
        Warn("the page was not tried in a browser: Playwright is not installed here")


Start(main)
```

With failure now propagating, a failed `gather`, `verify_all` or `build` fails `main`, and the report defer's `{error}` says why. Today the report never saw those failures. The report defer is kept after `keep_a_page`, so it runs first, as before.

`research.runa`:

```python
# Finding the leads: three researchers at once, one per group of labs, then one list without repeats.

from runa import AskText, Async, Do, Fail, Rule, Sh, Wait, Warn

Rule("A lead is one result on one problem: who, which system, which problem, when, and where it was announced.")

LAB_GROUPS = {
    "deepmind": "Google DeepMind (FunSearch, AlphaGeometry, AlphaProof, AlphaEvolve, Gemini Deep Think and others)",
    "openai": "OpenAI (its reasoning models at competitions and on open problems, Erdős problems included)",
    "others": "every other lab and group using frontier models: Meta, Harmonic, ByteDance Seed, Anthropic, xAI, Mistral, and mathematicians working with these models",
}


def gather(scope: str) -> None:
    preparing = Sh("mkdir -p research data site .bye-world")
    if not preparing.ok:
        Fail(f"could not make the working folders: {preparing.out}")
    jobs = {
        group: Async(leads, labs, f"research/{group}.json", scope)
        for group, labs in LAB_GROUPS.items()
    }
    Do("While the researchers search, write the plan for the page in .bye-world/plan.md: the sections, the filters (by lab, by kind) and how a card reads.")
    Wait()
    for group, job in jobs.items():
        if job.error:
            Warn(f"the {group} researcher failed: {job.error}")
        elif "none found" in job.result:
            Warn(f"a researcher found no leads: {job.result}")
    files = ", ".join(f"research/{group}.json" for group in LAB_GROUPS)
    Do(f"""
        Merge {files} into data/leads.json.
        Two leads about the same result on the same problem are one lead: keep every source either gave.
        Give each lead an id of a few lowercase words joined by dashes, such as alphaproof-imo-2024, and sort by date.
        """)


def leads(labs: str, file: str, scope: str) -> str:
    Do(f"""
        Search the web for results that {labs} announced on mathematical problems, within: {scope}.
        Look for open problems solved or advanced, bounds improved, olympiad results and formal proofs.
        """)
    Do(f"""
        Write {file} as a JSON array, one object per lead: "date" (YYYY-MM), "lab", "system", "problem",
        "field", "claim" (what was announced, in one sentence) and "leads" (the URLs where you saw it).
        """)
    return AskText(f"How many leads did you write to {file}, and which are the three most important? Say 'none found' if there were none.")
```

The dict comprehension holds `Async`, which only starts jobs. RL0051 would refuse that, so either `Async` is exempted (it takes no turn of this agent), or this becomes a three-line loop (open question 5). A failed researcher is now reported instead of being read as an empty result.

`verify.runa`:

```python
# Checking every lead against its primary source, and naming what the AI actually did.

from runa import Ask, AskList, AskText, Defer, Do, Failure, MaxRounds, Sh, Warn

CANDIDATES = 32
LIMIT = 24
KINDS = ["solved", "improved bound", "competition", "formalized", "found in literature"]
NEEDED = ["id", "date", "lab", "system", "problem", "field", "kind", "summary", "sources"]


def verify_all(scope: str) -> list[str]:
    started = Sh(f"""
        test -f data/events.json || echo '[]' > data/events.json
        cat > .bye-world/check.py <<'EOF'
        import json, sys
        events = json.load(open("data/events.json"))
        need = {NEEDED!r}
        kinds = {KINDS!r}
        for event in events:
            missing = [key for key in need if not event.get(key)]
            if missing:
                print(event.get("id", "an event"), "lacks", ", ".join(missing))
                sys.exit(1)
            if event["kind"] not in kinds:
                print(event["id"], "has kind", repr(event["kind"]), "which is none of", ", ".join(kinds))
                sys.exit(1)
        dates = [event["date"] for event in events]
        if dates != sorted(dates):
            print("the events are not in date order")
            sys.exit(1)
        print(len(events), "events")
        EOF
        """)
    if not started.ok:
        raise Failure(f"could not start data/events.json: {started.out}")
    lead_ids = AskList(f"Of the leads in data/leads.json within {scope}, pick the {CANDIDATES} that matter most, spread across the whole span and across the labs, and list their ids in date order.")
    added = 0
    for position, lead_id in enumerate(lead_ids):
        if added >= LIMIT:
            Warn(f"the timeline holds {LIMIT} events; {', '.join(lead_ids[position:])} were left out")
            break
        try:
            verdict = verify(lead_id)
        except Failure as failure:
            Warn(f"could not verify {lead_id}: {failure}")
            continue
        if verdict == "dropped":
            continue
        Do(f"Add {lead_id} to data/events.json as a {verdict} event from what .bye-world/verified.md holds for it, keeping the array in date order.")
        added += 1
    for _ in range(3):
        checked = Sh("python3 .bye-world/check.py")
        if checked.ok:
            break
        Do(f"data/events.json does not hold: {checked.out}\nFix what it names.")
    return AskList("List the id of every event now in data/events.json.")


def verify(lead_id: str) -> str:
    Defer(Do, f"Note under {lead_id} in .bye-world/verified.md whether it was kept or dropped, and the sources you opened.")
    while MaxRounds(3) and Ask(f"Is the lead {lead_id} in data/leads.json still without a primary source you have opened yourself?"):
        Do(f"Find and open the primary source for {lead_id}: the paper, the preprint, the lab's own post or the problem's own record.")
    if Ask(f"Is {lead_id} still without a primary source, or does the source say something other than the lead claims?"):
        Warn(f"dropped {lead_id}: no primary source backs it")
        return "dropped"
    kind = AskText(f"Which one kind fits what the AI did in {lead_id}: {', '.join(KINDS)}? Answer with the kind alone.").strip().lower()
    notes: dict[str, str] = {
        "found in literature": "which earlier work already held the answer, and who found that out",
        "competition": "the score, the medal and whether it ran within the contest's rules and time",
        "improved bound": "the bound before and after, in the source's own figures",
    }
    if kind in notes:
        Do(f"Write down under {lead_id} in .bye-world/verified.md {notes[kind]}.")
    if Ask(f"Did mathematicians dispute or qualify the claim in {lead_id} after it was announced?"):
        Do(f"Write down under {lead_id} in .bye-world/verified.md what was disputed, with the source of the dispute.")
    return kind
```

Four changes from a word-for-word translation, each to show the subset at work:

- The lists the check script needs are globals, filled into it with `{…!r}`.
- `added` counts the events this run added, replacing the `sh` that counted the file. That is a change in meaning if `data/events.json` already held events from an earlier run.
- A failed `verify` is caught and the lead skipped, where today it left `verdict` empty and went on.
- `for _ in range(3)` replaces `while not sh … max 3`, running the check once a round instead of twice.

`kind` is matched exactly after `strip().lower()`, where today it was matched by `contains`.

`build.runa`:

```python
# Making the page, trying it in a browser, and leaving one behind whatever happened.

from typing import Literal
from runa import Ask, Defer, Do, MaxRounds, Rule, Sh, Skill, Warn

design = Skill("./skills/skills/skills/frontend-design")
testing = Skill("./skills/skills/skills/webapp-testing")

Rule("The page is one file, site/index.html, with its data, styles and scripts inline and nothing loaded from the network.")


def build(scope: str) -> None:
    Do(f"""
        Read {design}, then write site/index.html: a timeline titled bye-world, one card per event in data/events.json,
        each card a goodbye to a problem's "open": the date, the lab, the system, the problem, a label for its kind,
        two or three sentences and links to its sources. Covering: {scope}
        """)
    Do("Add filters by lab and by kind, a short line on what the kinds mean, and a light and a dark theme that follow the system.")
    Do("Make it read at a phone's width of 390 pixels: the cards in one column, no text cut off and no sideways scrolling.")


def try_page() -> Literal["skipped", "tried"]:
    if not Sh("python3 -c 'import playwright.sync_api'"):
        return "skipped"
    server = Sh("python3 -m http.server 0 --bind 127.0.0.1 --directory site > .bye-world/server.log 2>&1 & echo $! > .bye-world/server.pid; sleep 1; cat .bye-world/server.log")

    @Defer
    def stop_server():
        stopped = Sh("kill $(cat .bye-world/server.pid)")
        if not stopped.ok:
            Warn(f"the page's server did not stop: {stopped.out}")

    Do(f"""
        Read {testing}, then write .bye-world/try.py and run it against the page this server serves: {server.out}
        Open it light and dark at 1280 and at 390 pixels wide, save a screenshot of each in .bye-world/shots,
        pick each filter once, and fail on a console error, cards out of date order or a page wider than the window.
        """)
    while MaxRounds(3) and Ask("Did the page fail any check, or does any screenshot look broken?"):
        Do("Fix site/index.html for what failed, then run .bye-world/try.py again.")
    return "tried"


def keep_a_page() -> None:
    if not Sh("test -s site/index.html"):
        Do("Write a plain site/index.html titled bye-world from whatever data/events.json holds, and say on it that the run did not finish.")
```

## Decisions on the open questions

The questions this draft left open were answered as it was approved:

1. **Failure propagation**: yes, as in Python, `try`/`except`/`finally`/`raise` included.
2. **Values across tasks are copied**: yes, arguments, returns, job results and inline `Defer` arguments.
3. **Handler condition**: `when=` on the decorator.
4. **Typed asks**: `AskChoice(question, options) -> Literal[…]` is added; the agent must answer one of the options, and runa-rt asks again otherwise. Conversion of `AskText` stays explicit. An agent's answer enters as a typed value: `runa-rt answer --item … / --text … / yes|no` gives `list[str]`, `str` or `bool`; the checker relies on these types.
5. **`Async` is allowed in comprehensions**, as it takes no turn of this agent; other turns, task calls, `Sh` and window queries are not.
6. **Triple-quoted text keeps Runa's dedent.**
7. **Skills are installed by the cookbooks CLI** from runa-cc's outline.
8. **`prompt`, `error`, `agent`, `subject` are implicit lowercase built-ins.**
9. **Loop limits as drafted**: `while MaxRounds(n) and …` for loops with turns, calls or `Sh` (default 100), pure loops bounded by 1,000,000 evaluation steps, 10 MB values and 100,000 items.
