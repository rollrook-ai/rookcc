//! Every case of server/tests/test_cawlang.py and the programs rook/tests/test_rook_caw.py parses,
//! ported: what cawlang.py accepts or refuses, runa-cc does too, on the same line, unless
//! docs/language-notes.md records the difference.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted, assert_refused, errors};
use runa_cc::ast::{Condition, Item, StatementKind, TextPart, Value};

const EXAMPLE: &str = r#"
# a playbook's body
rule "和用户交流用中文；issue 评论用英文"
rule """
  Before touching the dark library, read
    repo_hierarchy.md first.
  """
let repo = "mars-compute-ai/G-Watch"

on edit "third_parties/G-Watch-dark/**"
  let audit = sh "python3 scripts/audit_dark_so.py x.so"
  if not audit.ok
    do "The audit failed:\n{audit.out}"

on prompt "release" if sh "test -f release.md"
  run release

task fix-issues
  let issues = ask list "Which issues are open in {repo}?"
  for issue in issues
    do "Reproduce {issue}."
    if ask "复现出来了吗？" and not (sh "nvidia-smi" contains "No devices")
      do "Fix {issue}."
    elif issue contains "rocm"
      continue
    else
      do "Note the versions for {issue}, then \{stop\}."
  while ask "Anything left?" max 3
    do "Look again."
    break

task release
  return

start fix-issues
"#;

fn literal(parts: &[TextPart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            TextPart::Literal { text } => text.clone(),
            TextPart::Reference(reference) => format!("{{{}}}", reference.name.name),
        })
        .collect()
}

#[test]
fn a_program_parses_into_its_rules_handlers_tasks_and_start() {
    let analysis = analyse(EXAMPLE);
    assert!(
        analysis.list_diagnostics.is_empty(),
        "{:#?}",
        analysis.list_diagnostics
    );
    let list_rules: Vec<String> = analysis
        .program
        .list_items
        .iter()
        .filter_map(|item| match item {
            Item::Rule(rule) => Some(literal(&rule.text.list_parts)),
            _ => None,
        })
        .collect();
    assert_eq!(
        list_rules,
        vec![
            "和用户交流用中文；issue 评论用英文".to_string(),
            "Before touching the dark library, read\n  repo_hierarchy.md first.".to_string(),
        ]
    );
    let start = analysis
        .program
        .list_items
        .iter()
        .find_map(|item| match item {
            Item::Start(start) => Some(start),
            _ => None,
        });
    assert_eq!(start.unwrap().span.start.line, 35);
    let task = analysis
        .program
        .list_items
        .iter()
        .find_map(|item| match item {
            Item::Task(task) if task.name.name == "fix-issues" => Some(task),
            _ => None,
        });
    let body = &task.unwrap().body.list_statements;
    let StatementKind::For {
        body: loop_body, ..
    } = &body[1].kind
    else {
        panic!("expected a for");
    };
    let StatementKind::If {
        list_branches,
        otherwise,
    } = &loop_body.list_statements[1].kind
    else {
        panic!("expected an if");
    };
    assert!(matches!(list_branches[0].condition, Condition::And { .. }));
    assert_eq!(list_branches[1].body.list_statements[0].span.start.line, 25);
    let StatementKind::Do { text } = &otherwise.as_ref().unwrap().body.list_statements[0].kind
    else {
        panic!("expected a do");
    };
    assert_eq!(
        literal(&text.list_parts),
        "Note the versions for {issue}, then {stop}."
    );
    let StatementKind::While { max, .. } = &body[2].kind else {
        panic!("expected a while");
    };
    assert_eq!(max.unwrap().count, 3);
    assert_eq!(body[2].span.start.line, 28);
}

#[test]
fn a_program_that_does_not_parse_says_where() {
    let list_cases: [(&str, &str, usize, &str); 15] = [
        ("rule \"unclosed", "RL0003", 1, "never ends"),
        (
            "task a\n  do \"x\"\n   do \"y\"",
            "RL0009",
            3,
            "takes no body",
        ),
        (
            "task a\n  if true\n      do \"x\"\n    do \"y\"",
            "RL0008",
            4,
            "not indented",
        ),
        ("task a\n\tdo \"x\"", "RL0002", 2, "tabs"),
        ("task a", "RL0010", 1, "needs a body"),
        ("task a\n  break", "RL0107", 2, "inside a for"),
        ("task a\n  run b", "RL0105", 2, "no such task"),
        ("start b", "RL0104", 1, "no such task"),
        ("on boom\n  do \"x\"", "RL0015", 1, "no such event"),
        ("task a\n  else\n    do \"x\"", "RL0016", 2, "follows an if"),
        ("task a\n  do \"{oops\"", "RL0005", 2, "brace"),
        (
            "task a\n  if ask list \"x\"\n    return",
            "RL0018",
            2,
            "set it with let",
        ),
        ("  rule \"x\"", "RL0007", 1, "left margin"),
        (
            "task a\n  do \"x\"\ntask a\n  do \"y\"",
            "RL0101",
            3,
            "twice",
        ),
        ("rule \"x\" extra", "RL0012", 1, "unexpected"),
    ];
    for (source, code, line, fragment) in list_cases {
        assert_refused(source, code, line, fragment);
    }
}

