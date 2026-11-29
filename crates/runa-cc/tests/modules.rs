//! Cookbooks of many modules: imports and what they bind, qualified names, relative imports,
//! dependencies, cycles, how rules and handlers of other modules reach the program, every refusal
//! modules.md lists, and the manifest.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{FunctionKind, Op, Operand, Part, RunaBin};
use runa_cc::compiler::Compiler;
use runa_cc::cookbook::Cookbook;
use runa_cc::diagnostic::{Diagnostic, Severity};
use runa_cc::modules::{Reach, Unit};
use serde_json::{Value, json};

const MANIFEST: &str = "[cookbook]\nname = \"demo\"\nversion = \"0.1.0\"\n";

fn cookbook(files: Value) -> Cookbook {
    Cookbook::from_json(&json!({ "files": files }).to_string()).unwrap()
}

fn cookbook_with(files: Value, dependencies: Value) -> Cookbook {
    Cookbook::from_json(&json!({ "files": files, "dependencies": dependencies }).to_string())
        .unwrap()
}

fn check(cookbook: &Cookbook) -> Unit {
    Compiler::analyse_cookbook(cookbook, Reach::Cookbook)
}

fn build(cookbook: &Cookbook) -> RunaBin {
    let build = Compiler::build_cookbook(cookbook);
    assert!(
        !build.unit.has_errors(),
        "{:#?}",
        build.unit.list_diagnostics
    );
    build.runa_bin.unwrap()
}

fn errors(unit: &Unit) -> Vec<&Diagnostic> {
    unit.list_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_error())
        .collect()
}

/// Assert that a diagnostic of a code is in a file at a line, its message holding a fragment.
fn assert_reported(unit: &Unit, code: &str, file: &str, line: usize, fragment: &str) {
    assert!(
        unit.list_diagnostics.iter().any(|diagnostic| {
            diagnostic.code.as_str() == code
                && diagnostic.file.as_deref() == Some(file)
                && diagnostic.span.start.line == line
                && diagnostic.message.contains(fragment)
        }),
        "expected {code} in {file} at line {line} with {fragment:?}, got {:#?}",
        unit.list_diagnostics
            .iter()
            .map(|diagnostic| (
                diagnostic.code.as_str(),
                diagnostic.file.clone(),
                diagnostic.span.start.line,
                diagnostic.message.clone()
            ))
            .collect::<Vec<_>>()
    );
}

fn function<'r>(runa_bin: &'r RunaBin, name: &str) -> &'r runa_bin::Function {
    runa_bin
        .list_functions
        .iter()
        .find(|function| function.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no function {name} among {:?}",
                runa_bin
                    .list_functions
                    .iter()
                    .map(|function| &function.name)
                    .collect::<Vec<_>>()
            )
        })
}

fn calls(function: &runa_bin::Function) -> Vec<usize> {
    function
        .list_instructions
        .iter()
        .filter_map(|instruction| match &instruction.op {
            Op::Call { function, .. } | Op::Spawn { function, .. } => Some(function.0),
            _ => None,
        })
        .collect()
}

fn globals_read(function: &runa_bin::Function) -> Vec<usize> {
    function
        .list_instructions
        .iter()
        .filter_map(|instruction| match &instruction.op {
            Op::Do { text } => Some(text),
            _ => None,
        })
        .flat_map(|text| text.list_parts.iter())
        .filter_map(|part| match part {
            Part::Ref(Operand::Global { global }) => Some(global.0),
            _ => None,
        })
        .collect()
}

