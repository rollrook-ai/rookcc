//! How constructs lower to runa-bin, and the source map a debugger reads.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{
    AskForm, Expr, FailureKind, FunctionKind, InstructionId, Op, RunaBin, RunaBinError,
    StatementKind, Target, WindowQuery,
};
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;

const HEADER: &str = "from runa import After, Cancel, Every, Sleep, Timer, Ask, AskChoice, AskText, AskWindow, Async, Defer, Do, Fail, GetWindows, MaxRounds, OnPrompt, Sh, Start, Wait, Warn\n";

fn build(body: &str) -> RunaBin {
    let build = Compiler::build(&SourceFile::new(None, format!("{HEADER}{body}")));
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
        "def t():\n    v = \"1\"\n    Do(f\"Tag {v}.\")\n    if Ask(\"Ok?\"):\n        Do(\"Go.\")\n\nStart(t)\n",
    );
    let list_ops = ops(&runa_bin, "t");
    let list_yields: Vec<bool> = list_ops.iter().map(Op::is_yield_point).collect();
    assert_eq!(
        list_yields,
        vec![false, true, true, false, true, false, false]
    );
    assert!(matches!(list_ops[0], Op::Assign { .. }));
    assert!(matches!(
        &list_ops[2],
        Op::Ask {
            form: AskForm::Yes,
            ..
        }
    ));
}

#[test]
fn a_condition_that_only_computes_is_one_branch() {
    let runa_bin = build("def t(n: int):\n    if 0 < n <= 3 and n != 2:\n        Do(\"Go.\")\n");
    let list_ops = ops(&runa_bin, "t");
    assert!(matches!(
        &list_ops[0],
        Op::Branch {
            test: Expr::And { .. },
            ..
        }
    ));
}

#[test]
fn conditions_with_turns_short_circuit_left_to_right() {
    let runa_bin = build("def t():\n    if Ask(\"A?\") or not Ask(\"B?\"):\n        Do(\"Go.\")\n");
    let list_ops = ops(&runa_bin, "t");
    let Op::Branch {
        then, otherwise, ..
    } = &list_ops[1]
    else {
        panic!("{list_ops:#?}")
    };
    assert_eq!(*then, InstructionId(4));
    assert_eq!(*otherwise, InstructionId(2));
    let Op::Branch {
        then, otherwise, ..
    } = &list_ops[3]
    else {
        panic!()
    };
    assert_eq!((*then, *otherwise), (InstructionId(6), InstructionId(4)));
}

