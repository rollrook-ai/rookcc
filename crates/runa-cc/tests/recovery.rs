//! runa-cc reports every fault, not only the first, and does not cascade from one fault to others.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted, assert_refused, errors};

const HEADER: &str = "from runa import Ask, AskList, Do, MaxRounds, OnStart, Sh, Start, Wait\n";

fn program(body: &str) -> String {
    format!("{HEADER}{body}")
}

fn codes(body: &str) -> Vec<String> {
    errors(&program(body))
        .iter()
        .map(|diagnostic| diagnostic.code.as_str().to_string())
        .collect()
}

#[test]
fn every_fault_is_reported() {
    let list_codes = codes(
        "def a():\n    Do(f\"{nope}\")\n    nowhere()\n    class X: pass\n    r = \"t\"\n    Wait(r)\n\nStart(b)\nStart(a)\n",
    );
    assert_eq!(
        list_codes,
        vec!["RL0110", "RL0110", "RL0047", "RL0113", "RL0104", "RL0103"]
    );
}

#[test]
fn a_statement_that_does_not_parse_leaves_the_next_parsed() {
    let list_codes = codes("def a():\n    x = (\n    Do(\"y\")\n\ndef b():\n    Do(\"z\")\n");
    assert!(!list_codes.is_empty());
    let analysis = analyse(&program(
        "def a():\n    x = 1 +\n    Do(\"y\")\n\ndef b():\n    Do(\"z\")\n",
    ));
    let list_errors: Vec<_> = analysis
        .list_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_error())
        .collect();
    assert_eq!(list_errors.len(), 1, "{list_errors:#?}");
    assert_eq!(analysis.program.list_items.len(), 3);
}

#[test]
fn names_are_checked_where_they_are_read() {
    assert_refused(
        &program("def a():\n    if Ask(\"x\"):\n        x = \"1\"\n    Do(f\"{x}\")\n"),
        "RL0038",
        5,
        "x",
    );
    assert_refused(
        &program("def a():\n    Do(f\"{x}\")\n    x = \"1\"\n"),
        "RL0038",
        3,
        "x",
    );
    assert_refused(
        &program("def a():\n    r = Sh(\"ls\")\n    Do(r.output)\n"),
        "RL0111",
        4,
        "has no output",
    );
    assert_refused(
        &program("def a():\n    r = \"t\"\n    Wait(r)\n"),
        "RL0113",
        4,
        "not a job",
    );
    assert_refused(
        &program("@OnStart(f\"{x}\")\ndef go():\n    Do(\"y\")\n"),
        "RL0022",
        2,
        "no pattern",
    );
    assert_refused(
        &program(
            "from runa import OnEdit\n\n@OnEdit(f\"{X}\")\ndef go():\n    Do(\"y\")\n\nX = \"a\"\n",
        ),
        "RL0117",
        4,
        "plain string",
    );
    assert_refused(
        &program("def a():\n    error = \"1\"\n    Do(\"x\")\n"),
        "RL0115",
        3,
        "error",
    );
    assert_refused(&program("R = \"1\"\nR = \"2\"\n"), "RL0114", 3, "twice");
    assert_refused(
        &program("def a():\n    Do(agent.colour)\n"),
        "RL0111",
        3,
        "agent",
    );
    assert_refused(
        &program("def a():\n    while MaxRounds(0) and True:\n        return\n"),
        "RL0017",
        3,
        "out of range",
    );
    assert_refused(
        &program("def a():\n    Do(f\"}}{\")\n"),
        "RL0005",
        3,
        "never closes",
    );
    assert_refused(
        &program("def a():\n    Do(\"\\q\")\n"),
        "RL0004",
        3,
        "not an escape",
    );
}

#[test]
fn what_the_docs_allow_is_accepted() {
    assert_accepted(&program(
        "def a():\n    if \"opus\" in agent.model:\n        Do(agent.harness)\n",
    ));
    assert_accepted(&program(
        "def a():\n    Do(\"\"\"\n        one\n          two\n        \"\"\")\n",
    ));
    assert_accepted(&program(
        "def a():\n    while MaxRounds(3) and Ask(\"\"\"\n            More?\n            \"\"\"):\n        Do(\"x\")\n",
    ));
    assert_accepted(&program(
        "def a():\n    x = \"1\"\n    if Ask(\"y\"):\n        x = \"2\"\n        Do(x)\n    Do(x)\n",
    ));
    assert_accepted(&program(
        "def a():\n    items = AskList(\"Which?\")\n    Do(f\"{len(items)} items: {', '.join(items)}\")\n",
    ));
}

#[test]
fn warnings_do_not_refuse() {
    let analysis = analyse(&program(
        "from runa import OnIdle\n\ndef a():\n    return\n    Do(\"never\")\n\n@OnIdle\ndef idle():\n    return \"r\"\n",
    ));
    assert!(!analysis.has_errors(), "{:#?}", analysis.list_diagnostics);
    let list_codes: Vec<&str> = analysis
        .list_diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect();
    assert_eq!(list_codes, vec!["RL0901", "RL0902"]);
}

#[test]
fn a_program_too_long_is_refused_at_once() {
    let source = format!("from runa import Rule\nRule(\"{}\")\n", "x".repeat(100_001));
    assert_refused(&source, "RL0001", 1, "at most");
}

#[test]
fn a_stray_brace_in_an_f_string_is_one_fault() {
    let list_errors = errors(&program(
        "def a():\n    Do(f\"brace {} here, and } alone\")\n",
    ));
    let list_spans: Vec<(&str, usize)> = list_errors
        .iter()
        .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.span.start.column))
        .collect();
    assert_eq!(list_spans, vec![("RL0005", 16), ("RL0005", 29)]);
}