#[test]
fn a_qualified_run_and_global_read_reach_the_module_imported() {
    let runa_bin = build(&cookbook(json!({
        "cookbook.toml": MANIFEST,
        "main.runa": "import optimize.diagnose\ntask main\n  run optimize.diagnose.check(\"k\")\n  do \"Over {optimize.diagnose.threshold}.\"\nstart main\n",
        "optimize/diagnose.runa": "let threshold = \"0.8\"\ntask check(kernel)\n  do \"Profile {kernel} against {threshold}.\"\n",
    })));
    let names: Vec<&str> = runa_bin
        .list_sources
        .iter()
        .map(|source| source.name.as_deref().unwrap())
        .collect();
    assert_eq!(names, ["main.runa", "optimize/diagnose.runa"]);
    let check = function(&runa_bin, "optimize.diagnose.check");
    assert_eq!(check.module, "optimize.diagnose");
    assert_eq!(check.file, 1);
    assert_eq!(check.list_path, ["check"]);
    let main = function(&runa_bin, "main");
    assert_eq!(main.module, "");
    assert_eq!(main.file, 0);
    assert_eq!(calls(main), [check.id.0]);
    assert_eq!(globals_read(main), [0]);
    assert_eq!(runa_bin.list_globals[0].name, "threshold");
    assert_eq!(runa_bin.list_globals[0].file, 1);
    assert_eq!(runa_bin.start.unwrap().function, main.id);
    assert!(RunaBin::from_json(&runa_bin.to_json().unwrap()).is_ok());
}

#[test]
fn an_alias_binds_the_module_by_its_name() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import optimize.diagnose as diag\ntask main\n  run diag.check\n  let t = diag.threshold\n  do \"{diag.threshold} {t}\"\n",
        "optimize/diagnose.runa": "let threshold = \"0.8\"\ntask check\n  do \"x\"\n",
    })));
    let main = function(&runa_bin, "main");
    assert_eq!(
        calls(main),
        [function(&runa_bin, "optimize.diagnose.check").id.0]
    );
    assert!(main.list_instructions.iter().any(|instruction| matches!(
        &instruction.op,
        Op::Let { value: Operand::Global { global }, .. } if global.0 == 0
    )));
    assert_eq!(globals_read(main), [0]);
}

#[test]
fn a_from_import_binds_tasks_and_globals_as_the_modules_own() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "from deliver import deliver, write_report as report, channel\ntask main\n  run deliver\n  let r = run report(\"x\")\n  do \"To {channel}: {r}\"\n",
        "deliver.runa": "let channel = \"slack\"\ntask deliver\n  do \"Ship.\"\ntask write_report(what)\n  return \"{what} done\"\n",
    })));
    let main = function(&runa_bin, "main");
    assert_eq!(
        calls(main),
        [
            function(&runa_bin, "deliver.deliver").id.0,
            function(&runa_bin, "deliver.write_report").id.0
        ]
    );
    assert_eq!(globals_read(main), [0]);
}

#[test]
fn a_local_may_shadow_a_name_imported_by_from() {
    let unit = check(&cookbook(json!({
        "main.runa": "from deliver import channel\ntask main\n  let channel = \"mail\"\n  do \"{channel}\"\n",
        "deliver.runa": "let channel = \"slack\"\n",
    })));
    assert!(errors(&unit).is_empty(), "{:#?}", unit.list_diagnostics);
}

#[test]
fn relative_imports_start_from_the_modules_package() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import optimize.loop\ntask main\n  run optimize.loop.go\n",
        "optimize/loop.runa": "from . import diagnose\nfrom .helpers import retry\nfrom ..shared import notes\ntask go\n  run diagnose.check\n  run retry\n  do \"{notes}\"\n",
        "optimize/diagnose.runa": "task check\n  do \"check\"\n",
        "optimize/helpers.runa": "task retry\n  do \"retry\"\n",
        "shared.runa": "let notes = \"n\"\n",
    })));
    let go = function(&runa_bin, "optimize.loop.go");
    assert_eq!(
        calls(go),
        [
            function(&runa_bin, "optimize.diagnose.check").id.0,
            function(&runa_bin, "optimize.helpers.retry").id.0
        ]
    );
    assert_eq!(globals_read(go), [0]);
    assert_eq!(runa_bin.list_globals[0].name, "notes");
}

#[test]
fn a_relative_import_above_the_root_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from ..up import x\ntask main\n  do \"x\"\n",
    })));
    assert_reported(&unit, "RL0125", "main.runa", 1, "above the cookbook's root");
    let unit = check(&cookbook(json!({
        "main.runa": "task main\n  do \"x\"\n",
        "a/b.runa": "from ...c import x\n",
    })));
    assert_reported(&unit, "RL0125", "a/b.runa", 1, "above");
}

