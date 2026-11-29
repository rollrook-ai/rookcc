//! runa-cc reports every fault, not only the first, and does not cascade from one fault to others.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_refused, errors};

#[test]
fn every_fault_is_reported() {
    let source = "task a\n  do \"{nope}\"\n  run nowhere\n  frobnicate\n  if ask list \"x\"\n    do \"y\"\n  wait a\nstart b\nstart a\n";
    let list_codes: Vec<&str> = errors(source).iter().map(|d| d.code.as_str()).collect();
    assert_eq!(
        list_codes,
        vec![
            "RL0110", "RL0105", "RL0014", "RL0018", "RL0110", "RL0104", "RL0103"
        ]
    );
}

#[test]
fn a_let_that_does_not_parse_still_sets_its_name() {
    let source = "task a\n  let x = ask\n  do \"{x}\"\n";
    let list_errors = errors(source);
    assert_eq!(list_errors.len(), 1, "{list_errors:#?}");
    assert_eq!(list_errors[0].code.as_str(), "RL0011");
}

#[test]
fn names_are_checked_where_they_are_read() {
    assert_refused(
        "task a\n  if true\n    let x = \"1\"\n  do \"{x}\"\n",
        "RL0110",
        4,
        "x",
    );
    assert_refused("task a\n  do \"{x}\"\n  let x = \"1\"\n", "RL0110", 2, "x");
    assert_refused(
        "task a\n  let r = sh \"ls\"\n  do \"{r.output}\"\n",
        "RL0111",
        3,
        "no field output",
    );
    assert_refused(
        "task a\n  let r = \"t\"\n  wait r\n",
        "RL0113",
        3,
        "wait waits for a job",
    );
    assert_refused(
        "task a\n  let r = sh \"ls\"\n  if r is empty\n    return\n",
        "RL0116",
        3,
        "is empty",
    );
    assert_refused("let c = \"{x}\"\n", "RL0118", 1, "fixed");
    assert_refused("on edit \"{x}\"\n  do \"y\"\n", "RL0117", 1, "fixed");
    assert_refused(
        "task a\n  let error = \"1\"\n  do \"x\"\n",
        "RL0115",
        2,
        "error",
    );
    assert_refused(
        "task a\n  for in in [\"1\"]\n    do \"x\"\n",
        "RL0115",
        2,
        "in",
    );
    assert_refused("let r = \"1\"\nlet r = \"2\"\n", "RL0114", 2, "twice");
    assert_refused("task a\n  do \"{agent.colour}\"\n", "RL0111", 2, "agent");
    assert_refused(
        "task a\n  while true max 0\n    return\n",
        "RL0017",
        2,
        "at least once",
    );
    assert_refused("task a\n  do \"{{x}}\"\n", "RL0005", 2, "brace");
    assert_refused("task a\n  do \"\\q\"\n", "RL0004", 2, "unknown escape");
    assert_refused("on start \"x\"\n  do \"y\"\n", "RL0022", 1, "no pattern");
    assert_refused(
        "task a\n  for x in async run a\n    return\n",
        "RL0023",
        2,
        "async run",
    );
}

#[test]
fn what_the_docs_allow_is_accepted() {
    common::assert_accepted(
        "task a\n  if agent.model contains \"opus\"\n    do \"{agent.harness}\"\n",
    );
    common::assert_accepted("task a\n  do \"\"\"\n    one\n      two\n    \"\"\"\n");
    common::assert_accepted(
        "task a\n  while ask \"\"\"\n    More?\n    \"\"\" max 3\n    do \"x\"\n",
    );
    common::assert_accepted(
        "task a\n  let x = \"1\"\n  if true\n    let x = \"2\"\n    do \"{x}\"\n  do \"{x}\"\n",
    );
}

#[test]
fn warnings_do_not_refuse() {
    let analysis = analyse("task a\n  return\n  do \"never\"\non idle\n  return \"r\"\n");
    assert!(!analysis.has_errors());
    let list_codes: Vec<&str> = analysis
        .list_diagnostics
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(list_codes, vec!["RL0901", "RL0902"]);
}

#[test]
fn a_program_too_long_is_refused_at_once() {
    let source = format!("rule \"{}\"\n", "x".repeat(100_001));
    assert_refused(&source, "RL0001", 1, "at most");
}

#[test]
fn a_brace_pair_that_names_no_variable_is_one_fault() {
    let list_errors = errors("task a\n  do \"brace {1abc} here, and } alone\"\n");
    let list_spans: Vec<(&str, usize, usize)> = list_errors
        .iter()
        .map(|d| (d.code.as_str(), d.span.start.column, d.span.end.column))
        .collect();
    assert_eq!(list_spans, vec![("RL0005", 13, 19), ("RL0005", 30, 31)]);
}
