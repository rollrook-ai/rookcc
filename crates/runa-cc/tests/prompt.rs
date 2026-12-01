//! The run's prompt, the built-in `prompt`: read anywhere as text, compiled to runa-bin version 3,
//! hidden by a global, variable or parameter of its name with a warning, and listed for editors.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted, assert_refused};
use runa_bin::{Op, Operand, Part, RunaBin, RunaBinError};
use runa_cc::api::Api;
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;
use serde_json::Value;

fn build(source: &str) -> RunaBin {
    Compiler::build(&SourceFile::new(None, source))
        .runa_bin
        .unwrap()
}

fn warnings(source: &str) -> Vec<(String, usize, String)> {
    analyse(source)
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
    let source = "rule \"Answer in the words of: {prompt}\"\ntask main\n  let words = prompt\n  if prompt is empty\n    do \"Ask what to do.\"\n  else\n    do \"Do {words}.\"\non edit \"*.md\"\n  do \"Check {subject} against {prompt}.\"\nstart main\n";
    assert_accepted(source);
    assert!(warnings(source).is_empty());
    let runa_bin = build(source);
    let Part::Ref(operand) = &runa_bin.list_rules[0].text.list_parts[1] else {
        panic!("{:?}", runa_bin.list_rules[0].text)
    };
    assert_eq!(operand, &Operand::Prompt);
    let Op::Let { value, .. } = &runa_bin.list_functions[0].list_instructions[0].op else {
        panic!("{:?}", runa_bin.list_functions[0].list_instructions[0])
    };
    assert_eq!(value, &Operand::Prompt);
    assert!(runa_bin.reads_prompt());
}

#[test]
fn a_program_reading_prompt_is_version_3_and_one_that_does_not_stays_version_2() {
    let reading = build("task main\n  do \"Do {prompt}.\"\nstart main\n");
    assert_eq!(reading.version, RunaBin::RUNA_BIN_VERSION_3);
    assert_eq!(reading.version, 3);
    let plain = build("task main\n  do \"Do it.\"\nstart main\n");
    assert_eq!(plain.version, RunaBin::RUNA_BIN_VERSION_2);
    assert!(!plain.reads_prompt());
    let read_back = RunaBin::from_json(&reading.to_json().unwrap()).unwrap();
    assert_eq!(read_back, reading);
    assert!(RunaBin::from_json(&plain.to_json().unwrap()).is_ok());
}

#[test]
fn a_version_2_runa_bin_that_reads_the_prompt_is_refused() {
    let mut runa_bin = build("task main\n  do \"Do {prompt}.\"\nstart main\n");
    runa_bin.version = RunaBin::RUNA_BIN_VERSION_2;
    assert!(matches!(
        RunaBin::from_json(&runa_bin.to_json().unwrap()),
        Err(RunaBinError::Invalid(message)) if message.contains("prompt")
    ));
}

#[test]
fn prompt_is_text_and_has_no_fields() {
    assert_refused(
        "task main\n  do \"{prompt.out}\"\n",
        "RL0111",
        2,
        "prompt has no field out",
    );
    assert_refused(
        "task main\n  for line in prompt\n    do \"{line}\"\n",
        "RL0112",
        2,
        "text",
    );
}

#[test]
fn a_global_variable_or_parameter_named_prompt_hides_it_with_a_warning() {
    let source = "let prompt = \"fixed\"\ntask main(prompt)\n  do \"{prompt}\"\ntask other\n  let prompt = ask text \"What?\"\n  for prompt in [\"a\"]\n    do \"{prompt}\"\nstart other\n";
    assert_accepted(source);
    let list_warnings = warnings(source);
    let list_lines: Vec<usize> = list_warnings
        .iter()
        .filter(|(code, ..)| code == "RL0906")
        .map(|(_, line, _)| *line)
        .collect();
    assert_eq!(list_lines, vec![1, 2, 5, 6], "{list_warnings:?}");
    assert!(list_warnings[0].2.contains("global hides the run's prompt"));
    assert!(list_warnings[1].2.contains("parameter hides"));
    let runa_bin = build("task main(prompt)\n  do \"{prompt}\"\nstart main\n");
    assert!(!runa_bin.reads_prompt());
    assert_eq!(runa_bin.version, RunaBin::RUNA_BIN_VERSION_2);
}

#[test]
fn a_task_named_prompt_hides_nothing() {
    let source = "task prompt\n  do \"{prompt}\"\nstart prompt\n";
    assert_accepted(source);
    assert!(warnings(source).is_empty());
}

#[test]
fn a_slip_near_prompt_is_suggested() {
    let analysis = analyse("task main\n  do \"{promt}\"\n");
    assert_eq!(analysis.list_diagnostics[0].code.as_str(), "RL0110");
    assert!(
        analysis.list_diagnostics[0]
            .list_notes
            .iter()
            .any(|note| note.contains("did you mean prompt?"))
    );
}

#[test]
fn the_outline_lists_the_built_in_names() {
    let report: Value = serde_json::from_str(&Api::outline_json(&SourceFile::new(
        None,
        "task main\n  do \"{prompt}\"\n",
    )))
    .unwrap();
    let list_builtins = report["builtins"].as_array().unwrap();
    let list_names: Vec<&str> = list_builtins
        .iter()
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
    let reference = &report["program"]["tasks"][0]["body"][0]["text"]["refs"][0];
    assert_eq!(reference["name"], "prompt");
    let cookbook = r#"{"files": {"main.runa": "task main\n  do \"{prompt}\"\nstart main\n"}}"#;
    let report: Value = serde_json::from_str(&Api::outline_cookbook_json(cookbook)).unwrap();
    assert_eq!(report["builtins"][0]["name"], "prompt");
    assert_eq!(report["ok"], true);
}