#[test]
fn a_dependency_is_imported_by_its_name_with_dash_read_as_underscore() {
    let runa_bin = build(&cookbook_with(
        json!({
            "cookbook.toml": "[cookbook]\nname = \"demo\"\n\n[dependencies]\nruna-authoring = { path = \"../ra\" }\n",
            "main.runa": "import runa_authoring.edit\nfrom runa_authoring.edit import tidy as clean\ntask main\n  run runa_authoring.edit.tidy\n  run clean\n",
        }),
        json!({
            "runa-authoring": { "files": {
                "cookbook.toml": "[cookbook]\nname = \"runa-authoring\"\n",
                "edit.runa": "rule \"Keep the style.\"\ntask tidy\n  do \"Tidy.\"\n",
            }},
        }),
    ));
    let tidy = function(&runa_bin, "runa_authoring.edit.tidy");
    assert_eq!(tidy.module, "runa_authoring.edit");
    assert_eq!(
        runa_bin.list_sources[tidy.file].name.as_deref(),
        Some("@runa-authoring/edit.runa")
    );
    assert_eq!(calls(function(&runa_bin, "main")), [tidy.id.0, tidy.id.0]);
}

#[test]
fn a_dependency_imports_its_own_modules_and_dependencies() {
    let runa_bin = build(&cookbook_with(
        json!({ "main.runa": "import lib.api\ntask main\n  run lib.api.call\n" }),
        json!({
            "lib": {
                "files": {
                    "api.runa": "from .inner import work\nimport base.core\ntask call\n  run work\n  run base.core.run_it\n",
                    "inner.runa": "task work\n  do \"w\"\n",
                },
                "dependencies": { "base": { "files": { "core.runa": "task run_it\n  do \"r\"\n" } } },
            },
        }),
    ));
    let call = function(&runa_bin, "lib.api.call");
    assert_eq!(
        calls(call),
        [
            function(&runa_bin, "lib.inner.work").id.0,
            function(&runa_bin, "base.core.run_it").id.0
        ]
    );
}

#[test]
fn a_module_named_as_a_dependency_hides_it_with_a_warning() {
    let unit = check(&cookbook_with(
        json!({
            "main.runa": "import tools.x\ntask main\n  run tools.x.t\n",
            "tools/x.runa": "task t\n  do \"own\"\n",
        }),
        json!({ "tools": { "files": { "x.runa": "task t\n  do \"dependency\"\n" } } }),
    ));
    assert_reported(
        &unit,
        "RL0904",
        "main.runa",
        1,
        "hides the dependency tools",
    );
    assert!(errors(&unit).is_empty());
    let runa_bin = build(&cookbook_with(
        json!({
            "main.runa": "import tools.x\ntask main\n  run tools.x.t\n",
            "tools/x.runa": "task t\n  do \"own\"\n",
        }),
        json!({ "tools": { "files": { "x.runa": "task t\n  do \"dependency\"\n" } } }),
    ));
    assert_eq!(
        runa_bin.list_sources[1].name.as_deref(),
        Some("tools/x.runa")
    );
}

#[test]
fn modules_may_import_each_other_in_a_cycle() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import a\ntask main\n  run a.ping(\"3\")\nstart main\n",
        "a.runa": "import b\nimport main\ntask ping(n)\n  run b.pong(n)\ntask back\n  run main.main\n",
        "b.runa": "from a import ping\ntask pong(n)\n  run ping(n)\n",
    })));
    let ping = function(&runa_bin, "a.ping");
    let pong = function(&runa_bin, "b.pong");
    assert_eq!(calls(ping), [pong.id.0]);
    assert_eq!(calls(pong), [ping.id.0]);
    assert_eq!(
        calls(function(&runa_bin, "a.back")),
        [function(&runa_bin, "main").id.0]
    );
    let names: Vec<&str> = runa_bin
        .list_sources
        .iter()
        .map(|source| source.name.as_deref().unwrap())
        .collect();
    assert_eq!(names, ["main.runa", "a.runa", "b.runa"]);
}

