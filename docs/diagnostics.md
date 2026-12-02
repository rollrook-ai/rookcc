# Diagnostics

Every diagnostic carries a stable code: `RL00xx` for what does not parse or is outside Runa's subset of Python, `RL01xx` for what parses but does not hold together, `RL09xx` for warnings, which do not refuse a program. A code is never renumbered or reused; a new fault gets the next free number in its range, and a code tied only to the old syntax is retired. RL0116 kept its number with a narrower meaning: once `is empty` on a value that was not text or a list, it is now a job tested as a condition. Every refusal names what to write instead in a note; [python-syntax.md](python-syntax.md#not-supported) lists the parts of Python Runa refuses.

The draft numbered three of its new codes before the skill codes of runa-bin 4 took them; runa-cc keeps the skill codes and gives the draft's codes the next free numbers: a skill's path naming no skill folder is RL0131 to RL0133 (the draft's RL0131), a `[skills]` table is RL0134 (the draft's RL0129), and a cycle between globals is RL0135 (the draft's RL0132).

| Code | Severity | Means |
|---|---|---|
| `RL0001` | error | The source is longer than a program may be. |
| `RL0002` | error | A tab in a line's indentation. |
| `RL0003` | error | A text with no closing quote. |
| `RL0004` | error | A backslash before a character that is not an escape. |
| `RL0005` | error | A brace in an f-string that opens or closes no field, or a field with no expression. |
| `RL0006` | error | A character that begins no token, or a number that does not read. |
| `RL0007` | error | A top-level statement that does not start at the left margin. |
| `RL0008` | error | A line indented unlike any block around it. |
| `RL0009` | error | A line indented as if under a block that nothing opens. |
| `RL0010` | error | A block opener with no body under it. |
| `RL0011` | error | A token missing, or of the wrong kind. |
| `RL0012` | error | Tokens after a statement's end. |
| `RL0013` | error | A statement that does not belong at the top level of a module. |
| `RL0014` | retired | Was a word that begins no statement; Python statements replaced Runa's keywords. No longer reported, and not reused. |
| `RL0015` | retired | Was an event `on` does not know; a decorator Runa does not know is RL0050. No longer reported, and not reused. |
| `RL0016` | error | `elif`, `else`, `except` or `finally` with no `if` or `try` before it. |
| `RL0017` | error | A `MaxRounds` limit out of range. |
| `RL0018` | retired | Was `ask list` or `ask text` used as a condition; `AskText` and `AskList` in a condition are warned of (RL0911). No longer reported, and not reused. |
| `RL0019` | error | A keyword or a token where a value or a statement belongs. |
| `RL0020` | error | A `Rule` or a `def` outside the top level and the first level of a task. |
| `RL0021` | retired | Was a `defer` followed by what it cannot run on its line. No longer reported, and not reused. |
| `RL0022` | error | A pattern given to a handler decorator that takes none, or none to one that needs one. |
| `RL0023` | retired | Was `run` or `async run` where a value belongs; a task call stands anywhere a value is read. No longer reported, and not reused. |
| `RL0024` | retired | Was `stop`, which `return` replaced. No longer reported, and not reused. |
| `RL0025` | error | An `import` or a `from` outside the top level. |
| `RL0026` | error | A module's name in an import that no file can have. |
| `RL0027` | error | A `cookbook.toml` that does not parse as TOML. |
| `RL0031` | error | An agent turn, a task call, `Sh` or a window query inside an f-string's braces. |
| `RL0032` | error | A `Rule` or an inner `def` after a task's first other statement. |
| `RL0033` | error | `*args`, `**kwargs`, `/` or `*` in a `def`, a default that is mutable or not constant, or a handler with parameters. |
| `RL0034` | error | A string statement that is not a module's or a task's docstring. |
| `RL0035` | error | `if __name__ == "__main__":`. |
| `RL0036` | error | An `Ask`, `AskText`, `AskList`, `AskChoice`, `AskWindow` or `AskWindows` whose answer is not used. |
| `RL0037` | error | Chained assignment, `:=`, or a starred value. |
| `RL0038` | error | A variable read where it may not have been set. |
| `RL0039` | error | A `for` variable read after its loop. |
| `RL0040` | error | `is` or `is not` against anything but `None`. |
| `RL0041` | error | `else` on a `for` or a `while`. |
| `RL0042` | error | `MaxRounds` anywhere but as the first operand of a `while` condition's `and`. |
| `RL0043` | error | A bare `except:`, or `except Exception` or `BaseException`. |
| `RL0044` | error | `Defer`, `Async`, `After` or `Every` given a call, which runs now, instead of what to call; or `Defer` of what it cannot keep. |
| `RL0045` | error | `error` read outside a block defer. |
| `RL0046` | error | `async def`, `await`, `async for` or `async with`. |
| `RL0047` | error | Python that Runa does not have: classes, `lambda`, function values, generators, `with`, `global`, `nonlocal`, `del`, `assert`, `match`. |
| `RL0048` | error | Python that Runa does not have yet: sets, `%`-formatting of text, bytes, complex numbers, bitwise operators. |
| `RL0049` | error | A built-in function, method or name that Runa does not have. |
| `RL0050` | error | `import *`, a decorator Runa does not know, or `;` between statements. |
| `RL0051` | error | An agent turn, a task call, `Sh`, a window query, `After` or `Every` inside a comprehension, or a generator expression outside the calls that take one. |
| `RL0052` | error | A name from `typing` that Runa does not have. |
| `RL0053` | error | A value of a type that does not fit where it is used. |
| `RL0054` | error | A `return` inside a `finally`. |
| `RL0101` | error | Two tasks or handlers of one name at one level. |
| `RL0102` | error | A task inside a task named as a task already seen there. |
| `RL0103` | error | More than one `Start`. |
| `RL0104` | error | A `Start` naming no top-level task of the entry. |
| `RL0105` | error | A call of what is not a task: a handler, or a name of a module that has no such task; or `Async`, `After` or `Every` naming what is not a task. |
| `RL0106` | retired | Was a task with rules and tasks but no statement; such a body is valid Python. No longer reported, and not reused. |
| `RL0107` | error | `break` or `continue` outside a loop. |
| `RL0108` | error | A statement a defer cannot hold. |
| `RL0109` | error | A `return` with a value inside a defer. |
| `RL0110` | error | A name nothing defines here. |
| `RL0111` | error | A field the value does not have. |
| `RL0112` | error | A `for`, a comprehension or a built-in walking a value that is not iterable. |
| `RL0113` | error | `Wait` on a value that is not a job. |
| `RL0114` | error | A global assigned twice. |
| `RL0115` | error | A keyword, a built-in name or a Runa name bound as a name. |
| `RL0116` | error | A job tested as a condition. |
| `RL0117` | error | A handler's pattern that is not a plain string. |
| `RL0118` | retired | Was a reference inside a global; globals are computed by the compiler and may read one another. No longer reported, and not reused. |
| `RL0119` | error | A call giving a task or a built-in more, fewer or other arguments than it takes. |
| `RL0120` | retired | Was a `start` naming a task that takes parameters; such a task takes the run's arguments. No longer reported, and not reused. |
| `RL0121` | error | Two parameters of one name. |
| `RL0122` | error | A name a module binds twice. |
| `RL0123` | error | A variable or parameter named as a module its module imports. |
| `RL0124` | error | A `Start` in a module other than the entry, or not at the top level. |
| `RL0125` | error | A relative import above the cookbook's root. |
| `RL0126` | error | An import naming no module of the cookbook or of its dependencies, a package, or a Python library. |
| `RL0127` | error | A `from` import naming what its module, package, `runa`, `rollrook` or `typing` does not have; a name of the other one of `runa` and `rollrook` is named in the note (`Sh is runa's: from runa import Sh`). |
| `RL0128` | retired | Was a task or a global read through names no import binds as a module; such a name is now one nothing defines (RL0110). No longer reported, and not reused. |
| `RL0129` | error | A value in `cookbook.toml` of the wrong kind or form, or no `cookbook.name`. |
| `RL0130` | error | A cookbook whose entry module is not one of its files. |
| `RL0131` | error | A skill's path naming no folder. |
| `RL0132` | error | A skill's folder holding no `SKILL.md`. |
| `RL0133` | error | A skill's path that is absolute or goes above the cookbook's root. |
| `RL0134` | error | A `[skills]` table in `cookbook.toml`; modules declare their skills instead. |
| `RL0135` | error | Globals whose values depend on each other in a cycle. |
| `RL0136` | error | A global, a default or a pattern whose value needs the run: an agent turn, a task call, `Sh`, a window, `prompt`, or a failing computation. |
| `RL0137` | error | A global changed: assigned in a task, or mutated by a method or an item assignment. |
| `RL0138` | error | `Skill(path)` anywhere but as a global's whole value, or with a path that is not a plain string. |
| `RL0139` | error | `Cancel` of a value that is not a timer. |
| `RL0140` | error | The seconds of `Sleep`, `After` or `Every` not a number (`int` or `float`), or the task named before the seconds (`After(task, 5)`). |
| `RL0141` | error | Seconds written as a constant below what they may be: below 0 for `Sleep` and `After`, below 1 for `Every`. |
| `RL0901` | warning | A statement that can never run. |
| `RL0902` | warning | A `return` with a value in a handler, which nothing reads. |
| `RL0903` | warning | A key `cookbook.toml` does not know. |
| `RL0904` | warning | A module or package of the cookbook named as a dependency, which it hides. |
| `RL0905` | warning | A file of the cookbook, other than its entry, whose path no import can name. |
| `RL0906` | warning | A global, variable or parameter named `prompt`, which hides the run's prompt where it is seen. |
| `RL0907` | warning | A plain string holding `{name}` where `name` is a variable in scope, which is not filled in. |
| `RL0908` | warning | A skill's `SKILL.md` that gives no `name`; the folder's is used. |
| `RL0909` | warning | `@name` in text naming a skill, which is plain text. |
| `RL0910` | warning | A `Literal` compared with a value it can never equal. |
| `RL0911` | warning | `AskText` or `AskList` tested as a condition, which tests whether the answer is empty. |
| `RL0912` | warning | An `except` whose body only passes. |

## Formats

Human output, on stderr, follows rustc: `error[RL0110]: message`, the file, line and column, the source line with carets under the span and an optional label, then `= note:` lines, and a summary. For a cookbook the file is shown under the directory given on the command line (`cb/optimize/diagnose.runa`), and a dependency's as `@<name>/<path>`. JSON output (`--format json`, `runa_cc_check`, `runa_cc_check_cookbook`, the WebAssembly module) is unchanged by the Python syntax:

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
      "message": "nothing is named vrsion here",
      "file": "release.runa",
      "span": { "start": { "line": 6, "column": 21, "offset": 142 }, "end": { "line": 6, "column": 27, "offset": 148 } },
      "label": "not defined",
      "notes": ["did you mean version?"]
    }
  ]
}
```

Every diagnostic carries `file`, the path of the file it is in as the runa-bin's `sources` names it, `cookbook.toml` for the manifest's, or `null` for source from a string and for a fault of no file. The report's own `file` is the program's entry. For a cookbook, the diagnostics come file by file: the manifest's, then each module's in the order of the program, then the cookbook's other modules, each file's in source order.

A build's report through the C ABI and the WebAssembly module also carries `"runa_bin"` when `ok` is true.
