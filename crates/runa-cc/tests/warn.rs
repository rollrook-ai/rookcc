//! `stop` is gone, `return` ends a task, `warn` records a warning and the run carries on, and `fail`
//! ends the task as failed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted, assert_refused};
use runa_bin::{Op, Part};
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;

#[test]
fn stop_is_refused_with_a_note_to_use_return() {
    let source = "task a\n  if ask \"Done?\"\n    stop\n  do \"x\"\n";
    assert_refused(source, "RL0024", 3, "stop is gone");
    let analysis = analyse(source);
    assert!(analysis.list_diagnostics[0].list_notes[0].contains("return"));
    assert_accepted("task a\n  if ask \"Done?\"\n    return\n  do \"x\"\non idle\n  return\n");
}

#[test]
fn warn_records_a_warning_and_the_run_carries_on() {
    let build = Compiler::build(&SourceFile::new(
        None,
        "task a\n  let v = \"2.4\"\n  warn \"version {v} is old\"\n  do \"Release.\"\n",
    ));
    let runa_bin = build.runa_bin.unwrap();
    let list_ops: Vec<&Op> = runa_bin.list_functions[0]
        .list_instructions
        .iter()
        .map(|i| &i.op)
        .collect();
    let Op::Warn { text } = list_ops[1] else {
        panic!("{list_ops:?}")
    };
    assert!(matches!(text.list_parts[1], Part::Ref(_)));
    assert!(!list_ops[1].is_yield_point() && !list_ops[1].is_terminator());
    assert!(matches!(list_ops[2], Op::Do { .. }));
    assert_refused("task a\n  warn \"{nope}\"\n", "RL0110", 2, "nope");
    assert_refused("task a\n  warn\n", "RL0011", 2, "");
}

#[test]
fn a_defer_may_warn_and_return_but_not_fail() {
    assert_accepted(
        "task a\n  defer\n    if error\n      warn \"it failed: {error}\"\n      return\n    do \"Tidy.\"\n  do \"x\"\n",
    );
    assert_refused(
        "task a\n  defer\n    fail \"no\"\n  do \"x\"\n",
        "RL0108",
        3,
        "fail",
    );
}

#[test]
fn warn_is_a_keyword() {
    assert_refused(
        "task a\n  let warn = \"x\"\n  do \"y\"\n",
        "RL0115",
        2,
        "warn",
    );
    assert_refused("task warn\n  do \"y\"\n", "RL0115", 1, "warn");
}