#[test]
fn the_program_is_ordered_as_first_imported_depth_first() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import a\nimport c\ntask main\n  run a.t\n  run c.t\n",
        "a.runa": "import b\ntask t\n  run b.t\n",
        "b.runa": "task t\n  do \"b\"\n",
        "c.runa": "import b\ntask t\n  do \"c\"\n",
        "unused.runa": "task t\n  do \"never built\"\n",
    })));
    let names: Vec<&str> = runa_bin
        .list_sources
        .iter()
        .map(|source| source.name.as_deref().unwrap())
        .collect();
    assert_eq!(names, ["main.runa", "a.runa", "b.runa", "c.runa"]);
    let task_modules: Vec<&str> = runa_bin
        .list_functions
        .iter()
        .map(|function| function.module.as_str())
        .collect();
    assert_eq!(task_modules, ["", "a", "b", "c"]);
}

#[test]
fn each_module_has_globals_of_its_own() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import other\nlet name = \"main\"\ntask main\n  do \"{name} {other.name}\"\n  run other.t\n",
        "other.runa": "let name = \"other\"\ntask t\n  do \"{name}\"\n",
    })));
    assert_eq!(globals_read(function(&runa_bin, "main")), [0, 1]);
    assert_eq!(globals_read(function(&runa_bin, "other.t")), [1]);
    assert_eq!(runa_bin.list_globals[1].file, 1);
}

#[test]
fn a_modules_rules_are_told_with_each_of_its_tasks() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import other\nrule \"Program rule.\"\ntask main\n  rule \"Main's own.\"\n  run other.outer\n",
        "other.runa": "let tool = \"perf\"\nrule \"Use {tool}.\"\nrule \"Second.\"\ntask outer\n  rule \"Outer's own.\"\n  run inner\n  task inner\n    do \"x\"\n",
    })));
    let texts = |function: &runa_bin::Function| -> Vec<String> {
        function
            .list_rules
            .iter()
            .map(|rule| {
                rule.text
                    .list_parts
                    .iter()
                    .map(|part| match part {
                        Part::Text(text) => text.clone(),
                        Part::Ref(_) => "{}".to_string(),
                    })
                    .collect()
            })
            .collect()
    };
    assert_eq!(runa_bin.list_rules.len(), 1);
    assert_eq!(runa_bin.list_rules[0].file, 0);
    assert_eq!(texts(function(&runa_bin, "main")), ["Main's own."]);
    assert_eq!(
        texts(function(&runa_bin, "other.outer")),
        ["Use {}.", "Second.", "Outer's own."]
    );
    assert_eq!(
        texts(function(&runa_bin, "other.outer.inner")),
        ["Use {}.", "Second."]
    );
    let outer = function(&runa_bin, "other.outer");
    assert!(outer.list_rules.iter().all(|rule| rule.file == 1));
    assert!(matches!(
        outer.list_rules[0].text.list_parts[1],
        Part::Ref(Operand::Global { global }) if global.0 == 0
    ));
}

#[test]
fn handlers_of_every_module_are_installed_entry_first_then_as_first_imported() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import b\nimport a\non idle\n  do \"main\"\ntask main\n  run a.t\n",
        "a.runa": "on prompt \"a\"\n  do \"a\"\ntask t\n  do \"t\"\n",
        "b.runa": "on edit \"**\"\n  do \"b\"\non idle\n  do \"b2\"\n",
    })));
    let list_handlers: Vec<(&str, usize)> = runa_bin
        .list_handlers
        .iter()
        .map(|handler| {
            let function = runa_bin.function(handler.function).unwrap();
            assert_eq!(function.kind, FunctionKind::Handler);
            assert_eq!(handler.file, function.file);
            (function.module.as_str(), handler.file)
        })
        .collect();
    assert_eq!(list_handlers, [("", 0), ("b", 1), ("b", 1), ("a", 2)]);
}

#[test]
fn two_imports_binding_one_name_are_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\nfrom b import t\nimport a as x\nimport b as x\ntask main\n  run t\n",
        "a.runa": "task t\n  do \"a\"\n",
        "b.runa": "task t\n  do \"b\"\n",
    })));
    assert_reported(&unit, "RL0122", "main.runa", 2, "t is already bound");
    assert_reported(&unit, "RL0122", "main.runa", 4, "x is already bound");
}

