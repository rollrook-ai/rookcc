//! The run's prompt, the built-in `prompt`: read anywhere as a `str`, hidden by a global, variable
//! or parameter of its name with a warning, never a global's value, and listed for editors.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted, assert_refused};
use runa_bin::{Expr, FormatPart, Op, RunaBin};
use runa_cc::api::Api;
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;
use serde_json::Value;

const HEADER: &str = "from runa import AskText, Do, OnEdit, Rule, Start\n";

fn program(body: &str) -> String {
    format!("{HEADER}{body}")
}

fn build(body: &str) -> RunaBin {
    Compiler::build(&SourceFile::new(None, program(body)))
        .runa_bin
        .unwrap()
}

fn warnings(body: &str) -> Vec<(String, usize, String)> {
    analyse(&program(body))
        .list_diagnostics
        .into_iter()
        .filter(|diagnostic| !diagnostic.is_error())
        .map(|diagnostic| {
            (
                diagnostic.code.as_str().to_string(),
                diagnostic.span.start.line,
                diagnostic.message,
            )
        })
        .collect()
}

#[test]
fn prompt_is_read_in_any_text_and_as_a_value() {
    let body = "Rule(f\"Answer in the words of: {prompt}\")\n\ndef main():\n    words = prompt\n    if not prompt:\n        Do(\"Ask what to do.\")\n    else:\n        Do(f\"Do {words}.\")\n\n@OnEdit(\"*.md\")\ndef check():\n    Do(f\"Check {subject} against {prompt}.\")\n\nStart(main)\n";
    assert_accepted(&program(body));
    assert!(warnings(body).is_empty());
    let runa_bin = build(body);
    let Expr::Format { list_parts } = &runa_bin.list_rules[0].text else {
        panic!("{:?}", runa_bin.list_rules[0].text)
    };
    let FormatPart::Field(field) = &list_parts[1] else {
        panic!("{list_parts:?}")
    };
    assert_eq!(field.value, Expr::Prompt);
    let Op::Assign { value, .. } = &runa_bin.list_functions[0].list_instructions[0].op else {
        panic!("{:?}", runa_bin.list_functions[0].list_instructions[0])
    };
    assert_eq!(value, &Expr::Prompt);
    assert!(runa_bin.reads_prompt());
}

#[test]
fn every_program_is_version_5() {
    let reading = build("def main():\n    Do(f\"Do {prompt}.\")\n\nStart(main)\n");
    assert_eq!(reading.version, RunaBin::RUNA_BIN_VERSION_BASE);
    assert_eq!(reading.version, 5);
    let plain = build("def main():\n    Do(\"Do it.\")\n\nStart(main)\n");
    assert_eq!(plain.version, RunaBin::RUNA_BIN_VERSION_BASE);
    assert!(!plain.reads_prompt());
    let read_back = RunaBin::from_json(&reading.to_json().unwrap()).unwrap();
    assert_eq!(read_back, reading);
    assert!(RunaBin::from_json(&plain.to_json().unwrap()).is_ok());
}

#[test]
fn prompt_is_a_str() {
    assert_refused(
        &program("def main():\n    Do(prompt.out)\n"),
        "RL0111",
        3,
        "has no out",
    );
    assert_accepted(&program(
        "def main():\n    for word in prompt.split():\n        Do(word)\n",
    ));
}

#[test]
fn a_global_cannot_read_prompt() {
    assert_refused(&program("WORDS = prompt\n"), "RL0136", 2, "prompt");
}

#[test]
fn a_global_variable_or_parameter_named_prompt_hides_it_with_a_warning() {
    let body = "prompt = \"fixed\"\n\ndef main(prompt):\n    Do(prompt)\n\ndef other():\n    prompt = AskText(\"What?\")\n    for prompt in [\"a\"]:\n        Do(prompt)\n\nStart(other)\n";
    assert_accepted(&program(body));
    let list_warnings = warnings(body);
    let list_lines: Vec<usize> = list_warnings
        .iter()
        .filter(|(code, ..)| code == "RL0906")
        .map(|(_, line, _)| *line)
        .collect();
    assert_eq!(list_lines, vec![2, 4, 8, 9], "{list_warnings:?}");
    assert!(list_warnings[0].2.contains("hides the run's prompt"));
    let runa_bin = build("def main(prompt):\n    Do(prompt)\n\nStart(main)\n");
    assert!(!runa_bin.reads_prompt());
}

#[test]
fn a_for_variable_named_prompt_is_warned_of() {
    let list_warnings = warnings("def main():\n    for prompt in [\"a\"]:\n        Do(prompt)\n");
    assert_eq!(list_warnings.len(), 1, "{list_warnings:?}");
}

#[test]
fn a_task_named_prompt_hides_nothing() {
    let body = "def prompt():\n    Do(\"x\")\n\nStart(prompt)\n";
    let analysis = analyse(&program(body));
    assert!(!analysis.has_errors(), "{:#?}", analysis.list_diagnostics);
}

#[test]
fn a_slip_near_a_name_is_suggested() {
    let analysis = analyse(&program(
        "def main():\n    words = \"x\"\n    Do(f\"{wrds}\")\n",
    ));
    assert_eq!(analysis.list_diagnostics[0].code.as_str(), "RL0110");
    assert!(
        analysis.list_diagnostics[0]
            .list_notes
            .iter()
            .any(|note| note.contains("did you mean words?"))
    );
}

#[test]
fn the_outline_lists_the_built_in_names() {
    let report: Value = serde_json::from_str(&Api::outline_json(&SourceFile::new(
        None,
        program("def main():\n    Do(f\"{prompt}\")\n"),
    )))
    .unwrap();
    let list_builtins = report["builtins"].as_array().unwrap();
    let list_names: Vec<&str> = list_builtins
        .iter()
        .take(4)
        .map(|builtin| builtin["name"].as_str().unwrap())
        .collect();
    assert_eq!(list_names, vec!["prompt", "error", "agent", "subject"]);
    assert_eq!(list_builtins[0]["shadowable"], true);
    assert_eq!(list_builtins[0]["handler_only"], false);
    assert_eq!(
        list_builtins[2]["fields"],
        serde_json::json!(["model", "harness"])
    );
    assert_eq!(list_builtins[3]["handler_only"], true);
    assert!(
        list_builtins
            .iter()
            .any(|builtin| builtin["name"] == "Do" && builtin["origin"] == "runa")
    );
    let reference = &report["program"]["tasks"][0]["body"][0]["text"]["refs"][0];
    assert_eq!(reference["name"], "prompt");
    let cookbook = r#"{"files": {"main.runa": "from runa import Do, Start\n\ndef main():\n    Do(f\"{prompt}\")\n\nStart(main)\n"}}"#;
    let report: Value = serde_json::from_str(&Api::outline_cookbook_json(cookbook)).unwrap();
    assert_eq!(report["builtins"][0]["name"], "prompt");
    assert_eq!(report["ok"], true, "{report}");
}
