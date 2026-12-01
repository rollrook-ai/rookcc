//! `return` ends a task, `Warn` records a warning and the run carries on, and `Fail` raises a
//! failure that ends the task unless caught.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{assert_accepted, assert_refused};
use runa_bin::{Builtin, Expr, Op};
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;

const HEADER: &str = "from runa import Ask, Defer, Do, Fail, Warn\n";

fn program(body: &str) -> String {
    format!("{HEADER}{body}")
}

#[test]
fn return_ends_a_task_or_a_handler() {
    assert_accepted(&program(
        "from runa import OnIdle\n\ndef a():\n    if Ask(\"Done?\"):\n        return\n    Do(\"x\")\n\n@OnIdle\ndef idle():\n    return\n",
    ));
}

#[test]
fn warn_records_a_warning_and_the_run_carries_on() {
    let build = Compiler::build(&SourceFile::new(
        None,
        program(
            "def a():\n    v = \"2.4\"\n    Warn(f\"version {v} is old\")\n    Do(\"Release.\")\n",
        ),
    ));
    let runa_bin = build.runa_bin.unwrap();
    let list_ops: Vec<&Op> = runa_bin.list_functions[0]
        .list_instructions
        .iter()
        .map(|instruction| &instruction.op)
        .collect();
    let Op::Warn { text } = list_ops[1] else {
        panic!("{list_ops:?}")
    };
    assert!(matches!(text, Expr::Format { .. }));
    assert!(!list_ops[1].is_yield_point() && !list_ops[1].is_terminator());
    assert!(matches!(list_ops[2], Op::Do { .. }));
    assert_refused(
        &program("def a():\n    Warn(f\"{nope}\")\n"),
        "RL0110",
        3,
        "nope",
    );
    assert_refused(&program("def a():\n    Warn()\n"), "RL0119", 3, "Warn");
}

#[test]
fn fail_raises_a_failure() {
    let build = Compiler::build(&SourceFile::new(
        None,
        program("def a():\n    Fail(\"no\")\n"),
    ));
    let runa_bin = build.runa_bin.unwrap();
    let Op::Raise { value, .. } = &runa_bin.list_functions[0].list_instructions[0].op else {
        panic!()
    };
    assert!(matches!(
        value,
        Expr::Call {
            function: Builtin::Failure,
            ..
        }
    ));
}

#[test]
fn a_defer_may_warn_and_return() {
    assert_accepted(&program(
        "def a():\n    @Defer\n    def tidy():\n        if error:\n            Warn(f\"it failed: {error}\")\n            return\n        Do(\"Tidy.\")\n\n    Do(\"x\")\n",
    ));
}

#[test]
fn a_defer_cannot_fail() {
    assert_refused(
        &program("def a():\n    @Defer\n    def tidy():\n        Fail(\"no\")\n\n    Do(\"x\")\n"),
        "RL0108",
        5,
        "raise",
    );
}

#[test]
fn a_runa_name_is_not_bound() {
    assert_refused(
        &program("def a():\n    Warn = \"x\"\n    Do(\"y\")\n"),
        "RL0122",
        3,
        "Warn",
    );
}