#[test]
fn an_import_binding_a_name_of_the_modules_own_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\nimport b\nlet b = \"x\"\ntask t\n  do \"own\"\n",
        "a.runa": "task t\n  do \"a\"\n",
        "b.runa": "task u\n  do \"b\"\n",
    })));
    assert_reported(
        &unit,
        "RL0122",
        "main.runa",
        1,
        "t is already a task or a global",
    );
    assert_reported(
        &unit,
        "RL0122",
        "main.runa",
        2,
        "b is already a task or a global",
    );
}

#[test]
fn a_module_and_a_name_that_could_read_alike_are_refused_but_two_modules_are_not() {
    let unit = check(&cookbook(json!({
        "main.runa": "import a.b\nimport a.c\nfrom d import a\ntask main\n  do \"x\"\n",
        "a/b.runa": "let g = \"b\"\n",
        "a/c.runa": "let g = \"c\"\n",
        "d.runa": "let a = \"d\"\n",
    })));
    let list_errors = errors(&unit);
    assert_eq!(list_errors.len(), 1, "{list_errors:#?}");
    assert_reported(&unit, "RL0122", "main.runa", 3, "a is already bound");
}

#[test]
fn a_variable_or_parameter_named_as_a_module_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import diag\ntask main(diag)\n  let diag = \"x\"\n  for diag in [\"a\"]\n    do \"{diag}\"\n",
        "diag.runa": "let threshold = \"1\"\n",
    })));
    assert_reported(
        &unit,
        "RL0123",
        "main.runa",
        2,
        "a parameter cannot be named diag",
    );
    assert_reported(
        &unit,
        "RL0123",
        "main.runa",
        3,
        "a variable cannot be named diag",
    );
    assert_reported(
        &unit,
        "RL0123",
        "main.runa",
        4,
        "a variable cannot be named diag",
    );
}

#[test]
fn start_outside_the_entry_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import a\ntask main\n  run a.t\nstart main\n",
        "a.runa": "task t\n  do \"t\"\nstart t\n",
    })));
    assert_reported(&unit, "RL0124", "a.runa", 3, "only in the entry");
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\nstart t\n",
        "a.runa": "task t\n  do \"t\"\n",
    })));
    assert_reported(
        &unit,
        "RL0104",
        "main.runa",
        2,
        "no such task at the top level",
    );
}

#[test]
fn an_import_of_no_module_or_of_a_package_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import nowhere\nimport optimize\nfrom optimize import nothing\ntask main\n  run nowhere.t\n  do \"{nowhere.g}\"\n",
        "optimize/a.runa": "task t\n  do \"t\"\n",
    })));
    assert_reported(&unit, "RL0126", "main.runa", 1, "no such module: nowhere");
    assert_reported(&unit, "RL0126", "main.runa", 2, "optimize is a package");
    assert_reported(
        &unit,
        "RL0127",
        "main.runa",
        3,
        "optimize has no module named nothing",
    );
    assert_eq!(
        errors(&unit).len(),
        3,
        "an import not found is reported once"
    );
}

#[test]
fn a_from_import_of_a_name_the_module_lacks_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from a import missing\ntask main\n  run missing\n",
        "a.runa": "task t\n  do \"t\"\n",
    })));
    assert_reported(
        &unit,
        "RL0127",
        "main.runa",
        1,
        "a has no task, global or module named missing",
    );
    assert_eq!(errors(&unit).len(), 1);
}

#[test]
fn a_declared_dependency_not_fetched_says_so() {
    let unit = check(&cookbook(json!({
        "cookbook.toml": "[cookbook]\nname = \"demo\"\n[dependencies]\nruna-authoring = { git = \"x\", ref = \"v1\" }\n",
        "main.runa": "import runa_authoring.edit\ntask main\n  do \"x\"\n",
    })));
    let diagnostic = unit
        .list_diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "RL0126")
        .unwrap();
    assert!(diagnostic.list_notes[0].contains("declared in cookbook.toml but not fetched"));
}

