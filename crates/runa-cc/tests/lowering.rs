//! How constructs lower to runa-bin, and the source map a debugger reads.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{
    FunctionKind, InstructionId, Op, Operand, Part, RunaBin, RunaBinError, StatementKind, Test,
};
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

fn ops(runa_bin: &RunaBin, name: &str) -> Vec<Op> {
    let function = runa_bin
        .list_functions
        .iter()
        .find(|function| function.name == name)
        .unwrap();
    function
        .list_instructions
        .iter()
        .map(|instruction| instruction.op.clone())
        .collect()
}

#[test]
fn do_and_ask_are_the_only_yield_points_besides_wait() {
    let runa_bin = build(
        "task t\n  let v = \"1\"\n  do \"Tag {v}.\"\n  if ask \"Ok?\"\n    do \"Go.\"\nstart t\n",
    );
    let list_ops = ops(&runa_bin, "t");
    let list_yields: Vec<bool> = list_ops.iter().map(Op::is_yield_point).collect();
    assert_eq!(list_yields, vec![false, true, true, false, true, false]);
    let Op::Do { text } = &list_ops[1] else {
        panic!()
    };
    assert!(matches!(
        text.list_parts[1],
        Part::Ref(Operand::Slot { .. })
    ));
}

#[test]
fn conditions_short_circuit_left_to_right() {
    let runa_bin = build("task t\n  if ask \"A?\" or not ask \"B?\"\n    do \"Go.\"\n");
    let list_ops = ops(&runa_bin, "t");
    let Op::Branch {
        then, otherwise, ..
    } = &list_ops[1]
    else {
        panic!()
    };
    assert_eq!(*then, InstructionId(4));
    assert_eq!(*otherwise, InstructionId(2));
    let Op::Branch {
        then, otherwise, ..
    } = &list_ops[3]
    else {
        panic!()
    };
    assert_eq!((*then, *otherwise), (InstructionId(5), InstructionId(4)));
}

#[test]
fn loops_have_a_head_the_statement_begins_again_at() {
    let runa_bin = build(
        "task t\n  for b in [\"a\", \"b\"]\n    continue\n  while sh \"true\" max 5\n    break\n",
    );
    let list_ops = ops(&runa_bin, "t");
    assert!(matches!(list_ops[0], Op::IterStart { .. }));
    assert!(matches!(
        list_ops[1],
        Op::IterNext {
            done: InstructionId(4),
            ..
        }
    ));
    assert!(matches!(
        list_ops[2],
        Op::Jump {
            target: InstructionId(1)
        }
    ));
    assert!(matches!(list_ops[5], Op::Round { max: 5, .. }));
    let map = &runa_bin.source_map.list_functions[0];
    let list_entries: Vec<(StatementKind, Vec<InstructionId>)> = map
        .list_statements
        .iter()
        .map(|statement| (statement.kind, statement.list_entries.clone()))
        .collect();
    assert_eq!(
        list_entries[0],
        (StatementKind::For, vec![InstructionId(0), InstructionId(1)])
    );
    assert_eq!(
        list_entries[2],
        (
            StatementKind::While,
            vec![InstructionId(4), InstructionId(5)]
        )
    );
}

#[test]
fn a_defer_keeps_a_region_with_the_values_it_reads() {
    let runa_bin = build(
        "task t\n  for b in [\"a\", \"b\"]\n    defer do \"Delete {b}.\"\n  defer\n    if error\n      return\n    do \"Report.\"\n  do \"Work.\"\n",
    );
    let function = &runa_bin.list_functions[0];
    let list_ops = ops(&runa_bin, "t");
    let Op::Defer { region, capture } = &list_ops[2] else {
        panic!()
    };
    assert_eq!(capture.len(), 1);
    let region = function.list_regions[region.0];
    assert!(matches!(list_ops[region.entry.0], Op::Do { .. }));
    assert!(matches!(list_ops[region.end.0], Op::DeferEnd));
    let second = function.list_regions[1];
    assert!(
        list_ops[second.entry.0..=second.end.0]
            .iter()
            .any(|op| matches!(op, Op::Jump { target } if *target == second.end))
    );
    assert!(matches!(
        &list_ops[second.entry.0],
        Op::Branch {
            test: Test::Truthy {
                value: Operand::Error
            },
            ..
        }
    ));
}