#[test]
fn loops_have_a_head_the_statement_begins_again_at() {
    let runa_bin = build(
        "def t():\n    for b in [\"a\", \"b\"]:\n        continue\n    while MaxRounds(5) and Sh(\"true\"):\n        break\n",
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
    assert!(matches!(list_ops[4], Op::RoundStart { .. }));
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
fn a_loop_with_a_step_counts_rounds_and_one_that_computes_does_not() {
    let runa_bin = build(
        "def t():\n    while Ask(\"More?\"):\n        Do(\"x\")\n    items = [1, 2]\n    while items:\n        items.pop()\n",
    );
    let list_ops = ops(&runa_bin, "t");
    let list_rounds: Vec<u32> = list_ops
        .iter()
        .filter_map(|op| match op {
            Op::Round { max, .. } => Some(*max),
            _ => None,
        })
        .collect();
    assert_eq!(list_rounds, vec![100]);
    assert!(list_ops.iter().any(|op| matches!(op, Op::Eval { .. })));
}

#[test]
fn an_inline_defer_captures_its_arguments_and_a_block_defer_reads_live_slots() {
    let runa_bin = build(
        "def t():\n    for b in [\"a\", \"b\"]:\n        Defer(Do, f\"Delete {b}.\")\n\n    @Defer\n    def report():\n        if error:\n            return\n        Do(\"Report.\")\n\n    Do(\"Work.\")\n",
    );
    let function = &runa_bin.list_functions[0];
    let list_ops = ops(&runa_bin, "t");
    let (region, capture) = list_ops
        .iter()
        .find_map(|op| match op {
            Op::Defer { region, capture } => Some((*region, capture.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(capture.len(), 1);
    let first = function.list_regions[region.0];
    assert!(matches!(
        &list_ops[first.entry.0],
        Op::Do {
            text: Expr::Slot { slot },
            ..
        } if *slot == capture[0]
    ));
    assert!(matches!(list_ops[first.end.0], Op::DeferEnd));
    let second = function.list_regions[1];
    assert!(list_ops.iter().any(
        |op| matches!(op, Op::Defer { region, capture } if region.0 == 1 && capture.is_empty())
    ));
    assert!(
        list_ops[second.entry.0..=second.end.0]
            .iter()
            .any(|op| matches!(op, Op::Jump { target } if *target == second.end))
    );
    assert!(matches!(
        &list_ops[second.entry.0],
        Op::Branch {
            test: Expr::Error,
            ..
        }
    ));
}

#[test]
fn async_spawns_and_wait_names_the_jobs() {
    let runa_bin = build(
        "def ship():\n    check = Async(tests)\n    Async(tests)\n    Wait(check)\n    Wait()\n    Do(f\"{check.result}\")\n\ndef tests():\n    return \"ok\"\n",
    );
    let list_ops = ops(&runa_bin, "ship");
    let list_spawns: Vec<bool> = list_ops
        .iter()
        .filter_map(|op| match op {
            Op::Spawn { dest, .. } => Some(dest.is_some()),
            _ => None,
        })
        .collect();
    assert_eq!(list_spawns, vec![true, false]);
    assert!(
        list_ops
            .iter()
            .any(|op| matches!(op, Op::Wait { jobs: Some(list) } if list.len() == 1))
    );
    assert!(
        list_ops
            .iter()
            .any(|op| matches!(op, Op::Wait { jobs: None }))
    );
    assert!(matches!(
        ops(&runa_bin, "tests")[0],
        Op::Return { value: Some(_) }
    ));
}

#[test]
fn asks_and_window_queries_carry_their_forms() {
    let runa_bin = build(
        "def t():\n    kind = AskChoice(\"Which?\", [\"a\", \"b\"])\n    chats = GetWindows(\"WeChat\")\n    alice = AskWindow(\"Alice?\", among=chats)\n    if alice is None:\n        Fail(\"none\")\n    Do(f\"{kind}\", on=alice)\n",
    );
    let list_ops = ops(&runa_bin, "t");
    assert!(list_ops.iter().any(|op| matches!(
        op,
        Op::Ask {
            form: AskForm::Choice,
            options: Some(_),
            ..
        }
    )));
    assert!(list_ops.iter().any(|op| matches!(
        op,
        Op::Windows {
            query: WindowQuery::App,
            app: Some(_),
            ..
        }
    )));
    assert!(list_ops.iter().any(|op| matches!(
        op,
        Op::Ask {
            form: AskForm::Window,
            among: Some(_),
            ..
        }
    )));
    assert!(
        list_ops
            .iter()
            .any(|op| matches!(op, Op::Do { on: Some(_), .. }))
    );
}

#[test]
fn try_regions_catch_by_kind_and_finally_catches_every_failure() {
    let runa_bin = build(
        "def t():\n    try:\n        x = int(AskText(\"How many?\"))\n    except ValueError as failure:\n        Warn(f\"{failure}\")\n    finally:\n        print(\"done\")\n",
    );
    let function = &runa_bin.list_functions[0];
    assert_eq!(function.list_try_regions.len(), 2);
    let inner = &function.list_try_regions[0];
    assert_eq!(
        inner.list_clauses[0].kinds,
        Some(vec![FailureKind::ValueError])
    );
    assert!(inner.list_clauses[0].dest.is_some());
    let outer = &function.list_try_regions[1];
    assert_eq!(outer.list_clauses[0].kinds, None);
    assert!(outer.end > inner.end);
    let list_ops = ops(&runa_bin, "t");
    assert_eq!(
        list_ops
            .iter()
            .filter(|op| matches!(op, Op::Print { .. }))
            .count(),
        2
    );
    assert!(list_ops.iter().any(|op| matches!(op, Op::Raise { .. })));
}

#[test]
fn a_comprehension_holding_async_lowers_to_a_loop() {
    let runa_bin = build(
        "def t():\n    jobs = {name: Async(work, name) for name in [\"a\", \"b\"]}\n    Wait()\n\ndef work(name: str) -> str:\n    return name\n",
    );
    let list_ops = ops(&runa_bin, "t");
    assert!(list_ops.iter().any(|op| matches!(op, Op::Spawn { .. })));
    assert!(list_ops.iter().any(|op| matches!(op, Op::IterNext { .. })));
    assert!(list_ops.iter().any(|op| matches!(
        op,
        Op::Assign {
            target: Target::Index { .. },
            ..
        }
    )));
}

#[test]
fn a_handler_declines_when_its_condition_does_not_hold() {
    let runa_bin =
        build("@OnPrompt(\"ship\", when=Sh(\"test -f x\"))\ndef ship():\n    Do(\"Ship.\")\n");
    let function = &runa_bin.list_functions[0];
    assert_eq!(function.kind, FunctionKind::Handler);
    assert_eq!(function.name, "ship");
    assert_eq!(runa_bin.list_handlers[0].pattern.as_deref(), Some("ship"));
    assert_eq!(runa_bin.list_handlers[0].name, "ship");
    let list_ops = ops(&runa_bin, &function.name);
    assert!(matches!(list_ops[0], Op::Sh { .. }));
    assert!(matches!(list_ops[2], Op::Decline));
}

#[test]
fn inner_tasks_are_functions_with_their_parent_and_path() {
    let runa_bin = build(
        "def release():\n    def check():\n        Do(\"x\")\n\n    check()\n\nStart(release)\n",
    );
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
    let runa_bin = build(
        "def release():\n    version = \"2.4\"\n    Do(\"Cut it.\")\n    if Ask(\"Do the tests pass?\"):\n        Do(f\"Tag {version}.\")\n",
    );
    let list_found = runa_bin.source_map.statements_on_line(6);
    assert_eq!(list_found.len(), 1);
    let (function, statement) = list_found[0];
    let map = runa_bin.source_map.function(function).unwrap();
    let entry = statement.list_entries[0];
    assert!(map.is_statement_entry(entry));
    let map_locals = map.locals_at(entry);
    assert_eq!(map_locals["version"].slot, runa_bin::Slot(0));
    assert_eq!(map_locals["version"].type_name, "str");
    let ask = runa_bin.list_functions[0]
        .list_instructions
        .iter()
        .find(|instruction| matches!(instruction.op, Op::Ask { .. }))
        .unwrap();
    let span = map.span_of(ask.id).unwrap();
    assert_eq!((span.start.line, span.start.column), (5, 8));
}

#[test]
fn the_source_hash_names_the_source() {
    let runa_bin = build("def t():\n    Do(\"x\")\n");
    assert_eq!(runa_bin.list_sources.len(), 1);
    assert!(runa_bin.list_sources[0].hash.starts_with("sha256:"));
    assert_eq!(runa_bin.list_sources[0].hash.len(), "sha256:".len() + 64);
}

#[test]
fn a_runa_bin_of_another_version_or_broken_is_refused() {
    let runa_bin = build("def t():\n    Do(\"x\")\n");
    let json = runa_bin.to_json().unwrap();
    assert!(matches!(
        RunaBin::from_json(&json.replacen("\"version\": 5", "\"version\": 4", 1)),
        Err(RunaBinError::Version { found: 4, .. })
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

#[test]
fn timers_set_sleep_and_cancel_in_version_6() {
    let runa_bin = build(
        "def watch():\n    poll: Timer = Every(60, check, \"ci\")\n    After(2.5, check, target=\"deploy\")\n    Sleep(1)\n    Cancel(poll)\n\ndef check(target: str):\n    Do(target)\n",
    );
    assert_eq!(runa_bin.version, RunaBin::RUNA_BIN_VERSION);
    let list_ops = ops(&runa_bin, "watch");
    let list_timers: Vec<(bool, bool, usize)> = list_ops
        .iter()
        .filter_map(|op| match op {
            Op::Timer {
                every,
                dest,
                list_args,
                ..
            } => Some((*every, dest.is_some(), list_args.len())),
            _ => None,
        })
        .collect();
    assert_eq!(list_timers, vec![(true, true, 1), (false, false, 1)]);
    assert!(list_ops.iter().any(|op| matches!(op, Op::Sleep { .. })));
    assert!(list_ops.iter().any(|op| matches!(op, Op::Cancel { .. })));
    let json = runa_bin.to_json().unwrap();
    assert_eq!(RunaBin::from_json(&json).unwrap(), runa_bin);
    let plain = build("def t():\n    Do(\"x\")\n");
    assert_eq!(plain.version, RunaBin::RUNA_BIN_VERSION_BASE);
}

#[test]
fn calls_to_rollrook_are_version_6() {
    let runa_bin = build("from rollrook import Notify\n\ndef t():\n    Notify(\"done\")\n");
    assert_eq!(runa_bin.version, RunaBin::RUNA_BIN_VERSION);
    assert!(ops(&runa_bin, "t").iter().any(Op::is_version_6));
}

#[test]
fn a_while_loop_that_sleeps_is_bounded() {
    let runa_bin = build("def t():\n    while True:\n        Sleep(5)\n");
    assert!(
        ops(&runa_bin, "t")
            .iter()
            .any(|op| matches!(op, Op::Round { max: 100, .. }))
    );
}
