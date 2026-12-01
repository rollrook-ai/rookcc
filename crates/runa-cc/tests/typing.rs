//! The type checker: annotations, what the built-ins and Runa's functions return, inference without
//! annotations, narrowing of `Optional`, definite assignment, and return types on every path.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted};
use runa_cc::api::Api;
use runa_cc::source::SourceFile;

const HEADER: &str = "from runa import Ask, AskText, AskList, AskChoice, AskWindow, AskWindows, Async, Wait, Sh, GetWindow, GetWindows, StageWindows, Window, Job, ShResult, Warn, Fail, Failure, Do\nfrom typing import Any, Literal, Optional, Union\n";
const HEADER_LINES: usize = 2;

fn program(body: &str) -> String {
    format!("{HEADER}{body}")
}

fn refused(body: &str, code: &str, line: usize, fragment: &str) {
    let list_diagnostics = analyse(&program(body)).list_diagnostics;
    assert!(
        list_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == code
                && diagnostic.span.start.line == line + HEADER_LINES
                && diagnostic.message.contains(fragment)),
        "expected {code} at body line {line} with {fragment:?} for {body:?}, got {:#?}",
        list_diagnostics
            .iter()
            .map(|diagnostic| (
                diagnostic.code.as_str(),
                diagnostic.span.start.line.saturating_sub(HEADER_LINES),
                diagnostic.message.clone()
            ))
            .collect::<Vec<_>>()
    );
}

fn accepted(body: &str) {
    assert_accepted(&program(body));
}

