//! Every part of Python Runa refuses, by name, with its code and a hint: the table "Not supported" of
//! docs/python-syntax.md, and the rules of tasks, handlers, defers, failures, loops and globals.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted};
use runa_cc::diagnostic::Diagnostic;

const HEADER: &str = "from runa import After, Cancel, Every, Sleep, Ask, AskText, AskList, AskChoice, AskWindow, Async, Wait, Sh, GetWindow, GetWindows, Warn, Fail, Failure, Rule, Skill, Start, Defer, MaxRounds, OnEdit, OnIdle, OnStart, Do\nfrom typing import Literal, Optional\n";
const HEADER_LINES: usize = 2;

fn program(body: &str) -> String {
    format!("{HEADER}{body}")
}

fn diagnostics(body: &str) -> Vec<Diagnostic> {
    analyse(&program(body)).list_diagnostics
}

/// Assert a body is refused, or warned of, with a code on a line of the body, its message holding a
/// fragment, and with a note.
fn refused(body: &str, code: &str, line: usize, fragment: &str) {
    let list_diagnostics = diagnostics(body);
    let found = list_diagnostics.iter().find(|diagnostic| {
        diagnostic.code.as_str() == code
            && diagnostic.span.start.line == line + HEADER_LINES
            && diagnostic.message.contains(fragment)
    });
    assert!(
        found.is_some(),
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

fn clean(body: &str) {
    let list_diagnostics = diagnostics(body);
    assert!(
        list_diagnostics.is_empty(),
        "expected no diagnostic for {body:?}, got {list_diagnostics:#?}"
    );
}

#[test]
fn python_outside_the_subset_is_refused_by_name() {
    refused("class Foo:\n    pass\n", "RL0047", 1, "no classes");
    refused("def t():\n    f = lambda x: x\n", "RL0047", 2, "no lambda");
    refused(
        "def t():\n    x = 1\n    y = (yield x)\n",
        "RL0047",
        3,
        "no generators",
    );
    refused(
        "def t():\n    with x as y:\n        pass\n",
        "RL0047",
        2,
        "no with",
    );
    refused("def t():\n    global X\n", "RL0047", 2, "no global");
    refused("def t():\n    nonlocal x\n", "RL0047", 2, "no nonlocal");
    refused("def t():\n    d = {}\n    del d\n", "RL0047", 3, "no del");
    refused("def t():\n    assert True\n", "RL0047", 2, "no assert");
    refused(
        "def t(x: int):\n    match x:\n        case 1:\n            pass\n",
        "RL0047",
        2,
        "no match",
    );
    refused("def t():\n    s = {1, 2}\n", "RL0048", 2, "no sets");
    refused(
        "def t():\n    s = {n for n in range(3)}\n",
        "RL0048",
        2,
        "no sets",
    );
    refused(
        "def t():\n    s = \"%s\" % 1\n",
        "RL0048",
        2,
        "%-formatting",
    );
    refused("def t():\n    s = 1 & 2\n", "RL0048", 2, "no &");
    refused("def t():\n    s = 1 | 2\n", "RL0048", 2, "no |");
    refused("async def t():\n    pass\n", "RL0046", 1, "no async def");
    refused("def t():\n    x = await y\n", "RL0046", 2, "no await");
    refused("def t():\n    a = b = 1\n", "RL0037", 2, "chained");
    refused(
        "def t():\n    if (n := 1):\n        pass\n",
        "RL0037",
        2,
        ":=",
    );
    refused(
        "def t(items: list[int]):\n    first, *rest = items\n",
        "RL0037",
        2,
        "starred",
    );
    refused(
        "def t():\n    try:\n        pass\n    except:\n        pass\n",
        "RL0043",
        4,
        "bare except",
    );
    refused(
        "def t():\n    try:\n        pass\n    except Exception:\n        Warn(\"x\")\n",
        "RL0043",
        4,
        "Exception",
    );
    refused(
        "def t():\n    f = open(\"x\")\n",
        "RL0049",
        2,
        "not a Runa built-in",
    );
    refused("def t():\n    m = map(str, [1])\n", "RL0049", 2, "map");
    refused(
        "def t():\n    m = \"x\".capitalize()\n",
        "RL0049",
        2,
        "no method capitalize",
    );
    refused(
        "def t():\n    m = [3, 1]\n    m.sort(key=1)\n",
        "RL0047",
        3,
        "no key=",
    );
    refused("def t():\n    x = eval(\"1\")\n", "RL0047", 2, "eval");
    refused("def t():\n    x = set()\n", "RL0048", 2, "set");
    refused(
        "def t():\n    x = sorted([1], key=1)\n",
        "RL0047",
        2,
        "key=",
    );
    refused(
        "def t():\n    print(\"x\", end=\"\")\n",
        "RL0049",
        2,
        "end=",
    );
    refused("def t():\n    m = __name__\n", "RL0049", 2, "__name__");
    refused("import os\n", "RL0126", 1, "os");
    refused("from runa import *\n", "RL0050", 1, "import *");
    refused("from typing import Callable\n", "RL0052", 1, "Callable");
    refused("from runa import Teleport\n", "RL0127", 1, "Teleport");
    refused("@property\ndef t():\n    pass\n", "RL0050", 1, "decorator");
    refused(
        "def t():\n    x = 1; y = 2\n",
        "RL0050",
        2,
        "one statement a line",
    );
    refused("def t(*args):\n    pass\n", "RL0033", 1, "* parameters");
    refused("def t(**kwargs):\n    pass\n", "RL0033", 1, "** parameters");
    refused("def t(items=[]):\n    pass\n", "RL0033", 1, "never a list");
    refused(
        "def t():\n    for i in range(3):\n        pass\n    else:\n        pass\n",
        "RL0041",
        4,
        "else on a loop",
    );
    refused(
        "def t(x: int):\n    if x is 3:\n        pass\n",
        "RL0040",
        2,
        "only with None",
    );
    refused(
        "def t():\n    pass\n\nif __name__ == \"__main__\":\n    t()\n",
        "RL0035",
        4,
        "runs nothing",
    );
    refused(
        "def t():\n    s = f\"{AskText('q')}\"\n",
        "RL0031",
        2,
        "hidden step",
    );
    refused(
        "def t():\n    s = [Ask(q) for q in [\"a\"]]\n",
        "RL0051",
        2,
        "comprehension",
    );
    refused(
        "def t():\n    s = (n for n in range(3))\n",
        "RL0051",
        2,
        "generator expression",
    );
}

#[test]
fn modules_run_nothing_as_they_load() {
    refused("Do(\"x\")\n", "RL0013", 1, "runs nothing");
    refused("for i in range(3):\n    pass\n", "RL0013", 1, "top level");
    refused("a, b = 1, 2\n", "RL0013", 1, "one name");
    refused("\"\"\"doc\"\"\"\n\"stray\"\n", "RL0034", 2, "does nothing");
    refused(
        "def t():\n    \"\"\"doc\"\"\"\n    Do(\"x\")\n    \"stray\"\n",
        "RL0034",
        4,
        "does nothing",
    );
    refused("def t():\n    import os\n", "RL0025", 2, "top level");
}

#[test]
fn tasks_keep_their_rules_and_inner_tasks_first() {
    accepted(
        "def t():\n    \"\"\"Doc.\"\"\"\n    Rule(\"r\")\n    def inner():\n        Do(\"i\")\n    inner()\n",
    );
    refused(
        "def t():\n    Do(\"a\")\n    Rule(\"late\")\n",
        "RL0032",
        3,
        "Rule comes before",
    );
    refused(
        "def t():\n    Do(\"a\")\n    def late():\n        pass\n",
        "RL0032",
        3,
        "inner def",
    );
    refused(
        "def t():\n    if True:\n        def deep():\n            pass\n",
        "RL0020",
        3,
        "first level",
    );
    refused(
        "def t():\n    if True:\n        Rule(\"deep\")\n",
        "RL0020",
        3,
        "first level",
    );
    refused(
        "def t():\n    pass\n\ndef t():\n    pass\n",
        "RL0101",
        4,
        "defined twice",
    );
    refused("def t(a, a):\n    pass\n", "RL0121", 1, "twice");
    refused(
        "def t(a: int):\n    pass\n\ndef u():\n    t(1, 2)\n",
        "RL0119",
        5,
        "takes 1",
    );
    refused(
        "def t(a: int):\n    pass\n\ndef u():\n    t()\n",
        "RL0119",
        5,
        "not given a",
    );
    refused(
        "def t(a: int):\n    pass\n\ndef u():\n    t(b=1)\n",
        "RL0119",
        5,
        "no parameter b",
    );
    refused("def t():\n    f = t\n", "RL0047", 2, "not a value");
    refused(
        "def t():\n    x = 1\n\n    def inner():\n        Do(f\"{x}\")\n",
        "RL0032",
        4,
        "inner def",
    );
    refused(
        "def t():\n    def inner():\n        Do(f\"{x}\")\n    x = 1\n",
        "RL0110",
        3,
        "nothing is named x",
    );
}

#[test]
fn names_resolve_or_are_refused() {
    refused(
        "def t():\n    Teleport(\"x\")\n",
        "RL0110",
        2,
        "nothing is named Teleport",
    );
    let source = "from runa import Start\n\ndef t():\n    Do(\"x\")\n\nStart(t)\n";
    let list_diagnostics = analyse(source).list_diagnostics;
    assert!(
        list_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == "RL0110"
                && diagnostic.message.contains("Do is not imported")
                && diagnostic.list_notes[0].contains("from runa import")),
        "{list_diagnostics:#?}"
    );
    refused("def t():\n    len = 3\n", "RL0115", 2, "Python built-in");
    refused("def t():\n    Do = 3\n", "RL0122", 2, "imported here");
    refused(
        "def t():\n    error = \"x\"\n",
        "RL0115",
        2,
        "built-in value",
    );
    refused(
        "def t():\n    prompt = \"x\"\n",
        "RL0906",
        2,
        "hides the run's prompt",
    );
    refused(
        "def t():\n    Do(subject)\n",
        "RL0110",
        2,
        "only in a handler",
    );
    refused(
        "def t():\n    Do(error)\n",
        "RL0045",
        2,
        "only in a block defer",
    );
    refused("def t():\n    Do(agent)\n", "RL0111", 2, "by its fields");
    refused("def t():\n    Do(agent.memory)\n", "RL0111", 2, "no memory");
    accepted("def t():\n    Do(f\"{agent.model} {agent.harness} {prompt}\")\n");
}

#[test]
fn start_names_a_top_level_task_of_the_entry_once() {
    accepted("def main():\n    pass\n\nStart(main)\n");
    refused(
        "def main():\n    pass\n\nStart(nothing)\n",
        "RL0104",
        4,
        "no top-level task",
    );
    refused(
        "def main():\n    pass\n\nStart(main)\nStart(main)\n",
        "RL0103",
        5,
        "one Start",
    );
    refused("def main():\n    Start(main)\n", "RL0124", 2, "top level");
}

#[test]
fn handlers_take_a_plain_pattern_and_a_condition() {
    accepted(
        "@OnEdit(\"src/**\", when=subject.endswith(\".py\"))\ndef h():\n    Do(f\"Test {subject}.\")\n\n@OnIdle\ndef idle():\n    Do(\"Wrap up.\")\n\n@OnStart(when=Ask(\"Begin?\"))\ndef begin():\n    Do(\"Begin.\")\n",
    );
    refused(
        "@OnEdit\ndef h():\n    pass\n",
        "RL0022",
        1,
        "needs a pattern",
    );
    refused(
        "@OnIdle(\"x\")\ndef h():\n    pass\n",
        "RL0022",
        1,
        "takes no pattern",
    );
    refused(
        "P = \"x\"\n\n@OnEdit(P)\ndef h():\n    pass\n",
        "RL0117",
        3,
        "plain string",
    );
    refused(
        "@OnEdit(\"**\")\ndef h(x):\n    pass\n",
        "RL0033",
        2,
        "no parameters",
    );
    refused(
        "@OnIdle\ndef h():\n    return 3\n",
        "RL0902",
        3,
        "read by nothing",
    );
    refused(
        "def t():\n    pass\n\n@OnIdle(when=t())\ndef h():\n    pass\n",
        "RL0031",
        4,
        "when=",
    );
    refused(
        "@OnIdle\ndef h():\n    pass\n\ndef t():\n    h()\n",
        "RL0105",
        6,
        "handler",
    );
}

#[test]
fn defers_keep_calls_and_blocks_that_never_leave_them() {
    accepted(
        "def t():\n    Defer(Do, \"tidy\")\n    Defer(Warn, \"w\")\n    Defer(print, \"p\")\n    Defer(Sh, \"rm x\")\n    Defer(u, 1)\n\n    @Defer\n    def tidy():\n        r = Sh(\"kill 1\")\n        if not r.ok:\n            Warn(f\"{r.out} {error}\")\n            return\n        for i in range(3):\n            break\n\ndef u(n: int):\n    pass\n",
    );
    refused(
        "def t():\n    Defer(Do(\"now\"))\n",
        "RL0044",
        2,
        "runs Do now",
    );
    refused(
        "def t():\n    Defer(len, [1])\n",
        "RL0044",
        2,
        "keeps a call",
    );
    refused(
        "def t():\n    Defer(Do, f\"{error}\")\n",
        "RL0045",
        2,
        "when the Defer line runs",
    );
    refused(
        "def t():\n    @Defer\n    def d():\n        Fail(\"x\")\n",
        "RL0108",
        4,
        "cannot raise",
    );
    refused(
        "def t():\n    @Defer\n    def d():\n        return 3\n",
        "RL0109",
        4,
        "cannot return a value",
    );
    refused(
        "def t():\n    @Defer\n    def d():\n        Defer(Do, \"x\")\n",
        "RL0108",
        4,
        "cannot hold a defer",
    );
    refused(
        "def t():\n    for i in range(2):\n        @Defer\n        def d():\n            break\n",
        "RL0108",
        5,
        "would leave the defer",
    );
}

#[test]
fn failures_are_raised_and_caught_by_kind() {
    accepted(
        "def t():\n    try:\n        n = int(AskText(\"How many?\"))\n    except ValueError as failure:\n        Warn(f\"{failure} {failure.message}\")\n        raise\n    except (KeyError, IndexError):\n        Warn(\"k\")\n    else:\n        Do(f\"{n}\")\n    finally:\n        print(\"done\")\n    raise Failure(\"x\") from None\n",
    );
    refused("def t():\n    raise\n", "RL0053", 2, "raise alone");
    refused("def t():\n    raise 3\n", "RL0053", 2, "not a failure");
    refused(
        "def t():\n    try:\n        pass\n    finally:\n        return\n",
        "RL0054",
        5,
        "return inside finally",
    );
    refused(
        "def t():\n    try:\n        pass\n    except OSError:\n        Warn(\"x\")\n",
        "RL0053",
        4,
        "not a kind of failure",
    );
    refused(
        "def t():\n    try:\n        Do(\"x\")\n    except Failure:\n        pass\n",
        "RL0912",
        4,
        "drops the failure",
    );
}

#[test]
fn loops_are_bounded() {
    accepted(
        "def t():\n    while MaxRounds(5) and Ask(\"Again?\"):\n        Do(\"Again.\")\n    while Ask(\"More?\"):\n        Do(\"More.\")\n    n = 0\n    while n < 10:\n        n += 1\n",
    );
    refused(
        "def t():\n    while MaxRounds(0) and Ask(\"x\"):\n        pass\n",
        "RL0017",
        2,
        "out of range",
    );
    refused(
        "def t():\n    while MaxRounds(10001) and Ask(\"x\"):\n        pass\n",
        "RL0017",
        2,
        "out of range",
    );
    refused(
        "def t(n: int):\n    while MaxRounds(n) and Ask(\"x\"):\n        pass\n",
        "RL0017",
        2,
        "known before the run",
    );
    refused(
        "def t():\n    while Ask(\"x\") and MaxRounds(3):\n        pass\n",
        "RL0042",
        2,
        "first operand",
    );
    refused(
        "def t():\n    m = MaxRounds(3)\n",
        "RL0042",
        2,
        "first operand",
    );
    refused("def t():\n    break\n", "RL0107", 2, "outside a loop");
}

#[test]
fn asks_and_jobs_are_used_as_they_are_meant() {
    refused("def t():\n    Ask(\"unused?\")\n", "RL0036", 2, "not used");
    refused(
        "def t():\n    AskText(\"unused?\")\n",
        "RL0036",
        2,
        "not used",
    );
    refused(
        "def t():\n    if AskText(\"what?\"):\n        pass\n",
        "RL0911",
        2,
        "is empty",
    );
    refused(
        "def u():\n    pass\n\ndef t():\n    j = Async(u)\n    if j:\n        pass\n",
        "RL0116",
        6,
        "not true or false",
    );
    refused(
        "def u():\n    pass\n\ndef t():\n    j = Async(u())\n",
        "RL0044",
        5,
        "runs u now",
    );
    refused("def t():\n    Wait(3)\n", "RL0113", 2, "not a job");
    refused(
        "def t():\n    x = Do(\"a\")\n",
        "RL0053",
        2,
        "gives no value",
    );
    accepted(
        "def u(n: int) -> str:\n    return str(n)\n\ndef t():\n    jobs = {n: Async(u, n) for n in range(3)}\n    Wait()\n    for n, job in jobs.items():\n        if job.done and not job.error:\n            Do(job.result)\n",
    );
}

#[test]
fn globals_are_constants_the_compiler_computes() {
    accepted(
        "A = 2\nB = A * 3\nC = [f\"{n}\" for n in range(B)]\nD = {\"a\": len(C)}\nE: Literal[\"x\", \"y\"] = \"x\"\n",
    );
    refused("A = B\nB = A\n", "RL0135", 1, "reads itself");
    refused("A = prompt\n", "RL0136", 1, "cannot be computed");
    refused("A = Ask(\"x\")\n", "RL0136", 1, "needs the run");
    refused("A = 1 // 0\n", "RL0136", 1, "by zero");
    refused("A = 1\nA = 2\n", "RL0114", 2, "defined twice");
    refused(
        "A = [1]\n\ndef t():\n    A.append(2)\n",
        "RL0137",
        4,
        "never changes",
    );
    refused(
        "A = {\"a\": 1}\n\ndef t():\n    A[\"b\"] = 2\n",
        "RL0137",
        4,
        "never changes",
    );
    refused("A: int = \"x\"\n", "RL0053", 1, "where a int");
}

#[test]
fn skills_are_globals_naming_a_folder() {
    refused(
        "def t():\n    s = Skill(\"./x\")\n",
        "RL0138",
        2,
        "declared as a global",
    );
    refused(
        "P = \"./x\"\nS = Skill(P)\n",
        "RL0138",
        2,
        "one plain string",
    );
    refused("S = Skill(\"./nowhere\")\n", "RL0131", 1, "no such folder");
    refused("S = Skill(\"/etc\")\n", "RL0133", 1, "leaves the cookbook");
}

#[test]
fn plain_text_naming_a_variable_is_warned_of() {
    refused(
        "def t(version: str):\n    Do(\"Tag {version}.\")\n",
        "RL0907",
        2,
        "not an f-string",
    );
    clean("def t():\n    Sh(\"echo ${HOME} {not_a_name}\")\n");
}

#[test]
fn timers_take_seconds_then_a_task() {
    let tasks = "def check(target):\n    Do(target)\n\n";
    refused(
        &format!("{tasks}def t():\n    After(5, check(\"a\"))\n"),
        "RL0044",
        5,
        "runs check now",
    );
    refused(
        &format!("{tasks}def t():\n    After(check, 5)\n"),
        "RL0140",
        5,
        "seconds before the task",
    );
    refused(
        &format!("{tasks}def t():\n    Every(\"5\", check, \"a\")\n"),
        "RL0140",
        5,
        "not str",
    );
    refused(
        &format!("{tasks}def t():\n    Every(0.5, check, \"a\")\n"),
        "RL0141",
        5,
        "0.5 seconds",
    );
    refused(
        &format!("{tasks}def t():\n    After(-1, check, \"a\")\n"),
        "RL0141",
        5,
        "-1 seconds",
    );
    refused(
        "def t():\n    Sleep(-2)\n",
        "RL0141",
        2,
        "Sleep cannot wait",
    );
    refused(
        "def t():\n    Sleep(\"x\")\n",
        "RL0140",
        2,
        "int or a float",
    );
    refused(
        &format!("{tasks}def t():\n    After(5, nothing)\n"),
        "RL0105",
        5,
        "After runs a task",
    );
    refused(
        &format!("{tasks}def t():\n    After(5, check)\n"),
        "RL0119",
        5,
        "target",
    );
    refused(
        "@OnIdle\ndef idle():\n    Do(\"x\")\n\ndef t():\n    After(5, idle)\n",
        "RL0105",
        6,
        "not run by a timer",
    );
    refused(
        "def t():\n    Cancel(3)\n",
        "RL0139",
        2,
        "int is not a timer",
    );
    refused(
        "def t():\n    x = Sleep(3)\n",
        "RL0053",
        2,
        "gives no value",
    );
    refused(
        &format!("{tasks}def t():\n    Do(f\"{{After(5, check, 'a')}}\")\n"),
        "RL0031",
        5,
        "f-string",
    );
    refused(
        &format!("{tasks}def t():\n    xs = [After(5, check, n) for n in [\"a\"]]\n"),
        "RL0051",
        5,
        "comprehension",
    );
    refused(
        &format!("{tasks}@OnEdit(\"*\", when=After(5, check, \"a\"))\ndef e():\n    Do(\"x\")\n"),
        "RL0031",
        4,
        "when=",
    );
    accepted(&format!(
        "{tasks}def t():\n    every = 2\n    timer = Every(every, check, \"a\")\n    Sleep(0)\n    Cancel(timer)\n"
    ));
}
