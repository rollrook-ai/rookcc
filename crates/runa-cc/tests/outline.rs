//! The outline a UI draws charts from: every construct with its kind and span, every call with the
//! task it resolves to, and what parsed of a refused program.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_cc::api::Api;
use runa_cc::outline::Outline;
use runa_cc::source::SourceFile;
use serde_json::Value;

fn outline(source: &str) -> Value {
    serde_json::from_str(&Api::outline_json(&SourceFile::new(None, source))).unwrap()
}

#[test]
fn the_report_is_versioned_and_carries_the_diagnostics() {
    let report = outline("task a\n  run b\n");
    assert_eq!(report["format"], Outline::OUTLINE_FORMAT);
    assert_eq!(report["version"], Outline::OUTLINE_VERSION);
    assert_eq!(report["ok"], false);
    assert_eq!(report["error_count"], 1);
    assert_eq!(report["diagnostics"][0]["code"], "RL0105");
    assert_eq!(report["program"]["tasks"][0]["body"][0]["kind"], "run");
}

#[test]
fn a_task_keeps_its_parameters_rules_inner_tasks_and_path() {
    let report = outline("task a(x, y)\n  rule \"r\"\n  do \"{x}{y}\"\n  task b\n    do \"b\"\n");
    let task = &report["program"]["tasks"][0];
    assert_eq!(task["params"][1]["name"], "y");
    assert_eq!(task["params"][1]["span"]["start"]["column"], 11);
    assert_eq!(task["rules"][0]["text"]["text"], "r");
    assert_eq!(task["tasks"][0]["path"], serde_json::json!(["a", "b"]));
    assert_eq!(task["body"].as_array().unwrap().len(), 1);
    assert_eq!(task["span"]["start"]["line"], 1);
    assert_eq!(task["full_span"]["end"]["line"], 5);
}

#[test]
fn calls_resolve_to_the_task_seen_from_where_they_are_written() {
    let report = outline(
        "task a\n  run b\n  task b\n    do \"inner\"\ntask b\n  do \"outer\"\non idle\n  run b\n",
    );
    let program = &report["program"];
    assert_eq!(
        program["tasks"][0]["body"][0]["call"]["target"],
        serde_json::json!(["a", "b"])
    );
    assert_eq!(
        program["handlers"][0]["body"][0]["call"]["target"],
        serde_json::json!(["b"])
    );
}

#[test]
fn arguments_return_values_and_jobs_are_values() {
    let report = outline(
        "task a(v)\n  return \"{v}!\"\ntask b\n  let r = run a(\"1\")\n  let j = async run a(r)\n  wait j\n  async run a(j.result)\n",
    );
    let body = &report["program"]["tasks"][1]["body"];
    assert_eq!(body[0]["value"]["kind"], "run");
    assert_eq!(body[0]["value"]["call"]["args"][0]["kind"], "text");
    assert_eq!(body[1]["value"]["kind"], "async");
    assert_eq!(body[1]["value"]["call"]["args"][0]["name"], "r");
    assert_eq!(body[2]["names"], serde_json::json!(["j"]));
    assert_eq!(body[3]["kind"], "async");
    assert_eq!(body[3]["call"]["args"][0]["field"], "result");
    let returned = &report["program"]["tasks"][0]["body"][0]["value"];
    assert_eq!(returned["text"], "{v}!");
    assert_eq!(returned["refs"][0]["name"], "v");
}

#[test]
fn warn_fail_globals_subject_and_agent_are_kept() {
    let report = outline(
        "let repo = \"web\"\non command \"git push*\"\n  warn \"Pushed {subject} on {agent.model}\"\ntask a\n  fail \"no {repo}\"\n",
    );
    let program = &report["program"];
    assert_eq!(program["globals"][0]["name"], "repo");
    let warn = &program["handlers"][0]["body"][0];
    assert_eq!(warn["kind"], "warn");
    assert_eq!(warn["text"]["refs"][0]["name"], "subject");
    assert_eq!(warn["text"]["refs"][1]["field"], "model");
    assert_eq!(program["handlers"][0]["event"], "command");
    assert_eq!(program["handlers"][0]["pattern"]["text"], "git push*");
    assert_eq!(program["tasks"][0]["body"][0]["kind"], "fail");
}

#[test]
fn branches_loops_and_defers_hold_their_blocks() {
    let report = outline(
        "task a\n  if ask \"x?\"\n    do \"1\"\n  elif not sh \"t\"\n    do \"2\"\n  else\n    do \"3\"\n  while true max 3\n    break\n  while false\n    continue\n  for i in [\"p\", \"q\"]\n    defer do \"{i}\"\n  defer\n    do \"end\"\n",
    );
    let body = &report["program"]["tasks"][0]["body"];
    assert_eq!(body[0]["branches"][1]["condition"]["kind"], "not");
    assert_eq!(body[0]["else"]["body"][0]["text"]["text"], "3");
    assert_eq!(body[1]["max"], 3);
    assert_eq!(body[1]["max_span"]["start"]["line"], 8);
    assert_eq!(body[2]["max"], 100);
    assert_eq!(body[2]["max_span"], Value::Null);
    assert_eq!(body[3]["iterable"]["items"][1]["text"], "q");
    assert_eq!(body[3]["body"][0]["is_inline"], true);
    assert_eq!(body[4]["is_inline"], false);
    assert_eq!(body[4]["body"][0]["kind"], "do");
}

#[test]
fn start_names_its_task_and_a_refused_program_still_outlines() {
    let report = outline("task a\n  do \"x\"\n  frobnicate\nstart a\n");
    assert_eq!(report["ok"], false);
    assert_eq!(
        report["program"]["start"]["target"],
        serde_json::json!(["a"])
    );
    assert_eq!(report["program"]["tasks"][0]["body"][0]["kind"], "do");
}
