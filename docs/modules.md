# Cookbooks and modules

A Runa program can span many files. A **cookbook** is a directory with a `cookbook.toml` at its root; each `.runa` file in it is a **module**, and a module uses another's tasks and globals by importing it, as Python does ([python-syntax.md](python-syntax.md#imports)). A single `.runa` file with no `cookbook.toml` around it is still a program of its own, as before. This page is the contract runa-cc, runa-rt, runa-gdb, roost, RollRook, the VS Code extension and `npx @rollrook-ai/cookbooks` build to.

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
```

| Key | Is |
|---|---|
| `cookbook.name` | the cookbook's name: lowercase letters, digits and `-`, 1 to 64, starting with a letter. Another cookbook imports it by this name, with `-` read as `_` (`import runa_authoring.edit`) |
| `cookbook.version` | semver |
| `cookbook.description` | one line |
| `cookbook.entry` | the module whose `start` the cookbook runs, a path from the root; `main.runa` when left out |
| `dependencies.<name>` | another cookbook this one imports, by `git` and `ref` (a tag, branch or commit) or by `path`; `npx @rollrook-ai/cookbooks` fetches it, and the compiler is handed it already fetched (below) |

runa-cc reads `[cookbook]` and the names under `[dependencies]`; the rest is `npx @rollrook-ai/cookbooks`'. An unknown key is a warning (RL0903), not an error. The manifest names no skills: a cookbook's skills are the folders its modules reference ([below](#skills)), and a `[skills]` table, which listed them before, is refused (RL0134). `cookbook.name` is required, and a value of the wrong kind or form (a name, version, description or entry not as the table says, a dependency name that cannot name a cookbook) is refused (RL0129); a manifest that does not parse as TOML is refused (RL0027).

## Modules

A module's name is its path from the cookbook root without `.runa`, with `/` read as `.`: `optimize/diagnose.runa` is `optimize.diagnose`. A directory is a package: it needs no file of its own, and `optimize` names the package holding `optimize.diagnose` and `optimize.loop`. A file or directory name that is not a valid module name (letters, digits and `_`, not starting with a digit, not a Python keyword, not `runa`, `rollrook` or `typing`) cannot be imported: an import naming one is refused (RL0026), and a file of the cookbook other than its entry whose path no import can spell is a warning (RL0905). So `release-notes.runa` can be a lone program or a cookbook's entry, never an imported module.

The program is the entry module and every module it imports, directly or through others, in the order first imported: the entry, then the modules its imports name, in the order written, each followed at once by the modules it imports in turn (depth first, as loading them one by one would), each module once. `runa-cc check` on a cookbook checks every `.runa` file in it, imported or not, so a fault anywhere shows, leaving out directories whose name begins with `.` (`.cookbooks`, where dependencies are fetched, and `.git`); `build` compiles the program alone, and only the program's faults refuse it.

## Importing

```python
from runa import Do, Start
import prepare
import optimize.diagnose as diag
from deliver import deliver, write_report as report
from .helpers import retry
from ..shared import notes
import runa_authoring.edit
```

- `import runa`, `import runa as R`, `from runa import Do, Ask` and the same of `rollrook` and `typing` bind Runa's names, RollRook's and Python's typing; they name no file, and anything else `runa`, `rollrook` or `typing` does not have is refused (RL0127, RL0052). Any other module is the cookbook's or a dependency's; `import os` is refused (RL0126) with a note that Runa runs no Python library.
- `import a.b` binds `a.b`: its tasks are called as `a.b.task(…)` and its globals read as `a.b.GLOBAL`. `import a.b as x` binds `x` instead. `import` names a module; a package, which has no tasks or globals, is refused (RL0126): import one of its modules, or `from <package> import <module>`.
- `from a.b import t, g as h` binds tasks and globals by name, read as if they were the module's own. A name is looked for among the module's own top-level tasks and globals, then as a module of the package of the same path (`from optimize import diagnose`, where `optimize` is a package); a name the module only imports is not brought along. A name found nowhere is refused (RL0127).
- `from . import diagnose` and `from .diagnose import t` are relative to the importing module's package; each extra `.` goes up one package. A relative import above the cookbook root is refused (RL0125). A relative import stays inside the importing module's cookbook.
- An absolute name is looked for in the cookbook first, then among the dependencies by name: its first name is the dependency's, the rest a module's path from that dependency's root. A dependency's module looks among its own dependencies, then those of the cookbook depending on it, up to the cookbook compiled. A module or package of the cookbook named like a dependency shadows it, with a warning (RL0904). A name found nowhere is refused (RL0126), with a note when it names a dependency the manifest declares but which was not found.
- Imports are top-level statements, written anywhere at the top level; the convention is first. One inside a task or a handler is refused (RL0025).
- Cycles of imports are allowed: modules declare, they run nothing as they load. Globals may read globals of other modules (`from verify import KINDS`, `verify.KINDS`); the compiler computes them in the order they read one another, and refuses a cycle between globals (RL0135).
- A name bound twice in a module, by two imports or by an import and the module's own task, handler or global, is refused (RL0122). So is a module binding and another name that `name.field` could read either way: `import a.b` beside a global `a`, or beside `from x import a`; `import a.b` beside `import a.c` binds two modules and is allowed. A local variable or parameter hides an imported task or global in its task, as it hides a global.
- In `name.field`, a first name that is a module binding reads a task or global of that module (`diag.THRESHOLD`, `diag.check()`); a variable or parameter named as the first name of a module binding is refused (RL0123), so the reading is never in doubt. With more names, `a.b.G`, everything before the last name must be exactly a module binding (`a.b`); a module that has no such task or global is refused (RL0110, RL0105).
- Only tasks and globals are imported. Handlers are not names.
- An inner task named as a task the module imports by name would hide it, and is refused (RL0102), as an inner task hiding a top-level one is.

## Skills

A module declares a skill as a global whose whole value is `Skill(path)`, the path a plain string relative to the module's file: `design = Skill("./skills/frontend-design")`. The global is the name the module's text knows the skill by (`f"Read {design}."`, and other modules may import it); `Skill` anywhere else, or with a path that is not a plain string, is refused (RL0138). Then:

- The path is followed from the directory of the module's file (`./` may begin it, `..` goes up one). It stays inside the cookbook: an absolute path or one above the root is refused (RL0133). The folder must be there (RL0131) and hold a `SKILL.md` (RL0132); a git submodule not checked out is an empty folder. `SkillFolder::resolve` in `crates/runa-cc/src/skills.rs` does all of it, and gives the diagnostic at the path.
- Where a skill comes from and at which version is git's: it is usually a git submodule under `skills/`, pinned at a commit by `.gitmodules` and the cookbook's tree. The manifest says nothing of it.
- A skill's **name** is its `SKILL.md` front matter's `name`, else its folder's last name, with a warning (RL0908): the name `npx skills` installs it under, and so the name the agent has it by. The global's value is the constant `{"type": "skill", "name", "path"}`.
- Each module keeps its linked skills (`Module::list_skills`). The outline lists them per file, and every folder the cookbook's own modules declare once, for `npx @rollrook-ai/cookbooks` to install ([outline.md](outline.md)); runa-bin records each file's in its source's `skills` ([runa-bin.md](runa-bin.md#the-file)).
- `@name` in text is plain text: an `@word` naming a skill the module declares is warned of (RL0909), with the f-string to write instead.

## What each module brings to the program

- **Tasks** keep their own names within their module. In runa-bin a task of a module other than the entry is named `<module>.<task path>` (`optimize.diagnose.diagnose`), and the function carries its `module`; the entry's tasks keep their bare names. A call of a bare name finds the task's locals first, then the module's own tasks (inner tasks, then outward, then its top level), then its globals and handlers, then a name the module imports, then Runa's and Python's built-ins.
- **Globals** are the module's own; two modules may each have a global of a name.
- **Rules.** The entry module's top-level `Rule`s are the program's: told as a run starts. Another module's top-level rules are told with each of its tasks, inner tasks included, before that task's own rules, as if written at the head of each: they hold while that module's work runs and not elsewhere. They read the globals of their own module.
- **Handlers** of every module in the program are installed, in the order: the entry's, then each module's in the order first imported.
- **`Start`** is written only in the entry module; elsewhere it is refused (RL0124). It names a top-level task of the entry itself, not one the entry imports.

## runa-bin

A program of many modules compiles to one runa-bin ([runa-bin.md](runa-bin.md)): `sources` lists the entry, then each module of the program in the order first imported, `name` the path from the cookbook root, the file name for a lone file, `@<dependency>/<path from its root>` for a dependency's; every global, rule, handler and function carries the `file` it was written in, and every function its `module` (`""` for the entry). Functions are numbered module by module in the order of `sources`, each module's breadth first, then the handlers; globals and handlers follow the same order of modules. A non-entry module's rules are the head of each of its functions' `rules`.

## Diagnostics and the outline

Every diagnostic carries `file`, the path of the file it is in, as `sources` names it (`cookbook.toml` for the manifest's, `null` for source from a string or a fault of no file, as a cookbook without an entry). A cookbook's check report is the check report of one file, its `file` the entry's, its diagnostics file by file: the manifest's, then each module's in the order of the program, then the other modules checked.

The outline of a cookbook is `{"format": "runa-cc-outline", "version": 4, "entry": "main.runa", "ok", "error_count", "warning_count", "diagnostics", "files": {"<path>": <the outline of one file as version 3 gives its "program", with "module", "imports" and "skills">}, "start": …, "skills": …}`, with every file checked; `start` is the entry's. An import in the outline is `{"module", "names": [{"name", "as", "span", "resolved"}] or null, "as", "relative", "span", "resolved": "<path>" or null}`: `module` the names after the dots, `relative` the number of dots (0 for an absolute import), `resolved` the path of the module's file (`null` for a package or nothing found), and for each name the file of the module it is or is in. A call in a cookbook's outline also carries `target_file`, the file of the task it resolves to. [outline.md](outline.md) has it all.

## The compiler's input

The command line takes a path: a directory is a cookbook (its `cookbook.toml` read), a file a lone module, whose own directory is searched for the modules it imports, and `-` one module on stdin, which imports nothing. `--dep <name>=<dir>` hands a dependency already fetched; without it, `runa-cc` looks for each dependency the manifest declares in `.cookbooks/<name>` under the cookbook, then `~/.cookbooks/<name>`, and so for a dependency's own dependencies under it. A lone module has no manifest: its dependencies are those handed over with `--dep`, then every cookbook under `.cookbooks` beside it, then under `~/.cookbooks`. `check` and `outline` of a lone module cover it and what it imports, not its directory's other files.

The C ABI and the WebAssembly module take a cookbook as JSON, as RollRook and roost hold one without a directory:

```json
{
  "files": { "cookbook.toml": "…", "main.runa": "…", "optimize/diagnose.runa": "…" },
  "dependencies": { "runa_authoring": { "files": { … } } }
}
```

`runa_cc_check_cookbook`, `runa_cc_build_cookbook` and `runa_cc_outline_cookbook` take that JSON and answer as `runa_cc_check`, `runa_cc_build` and `runa_cc_outline` do (the outline as version 4, above); the single-source functions stay, and their outline is version 3. A dependency may hold `dependencies` of its own, in the same form. A dependency's key is its name with `-` or `_` alike; one the manifest declares and `dependencies` lacks is reported as not fetched when imported. A cookbook with no `cookbook.toml` in `files` is read with `main.runa` as its entry, or its only `.runa` file; a cookbook with neither, or whose manifest names an entry it lacks, is refused (RL0130). JSON that is not of this form gives `"ok": false` and `"internal_error"`.