#[test]
fn names_through_no_bound_module_are_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\ntask main\n  run b.t\n  run t.x\n  do \"{c.d.g}\"\n",
        "a.runa": "task t\n  do \"t\"\n",
    })));
    assert_reported(
        &unit,
        "RL0128",
        "main.runa",
        3,
        "no module is imported as b here",
    );
    assert_reported(
        &unit,
        "RL0128",
        "main.runa",
        4,
        "no module is imported as t here",
    );
    assert_reported(
        &unit,
        "RL0128",
        "main.runa",
        5,
        "no module is imported as c.d here",
    );
}

#[test]
fn a_task_or_global_a_module_lacks_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import a\ntask main\n  run a.tt\n  do \"{a.gg}\"\n  run a.t(\"x\")\n",
        "a.runa": "let g = \"g\"\ntask t\n  do \"t\"\n",
    })));
    assert_reported(&unit, "RL0105", "main.runa", 3, "module a has no task tt");
    assert_reported(&unit, "RL0110", "main.runa", 4, "module a has no global gg");
    assert_reported(
        &unit,
        "RL0119",
        "main.runa",
        5,
        "task a.t takes 0 arguments",
    );
    let arity = unit
        .list_diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "RL0119")
        .unwrap();
    assert_eq!(arity.list_notes, ["task a.t takes no arguments"]);
}

#[test]
fn an_import_goes_at_the_top_level_and_names_a_module_by_names() {
    let unit = check(&cookbook(json!({
        "main.runa": "import my-helper\nimport task\ntask main\n  import a\n  from a import t\n  do \"x\"\n",
        "a.runa": "task t\n  do \"t\"\n",
    })));
    assert_reported(
        &unit,
        "RL0026",
        "main.runa",
        1,
        "my-helper cannot name a module",
    );
    assert_reported(&unit, "RL0026", "main.runa", 2, "task cannot name a module");
    assert_reported(
        &unit,
        "RL0025",
        "main.runa",
        4,
        "import goes at the top level",
    );
    assert_reported(
        &unit,
        "RL0025",
        "main.runa",
        5,
        "from goes at the top level",
    );
}

#[test]
fn an_inner_task_hiding_an_imported_one_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\ntask main\n  run t\n  task t\n    do \"inner\"\n",
        "a.runa": "task t\n  do \"t\"\n",
    })));
    assert_reported(
        &unit,
        "RL0102",
        "main.runa",
        4,
        "task t is already a task seen here",
    );
}

#[test]
fn check_reads_every_module_and_build_only_the_program() {
    let cookbook = cookbook(json!({
        "cookbook.toml": MANIFEST,
        "main.runa": "task main\n  do \"x\"\n",
        "stray.runa": "task t\n  run nothing\n",
        "notes/release-notes.runa": "task t\n  do \"x\"\n",
        ".cookbooks/dep/x.runa": "task broken\n  run nothing\n",
    }));
    let unit = check(&cookbook);
    assert_reported(&unit, "RL0105", "stray.runa", 2, "no such task");
    assert_reported(
        &unit,
        "RL0905",
        "notes/release-notes.runa",
        1,
        "no import can name",
    );
    assert!(
        unit.list_diagnostics
            .iter()
            .all(|diagnostic| diagnostic.file.as_deref() != Some(".cookbooks/dep/x.runa"))
    );
    let build = Compiler::build_cookbook(&cookbook);
    assert!(!build.unit.has_errors());
    assert_eq!(build.runa_bin.unwrap().list_sources.len(), 1);
}

#[test]
fn every_diagnostic_carries_its_file() {
    let unit = check(&cookbook(json!({
        "main.runa": "import a\ntask main\n  run a.t\n  do \"{nope}\"\n",
        "a.runa": "task t\n  do \"{also_nope}\"\n",
    })));
    let list_files: Vec<Option<&str>> = unit
        .list_diagnostics
        .iter()
        .map(|diagnostic| diagnostic.file.as_deref())
        .collect();
    assert_eq!(list_files, [Some("main.runa"), Some("a.runa")]);
}

