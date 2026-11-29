//! Scope like Go: globals read everywhere, locals per task, values passed as parameters and
//! returned through run and async run.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{assert_accepted, assert_refused};
use runa_bin::{Op, Operand, RunaBin};
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;

fn build(source: &str) -> RunaBin {
    let build = Compiler::build(&SourceFile::new(None, source));
    assert!(
        !build.analysis.has_errors(),
        "{:#?}",
        build.analysis.list_diagnostics
    );
    build.runa_bin.unwrap()
}

#[test]
fn a_global_is_read_from_every_task_and_handler_and_a_local_may_shadow_it() {
    assert_accepted(
        "let repo = \"web\"\non idle\n  do \"{repo}\"\ntask a\n  do \"{repo}\"\n  let repo = \"api\"\n  do \"{repo}\"\n",
    );
    let runa_bin = build("let repo = \"web\"\ntask a\n  let repo = \"api\"\n  do \"{repo}\"\n");
    let Op::Do { text } = &runa_bin.list_functions[0].list_instructions[1].op else {
        panic!()
    };
    assert!(matches!(
        text.list_parts[0],
        runa_bin::Part::Ref(Operand::Slot { .. })
    ));
}

#[test]
fn a_task_does_not_see_its_callers_locals() {
    assert_refused(
        "task release\n  let version = \"2.4\"\n  run build\ntask build\n  do \"Build {version}.\"\n",
        "RL0110",
        5,
        "version",
    );
}

#[test]
fn parameters_are_locals_of_the_callee() {
    assert_accepted(
        "task release\n  let version = \"2.4\"\n  run build(version)\n  run deploy(\"prod\", version)\ntask build(version)\n  do \"Build {version}.\"\ntask deploy(env, version)\n  do \"Deploy {version} to {env}.\"\ntask noop()\n  do \"x\"\n",
    );
    let runa_bin = build(
        "task a\n  run b(\"x\", [\"1\", \"2\"])\ntask b(one, many)\n  for item in many\n    do \"{one} {item}\"\n",
    );
    let callee = &runa_bin.list_functions[1];
    assert_eq!(callee.param_count, 2);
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
fn a_call_gives_one_argument_per_parameter() {
    assert_refused(
        "task a\n  run b\ntask b(version)\n  do \"{version}\"\n",
        "RL0119",
        2,
        "takes 1 argument, and this gives it 0",
    );
    assert_refused(
        "task a\n  run b(\"1\", \"2\")\ntask b(version)\n  do \"x\"\n",
        "RL0119",
        2,
        "takes 1 argument",
    );
    assert_refused(
        "task a\n  async run b(\"1\")\ntask b\n  do \"x\"\n",
        "RL0119",
        2,
        "takes 0 arguments",
    );
    assert_refused(
        "task a\n  let r = run b()\ntask b(x)\n  return x\n",
        "RL0119",
        2,
        "",
    );
    assert_refused(
        "task b(x, x)\n  do \"y\"\n",
        "RL0121",
        1,
        "two parameters named x",
    );
    assert_refused("task b(in)\n  do \"y\"\n", "RL0115", 1, "in");
}

#[test]
fn start_names_a_task_whose_parameters_are_the_run_arguments() {
    let source = "task release(version, notes)\n  do \"{version}\"\nstart release\n";
    assert_accepted(source);
    let runa_bin = build(source);
    let start = runa_bin.start.as_ref().expect("a start task");
    assert_eq!(runa_bin.list_functions[start.function.0].param_count, 2);
    let list_names: Vec<&str> = runa_bin
        .source_map
        .function(start.function)
        .expect("a source map entry")
        .list_locals
        .iter()
        .take(2)
        .map(|local| local.name.as_str())
        .collect();
    assert_eq!(list_names, ["version", "notes"]);
    assert!(RunaBin::from_json(&runa_bin.to_json().unwrap()).is_ok());
    assert_accepted("task a()\n  do \"x\"\nstart a\n");
}

#[test]
fn run_and_async_run_carry_the_value_returned() {
    let source = "task ship\n  let notes = run notes(\"2.4\")\n  do \"{notes}\"\n  let job = async run tests(\"unit\")\n  wait job\n  do \"{job.result} {job.error}\"\ntask notes(version)\n  return \"notes for {version}\"\ntask tests(kind)\n  let out = sh \"make {kind}\"\n  return out\n";
    let runa_bin = build(source);
    let list_ops: Vec<&Op> = runa_bin.list_functions[0]
        .list_instructions
        .iter()
        .map(|i| &i.op)
        .collect();
    assert!(matches!(list_ops[0], Op::Call { dest: Some(_), .. }));
    assert!(matches!(list_ops[2], Op::Spawn { dest: Some(_), .. }));
    assert!(matches!(
        &runa_bin.list_functions[2].list_instructions[1].op,
        Op::Return {
            value: Some(Operand::Slot { .. })
        }
    ));
    assert_accepted("task a\n  let r = run b\n  do \"{r.out}\"\ntask b\n  return sh \"ls\"\n");
    assert_refused(
        "task a\n  let r = run b\n  do \"{r.output}\"\ntask b\n  return \"x\"\n",
        "RL0111",
        3,
        "no field output",
    );
    assert_refused(
        "task a\n  for x in run b\n    return\ntask b\n  return \"x\"\n",
        "RL0023",
        2,
        "only as the whole of a let",
    );
}

#[test]
fn a_handler_takes_no_parameters_and_reads_its_subject() {
    let runa_bin = build("on edit \"src/**\"\n  do \"Review {subject}.\"\n");
    let Op::Do { text } = &runa_bin.list_functions[0].list_instructions[0].op else {
        panic!()
    };
    assert!(matches!(
        text.list_parts[1],
        runa_bin::Part::Ref(Operand::Subject)
    ));
    assert_refused(
        "task a\n  do \"{subject}\"\n",
        "RL0110",
        2,
        "only in a handler",
    );
    assert_refused("rule \"{subject}\"\n", "RL0110", 1, "only in a handler");
    assert_refused(
        "task a\n  let subject = \"x\"\n  do \"y\"\n",
        "RL0115",
        2,
        "subject",
    );
    assert_refused("on edit(path) \"src/**\"\n  do \"x\"\n", "RL0011", 1, "");
}
