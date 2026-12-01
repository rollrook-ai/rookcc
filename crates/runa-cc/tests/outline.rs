//! The outline a UI draws charts from: every construct with its kind and span, every call with the
//! task it resolves to, and what parsed of a refused program.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_cc::api::Api;
use runa_cc::outline::Outline;
use runa_cc::source::SourceFile;
use serde_json::{Value, json};

const HEADER: &str = "from runa import Ask, AskText, Async, Defer, Do, Fail, MaxRounds, OnCommand, OnIdle, Rule, Sh, Start, Wait, Warn\n";

fn outline(body: &str) -> Value {
    let source = format!("{HEADER}{body}");
    serde_json::from_str(&Api::outline_json(&SourceFile::new(None, source))).unwrap()
}

#[test]
fn the_report_is_versioned_and_carries_the_diagnostics() {
    let report = outline("def a():\n    b()\n");
    assert_eq!(report["format"], Outline::OUTLINE_FORMAT);
    assert_eq!(report["version"], Outline::OUTLINE_VERSION);
    assert_eq!(report["ok"], false);
    assert_eq!(report["error_count"], 1);
    assert_eq!(report["diagnostics"][0]["code"], "RL0110");
    assert_eq!(report["program"]["tasks"][0]["body"][0]["kind"], "expr");
    assert!(
        report["builtins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name["name"] == "prompt" && name["origin"] == "implicit")
    );
}

#[test]
fn a_task_keeps_its_signature_docstring_rules_inner_tasks_and_path() {
    let report = outline(
        "def a(x: str, y: int = 2) -> None:\n    \"\"\"Does a.\"\"\"\n    Rule(\"r\")\n\n    def b():\n        Do(\"b\")\n\n    Do(f\"{x}{y}\")\n",
    );
    let task = &report["program"]["tasks"][0];
    assert_eq!(task["doc"], "Does a.");
    assert_eq!(task["params"][1]["name"], "y");
    assert_eq!(task["params"][1]["type"], "int");
    assert_eq!(task["params"][1]["default"], "2");
    assert_eq!(task["params"][1]["span"]["start"]["column"], 15);
    assert_eq!(task["signature"], "def a(x: str, y: int = 2) -> None");
    assert_eq!(task["return_type"], "None");
    assert_eq!(task["rules"][0]["text"]["text"], "r");
    assert_eq!(task["tasks"][0]["path"], json!(["a", "b"]));
    assert_eq!(task["body"].as_array().unwrap().len(), 1);
    assert_eq!(task["span"]["start"]["line"], 2);
    assert!(task["full_span"]["end"]["line"].as_u64().unwrap() >= 9);
}

#[test]
fn a_task_full_span_ends_on_its_last_line() {
    let report = outline("def a():\n    Do(\"x\")\n\ndef b():\n    Do(\"y\")\n");
    assert_eq!(report["program"]["tasks"][0]["full_span"]["end"]["line"], 3);
}

#[test]
fn calls_resolve_to_the_task_seen_from_where_they_are_written() {
    let report = outline(
        "def a():\n    def b():\n        Do(\"inner\")\n\n    b()\n\ndef b():\n    Do(\"outer\")\n\n@OnIdle\ndef idle():\n    b()\n",
    );
    let program = &report["program"];
    assert_eq!(
        program["tasks"][0]["body"][0]["call"]["target"],
        json!(["a", "b"])
    );
    assert_eq!(
        program["handlers"][0]["body"][0]["call"]["target"],
        json!(["b"])
    );
    assert_eq!(program["handlers"][0]["name"], "idle");
}

#[test]
fn arguments_return_values_and_jobs_are_values() {
    let report = outline(
        "def a(v):\n    return f\"{v}!\"\n\ndef b():\n    r = a(\"1\")\n    j = Async(a, r)\n    Wait(j)\n    Async(a, j.result)\n",
    );
    let body = &report["program"]["tasks"][1]["body"];
    assert_eq!(body[0]["kind"], "assign");
    assert_eq!(body[0]["names"], json!(["r"]));
    assert_eq!(body[0]["value"]["kind"], "call");
    assert_eq!(body[0]["value"]["call"]["args"][0]["kind"], "text");
    assert_eq!(body[1]["value"]["kind"], "async");
    assert_eq!(body[1]["value"]["call"]["target"], json!(["a"]));
    assert_eq!(body[1]["value"]["call"]["args"][0]["refs"][0]["name"], "r");
    assert_eq!(body[2]["kind"], "wait");
    assert_eq!(body[2]["jobs"][0]["source"], "j");
    assert_eq!(body[3]["kind"], "async");
    assert_eq!(body[3]["call"]["args"][0]["refs"][0]["field"], "result");
    let returned = &report["program"]["tasks"][0]["body"][0]["value"];
    assert_eq!(returned["text"], "{v}!");
    assert_eq!(returned["is_fstring"], true);
    assert_eq!(returned["refs"][0]["name"], "v");
}

#[test]
fn warn_fail_globals_subject_and_agent_are_kept() {
    let report = outline(
        "REPO = \"web\"\n\n@OnCommand(\"git push*\")\ndef pushed():\n    Warn(f\"Pushed {subject} on {agent.model}\")\n\ndef a():\n    Fail(f\"no {REPO}\")\n",
    );
    let program = &report["program"];
    assert_eq!(program["globals"][0]["name"], "REPO");
    assert_eq!(program["globals"][0]["type"], "str");
    assert_eq!(program["globals"][0]["constant"]["value"], "web");
    let warn = &program["handlers"][0]["body"][0];
    assert_eq!(warn["kind"], "warn");
    assert_eq!(warn["text"]["refs"][0]["name"], "subject");
    assert_eq!(warn["text"]["refs"][1]["field"], "model");
    assert_eq!(program["handlers"][0]["event"], "command");
    assert_eq!(program["handlers"][0]["pattern"], "git push*");
    assert_eq!(program["tasks"][0]["body"][0]["kind"], "fail");
}

#[test]
fn branches_loops_tries_and_defers_hold_their_blocks() {
    let report = outline(
        "def a():\n    if Ask(\"x?\"):\n        Do(\"1\")\n    elif not Sh(\"t\"):\n        Do(\"2\")\n    else:\n        Do(\"3\")\n    while MaxRounds(3) and True:\n        break\n    while Ask(\"more?\"):\n        continue\n    for i in [\"p\", \"q\"]:\n        Defer(Do, f\"{i}\")\n\n    @Defer\n    def end():\n        Do(\"end\")\n\n    try:\n        pass\n    except Failure as failure:\n        Warn(f\"{failure}\")\n    finally:\n        print(\"done\")\n",
    );
    let body = &report["program"]["tasks"][0]["body"];
    assert_eq!(body[0]["branches"][1]["condition"]["kind"], "expr");
    assert_eq!(body[0]["branches"][0]["condition"]["kind"], "ask");
    assert_eq!(body[0]["else"]["body"][0]["text"]["text"], "3");
    assert_eq!(body[1]["max"], 3);
    assert_eq!(body[1]["max_span"]["start"]["line"], 9);
    assert_eq!(body[2]["max"], 100);
    assert_eq!(body[2]["max_span"], Value::Null);
    assert_eq!(body[3]["iterable"]["source"], "[\"p\", \"q\"]");
    assert_eq!(body[3]["body"][0]["is_inline"], true);
    assert_eq!(body[3]["body"][0]["body"][0]["kind"], "do");
    assert_eq!(body[4]["is_inline"], false);
    assert_eq!(body[4]["name"], "end");
    assert_eq!(body[4]["body"][0]["kind"], "do");
    assert_eq!(body[5]["kind"], "try");
    assert_eq!(body[5]["handlers"][0]["kinds"], json!(["Failure"]));
    assert_eq!(body[5]["handlers"][0]["name"], "failure");
    assert_eq!(body[5]["finally"]["body"][0]["kind"], "print");
}

#[test]
fn start_names_its_task_and_a_refused_program_still_outlines() {
    let report = outline("def a():\n    Do(\"x\")\n    frobnicate(\n\nStart(a)\n");
    assert_eq!(report["ok"], false);
    assert_eq!(report["program"]["tasks"][0]["body"][0]["kind"], "do");
    let report = outline("def a():\n    Do(\"x\")\n    1 +\n\nStart(a)\n");
    assert_eq!(report["ok"], false);
    assert_eq!(report["program"]["start"]["target"], json!(["a"]));
    assert_eq!(report["program"]["tasks"][0]["body"][0]["kind"], "do");
}
