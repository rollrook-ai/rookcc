# Language notes

What runa-cc decides where [python-syntax.md](python-syntax.md), the language's design, is silent or leaves a choice, and where it differs from Python on purpose. [grammar.md](grammar.md) is what parses; [diagnostics.md](diagnostics.md) lists the codes.

## The answers to the design's open questions

1. **Failure propagates**, as in Python: a failed task fails its caller unless a `try` catches it ([runa-bin.md](runa-bin.md#failures)).
2. **Values cross tasks as copies**: arguments, return values, a job's result and an inline `Defer`'s arguments. Within a task, lists and dicts are shared as Python shares them.
3. **A handler's condition is `when=`** on its decorator, tested each time the event happens.
4. **`AskChoice(question, options)`** answers with one of the options; runa-rt asks again until it does. Its type is `Literal[…]` of the options when they are known before the run (a list or tuple of string literals, or a global holding one), else `str`. Conversion of `AskText` stays explicit: `int(AskText(…))` raises `ValueError` on "three".
5. **`Async` may stand in a comprehension**, which then lowers to a loop of `spawn`s. Other steps may not (RL0051), except in the first clause's iterable, which Python evaluates once, before the loop, in the enclosing scope: `[item.strip() for item in AskList("…")]` asks once.
6. **Triple-quoted text keeps Runa's dedent** ([grammar.md](grammar.md#tokens)).
7. **Skills are installed by the cookbooks CLI** from the outline's top-level `skills`; runa-bin records each file's skills for runa-rt to describe them.
8. **`prompt`, `error`, `agent` and `subject` are implicit lowercase names**, never imported.
9. **Loop limits**: `while MaxRounds(n) and …` (1 ≤ n ≤ 10,000; `n` an int literal or a global int), a default of 100 rounds for a `while` holding a turn, a task call, `Async`, `Sh` or a window query, and for one that only computes, runa-rt's budget of 1,000,000 evaluation steps between two yields, 10 MB for a `str` and 100,000 items for a `list`, `dict` or `tuple`.

## Input

- **The input is Runa modules**: a cookbook, a directory of `.runa` files with a `cookbook.toml`, or a lone `.runa` file ([modules.md](modules.md)). A file is at most 100,000 characters.
- **No module is named `runa`, `rollrook` or `typing`**: an import of any of these names means Runa's own, RollRook's and Python's typing, never a file of the cookbook, and a file so named cannot be imported (RL0905).
- **As before Python 3.12, an f-string field cannot hold the quote that encloses the f-string**, nor a backslash: PEP 701's nesting is not read. Use the other quote inside.
- **An unknown escape is refused** (RL0004), where Python 3.12 only warns of it: `Sh("grep '\d'")` is written `Sh(r"grep '\d'")` or with `\\`.
- A tab in the indentation is refused (RL0002) and counts as eight columns.

## Names and scope

- **Scope is Python's.** A name assigned anywhere in a task (a plain, augmented, annotated or unpacking assignment, a `for` target, an `except … as` name) is local to the whole task, and hides a global or an imported name of its spelling there. Reading it where it may be unset is RL0038; reading a `for` variable after its loop is RL0039.
- **Every local has one slot for the whole task**, so a debugger shows each name across the task, typed by what the checker infers.
- **A name nothing defines** is RL0110, with a note when it is a Runa name not imported (`from runa import Do`), a name of `typing`, a variable of an enclosing task (an inner task is not a closure), or near a known name. A Python built-in Runa does not have is RL0049 (`exec` and `eval` are RL0047, `set` and `frozenset` RL0048), with what to write instead.
- **Binding a name Runa or Python keeps** is refused: a Python built-in (`list = …`, RL0115), a name the module imports from `runa` (`Do = …`, RL0122), `error`, `agent` or `subject` (RL0115), a module the module imports (RL0123). `prompt` may be bound, with RL0906, as a `for` variable too.
- **A block `@Defer` is a closure** over its task: it reads and writes the task's variables as they are when it runs, and names it assigns that the task does not have are its own. A variable unset when the defer runs (the task failed before setting it) raises `Failure` as the defer reads it; the checker does not follow when a defer runs.
- **Inner tasks** stand at the first level of a task, before its first other statement, with its `Rule`s (RL0032); deeper is RL0020. An inner task named as a task the module imports by name is RL0102.
- **Handlers are named** by their `def`, and a module's tasks, handlers and globals share one namespace (RL0101, RL0114). A handler cannot be called, imported or started by `Async` (RL0105), and takes no parameters (RL0033).
- **`error`** is read only in a block `@Defer` (RL0045); in an inline `Defer`'s arguments it would be read when the `Defer` line runs, before the task ends, and is refused too.

## Types

- **A variable keeps the type of what it is given.** A literal given to an unannotated variable is widened to its type (`kind = "x"` is a `str`), while a value whose type is a `Literal` keeps it (`pick = AskChoice("…", KINDS)` is `Literal[…]`), so `pick == "z"` is warned of (RL0910) and `return pick` fits a `Literal` return.
- **An annotated global has its annotation's type**; an unannotated one the type of the value the compiler computed.
- **Narrowing** follows `x is None`, `x is not None`, `x == None`, a bare `x` (truth rules `None` out), `not`, `and` (each operand is checked with the ones before it holding), `or`, `isinstance(x, T)` and a branch that never falls through (`if x is None: Fail(…)`), for a task's locals and parameters.
- **What is not known is `Any`**, checked as the program runs: an unannotated parameter, a task's return with no annotation that returns a value, an empty list's items. A name nothing defines has no type, and reads of it report nothing more.
- **`bool` is an `int` and an `int` a `float`**, as Python's numeric tower has it. Containers are read covariantly: a `list[Literal["a"]]` fits a `list[str]`.
- **A task annotated to return a type that excludes `None`** must return on every path (RL0053); `Fail` and `raise` count as leaving.

## Where Runa differs from Python on purpose

- **An int is 64 bits**; past it the evaluator raises `ValueError("integer overflow")`.
- **`enumerate`, `zip`, `reversed`, `sorted`, `range` turned to a list, and a dict's `keys`, `values` and `items`** give new lists, not lazy iterators or views; `range(…)` itself stays a range.
- **`x += y` rebinds `x`** to `x + y` for every type: on a list it makes a new list instead of extending the one `x` holds, so another name for that list does not see the items. Write `x.extend(y)` to change the list in place.
- **The parts of an expression holding a step are computed after its steps.** In `xs.pop() + str(len(AskList("…")))` the ask runs first. Steps run in the order written, and an `and`, `or`, conditional or comparison chain holding one evaluates no more than Python would.
- **An f-string shows `None` as `""`**, a skill as runa-rt's description of it, a job as its result and a window as its description; `str(None)` and `print(None)` are still `None`.
- **A global is frozen**: changing one by a method (`LANES.append(…)`) or an item (`RETRIES["x"] = 1`) through its name is RL0137, and reading one gives a copy, so a task changing a list it read from a global changes only its copy.
- **`when=` is evaluated lazily**, each time the event happens; it may hold an agent turn but no task call or `Async` (RL0031).

## Timers

The design gave `Sleep`, `After`, `Every` and `Cancel`; these are what the compiler and runa-rt decided where it was silent.

- **The seconds come first**, before the task: `After(5, check, "ci")`. A task named first (`After(check, 5)`) is RL0140 with that hint, and a call in either place (`After(5, check("ci"))`) is RL0044.
- **The shortest interval of `Every` is 1 second** (`Op::TIMER_EVERY_MIN_SECONDS`). A constant below it, a literal or a global, is RL0141 at compile time, as are negative constant seconds of `After` and `Sleep`; seconds computed at run time are checked there, raising `ValueError`.
- **A firing due while the timer's last firing is still queued or running is skipped**, not queued behind it, and an `Every` that missed several periods runs once and stays on its schedule, next due at the first period boundary after now. So a slow task, or an agent in a long turn, never builds a backlog of firings.
- **`After` and `Every` are steps where they stand**: they may be assigned, passed or kept in a list, as `Async` may, but not in a comprehension (RL0051, unlike `Async`), an f-string, a handler's `when=` or a global. `Sleep` and `Cancel` stand only as statements. A `while` loop whose body sleeps or sets a timer gets the 100-round bound of a loop with a step.
- **Time is the run's inputs' time.** Runa still has no clock a program reads; a timer comes due by the time an input to the run arrived, which the event log records, so a replay or a fork fires the same timers at the same points.
- **A program that uses timers or calls RollRook is runa-bin 6**, every other one runa-bin 5, so a runtime that knows only version 5 still runs every program it could run before.

## Calling runa-cc from roost

Until there are Python bindings, roost can run `runa-cc build - --format json -o -` with a lone program's source on stdin (or `runa-cc build <dir> --format json -o -` for a cookbook it has written out), reading the runa-bin from stdout and the diagnostics report from stderr (or `runa-cc check - --format json` to check only), and map the first error's `span.start` onto its own error type, or return every diagnostic.