#[test]
fn async_spawns_and_wait_names_the_job_slots() {
    let runa_bin = build(
        "task ship\n  let check = async run tests\n  async run tests\n  wait check\n  wait\n  do \"{check.result}\"\ntask tests\n  return \"ok\"\n",
    );
    let list_ops = ops(&runa_bin, "ship");
    assert!(matches!(list_ops[0], Op::Spawn { dest: Some(_), .. }));
    assert!(matches!(list_ops[1], Op::Spawn { dest: None, .. }));
    assert!(matches!(&list_ops[2], Op::Wait { jobs: Some(list) } if list.len() == 1));
    assert!(matches!(list_ops[3], Op::Wait { jobs: None }));
    assert!(matches!(
        ops(&runa_bin, "tests")[0],
        Op::Return { value: Some(_) }
    ));
}

#[test]
fn a_handler_declines_when_its_condition_does_not_hold() {
    let runa_bin = build("on prompt \"ship\" if sh \"test -f x\"\n  do \"Ship.\"\n");
    let function = &runa_bin.list_functions[0];
    assert_eq!(function.kind, FunctionKind::Handler);
    assert_eq!(runa_bin.list_handlers[0].pattern.as_deref(), Some("ship"));
    let list_ops = ops(&runa_bin, &function.name);
    assert!(matches!(list_ops[2], Op::Decline));
}

#[test]
fn inner_tasks_are_functions_with_their_parent_and_path() {
    let runa_bin = build("task release\n  task check\n    do \"x\"\n  run check\nstart release\n");
    let check = runa_bin.task_at_path(&["release", "check"]).unwrap();
    assert_eq!(check.parent, Some(runa_bin.list_functions[0].id));
    assert!(
        matches!(ops(&runa_bin, "release")[0], Op::Call { function, .. } if function == check.id)
    );
    assert_eq!(
        runa_bin.start.unwrap().function,
        runa_bin.list_functions[0].id
    );
}

#[test]
fn the_source_map_answers_a_debugger() {
    let source = "task release\n  let version = \"2.4\"\n  do \"Cut it.\"\n  if ask \"Do the tests pass?\"\n    do \"Tag {version}.\"\n";
    let runa_bin = build(source);
    let list_found = runa_bin.source_map.statements_on_line(5);
    assert_eq!(list_found.len(), 1);
    let (function, statement) = list_found[0];
    let map = runa_bin.source_map.function(function).unwrap();
    let entry = statement.list_entries[0];
    assert!(map.is_statement_entry(entry));
    let map_locals = map.locals_at(entry);
    assert_eq!(map_locals["version"].slot, runa_bin::Slot(0));
    assert!(map.locals_at(InstructionId(0)).is_empty());
    let ask = runa_bin.list_functions[0]
        .list_instructions
        .iter()
        .find(|instruction| matches!(instruction.op, Op::Ask { .. }))
        .unwrap();
    let span = map.span_of(ask.id).unwrap();
    assert_eq!((span.start.line, span.start.column), (4, 6));
}

#[test]
fn the_source_hash_names_the_source() {
    let runa_bin = build("task t\n  do \"x\"\n");
    assert_eq!(runa_bin.list_sources.len(), 1);
    assert!(runa_bin.list_sources[0].hash.starts_with("sha256:"));
    assert_eq!(runa_bin.list_sources[0].hash.len(), "sha256:".len() + 64);
}

#[test]
fn a_runa_bin_of_another_version_or_broken_is_refused() {
    let runa_bin = build("task t\n  do \"x\"\n");
    let json = runa_bin.to_json().unwrap();
    assert!(matches!(
        RunaBin::from_json(&json.replacen("\"version\": 2", "\"version\": 5", 1)),
        Err(RunaBinError::Version { found: 5, .. })
    ));
    assert!(matches!(
        RunaBin::from_json(&json.replacen("\"format\": \"runa-bin\"", "\"format\": \"x\"", 1)),
        Err(RunaBinError::Format { .. })
    ));
    let mut broken = runa_bin.clone();
    broken.list_functions[0].list_instructions[0].op = Op::Jump {
        target: InstructionId(99),
    };
    assert!(matches!(broken.validate(), Err(RunaBinError::Invalid(_))));
}
