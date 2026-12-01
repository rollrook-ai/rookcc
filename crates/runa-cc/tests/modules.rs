//! Cookbooks of many modules: imports and what they bind, qualified names, relative imports,
//! dependencies, cycles, how rules and handlers of other modules reach the program, every refusal
//! modules.md lists, and the manifest.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{Expr, FormatPart, FunctionKind, Op, RunaBin};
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
        "expected {code} in {file} at line {line} with {fragment:?}, got {:?}",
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
    let mut list_globals = Vec::new();
    for instruction in &function.list_instructions {
        if let Op::Do { text, .. } = &instruction.op {
            text.collect_globals(&mut list_globals);
        }
    }
    list_globals.into_iter().map(|global| global.0).collect()
}

#[test]
fn a_qualified_run_and_global_read_reach_the_module_imported() {
    let runa_bin = build(&cookbook(json!({
        "cookbook.toml": MANIFEST,
        "main.runa": "import optimize.diagnose\ndef main():\n    optimize.diagnose.check(\"k\")\n    Do(f\"Over {optimize.diagnose.threshold}.\")\nStart(main)\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "optimize/diagnose.runa": "threshold = \"0.8\"\ndef check(kernel):\n    Do(f\"Profile {kernel} against {threshold}.\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "import optimize.diagnose as diag\ndef main():\n    diag.check()\n    t = diag.threshold\n    Do(f\"{diag.threshold} {t}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "optimize/diagnose.runa": "threshold = \"0.8\"\ndef check():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    let main = function(&runa_bin, "main");
    assert_eq!(
        calls(main),
        [function(&runa_bin, "optimize.diagnose.check").id.0]
    );
    assert!(main.list_instructions.iter().any(|instruction| matches!(
        &instruction.op,
        Op::Assign { value: Expr::Global { global }, .. } if global.0 == 0
    )));
    assert_eq!(globals_read(main), [0]);
}

#[test]
fn a_from_import_binds_tasks_and_globals_as_the_modules_own() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "from deliver import deliver, write_report as report, channel\ndef main():\n    deliver()\n    r = report(\"x\")\n    Do(f\"To {channel}: {r}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "deliver.runa": "channel = \"slack\"\ndef deliver():\n    Do(\"Ship.\")\ndef write_report(what):\n    return f\"{what} done\"\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "from deliver import channel\ndef main():\n    channel = \"mail\"\n    Do(f\"{channel}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "deliver.runa": "channel = \"slack\"\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert!(errors(&unit).is_empty(), "{:#?}", unit.list_diagnostics);
}

#[test]
fn relative_imports_start_from_the_modules_package() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import optimize.loop\ndef main():\n    optimize.loop.go()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "optimize/loop.runa": "from . import diagnose\nfrom .helpers import retry\nfrom ..shared import notes\ndef go():\n    diagnose.check()\n    retry()\n    Do(f\"{notes}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "optimize/diagnose.runa": "def check():\n    Do(\"check\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "optimize/helpers.runa": "def retry():\n    Do(\"retry\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "shared.runa": "notes = \"n\"\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "from ..up import x\ndef main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0125", "main.runa", 1, "above the cookbook's root");
    let unit = check(&cookbook(json!({
        "main.runa": "def main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a/b.runa": "from ...c import x\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0125", "a/b.runa", 1, "above");
}

#[test]
fn a_dependency_is_imported_by_its_name_with_dash_read_as_underscore() {
    let runa_bin = build(&cookbook_with(
        json!({
            "cookbook.toml": "[cookbook]\nname = \"demo\"\n\n[dependencies]\nruna-authoring = { path = \"../ra\" }\n",
            "main.runa": "import runa_authoring.edit\nfrom runa_authoring.edit import tidy as clean\ndef main():\n    runa_authoring.edit.tidy()\n    clean()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        }),
        json!({
            "runa-authoring": { "files": {
                "cookbook.toml": "[cookbook]\nname = \"runa-authoring\"\n",
                "edit.runa": "Rule(\"Keep the style.\")\ndef tidy():\n    Do(\"Tidy.\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        json!({ "main.runa": "import lib.api\ndef main():\n    lib.api.call()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n" }),
        json!({
            "lib": {
                "files": {
                    "api.runa": "from .inner import work\nimport base.core\ndef call():\n    work()\n    base.core.run_it()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
                    "inner.runa": "def work():\n    Do(\"w\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
                },
                "dependencies": { "base": { "files": { "core.runa": "def run_it():\n    Do(\"r\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n" } } },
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
            "main.runa": "import tools.x\ndef main():\n    tools.x.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
            "tools/x.runa": "def t():\n    Do(\"own\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        }),
        json!({ "tools": { "files": { "x.runa": "def t():\n    Do(\"dependency\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n" } } }),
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
            "main.runa": "import tools.x\ndef main():\n    tools.x.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
            "tools/x.runa": "def t():\n    Do(\"own\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        }),
        json!({ "tools": { "files": { "x.runa": "def t():\n    Do(\"dependency\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n" } } }),
    ));
    assert_eq!(
        runa_bin.list_sources[1].name.as_deref(),
        Some("tools/x.runa")
    );
}

#[test]
fn modules_may_import_each_other_in_a_cycle() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import a\ndef main():\n    a.ping(\"3\")\nStart(main)\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "import b\nimport main\ndef ping(n):\n    b.pong(n)\ndef back():\n    main.main()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "b.runa": "from a import ping\ndef pong(n):\n    ping(n)\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "import a\nimport c\ndef main():\n    a.t()\n    c.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "import b\ndef t():\n    b.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "b.runa": "def t():\n    Do(\"b\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "c.runa": "import b\ndef t():\n    Do(\"c\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "unused.runa": "def t():\n    Do(\"never built\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "import other\nname = \"main\"\ndef main():\n    Do(f\"{name} {other.name}\")\n    other.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "other.runa": "name = \"other\"\ndef t():\n    Do(f\"{name}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_eq!(globals_read(function(&runa_bin, "main")), [0, 1]);
    assert_eq!(globals_read(function(&runa_bin, "other.t")), [1]);
    assert_eq!(runa_bin.list_globals[1].file, 1);
}

#[test]
fn a_modules_rules_are_told_with_each_of_its_tasks() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import other\nRule(\"Program rule.\")\ndef main():\n    Rule(\"Main's own.\")\n    other.outer()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "other.runa": "tool = \"perf\"\nRule(f\"Use {tool}.\")\nRule(\"Second.\")\ndef outer():\n    Rule(\"Outer's own.\")\n    def inner():\n        Do(\"x\")\n    inner()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    let texts = |function: &runa_bin::Function| -> Vec<String> {
        function
            .list_rules
            .iter()
            .map(|rule| match &rule.text {
                Expr::Const { value } => match value {
                    runa_bin::Constant::Str { value } => value.clone(),
                    other => format!("{other:?}"),
                },
                Expr::Format { list_parts } => list_parts
                    .iter()
                    .map(|part| match part {
                        FormatPart::Text(text) => text.clone(),
                        FormatPart::Field(_) => "{}".to_string(),
                    })
                    .collect(),
                other => format!("{other:?}"),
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
    let Expr::Format { list_parts } = &outer.list_rules[0].text else {
        panic!("{:?}", outer.list_rules[0].text)
    };
    assert!(matches!(
        &list_parts[1],
        FormatPart::Field(field) if field.value == Expr::Global { global: runa_bin::GlobalId(0) }
    ));
}

#[test]
fn handlers_of_every_module_are_installed_entry_first_then_as_first_imported() {
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import b\nimport a\n@OnIdle\ndef on_idle_1():\n    Do(\"main\")\ndef main():\n    a.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "@OnPrompt(\"a\")\ndef on_prompt_1():\n    Do(\"a\")\ndef t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "b.runa": "@OnEdit(\"**\")\ndef on_edit_1():\n    Do(\"b\")\n@OnIdle\ndef on_idle_2():\n    Do(\"b2\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "from a import t\nfrom b import t\nimport a as x\nimport b as x\ndef main():\n    t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"a\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "b.runa": "def t():\n    Do(\"b\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0122", "main.runa", 2, "t is already bound");
    assert_reported(&unit, "RL0122", "main.runa", 4, "x is already bound");
}

#[test]
fn an_import_binding_a_name_of_the_modules_own_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\nimport b\nb = \"x\"\ndef t():\n    Do(\"own\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"a\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "b.runa": "def u():\n    Do(\"b\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(
        &unit,
        "RL0122",
        "main.runa",
        1,
        "t is already a task, a handler or a global",
    );
    assert_reported(
        &unit,
        "RL0122",
        "main.runa",
        2,
        "b is already a task, a handler or a global",
    );
}

#[test]
fn a_module_and_a_name_that_could_read_alike_are_refused_but_two_modules_are_not() {
    let unit = check(&cookbook(json!({
        "main.runa": "import a.b\nimport a.c\nfrom d import a\ndef main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a/b.runa": "g = \"b\"\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a/c.runa": "g = \"c\"\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "d.runa": "a = \"d\"\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    let list_errors = errors(&unit);
    assert_eq!(list_errors.len(), 1, "{list_errors:#?}");
    assert_reported(&unit, "RL0122", "main.runa", 3, "a is already bound");
}

#[test]
fn a_variable_or_parameter_named_as_a_module_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import diag\ndef main(diag):\n    diag = \"x\"\n    for diag in [\"a\"]:\n        Do(f\"{diag}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "diag.runa": "threshold = \"1\"\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(
        &unit,
        "RL0123",
        "main.runa",
        2,
        "diag is a module this module imports",
    );
    assert_reported(
        &unit,
        "RL0123",
        "main.runa",
        3,
        "diag is a module this module imports",
    );
}

#[test]
fn a_for_variable_named_as_a_module_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import diag\nfrom runa import Do\ndef main():\n    for diag in [\"a\"]:\n        Do(diag)\n",
        "diag.runa": "THRESHOLD = 1\n",
    })));
    assert_reported(&unit, "RL0123", "main.runa", 4, "diag is a module");
}

#[test]
fn start_outside_the_entry_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import a\ndef main():\n    a.t()\nStart(main)\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"t\")\nStart(t)\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0124", "a.runa", 3, "only in the entry");
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\nStart(t)\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(
        &unit,
        "RL0104",
        "main.runa",
        2,
        "no top-level task named t here",
    );
}

#[test]
fn an_import_of_no_module_or_of_a_package_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import nowhere\nimport optimize\nfrom optimize import nothing\ndef main():\n    nowhere.t()\n    Do(f\"{nowhere.g}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "optimize/a.runa": "def t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "from a import missing\ndef main():\n    missing()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "import runa_authoring.edit\ndef main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "from a import t\ndef main():\n    b.t()\n    t.x()\n    Do(f\"{c.d.g}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0110", "main.runa", 3, "nothing is named b");
    assert_reported(&unit, "RL0047", "main.runa", 4, "t is a task, not a value");
    assert_reported(&unit, "RL0110", "main.runa", 5, "nothing is named c");
}

#[test]
fn an_unknown_name_is_reported_once() {
    let unit = check(&cookbook(json!({
        "main.runa": "from runa import Do\ndef main():\n    b.t()\n    Do(f\"{c.d.g}\")\n",
    })));
    assert_eq!(errors(&unit).len(), 2, "{:?}", unit.list_diagnostics);
}

#[test]
fn a_task_or_global_a_module_lacks_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "import a\ndef main():\n    a.tt()\n    Do(f\"{a.gg}\")\n    a.t(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "g = \"g\"\ndef t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0105", "main.runa", 3, "a has no task named tt");
    assert_reported(&unit, "RL0110", "main.runa", 4, "a has no gg");
    assert_reported(&unit, "RL0119", "main.runa", 5, "t takes 0 arguments");
}

#[test]
fn an_import_goes_at_the_top_level_and_names_a_module_by_names() {
    let unit = check(&cookbook(json!({
        "main.runa": "import my-helper\nimport def\ndef main():\n    import a\n    from a import t\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0012", "main.runa", 1, "the line goes on");
    assert_reported(&unit, "RL0026", "main.runa", 2, "def cannot name a module");
    assert_reported(&unit, "RL0025", "main.runa", 4, "at the top level");
    assert_reported(&unit, "RL0025", "main.runa", 5, "at the top level");
}

#[test]
fn an_inner_task_hiding_an_imported_one_is_refused() {
    let unit = check(&cookbook(json!({
        "main.runa": "from a import t\ndef main():\n    def t():\n        Do(\"inner\")\n    t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"t\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(
        &unit,
        "RL0102",
        "main.runa",
        3,
        "task t is already a task seen here",
    );
}

#[test]
fn check_reads_every_module_and_build_only_the_program() {
    let cookbook = cookbook(json!({
        "cookbook.toml": MANIFEST,
        "main.runa": "def main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "stray.runa": "def t():\n    nothing()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "notes/release-notes.runa": "def t():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        ".cookbooks/dep/x.runa": "def broken():\n    nothing()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    }));
    let unit = check(&cookbook);
    assert_reported(&unit, "RL0110", "stray.runa", 2, "nothing is named nothing");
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
        "main.runa": "import a\ndef main():\n    a.t()\n    Do(f\"{nope}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(f\"{also_nope}\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "flows/run.runa": "def go():\n    Do(\"x\")\nStart(go)\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_eq!(
        runa_bin.list_sources[0].name.as_deref(),
        Some("flows/run.runa")
    );
    assert!(runa_bin.start.is_some());
    let unit = check(&cookbook(json!({
        "cookbook.toml": "[cookbook]\nname = \"Demo\"\nversion = \"one\"\nauthor = \"me\"\n[tools]\nx = 1\n[dependencies]\nBad_Name = { path = \"x\" }\n",
        "main.runa": "def main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "main.runa": "def main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_reported(&unit, "RL0027", "cookbook.toml", 1, "does not parse");
    let unit = check(&cookbook(json!({
        "cookbook.toml": "[cookbook]\nname = \"demo\"\nentry = \"missing.runa\"\n",
        "main.runa": "def main():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
    let runa_bin = build(&cookbook(
        json!({ "flow.runa": "def go():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n" }),
    ));
    assert_eq!(runa_bin.list_sources[0].name.as_deref(), Some("flow.runa"));
    let runa_bin = build(&cookbook(json!({
        "main.runa": "import other\ndef go():\n    other.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "other.runa": "def t():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
    })));
    assert_eq!(runa_bin.list_sources[0].name.as_deref(), Some("main.runa"));
    let unit = check(&cookbook(json!({
        "a.runa": "def go():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "b.runa": "def go():\n    Do(\"x\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
        "import other\n\ndef main():\n    other.t()\n",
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
        "main.runa": "import a\ndef main():\n    a.t()\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
        "a.runa": "def t():\n    Do(\"x\")\n    Do(\"y\")\nfrom runa import Async, Do, Fail, OnEdit, OnIdle, OnPrompt, OnStart, Rule, Start, Wait, Warn\n",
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
