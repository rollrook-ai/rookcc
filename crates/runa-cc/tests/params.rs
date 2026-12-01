//! Python's scope: globals read everywhere, a name assigned in a task its local for the whole task,
//! values passed as parameters, by position or by name, with defaults, and returned by calls and
//! jobs.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{assert_accepted, assert_refused};
use runa_bin::{Constant, Expr, FormatPart, Op, RunaBin};
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;

const HEADER: &str = "from runa import Async, Do, OnEdit, Rule, Sh, Start, Wait\n";

fn program(body: &str) -> String {
    format!("{HEADER}{body}")
}

fn build(body: &str) -> RunaBin {
    let build = Compiler::build(&SourceFile::new(None, program(body)));
    assert!(
        !build.analysis.has_errors(),
        "{:#?}",
        build.analysis.list_diagnostics
    );
    build.runa_bin.unwrap()
}

fn first_field(text: &Expr) -> &Expr {
    let Expr::Format { list_parts } = text else {
        panic!("{text:?}")
    };
    list_parts
        .iter()
        .find_map(|part| match part {
            FormatPart::Field(field) => Some(&field.value),
            FormatPart::Text(_) => None,
        })
        .unwrap()
}

#[test]
fn a_global_is_read_from_every_task_and_handler_and_a_local_may_hide_it() {
    assert_accepted(&program(
        "REPO = \"web\"\n\n@OnEdit(\"**\")\ndef edited():\n    Do(f\"{REPO}\")\n\ndef a():\n    Do(f\"{REPO}\")\n",
    ));
    let runa_bin = build("REPO = \"web\"\n\ndef a():\n    REPO = \"api\"\n    Do(f\"{REPO}\")\n");
    let Op::Do { text, .. } = &runa_bin.list_functions[0].list_instructions[1].op else {
        panic!()
    };
    assert!(matches!(first_field(text), Expr::Slot { .. }));
    assert_refused(
        &program("REPO = \"web\"\n\ndef a():\n    Do(f\"{REPO}\")\n    REPO = \"api\"\n"),
        "RL0038",
        5,
        "REPO",
    );
}

#[test]
fn a_task_does_not_see_its_callers_locals() {
    assert_refused(
        &program(
            "def release():\n    version = \"2.4\"\n    build()\n\ndef build():\n    Do(f\"Build {version}.\")\n",
        ),
        "RL0110",
        7,
        "version",
    );
}

#[test]
fn parameters_are_locals_of_the_callee() {
    assert_accepted(&program(
        "def release():\n    version = \"2.4\"\n    build(version)\n    deploy(\"prod\", version=version)\n\ndef build(version):\n    Do(f\"Build {version}.\")\n\ndef deploy(env, version):\n    Do(f\"Deploy {version} to {env}.\")\n\ndef noop():\n    Do(\"x\")\n",
    ));
    let runa_bin = build(
        "def a():\n    b(\"x\", [\"1\", \"2\"])\n\ndef b(one, many):\n    for item in many:\n        Do(f\"{one} {item}\")\n",
    );
    let callee = &runa_bin.list_functions[1];
    assert_eq!(callee.param_count, 2);
    assert_eq!(callee.list_params[1].name, "many");
    let Op::Call {
        list_args, dest, ..
    } = &runa_bin.list_functions[0].list_instructions[0].op
    else {
        panic!()
    };
    assert_eq!(list_args.len(), 2);
    assert!(dest.is_none());
    let map = &runa_bin.source_map.list_functions[1];
    let map_locals = map.locals_at(runa_bin::InstructionId(0));
    assert_eq!(map_locals["one"].slot, runa_bin::Slot(0));
    assert_eq!(map_locals["many"].slot, runa_bin::Slot(1));
}

#[test]
fn a_call_fills_in_keywords_and_defaults() {
    let runa_bin = build(
        "def a():\n    b(\"x\")\n    b(\"y\", times=3)\n\ndef b(text: str, times: int = 2):\n    Do(f\"{text} {times}\")\n",
    );
    let callee = &runa_bin.list_functions[1];
    assert_eq!(
        callee.list_params[1].default,
        Some(Constant::Int { value: 2 })
    );
    assert_eq!(
        callee.list_params[1].type_spec,
        Some(runa_bin::TypeSpec::Int)
    );
    let Op::Call { list_args, .. } = &runa_bin.list_functions[0].list_instructions[0].op else {
        panic!()
    };
    assert_eq!(
        list_args[1],
        Expr::Const {
            value: Constant::Int { value: 2 }
        }
    );
    let Op::Call { list_args, .. } = &runa_bin.list_functions[0].list_instructions[1].op else {
        panic!()
    };
    assert_eq!(
        list_args[1],
        Expr::Const {
            value: Constant::Int { value: 3 }
        }
    );
}