#[test]
fn the_manifest_names_the_entry_and_its_faults_are_reported() {
    let runa_bin = build(&cookbook(json!({
        "cookbook.toml": "[cookbook]\nname = \"demo\"\nentry = \"flows/run.runa\"\n",
        "flows/run.runa": "task go\n  do \"x\"\nstart go\n",
    })));
    assert_eq!(
        runa_bin.list_sources[0].name.as_deref(),
        Some("flows/run.runa")
    );
    assert!(runa_bin.start.is_some());
    let unit = check(&cookbook(json!({
        "cookbook.toml": "[cookbook]\nname = \"Demo\"\nversion = \"one\"\nauthor = \"me\"\n[tools]\nx = 1\n[dependencies]\nBad_Name = { path = \"x\" }\n",
        "main.runa": "task main\n  do \"x\"\n",
    })));
    assert_reported(
        &unit,
        "RL0129",
        "cookbook.toml",
        2,
        "Demo cannot name a cookbook",
    );
    assert_reported(&unit, "RL0129", "cookbook.toml", 3, "one is not a version");
    assert_reported(
        &unit,
        "RL0903",
        "cookbook.toml",
        4,
        "[cookbook] has no key author",
    );
    assert_reported(
        &unit,
        "RL0903",
        "cookbook.toml",
        5,
        "cookbook.toml has no key tools",
    );
    assert_reported(
        &unit,
        "RL0129",
        "cookbook.toml",
        8,
        "Bad_Name cannot name a cookbook",
    );
    let warning = unit
        .list_diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code.as_str() == "RL0903")
        .unwrap();
    assert_eq!(warning.severity, Severity::Warning);
}

#[test]
fn a_manifest_that_does_not_parse_or_names_no_entry_file_is_refused() {
    let unit = check(&cookbook(json!({
        "cookbook.toml": "[cookbook\nname = \"demo\"\n",
        "main.runa": "task main\n  do \"x\"\n",
    })));
    assert_reported(&unit, "RL0027", "cookbook.toml", 1, "does not parse");
    let unit = check(&cookbook(json!({
        "cookbook.toml": "[cookbook]\nname = \"demo\"\nentry = \"missing.runa\"\n",
        "main.runa": "task main\n  do \"x\"\n",
    })));
    assert_reported(
        &unit,
        "RL0130",
        "cookbook.toml",
        3,
        "missing.runa is not one of its files",
    );
    assert!(
        Compiler::build_cookbook(&cookbook(json!({
            "cookbook.toml": "[cookbook]\nname = \"demo\"\nentry = \"missing.runa\"\n",
        })))
        .runa_bin
        .is_none()
    );
}

#[test]
fn a_cookbook_without_a_manifest_runs_main_or_its_only_module() {
    let runa_bin = build(&cookbook(json!({ "flow.runa": "task go\n  do \"x\"\n" })));
    assert_eq!(runa_bin.list_sources[0].name.as_deref(), Some("flow.runa"));
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import other\ntask go\n  run other.t\n",
        "other.runa": "task t\n  do \"x\"\n",
    })));
    assert_eq!(runa_bin.list_sources[0].name.as_deref(), Some("main.runa"));
    let unit = check(&cookbook(json!({
        "a.runa": "task go\n  do \"x\"\n",
        "b.runa": "task go\n  do \"x\"\n",
    })));
    assert!(
        unit.list_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "RL0130" && diagnostic.file.is_none())
    );
}

#[test]
fn a_lone_program_from_a_string_finds_no_import() {
    let analysis = Compiler::analyse(&runa_cc::source::SourceFile::new(
        None,
        "import other\ntask main\n  run other.t\n",
    ));
    let list_codes: Vec<&str> = analysis
        .list_diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert_eq!(list_codes, ["RL0126"]);
    assert_eq!(analysis.list_diagnostics[0].file, None);
}

#[test]
fn a_line_breakpoint_keeps_to_its_file() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import a\ntask main\n  run a.t\n",
        "a.runa": "task t\n  do \"x\"\n  do \"y\"\n",
    })));
    let found = runa_bin.statements_on_file_line(1, 3);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, function(&runa_bin, "a.t").id);
    assert!(
        runa_bin
            .statements_on_file_line(0, 3)
            .iter()
            .all(|(function_id, _)| { *function_id == function(&runa_bin, "main").id })
    );
    assert_eq!(
        runa_bin.task_of_module("a", &["t"]).unwrap().id,
        function(&runa_bin, "a.t").id
    );
}