/// The type the outline gives a local of the task `t`.
fn local_type(body: &str, name: &str) -> String {
    let report: serde_json::Value =
        serde_json::from_str(&Api::outline_json(&SourceFile::new(None, program(body)))).unwrap();
    let list_tasks = report["program"]["tasks"].as_array().unwrap();
    let task = list_tasks.iter().find(|task| task["name"] == "t").unwrap();
    let list_locals = task["locals"].as_array().unwrap();
    list_locals
        .iter()
        .find(|local| local["name"] == name)
        .unwrap_or_else(|| panic!("no local {name} in {list_locals:?}"))["type"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn locals_take_the_types_of_what_they_are_given() {
    let body = "def t():\n    a = AskText(\"q\")\n    b = AskList(\"q\")\n    c = Ask(\"q\")\n    d = Sh(\"ls\")\n    e = GetWindow(\"Mail\")\n    f = GetWindows(\"Mail\")\n    g = len(b)\n    h = a.split(\",\")\n    i = {k: len(k) for k in b}\n    j = [n / 2 for n in range(3)]\n    k = d.out.splitlines()[0]\n    l = (g, a)\n    m = AskChoice(\"pick\", [\"x\", \"y\"])\n    n = d.code + 1\n";
    let expected = [
        ("a", "str"),
        ("b", "list[str]"),
        ("c", "bool"),
        ("d", "ShResult"),
        ("e", "Window | None"),
        ("f", "list[Window]"),
        ("g", "int"),
        ("h", "list[str]"),
        ("i", "dict[str, int]"),
        ("j", "list[float]"),
        ("k", "str"),
        ("l", "tuple[int, str]"),
        ("m", "Literal[\"x\", \"y\"]"),
        ("n", "int"),
    ];
    for (name, ty) in expected {
        assert_eq!(local_type(body, name), ty, "{name}");
    }
    assert_eq!(
        local_type(
            "def u(n: int) -> list[int]:\n    return [n]\n\ndef t():\n    job = Async(u, 3)\n",
            "job"
        ),
        "Job[list[int]]"
    );
}

#[test]
fn operators_and_methods_are_checked_against_known_types() {
    refused(
        "def t():\n    x = len(AskText(\"q\")) + \"x\"\n",
        "RL0053",
        2,
        "int + str does not compute",
    );
    refused(
        "def t():\n    x = AskText(\"q\") - 1\n",
        "RL0053",
        2,
        "does not compute",
    );
    refused(
        "def t():\n    x = AskList(\"q\").upper()\n",
        "RL0049",
        2,
        "list has no method upper",
    );
    refused(
        "def t():\n    x = Sh(\"ls\").stdout\n",
        "RL0111",
        2,
        "ShResult has no stdout",
    );
    refused(
        "def t():\n    x = Sh(\"ls\")[0]\n",
        "RL0053",
        2,
        "cannot be indexed",
    );
    refused("def t():\n    x = (1, 2)[2]\n", "RL0053", 2, "no item 2");
    refused(
        "def t():\n    for line in Sh(\"ls\"):\n        pass\n",
        "RL0112",
        2,
        "cannot be walked",
    );
    refused("def t():\n    x = \"a\" < 1\n", "RL0053", 2, "no order");
    refused("def t():\n    x = 1 in 5\n", "RL0053", 2, "in looks inside");
    refused(
        "def t():\n    x = {[1]: 2}\n",
        "RL0053",
        2,
        "cannot be a dict's key",
    );
    refused(
        "def t():\n    x = sum([\"a\"])\n",
        "RL0053",
        2,
        "sum adds numbers",
    );
    refused(
        "def t():\n    x = \", \".join([1, 2])\n",
        "RL0053",
        2,
        "each item join joins",
    );
    accepted(
        "def t():\n    x = \"3\" * 2 + str(1.5) + f\"{2 ** -1:.2f}\"\n    y = [1] * 3 + [2]\n    z = (1,) + (2, 3)\n    w = 7 // 2 + 7 % 3 + abs(-1) + round(2.5)\n",
    );
}

#[test]
fn calls_are_checked_against_annotations() {
    accepted(
        "def u(n: int, label: str = \"x\") -> str:\n    return f\"{label}{n}\"\n\ndef t():\n    s: str = u(1)\n    s = u(n=2, label=\"y\")\n    flag = True\n    u(flag)\n",
    );
    refused(
        "def u(n: int) -> None:\n    pass\n\ndef t():\n    u(\"one\")\n",
        "RL0053",
        5,
        "argument for n",
    );
    refused(
        "def u() -> int:\n    return 1\n\ndef t():\n    s: str = u()\n",
        "RL0053",
        5,
        "value of s",
    );
    refused("def t():\n    Do(\"x\", on=\"Mail\")\n", "RL0053", 2, "on=");
    refused(
        "def t():\n    w = AskWindow(\"which?\", among=GetWindow(\"Mail\"))\n",
        "RL0053",
        2,
        "among=",
    );
    refused(
        "def t():\n    Do(\"x\", within=1)\n",
        "RL0119",
        2,
        "takes no within=",
    );
    refused("def t():\n    s = Sh()\n", "RL0119", 2, "takes command");
    refused(
        "def t():\n    s = AskChoice(\"pick\", 3)\n",
        "RL0053",
        2,
        "the options",
    );
}

#[test]
fn optional_values_are_narrowed_before_use() {
    refused(
        "def t():\n    inbox = GetWindow(\"Mail\")\n    Do(\"Read.\", on=inbox)\n",
        "RL0053",
        3,
        "Window | None",
    );
    accepted(
        "def t():\n    inbox = GetWindow(\"Mail\")\n    if inbox is None:\n        Fail(\"no inbox\")\n    Do(\"Read.\", on=inbox)\n    Do(inbox.title)\n",
    );
    accepted(
        "def t():\n    inbox = GetWindow(\"Mail\")\n    sheet = GetWindow(\"Numbers\")\n    if inbox is None or sheet is None:\n        Fail(\"open both\")\n    Do(\"Copy.\", on=[inbox, sheet])\n",
    );
    accepted(
        "def t():\n    inbox = GetWindow(\"Mail\")\n    if inbox:\n        Do(\"Read.\", on=inbox)\n    if inbox is not None:\n        Do(inbox.app)\n",
    );
    accepted("def t(x: Union[int, str]):\n    if isinstance(x, str):\n        Do(x.upper())\n");
    refused(
        "def t():\n    inbox = GetWindow(\"Mail\")\n    Do(inbox.title)\n",
        "RL0053",
        3,
        "Window | None has no title",
    );
    accepted(
        "def t():\n    chats = GetWindows(\"WeChat\")\n    if not chats:\n        Fail(\"no window\")\n    alice = AskWindow(\"Which?\", among=chats)\n    if alice is None:\n        return\n    Do(\"Reply.\", on=alice)\n",
    );
}

#[test]
fn literals_are_kept_where_they_matter() {
    accepted(
        "def t() -> Literal[\"a\", \"b\"]:\n    if Ask(\"a?\"):\n        return \"a\"\n    return \"b\"\n",
    );
    refused(
        "def t() -> Literal[\"a\", \"b\"]:\n    return AskText(\"which?\")\n",
        "RL0053",
        2,
        "Literal[\"a\", \"b\"]",
    );
    accepted("def t() -> Literal[\"x\", \"y\"]:\n    return AskChoice(\"pick\", [\"x\", \"y\"])\n");
    refused(
        "def t():\n    pick = AskChoice(\"pick\", [\"x\", \"y\"])\n    if pick == \"z\":\n        pass\n",
        "RL0910",
        3,
        "never \"z\"",
    );
    accepted(
        "KINDS = [\"a\", \"b\"]\n\ndef t():\n    pick = AskChoice(\"pick\", KINDS)\n    if pick == \"a\":\n        Do(\"a\")\n",
    );
}

#[test]
fn variables_are_read_only_where_they_are_set() {
    refused(
        "def t():\n    if Ask(\"x\"):\n        found = AskText(\"q\")\n    Do(found)\n",
        "RL0038",
        4,
        "may be unset",
    );
    refused(
        "def t():\n    Do(found)\n    found = \"x\"\n",
        "RL0038",
        2,
        "before it is set",
    );
    refused(
        "def t():\n    for item in AskList(\"q\"):\n        pass\n    Do(item)\n",
        "RL0039",
        4,
        "read after the loop",
    );
    accepted(
        "def t():\n    if Ask(\"x\"):\n        found = AskText(\"q\")\n    else:\n        found = \"none\"\n    Do(found)\n",
    );
    accepted(
        "def t():\n    try:\n        n = int(AskText(\"q\"))\n    except ValueError:\n        n = 0\n    Do(f\"{n}\")\n",
    );
    accepted(
        "def t():\n    while True:\n        answer = AskText(\"q\")\n        if answer:\n            break\n    found = 1\n    Do(f\"{found}\")\n",
    );
}

#[test]
fn a_task_with_a_return_type_returns_on_every_path() {
    refused(
        "def t() -> str:\n    if Ask(\"x\"):\n        return \"a\"\n",
        "RL0053",
        1,
        "can end without returning",
    );
    accepted("def t() -> str:\n    if Ask(\"x\"):\n        return \"a\"\n    Fail(\"no\")\n");
    accepted("def t() -> Optional[str]:\n    if Ask(\"x\"):\n        return \"a\"\n");
    refused(
        "def t() -> int:\n    return \"a\"\n",
        "RL0053",
        2,
        "return value",
    );
    refused("def t() -> int:\n    return\n", "RL0053", 2, "returns None");
}

#[test]
fn annotations_read_only_the_types_runa_has() {
    accepted(
        "def t(a: list[str], b: dict[str, int], c: tuple[int, ...], d: tuple[int, str], e: Optional[Window], f: Job[str], g: ShResult, h: Any, i: int | None, j: Failure) -> None:\n    pass\n",
    );
    refused("def t(a: set[int]):\n    pass\n", "RL0048", 1, "no set");
    refused("def t(a: \"str\"):\n    pass\n", "RL0053", 1, "in quotes");
    refused(
        "def t(a: list[int, str]):\n    pass\n",
        "RL0053",
        1,
        "takes 1 types",
    );
    refused(
        "def t(a: Literal[1.5]):\n    pass\n",
        "RL0053",
        1,
        "str, int and bool",
    );
}