#[test]
fn a_task_keeps_its_own_rules_and_tasks_and_a_run_finds_the_nearest() {
    let source = "task release\n  rule \"Never tag on a dirty tree.\"\n  task check\n    rule \"Run the slow tests too.\"\n    do \"Run every test.\"\n  run check\n  do \"Tag it.\"\ntask check\n  do \"A different check.\"\non prompt \"ship\"\n  run release\n  run check\nstart release\n";
    assert_refused(source, "RL0102", 3, "already a task seen here");
    let fixed = source
        .replace(
            "task check\n  do \"A different",
            "task verify\n  do \"A different",
        )
        .replace("  run check\nstart", "  run verify\nstart");
    assert_accepted(&fixed);
    let Item::Task(release) = &analyse(&fixed).program.list_items[0] else {
        panic!("expected a task");
    };
    assert_eq!(release.list_rules.len(), 1);
    assert_eq!(release.list_tasks[0].list_rules.len(), 1);
    assert_eq!(release.body.list_statements.len(), 2);
}

#[test]
fn an_inner_task_is_not_seen_outside_the_task_around_it() {
    assert_refused(
        "task release\n  task check\n    do \"x\"\n  run check\ntask other\n  run check\n",
        "RL0105",
        6,
        "no such task seen here: check",
    );
    assert_refused(
        "task release\n  task check\n    do \"x\"\n  run check\nstart check\n",
        "RL0104",
        5,
        "at the top level",
    );
}

#[test]
fn rules_and_tasks_go_only_at_the_first_level_of_a_task() {
    for (source, code, line) in [
        (
            "task a\n  if true\n    rule \"x\"\n  do \"y\"\n",
            "RL0020",
            3,
        ),
        ("on idle\n  rule \"x\"\n", "RL0020", 2),
        (
            "task a\n  for x in [\"1\"]\n    task b\n      do \"y\"\n  do \"z\"\n",
            "RL0020",
            3,
        ),
        ("task a\n  rule \"x\"\n", "RL0106", 1),
        (
            "task a\n  task b\n    do \"y\"\n  task b\n    do \"z\"\n  run b\n",
            "RL0101",
            4,
        ),
    ] {
        assert_refused(source, code, line, "");
    }
}

#[test]
fn a_defer_keeps_what_it_runs_and_fail_says_why() {
    let source = "task release\n  defer do \"Delete the branch tmp-release.\"\n  defer\n    if error\n      do \"Tell the user it failed: {error}\"\n  if not ask \"Did the tests pass?\"\n    fail \"the tests failed\"\n  defer run tidy\n  do \"Tag it.\"\ntask tidy\n  do \"Tidy up.\"\n";
    assert_accepted(source);
    let Item::Task(release) = &analyse(source).program.list_items[0] else {
        panic!("expected a task");
    };
    let list_kinds: Vec<&str> = release
        .body
        .list_statements
        .iter()
        .map(|statement| match statement.kind {
            StatementKind::Defer { .. } => "defer",
            StatementKind::If { .. } => "if",
            StatementKind::Do { .. } => "do",
            _ => "other",
        })
        .collect();
    assert_eq!(list_kinds, vec!["defer", "defer", "if", "defer", "do"]);
}

#[test]
fn a_defer_runs_no_control_flow_of_its_own() {
    for (source, code, line) in [
        ("task a\n  defer\n    stop\n  do \"x\"\n", "RL0024", 3),
        (
            "task a\n  defer\n    defer do \"y\"\n  do \"x\"\n",
            "RL0108",
            3,
        ),
        (
            "task a\n  for i in [\"1\"]\n    defer\n      break\n  do \"x\"\n",
            "RL0108",
            4,
        ),
        ("task a\n  defer fail \"no\"\n  do \"x\"\n", "RL0021", 2),
        (
            "task a\n  defer\n    fail \"no\"\n  do \"x\"\n",
            "RL0108",
            3,
        ),
        ("task a\n  defer\n  do \"x\"\n", "RL0010", 2),
    ] {
        assert_refused(source, code, line, "");
    }
}

