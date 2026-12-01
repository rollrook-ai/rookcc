//! The Python tokenizer and parser: indentation, line joining, literals, strings and f-strings with
//! their format specs, Runa's dedent of triple-quoted text, and the faults of what does not parse.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{analyse, assert_accepted, assert_refused};
use runa_cc::ast::{Expr, ExprKind, FPart, Item, StmtKind};

const HEADER: &str = "from runa import Do, Sh, Start\n";

fn program(body: &str) -> String {
    format!("{HEADER}{body}")
}

/// The value of the global `X` a program declares.
fn global(source: &str) -> Expr {
    let analysis = analyse(source);
    analysis
        .program
        .list_items
        .iter()
        .find_map(|item| match item {
            Item::Global(global) if global.name.name == "X" => Some(global.value.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no X in {source:?}: {:#?}", analysis.list_diagnostics))
}

fn text_of(source: &str) -> String {
    match global(source).kind {
        ExprKind::Str { value, .. } => value,
        other => panic!("X is not a string: {other:?}"),
    }
}

fn parts_of(source: &str) -> Vec<FPart> {
    match global(source).kind {
        ExprKind::FString { list_parts } => list_parts,
        other => panic!("X is not an f-string: {other:?}"),
    }
}

#[test]
fn numbers_read_as_python_reads_them() {
    let cases: [(&str, ExprKind); 7] = [
        ("X = 1_000\n", ExprKind::Int { value: 1000 }),
        ("X = 0x1F\n", ExprKind::Int { value: 31 }),
        ("X = 0o17\n", ExprKind::Int { value: 15 }),
        ("X = 0b101\n", ExprKind::Int { value: 5 }),
        ("X = -7\n", ExprKind::Int { value: -7 }),
        ("X = 1e3\n", ExprKind::Float { value: 1000.0 }),
        ("X = .5\n", ExprKind::Float { value: 0.5 }),
    ];
    for (source, expected) in cases {
        assert_eq!(global(source).kind, expected, "{source}");
    }
    assert_refused("X = 012\n", "RL0006", 1, "begin with 0");
    assert_refused("X = 99999999999999999999\n", "RL0006", 1, "64 bits");
    assert_refused("X = 3j\n", "RL0048", 1, "complex");
}

#[test]
fn strings_take_python_escapes_prefixes_and_concatenation() {
    assert_eq!(text_of("X = 'it\\'s'\n"), "it's");
    assert_eq!(text_of("X = \"a\\tb\\n\\x41\\u00e9\"\n"), "a\tb\nAé");
    assert_eq!(text_of("X = r\"\\d+\"\n"), "\\d+");
    assert_eq!(text_of("X = \"a\" 'b' \"c\"\n"), "abc");
    assert_eq!(text_of("X = \"{literal} braces\"\n"), "{literal} braces");
    assert_eq!(
        text_of("X = (\n    \"one \"\n    \"two\"\n)\n"),
        "one two",
        "lines join inside brackets"
    );
    assert_eq!(
        text_of("X = \"a\" \\\n    \"b\"\n"),
        "ab",
        "a backslash joins lines"
    );
    assert_refused("X = \"\\d\"\n", "RL0004", 1, "not an escape");
    assert_refused("X = \"open\n", "RL0003", 1, "never ends");
    assert_refused("X = b\"bytes\"\n", "RL0048", 1, "bytes");
}

#[test]
fn triple_quoted_text_is_dedented_as_runa_always_did() {
    let source = "def t():\n    X = 1\n\nX = \"\"\"\n    first line\n      indented\n    last line\n    \"\"\"\n";
    assert_eq!(text_of(source), "first line\n  indented\nlast line");
    assert_eq!(text_of("X = \"\"\"one line\"\"\"\n"), "one line");
    let fstring = "N = 3\nX = f\"\"\"\n    count: {N}\n      done\n    \"\"\"\n";
    let list_parts = parts_of(fstring);
    assert!(matches!(&list_parts[0], FPart::Text { text } if text == "count: "));
    assert!(matches!(&list_parts[2], FPart::Text { text } if text == "\n  done"));
}

#[test]
fn fstrings_hold_fields_conversions_and_format_specs() {
    let list_parts =
        parts_of("R = 0.25\nX = f\"{R:.1%} of {', '.join(['a', 'b'])!r} {{kept}} {R:>{8}}\"\n");
    let FPart::Field {
        spec, conversion, ..
    } = &list_parts[0]
    else {
        panic!("{list_parts:?}");
    };
    assert_eq!(conversion, &None);
    assert!(matches!(spec.as_deref(), Some([FPart::Text { text }]) if text == ".1%"));
    let FPart::Field {
        value, conversion, ..
    } = &list_parts[2]
    else {
        panic!("{list_parts:?}");
    };
    assert_eq!(conversion, &Some('r'));
    assert!(matches!(value.kind, ExprKind::Call { .. }));
    assert!(matches!(&list_parts[3], FPart::Text { text } if text == " {kept} "));
    let FPart::Field { spec, .. } = &list_parts[4] else {
        panic!("{list_parts:?}");
    };
    assert!(matches!(
        spec.as_deref(),
        Some([FPart::Text { .. }, FPart::Field { .. }])
    ));
    assert_refused("X = f\"{\"\n", "RL0005", 1, "never closes");
    assert_refused("X = f\"a } b\"\n", "RL0005", 1, "closes no field");
    assert_refused("X = f\"{}\"\n", "RL0005", 1, "no expression");
    assert_refused("V = 1\nX = f\"{V=}\"\n", "RL0047", 2, "self-documenting");
    assert_refused("V = 1\nX = f\"{V!a}\"\n", "RL0049", 2, "!a");
}

#[test]
fn indentation_opens_and_closes_blocks() {
    let source = program(
        "def t(n: int) -> None:\n    if n > 1:\n        Do(\"big\")\n    elif n == 1:\n        Do(\"one\")\n    else:\n        pass\n\n    for i in range(n):\n        if i:\n            continue\n        Do(f\"{i}\")\n\nStart(t)\n",
    );
    assert_accepted(&source);
    let analysis = analyse(&source);
    let Item::Task(task) = &analysis.program.list_items[1] else {
        panic!("{:?}", analysis.program.list_items);
    };
    assert_eq!(task.list_body.len(), 2);
    assert!(matches!(task.list_body[0].kind, StmtKind::If { .. }));
    assert!(matches!(task.list_body[1].kind, StmtKind::For { .. }));
    assert_accepted(&program(
        "def t():\n  Do(\"two spaces\")\n  if True: Do(\"inline\")\n",
    ));
}

#[test]
fn indentation_faults_are_reported() {
    assert_refused(&program("def t():\n\tDo(\"x\")\n"), "RL0002", 3, "tab");
    assert_refused(&program("   X = 1\n"), "RL0007", 2, "left margin");
    assert_refused(
        &program("def t():\n    if True:\n        Do(\"a\")\n      Do(\"b\")\n"),
        "RL0008",
        5,
        "indented unlike",
    );
    assert_refused(
        &program("def t():\n    Do(\"a\")\n        Do(\"b\")\n"),
        "RL0009",
        4,
        "nothing above opens",
    );
    assert_refused(&program("def t():\n\nX = 1\n"), "RL0010", 2, "no body");
}

#[test]
fn statements_that_do_not_parse_are_reported_and_the_rest_is_read() {
    let source =
        program("def t():\n    Do(\"a\" \"b\" +)\n    Do(\"next\")\n    else:\n        pass\n");
    assert_refused(&source, "RL0019", 3, "expected a value");
    assert_refused(&source, "RL0016", 5, "else with no if");
    assert_refused(
        &program("def t():\n    Do(\"a\") Do(\"b\")\n"),
        "RL0012",
        3,
        "line goes on",
    );
    assert_refused(&program("def t(:\n    pass\n"), "RL0011", 2, "expected");
    let list_errors = common::errors(&program("def t():\n    x = (1, 2\n"));
    assert!(
        list_errors
            .iter()
            .any(|error| error.code.as_str() == "RL0011")
    );
}

#[test]
fn every_python_keyword_is_reserved() {
    assert_refused(
        &program("def t():\n    x = class\n"),
        "RL0019",
        3,
        "keyword",
    );
    let source = program("def t():\n    for = 1\n");
    assert!(!analyse(&source).list_diagnostics.is_empty());
}

#[test]
fn a_program_is_valid_python_in_its_whole_subset() {
    assert_accepted(
        &program(
            r#"
X = {"k": [1, 2.5, None, True], "t": (1,), "e": ()}
Y = [n * 2 for n in range(4) if n % 2 == 0]
Z = {n: str(n) for n in range(3)}
W = "-".join(str(n) for n in Y)
V = X["k"][1:] + [n for n in range(2)]
U = 1 if len(Y) > 1 else 2
T = not (1 < U <= 3) or "k" in X
S = -U ** 2 // 3 % 5

def t(a: int, b: str = "x", c: Optional[list[str]] = None) -> tuple[int, str]:
    first, (second, third) = a, (b, b)
    items: list[str] = []
    items.append(second or third)
    items.append(str(first))
    items[0] = b.upper()
    a += 1
    return a, b
"#,
        )
        .replace(
            "from runa import",
            "from typing import Optional\nfrom runa import",
        ),
    );
}