#[test]
fn a_call_gives_every_parameter_a_value() {
    assert_refused(
        &program("def a():\n    b()\n\ndef b(version):\n    Do(f\"{version}\")\n"),
        "RL0119",
        3,
        "not given version",
    );
    assert_refused(
        &program("def a():\n    b(\"1\", \"2\")\n\ndef b(version):\n    Do(\"x\")\n"),
        "RL0119",
        3,
        "takes 1 arguments",
    );
    assert_refused(
        &program("def a():\n    Async(b, \"1\")\n\ndef b():\n    Do(\"x\")\n"),
        "RL0119",
        3,
        "takes 0 arguments",
    );
    assert_refused(
        &program("def a():\n    b(nope=1)\n\ndef b(x=1):\n    Do(\"x\")\n"),
        "RL0119",
        3,
        "no parameter nope",
    );
    assert_refused(
        &program("def b(x, x):\n    Do(\"y\")\n"),
        "RL0121",
        2,
        "x is a parameter twice",
    );
    assert_refused(&program("def b(len):\n    Do(\"y\")\n"), "RL0115", 2, "len");
    assert_refused(
        &program("def b(items=[]):\n    Do(\"y\")\n"),
        "RL0033",
        2,
        "never a list",
    );
}

#[test]
fn start_names_a_task_whose_parameters_are_the_run_arguments() {
    let body = "def release(version: str, notes=\"none\"):\n    Do(f\"{version} {notes}\")\n\nStart(release)\n";
    assert_accepted(&program(body));
    let runa_bin = build(body);
    let start = runa_bin.start.as_ref().expect("a start task");
    let function = &runa_bin.list_functions[start.function.0];
    assert_eq!(function.param_count, 2);
    let list_names: Vec<&str> = function
        .list_params
        .iter()
        .map(|param| param.name.as_str())
        .collect();
    assert_eq!(list_names, ["version", "notes"]);
    assert_eq!(function.list_params[1].default, Some(Constant::str("none")));
    assert!(RunaBin::from_json(&runa_bin.to_json().unwrap()).is_ok());
    assert_accepted(&program("def a():\n    Do(\"x\")\n\nStart(a)\n"));
}

#[test]
fn calls_and_jobs_carry_the_value_returned() {
    let runa_bin = build(
        "def ship():\n    notes = make_notes(\"2.4\")\n    Do(f\"{notes}\")\n    job = Async(tests, \"unit\")\n    Wait(job)\n    Do(f\"{job.result} {job.error}\")\n\ndef make_notes(version):\n    return f\"notes for {version}\"\n\ndef tests(kind):\n    out = Sh(f\"make {kind}\")\n    return out\n",
    );
    let list_ops: Vec<&Op> = runa_bin.list_functions[0]
        .list_instructions
        .iter()
        .map(|instruction| &instruction.op)
        .collect();
    assert!(matches!(list_ops[0], Op::Call { dest: Some(_), .. }));
    assert!(
        list_ops
            .iter()
            .any(|op| matches!(op, Op::Spawn { dest: Some(_), .. }))
    );
    let last = runa_bin.list_functions[2]
        .list_instructions
        .iter()
        .rev()
        .find(|instruction| matches!(instruction.op, Op::Return { .. }))
        .unwrap();
    assert!(matches!(
        last.op,
        Op::Return {
            value: Some(Expr::Slot { .. })
        }
    ));
    assert_accepted(&program(
        "def a():\n    r = b()\n    Do(r.out)\n\ndef b():\n    return Sh(\"ls\")\n",
    ));
    assert_refused(
        &program(
            "def a() -> None:\n    r = b()\n    Do(r.output)\n\ndef b() -> str:\n    return \"x\"\n",
        ),
        "RL0111",
        4,
        "has no output",
    );
}

#[test]
fn a_handler_takes_no_parameters_and_reads_its_subject() {
    let runa_bin = build("@OnEdit(\"src/**\")\ndef review():\n    Do(f\"Review {subject}.\")\n");
    let Op::Do { text, .. } = &runa_bin.list_functions[0].list_instructions[0].op else {
        panic!()
    };
    assert!(matches!(first_field(text), Expr::Subject));
    assert_refused(
        &program("def a():\n    Do(f\"{subject}\")\n"),
        "RL0110",
        3,
        "only in a handler",
    );
    assert_refused(
        &program("def a():\n    subject = \"x\"\n    Do(\"y\")\n"),
        "RL0115",
        3,
        "subject",
    );
    assert_refused(
        &program("@OnEdit(\"src/**\")\ndef review(path):\n    Do(\"x\")\n"),
        "RL0033",
        3,
        "no parameters",
    );
}

#[test]
fn a_rule_reads_no_subject() {
    assert_refused(
        &program("Rule(f\"{subject}\")\n"),
        "RL0110",
        2,
        "only in a handler",
    );
}
