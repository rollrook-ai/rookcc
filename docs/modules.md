# Cookbooks and modules

A Runa program can span many files. A **cookbook** is a directory with a `cookbook.toml` at its root; each `.runa` file in it is a **module**, and a module uses another's tasks and globals by importing it, as Python does. A single `.runa` file with no `cookbook.toml` around it is still a program of its own, as before. This page is the contract runa-cc, runa-rt, runa-gdb, roost, RollRook, the VS Code extension and `npx cookbooks` build to.

## The manifest

```toml
[cookbook]
name = "gwatch-cuda-auto-optimization"
version = "0.1.0"
description = "Optimize a GPU kernel with G-Watch within a time budget."
entry = "main.runa"

[dependencies]
runa-authoring = { git = "https://github.com/rollrook-ai/runa-authoring", ref = "v0.1.0" }
local-helper = { path = "../local-helper" }

[skills]
gwatch-cuda-pc-sampling = { path = "skills/G-Watch/skills/gwatch-cuda-pc-sampling" }
xplain = { path = "skills/xplain" }
```

| Key | Is |
|---|---|
| `cookbook.name` | the cookbook's name: lowercase letters, digits and `-`, 1 to 64, starting with a letter. Another cookbook imports it by this name, with `-` read as `_` (`import runa_authoring.edit`) |
| `cookbook.version` | semver |
| `cookbook.description` | one line |
| `cookbook.entry` | the module whose `start` the cookbook runs, a path from the root; `main.runa` when left out |
| `dependencies.<name>` | another cookbook this one imports, by `git` and `ref` (a tag, branch or commit) or by `path`; `npx cookbooks` fetches it, and the compiler is handed it already fetched (below) |
| `skills.<name>` | a skill the cookbook brings, by its folder in the cookbook, usually inside a git submodule under `skills/`, which pins its version; `npx cookbooks` installs it with `npx skills add <that folder>` |

runa-cc reads `[cookbook]` and the names under `[dependencies]`; the rest is `npx cookbooks`'. An unknown key is a warning, not an error.

## Modules

A module's name is its path from the cookbook root without `.runa`, with `/` read as `.`: `optimize/diagnose.runa` is `optimize.diagnose`. A directory is a package: it needs no file of its own, and `optimize` names the package holding `optimize.diagnose` and `optimize.loop`. A file or directory name that is not a valid name (letters, digits and `_`, not starting with a digit, not a keyword) cannot be imported; `-` in a file name is refused as it is in a Runa name.

The program is the entry module and every module it imports, directly or through others. `runa-cc check` on a cookbook checks every `.runa` file in it, imported or not, so a fault anywhere shows; `build` compiles the program alone.

## Importing

```runa
import prepare
import optimize.diagnose as diag
from deliver import deliver, write_report as report
from .helpers import retry
from ..shared import notes
import runa_authoring.edit
```

- `import a.b` binds `a.b`: its tasks are run as `run a.b.task(…)` and its globals read as `{a.b.global}`. `import a.b as x` binds `x` instead.
- `from a.b import t, g as h` binds tasks and globals by name, read as if they were the module's own.
- `from . import diagnose` and `from .diagnose import t` are relative to the importing module's package; each extra `.` goes up one package. A relative import above the cookbook root is refused.
- An absolute name is looked for in the cookbook first, then among the dependencies by name. A module of the cookbook named like a dependency shadows it, with a warning.
- Imports are top-level statements, written anywhere at the top level; the convention is first.
- Cycles are allowed: modules declare, they run nothing as they load, and a global's text names nothing, so no order of loading can matter.
- A name bound twice in a module, by two imports or by an import and the module's own task or global, is refused. A local variable or parameter may shadow an imported name inside its block, as it may a global.
- In `{name.field}`, a first segment that is a module binding reads a global of that module (`{diag.threshold}`); a variable of the same name as a module binding is refused, so the reading is never in doubt.
- Only tasks and globals are imported. Handlers are not names.

## What each module brings to the program

- **Tasks** keep their own names within their module. In runa-bin a task of a module other than the entry is named `<module>.<task path>` (`optimize.diagnose.diagnose`), and the function carries its `module`; the entry's tasks keep their bare names.
- **Globals** are the module's own; two modules may each have a global of a name.
- **Rules.** The entry module's top-level rules are the program's: told as a run starts, as before. Another module's top-level rules are told with each of its tasks, before that task's own rules, as if written at the head of each: they hold while that module's work runs and not elsewhere.
- **Handlers** of every module in the program are installed, in the order: the entry's, then each module's in the order first imported.
- **`start`** is written only in the entry module; elsewhere it is refused.

## runa-bin, version 2

Version 2 is version 1 with the sources of many files:

| Change | |
|---|---|
| `source` | replaced by `sources`, a list of `{"name", "hash", "length", "text"}`, the entry first; `name` is the path from the cookbook root, or the file name for a lone file |
| `globals[i].file`, `rules[i].file`, `handlers[i].file`, `functions[i].file` | the index in `sources` of the file it was written in; every span inside a function, a global, a rule or a handler is in that file |
| `functions[i].module` | the module the function was written in, `""` for the entry |
| `start` | unchanged: a function of the entry |

A reader of version 1 refuses version 2, and runa-rt reads both. A lone file compiles to version 2 with one source.

## Diagnostics and the outline

Every diagnostic carries `file`, the path of the file it is in, as `sources` names it. The outline of a cookbook is `{"format": "runa-cc-outline", "version": 2, "entry": "main.runa", "files": {"<path>": <the outline of one file as version 1 gives it, with "module" and "imports">}, "start": …}`; an import in the outline is `{"module", "names": [{"name", "as"}] or null, "as", "relative", "span", "resolved": "<path>" or null}`.

## The compiler's input

The command line takes a path: a directory is a cookbook (its `cookbook.toml` read), a file a lone module, whose own directory is searched for the modules it imports. `--dep <name>=<dir>` hands a dependency already fetched; without it, `runa-cc` looks for each dependency in `.cookbooks/<name>` under the cookbook, then `~/.cookbooks/<name>`.

The C ABI and the WebAssembly module take a cookbook as JSON, as RollRook and roost hold one without a directory:

```json
{
  "files": { "cookbook.toml": "…", "main.runa": "…", "optimize/diagnose.runa": "…" },
  "dependencies": { "runa_authoring": { "files": { … } } }
}
```

`runa_cc_check_cookbook`, `runa_cc_build_cookbook` and `runa_cc_outline_cookbook` take that JSON and answer as `runa_cc_check`, `runa_cc_build` and `runa_cc_outline` do; the single-source functions stay. A cookbook with no `cookbook.toml` in `files` is read with `main.runa` as its entry, or its only `.runa` file.