#[test]
fn async_runs_a_task_beside_and_wait_joins_it_for_its_return() {
    let source = "task ship\n  task check\n    do \"Run the tests.\"\n    return \"all pass\"\n  let job = async run check\n  async run lint\n  do \"Write the changelog.\"\n  wait job\n  wait\n  return\ntask lint\n  do \"Lint.\"\n";
    assert_accepted(source);
    let Item::Task(ship) = &analyse(source).program.list_items[0] else {
        panic!("expected a task");
    };
    assert!(matches!(
        &ship.body.list_statements[0].kind,
        StatementKind::Let {
            value: Some(Value::Async { .. }),
            ..
        }
    ));
    assert_refused("task a\n  async run nowhere\n", "RL0105", 2, "");
    assert_refused("task a\n  async go b\n", "RL0011", 2, "");
}

#[test]
fn a_defer_may_wait_and_start_jobs_as_the_docs_allow() {
    assert_accepted("task a\n  defer\n    wait\n  do \"x\"\n");
    assert_accepted("task a\n  defer\n    let j = async run a\n    wait j\n  do \"x\"\n");
    assert_accepted("task a\n  defer\n    if error\n      return\n    do \"y\"\n  do \"x\"\n");
    assert_refused(
        "task a\n  defer\n    return \"r\"\n  do \"x\"\n",
        "RL0109",
        3,
        "",
    );
    assert_accepted("task a\n  defer\n    for i in [\"1\"]\n      break\n  do \"x\"\n");
}

const ISSUES: &str = "rule \"be brief, and leave \\\\cite\\{\\} empty\"\ntask fix\n  let issues = ask list \"Which issues are open?\"\n  for issue in issues\n    do \"Reproduce {issue}.\"\n    if ask \"Did {issue} reproduce?\"\n      do \"Fix {issue}.\"\n    else\n      do \"Note the versions for {issue}.\"\nstart fix\n";

#[test]
fn the_programs_rook_caw_runs_are_accepted() {
    let list_sources = [
        ISSUES,
        "task t\n  if ask \"Ready?\"\n    do \"Go.\"\nstart t\n",
        "rule \"top\"\ntask release\n  rule \"no dirty tags\"\n  task check\n    rule \"slow tests too\"\n    do \"Run the tests.\"\n  run check\n  do \"Tag it.\"\nstart release\n",
        "let stage = \"rc1\"\ntask release\n  defer do \"Delete tmp.\"\n  defer\n    if error\n      do \"Report: {error}\"\n  if not ask \"Do the tests pass?\"\n    fail \"the tests failed on {stage}\"\n  do \"Tag it.\"\ntask main\n  run release\n  if error\n    do \"The release failed: {error}\"\n  do \"Done.\"\nstart main\n",
        "rule \"be brief\"\ntask ship\n  task check\n    rule \"run the slow tests too\"\n    if ask \"Is the build clean?\"\n      do \"Run the tests.\"\n    return \"all pass\"\n  let job = async run check\n  do \"Write the changelog.\"\n  wait job\n  do \"Check said: {job.result} [{job.error}]\"\nstart ship\n",
        "on edit \"src/**\" if sh \"test -f marker\"\n  let check = sh \"echo checked; exit 3\"\n  if not check.ok\n    do \"The check said {check.out} with {check.code}.\"\ntask t\n  while sh \"test ! -f done\" max 2\n    do \"Work.\"\n    break\n  run other\n  do \"Back from the run.\"\ntask other\n  return\nstart t\n",
        "task t\n  do \"One.\"\n  do \"Two.\"\nstart t\n",
        "task t\n  let n = \"1\"\n  do \"One {n}.\"\n  do \"Two.\"\nstart t\n",
    ];
    for source in list_sources {
        assert_accepted(source);
    }
}

#[test]
fn walking_a_string_is_refused_before_it_runs() {
    let source = "task broken\n  defer do \"Clean up after {error}.\"\n  for item in \"not a list\"\n    do \"{item}\"\n  do \"Never.\"\nstart broken\n";
    assert_refused(source, "RL0112", 3, "for walks a list");
    assert!(errors(source).len() == 1);
}
