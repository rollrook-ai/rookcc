//! The bye-world cookbook of docs/python-syntax.md, its four modules as the draft writes them, compiles
//! clean: no error and no warning, to a runa-bin that holds together, with the shape the draft
//! describes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{AskForm, FunctionKind, Op, RunaBin};
use runa_cc::api::Api;
use runa_cc::compiler::Compiler;
use runa_cc::cookbook::{Cookbook, DependencyPaths};
use std::path::Path;

fn cookbook() -> Cookbook {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bye-world");
    Cookbook::from_directory(&root, &DependencyPaths::default()).unwrap()
}

fn runa_bin() -> RunaBin {
    let build = Compiler::build_cookbook(&cookbook());
    assert!(
        build.unit.list_diagnostics.is_empty(),
        "bye-world should compile clean, got {:#?}",
        build.unit.list_diagnostics
    );
    build.runa_bin.unwrap()
}

#[test]
fn every_module_compiles_without_a_diagnostic() {
    let report: serde_json::Value =
        serde_json::from_str(&Api::check_cookbook(&cookbook())).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["error_count"], 0);
    assert_eq!(report["warning_count"], 0);
}

#[test]
fn the_runa_bin_reads_back_and_holds_together() {
    let runa_bin = runa_bin();
    assert_eq!(runa_bin.version, RunaBin::RUNA_BIN_VERSION_BASE);
    let text = runa_bin.to_json().unwrap();
    let read = RunaBin::from_json(&text).unwrap();
    assert_eq!(read, runa_bin);
    let list_names: Vec<_> = runa_bin
        .list_sources
        .iter()
        .map(|source| source.name.clone().unwrap())
        .collect();
    assert_eq!(
        list_names,
        ["main.runa", "research.runa", "verify.runa", "build.runa"]
    );
}

#[test]
fn the_globals_are_computed_by_the_compiler() {
    let runa_bin = runa_bin();
    let global = |name: &str| {
        runa_bin
            .list_globals
            .iter()
            .find(|global| global.name == name)
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(global("CANDIDATES"), runa_bin::Constant::Int { value: 32 });
    assert!(matches!(
        global("OWN_PATHS"),
        runa_bin::Constant::Tuple { list_items } if list_items.len() == 5
    ));
    assert!(matches!(
        global("LAB_GROUPS"),
        runa_bin::Constant::Dict { list_entries } if list_entries.len() == 3
    ));
    assert_eq!(
        global("design"),
        runa_bin::Constant::Skill {
            name: "frontend-design".to_string(),
            path: "skills/skills/skills/frontend-design".to_string(),
        }
    );
    let build = runa_bin.list_sources.last().unwrap();
    assert_eq!(build.list_skills.len(), 2);
    assert_eq!(build.list_skills[1].name, "webapp-testing");
}

#[test]
fn the_tasks_and_handlers_have_the_shape_the_draft_describes() {
    let runa_bin = runa_bin();
    let function = |name: &str| {
        runa_bin
            .list_functions
            .iter()
            .find(|function| function.name == name)
            .unwrap_or_else(|| panic!("no function {name}"))
    };
    let main = function("main");
    let list_defers: Vec<_> = main
        .list_instructions
        .iter()
        .filter(|instruction| matches!(instruction.op, Op::Defer { .. }))
        .collect();
    assert_eq!(list_defers.len(), 2, "keep_a_page, then the report's block");
    assert_eq!(main.list_regions.len(), 2);
    let verify_all = function("verify.verify_all");
    assert_eq!(verify_all.list_try_regions.len(), 1);
    assert_eq!(
        verify_all.list_try_regions[0].list_clauses[0].kinds,
        Some(vec![runa_bin::FailureKind::Failure])
    );
    let gather = function("research.gather");
    assert!(
        gather
            .list_instructions
            .iter()
            .any(|instruction| matches!(instruction.op, Op::Spawn { .. })),
        "the comprehension's Async starts jobs"
    );
    let verify = function("verify.verify");
    assert!(
        verify
            .list_instructions
            .iter()
            .any(|instruction| matches!(instruction.op, Op::Round { max: 3, .. }))
    );
    assert!(verify.list_instructions.iter().any(|instruction| matches!(
        instruction.op,
        Op::Ask {
            form: AskForm::Text,
            ..
        }
    )));
    let try_page = function("build.try_page");
    assert!(try_page.returns.is_some());
    assert_eq!(try_page.list_regions.len(), 1, "the server's block defer");
    let list_handlers: Vec<_> = runa_bin
        .list_handlers
        .iter()
        .map(|handler| handler.name.as_str())
        .collect();
    assert_eq!(list_handlers, ["stay_in_lane", "point_to_page"]);
    assert!(
        runa_bin
            .list_functions
            .iter()
            .filter(|function| function.kind == FunctionKind::Handler)
            .count()
            == 2
    );
    let start = runa_bin.start.unwrap();
    assert_eq!(runa_bin.function(start.function).unwrap().name, "main");
    assert_eq!(runa_bin.list_rules.len(), 3);
}

#[test]
fn the_outline_lists_the_skills_to_install() {
    let report: serde_json::Value =
        serde_json::from_str(&Api::outline_cookbook(&cookbook())).unwrap();
    assert_eq!(report["version"], 4);
    assert_eq!(report["skills"][0]["name"], "frontend-design");
    assert_eq!(report["skills"][1]["name"], "webapp-testing");
    let build = &report["files"]["build.runa"];
    assert_eq!(build["skills"][0]["alias"], "design");
    let try_page = &build["tasks"][1];
    assert_eq!(
        try_page["signature"],
        "def try_page() -> Literal[\"skipped\", \"tried\"]"
    );
    let verify = &report["files"]["verify.runa"]["tasks"][1];
    assert_eq!(verify["locals"][0]["name"], "kind");
    assert_eq!(verify["locals"][0]["type"], "str");
    let main = &report["files"]["main.runa"];
    assert_eq!(main["handlers"][0]["name"], "stay_in_lane");
    assert_eq!(main["handlers"][0]["pattern"], "**");
    assert_eq!(main["start"]["target"][0], "main");
}
