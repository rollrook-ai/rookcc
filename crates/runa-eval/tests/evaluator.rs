#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{
    AgentField, BinaryOp, Builtin, CompareOp, Comparison, Constant, Conversion, DictEntry, Expr,
    FailureKind, FormatField, FormatPart, Generator, GlobalId, Keyword, Slot, Target, TypeSpec,
    UnaryOp, ValueField,
};
use runa_eval::{Budget, Evaluator, Failure, Frame, Host, Value};

struct TestHost {
    list_globals: Vec<Constant>,
}

impl Host for TestHost {
    fn global(&self, global: GlobalId) -> Option<Constant> {
        self.list_globals.get(global.0).cloned()
    }
    fn prompt(&self) -> Result<String, Failure> {
        Ok("the prompt".to_string())
    }
    fn subject(&self) -> Result<String, Failure> {
        Ok("src/a.rs".to_string())
    }
    fn error(&self) -> Result<String, Failure> {
        Ok(String::new())
    }
    fn agent(&self, field: AgentField) -> Result<String, Failure> {
        Ok(match field {
            AgentField::Model => "m".to_string(),
            AgentField::Harness => "claude".to_string(),
        })
    }
    fn job(&mut self, id: &str, field: ValueField) -> Result<Constant, Failure> {
        match (id, field) {
            ("ok", ValueField::Result) => Ok(Constant::str("done well")),
            ("bad", ValueField::Result) => Err(Failure::value_error("it broke")),
            ("bad", ValueField::Error) => Ok(Constant::str("it broke")),
            (_, ValueField::Done) => Ok(Constant::Bool { value: true }),
            _ => Ok(Constant::str("")),
        }
    }
}

fn host() -> TestHost {
    TestHost {
        list_globals: vec![Constant::List {
            list_items: vec![Constant::str("api"), Constant::str("web")],
        }],
    }
}

fn int(value: i64) -> Expr {
    Expr::constant(Constant::Int { value })
}
fn float(value: f64) -> Expr {
    Expr::constant(Constant::Float { value })
}
fn text(value: &str) -> Expr {
    Expr::constant(Constant::str(value))
}
fn none() -> Expr {
    Expr::constant(Constant::None)
}
fn boolean(value: bool) -> Expr {
    Expr::constant(Constant::Bool { value })
}
fn list(list_items: Vec<Expr>) -> Expr {
    Expr::List { list_items }
}
fn tuple(list_items: Vec<Expr>) -> Expr {
    Expr::Tuple { list_items }
}
fn dict(list_pairs: Vec<(Expr, Expr)>) -> Expr {
    Expr::Dict {
        list_entries: list_pairs
            .into_iter()
            .map(|(key, value)| DictEntry { key, value })
            .collect(),
    }
}
fn slot(index: usize) -> Expr {
    Expr::Slot { slot: Slot(index) }
}
fn target(index: usize) -> Target {
    Target::Slot { slot: Slot(index) }
}
fn binary(op: BinaryOp, left: Expr, right: Expr) -> Expr {
    Expr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
    }
}
fn compare(left: Expr, list_rest: Vec<(CompareOp, Expr)>) -> Expr {
    Expr::Compare {
        left: Box::new(left),
        list_comparisons: list_rest
            .into_iter()
            .map(|(op, right)| Comparison { op, right })
            .collect(),
    }
}
fn call(function: Builtin, list_args: Vec<Expr>) -> Expr {
    Expr::Call {
        function,
        list_args,
        list_kwargs: Vec::new(),
    }
}
fn call_kw(function: Builtin, list_args: Vec<Expr>, list_kwargs: Vec<(&str, Expr)>) -> Expr {
    Expr::Call {
        function,
        list_args,
        list_kwargs: list_kwargs
            .into_iter()
            .map(|(name, value)| Keyword {
                name: name.to_string(),
                value,
            })
            .collect(),
    }
}
fn method(receiver: Expr, name: &str, list_args: Vec<Expr>) -> Expr {
    method_kw(receiver, name, list_args, Vec::new())
}
fn method_kw(
    receiver: Expr,
    name: &str,
    list_args: Vec<Expr>,
    list_kwargs: Vec<(&str, Expr)>,
) -> Expr {
    Expr::Method {
        receiver: Box::new(receiver),
        method: name.to_string(),
        list_args,
        list_kwargs: list_kwargs
            .into_iter()
            .map(|(name, value)| Keyword {
                name: name.to_string(),
                value,
            })
            .collect(),
    }
}
fn index(value: Expr, at: Expr) -> Expr {
    Expr::Index {
        value: Box::new(value),
        index: Box::new(at),
    }
}
fn slice(value: Expr, lower: Option<i64>, upper: Option<i64>, step: Option<i64>) -> Expr {
    Expr::Slice {
        value: Box::new(value),
        lower: lower.map(|bound| Box::new(int(bound))),
        upper: upper.map(|bound| Box::new(int(bound))),
        step: step.map(|bound| Box::new(int(bound))),
    }
}
fn field(value: Expr, spec: &str) -> FormatPart {
    FormatPart::Field(FormatField {
        value,
        conversion: None,
        spec: (!spec.is_empty()).then(|| vec![FormatPart::Text(spec.to_string())]),
    })
}
fn format(list_parts: Vec<FormatPart>) -> Expr {
    Expr::Format { list_parts }
}

/// Evaluate a sequence of assignments into slots, then an expression, giving its repr.
fn run(list_assignments: Vec<(Target, Expr)>, expr: Expr) -> Result<String, Failure> {
    let mut frame = Frame::new(8);
    let mut test_host = host();
    let mut budget = Budget::new();
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    for (assigned, value) in list_assignments {
        let value = evaluator.eval(&value)?;
        evaluator.assign(&assigned, value)?;
    }
    let value = evaluator.eval(&expr)?;
    Ok(evaluator.repr_of(&value))
}

fn repr(expr: Expr) -> String {
    run(Vec::new(), expr).unwrap()
}

fn failure(expr: Expr) -> Failure {
    run(Vec::new(), expr).unwrap_err()
}

#[test]
fn floor_division_and_modulo_take_the_divisors_sign() {
    let list_cases = [
        (7, 2, "3", "1"),
        (-7, 2, "-4", "1"),
        (7, -2, "-4", "-1"),
        (-7, -2, "3", "-1"),
        (6, 3, "2", "0"),
    ];
    for (a, b, quotient, remainder) in list_cases {
        assert_eq!(repr(binary(BinaryOp::FloorDiv, int(a), int(b))), quotient);
        assert_eq!(repr(binary(BinaryOp::Mod, int(a), int(b))), remainder);
    }
    assert_eq!(
        repr(binary(BinaryOp::FloorDiv, float(-7.0), int(2))),
        "-4.0"
    );
    assert_eq!(repr(binary(BinaryOp::Mod, float(-7.5), int(2))), "0.5");
    assert_eq!(repr(binary(BinaryOp::Mod, float(7.5), int(-2))), "-0.5");
    assert_eq!(repr(binary(BinaryOp::Div, int(7), int(2))), "3.5");
    assert_eq!(repr(binary(BinaryOp::Div, int(6), int(3))), "2.0");
    assert_eq!(repr(binary(BinaryOp::Pow, int(2), int(10))), "1024");
    assert_eq!(repr(binary(BinaryOp::Pow, int(2), int(-1))), "0.5");
    assert_eq!(repr(binary(BinaryOp::Add, boolean(true), int(1))), "2");
    assert_eq!(
        repr(binary(BinaryOp::Mul, float(0.1), int(3))),
        "0.30000000000000004"
    );
    let zero = failure(binary(BinaryOp::FloorDiv, int(1), int(0)));
    assert_eq!(zero.kind, FailureKind::ZeroDivisionError);
    assert_eq!(zero.message, "integer division or modulo by zero");
    assert_eq!(
        failure(binary(BinaryOp::Div, int(1), int(0))).message,
        "division by zero"
    );
    assert_eq!(
        failure(binary(BinaryOp::Mod, float(1.0), int(0))).message,
        "float modulo"
    );
    assert_eq!(
        failure(binary(BinaryOp::Pow, int(0), int(-1))).kind,
        FailureKind::ZeroDivisionError
    );
}

#[test]
fn integers_past_64_bits_raise_value_error() {
    let overflow = failure(binary(BinaryOp::Mul, int(i64::MAX), int(2)));
    assert_eq!(overflow.kind, FailureKind::ValueError);
    assert_eq!(overflow.message, "integer overflow");
    assert_eq!(
        failure(binary(BinaryOp::Pow, int(10), int(19))).kind,
        FailureKind::ValueError
    );
    assert_eq!(
        failure(Expr::Unary {
            op: UnaryOp::Neg,
            operand: Box::new(int(i64::MIN)),
        })
        .kind,
        FailureKind::ValueError
    );
}

#[test]
fn concatenation_repetition_and_type_errors() {
    assert_eq!(repr(binary(BinaryOp::Add, text("a"), text("b"))), "'ab'");
    assert_eq!(repr(binary(BinaryOp::Mul, text("ab"), int(3))), "'ababab'");
    assert_eq!(repr(binary(BinaryOp::Mul, int(-1), text("ab"))), "''");
    assert_eq!(
        repr(binary(
            BinaryOp::Add,
            list(vec![int(1)]),
            list(vec![int(2)])
        )),
        "[1, 2]"
    );
    assert_eq!(
        repr(binary(BinaryOp::Mul, tuple(vec![int(1)]), int(2))),
        "(1, 1)"
    );
    let wrong = failure(binary(BinaryOp::Add, text("a"), int(1)));
    assert_eq!(wrong.kind, FailureKind::TypeError);
    assert_eq!(
        wrong.message,
        "can only concatenate str (not \"int\") to str"
    );
    assert_eq!(
        failure(binary(BinaryOp::Sub, text("a"), int(1))).message,
        "unsupported operand type(s) for -: 'str' and 'int'"
    );
}

#[test]
fn comparisons_chain_and_compare_as_python_does() {
    assert_eq!(
        repr(compare(
            int(0),
            vec![(CompareOp::Lt, int(3)), (CompareOp::Le, int(3))]
        )),
        "True"
    );
    assert_eq!(
        repr(compare(
            int(0),
            vec![(CompareOp::Lt, int(3)), (CompareOp::Lt, int(3))]
        )),
        "False"
    );
    assert_eq!(
        repr(compare(text("32"), vec![(CompareOp::Eq, int(32))])),
        "False"
    );
    assert_eq!(
        repr(compare(int(1), vec![(CompareOp::Eq, float(1.0))])),
        "True"
    );
    assert_eq!(
        repr(compare(boolean(true), vec![(CompareOp::Eq, int(1))])),
        "True"
    );
    assert_eq!(
        repr(compare(text("abc"), vec![(CompareOp::Lt, text("abd"))])),
        "True"
    );
    assert_eq!(
        repr(compare(
            list(vec![int(1), int(2)]),
            vec![(CompareOp::Lt, list(vec![int(1), int(3)]))]
        )),
        "True"
    );
    assert_eq!(
        repr(compare(
            tuple(vec![int(1)]),
            vec![(CompareOp::Lt, tuple(vec![int(1), int(0)]))]
        )),
        "True"
    );
    assert_eq!(
        repr(compare(float(f64::NAN), vec![(CompareOp::Lt, int(1))])),
        "False"
    );
    assert_eq!(
        failure(compare(text("a"), vec![(CompareOp::Lt, int(1))])).message,
        "'<' not supported between instances of 'str' and 'int'"
    );
    assert_eq!(
        repr(compare(text("ell"), vec![(CompareOp::In, text("hello"))])),
        "True"
    );
    assert_eq!(
        repr(compare(
            text("ell"),
            vec![(CompareOp::In, list(vec![text("hello")]))]
        )),
        "False"
    );
    assert_eq!(
        repr(compare(
            int(2),
            vec![(CompareOp::In, dict(vec![(int(2), none())]))]
        )),
        "True"
    );
    assert_eq!(
        repr(compare(
            int(4),
            vec![(
                CompareOp::In,
                call(Builtin::Range, vec![int(0), int(10), int(2)])
            )]
        )),
        "True"
    );
    assert_eq!(repr(compare(none(), vec![(CompareOp::Is, none())])), "True");
    assert_eq!(
        repr(compare(int(0), vec![(CompareOp::IsNot, none())])),
        "True"
    );
    assert_eq!(
        repr(Expr::And {
            list_operands: vec![int(1), text(""), int(3)],
        }),
        "''"
    );
    assert_eq!(
        repr(Expr::Or {
            list_operands: vec![int(0), text("x")],
        }),
        "'x'"
    );
}

#[test]
fn negative_indices_and_index_errors() {
    let items = list(vec![int(10), int(20), int(30)]);
    assert_eq!(repr(index(items.clone(), int(-1))), "30");
    assert_eq!(repr(index(text("hello"), int(-2))), "'l'");
    assert_eq!(repr(index(tuple(vec![int(1), int(2)]), int(0))), "1");
    let out = failure(index(items.clone(), int(3)));
    assert_eq!(out.kind, FailureKind::IndexError);
    assert_eq!(out.message, "list index out of range");
    assert_eq!(
        failure(index(text("ab"), int(-3))).message,
        "string index out of range"
    );
    let missing = failure(index(dict(vec![(text("a"), int(1))]), text("b")));
    assert_eq!(missing.kind, FailureKind::KeyError);
    assert_eq!(missing.message, "'b'");
    assert_eq!(
        failure(index(items, text("a"))).message,
        "list indices must be integers or slices, not str"
    );
}

#[test]
fn slices_follow_pythons_bounds() {
    let digits = text("0123456789");
    let list_cases = [
        ((Some(2), Some(5), None), "'234'"),
        ((None, None, Some(-1)), "'9876543210'"),
        ((Some(-3), None, None), "'789'"),
        ((None, Some(-7), None), "'012'"),
        ((Some(8), Some(2), Some(-2)), "'864'"),
        ((None, None, Some(3)), "'0369'"),
        ((Some(100), None, None), "''"),
        ((Some(-100), Some(2), None), "'01'"),
        ((Some(5), None, Some(-1)), "'543210'"),
        ((None, Some(-100), Some(-1)), "'9876543210'"),
    ];
    for ((lower, upper, step), expected) in list_cases {
        assert_eq!(repr(slice(digits.clone(), lower, upper, step)), expected);
    }
    let items = list(vec![int(1), int(2), int(3), int(4)]);
    assert_eq!(repr(slice(items.clone(), Some(1), None, None)), "[2, 3, 4]");
    assert_eq!(repr(slice(items.clone(), None, None, Some(-2))), "[4, 2]");
    assert_eq!(
        repr(slice(tuple(vec![int(1), int(2)]), None, Some(1), None)),
        "(1,)"
    );
    let zero = failure(slice(items, None, None, Some(0)));
    assert_eq!(zero.kind, FailureKind::ValueError);
    assert_eq!(zero.message, "slice step cannot be zero");
}

#[test]
fn round_rounds_half_to_even() {
    assert_eq!(repr(call(Builtin::Round, vec![float(2.5)])), "2");
    assert_eq!(repr(call(Builtin::Round, vec![float(3.5)])), "4");
    assert_eq!(repr(call(Builtin::Round, vec![float(-2.5)])), "-2");
    assert_eq!(
        repr(call(Builtin::Round, vec![float(0.125), int(2)])),
        "0.12"
    );
    assert_eq!(
        repr(call(Builtin::Round, vec![float(2.675), int(2)])),
        "2.67"
    );
    assert_eq!(repr(call(Builtin::Round, vec![float(1.5), int(0)])), "2.0");
    assert_eq!(repr(call(Builtin::Round, vec![int(1250), int(-2)])), "1200");
    assert_eq!(repr(call(Builtin::Round, vec![int(1350), int(-2)])), "1400");
    assert_eq!(repr(call(Builtin::Round, vec![int(7), int(2)])), "7");
    assert_eq!(
        repr(call(Builtin::Round, vec![float(1234.5), int(-1)])),
        "1230.0"
    );
    assert_eq!(
        failure(call(Builtin::Round, vec![float(f64::NAN)])).kind,
        FailureKind::ValueError
    );
}

#[test]
fn str_and_repr_of_values_are_pythons() {
    let list_cases = [
        (float(0.1), "0.1"),
        (float(1e16), "1e+16"),
        (float(1e-5), "1e-05"),
        (float(123456789012345680.0), "1.2345678901234568e+17"),
        (float(-0.0), "-0.0"),
        (float(3.0), "3.0"),
        (float(f64::INFINITY), "inf"),
        (float(f64::NAN), "nan"),
        (float(2.5e-7), "2.5e-07"),
        (none(), "None"),
        (boolean(true), "True"),
    ];
    for (value, expected) in list_cases {
        assert_eq!(
            repr(call(Builtin::Str, vec![value])),
            format!("'{expected}'")
        );
    }
    assert_eq!(repr(text("it's")), "\"it's\"");
    assert_eq!(repr(text("a'b\"c\n")), "'a\\'b\"c\\n'");
    assert_eq!(repr(tuple(vec![int(1)])), "(1,)");
    assert_eq!(repr(tuple(Vec::new())), "()");
    assert_eq!(
        repr(dict(vec![(text("a"), list(vec![int(1), none()]))])),
        "{'a': [1, None]}"
    );
    assert_eq!(repr(call(Builtin::Repr, vec![text("x")])), "\"'x'\"");
    assert_eq!(
        repr(call(Builtin::Str, vec![list(vec![text("a")])])),
        "\"['a']\""
    );
}

#[test]
fn dicts_keep_insertion_order() {
    let assignments = vec![
        (
            target(0),
            dict(vec![
                (text("b"), int(1)),
                (text("a"), int(2)),
                (text("c"), int(3)),
            ]),
        ),
        (
            Target::Index {
                value: slot(0),
                index: text("b"),
            },
            int(10),
        ),
        (target(1), method(slot(0), "pop", vec![text("a")])),
        (
            Target::Index {
                value: slot(0),
                index: text("a"),
            },
            int(4),
        ),
        (
            target(2),
            method(
                slot(0),
                "update",
                vec![dict(vec![(text("c"), int(30)), (text("d"), int(5))])],
            ),
        ),
    ];
    assert_eq!(
        run(assignments, slot(0)).unwrap(),
        "{'b': 10, 'c': 30, 'a': 4, 'd': 5}"
    );
    assert_eq!(
        repr(dict(vec![
            (int(1), text("a")),
            (boolean(true), text("b")),
            (float(1.0), text("c"))
        ])),
        "{1: 'c'}"
    );
    assert_eq!(
        repr(method(
            dict(vec![(text("x"), int(1)), (text("y"), int(2))]),
            "items",
            vec![]
        )),
        "[('x', 1), ('y', 2)]"
    );
    assert_eq!(
        failure(dict(vec![(list(vec![]), int(1))])).message,
        "unhashable type: 'list'"
    );
}

#[test]
fn str_methods_behave_as_pythons() {
    let s = |value: &str| text(value);
    assert_eq!(
        repr(method(s("  a  b\tc \n"), "split", vec![])),
        "['a', 'b', 'c']"
    );
    assert_eq!(
        repr(method(s("a,b,,c"), "split", vec![s(",")])),
        "['a', 'b', '', 'c']"
    );
    assert_eq!(
        repr(method(s("a b c d"), "split", vec![none(), int(2)])),
        "['a', 'b', 'c d']"
    );
    assert_eq!(
        repr(method(s("  a b c  "), "split", vec![none(), int(1)])),
        "['a', 'b c  ']"
    );
    assert_eq!(
        repr(method(s("a b c d"), "rsplit", vec![none(), int(1)])),
        "['a b c', 'd']"
    );
    assert_eq!(
        repr(method(s("  a b c  "), "rsplit", vec![none(), int(1)])),
        "['  a b', 'c']"
    );
    assert_eq!(
        repr(method(s("a-b-c"), "rsplit", vec![s("-"), int(1)])),
        "['a-b', 'c']"
    );
    assert_eq!(repr(method(s(""), "split", vec![])), "[]");
    assert_eq!(repr(method(s(""), "split", vec![s(",")])), "['']");
    assert_eq!(
        failure(method(s("a"), "split", vec![s("")])).message,
        "empty separator"
    );
    assert_eq!(
        repr(method(s("a\nb\r\nc\n"), "splitlines", vec![])),
        "['a', 'b', 'c']"
    );
    assert_eq!(
        repr(method_kw(
            s("a\nb"),
            "splitlines",
            vec![],
            vec![("keepends", boolean(true))]
        )),
        "['a\\n', 'b']"
    );
    assert_eq!(
        repr(method(s("-"), "join", vec![list(vec![s("a"), s("b")])])),
        "'a-b'"
    );
    assert_eq!(
        failure(method(s("-"), "join", vec![list(vec![int(1)])])).message,
        "sequence item 0: expected str instance, int found"
    );
    assert_eq!(repr(method(s("xxhixx"), "strip", vec![s("x")])), "'hi'");
    assert_eq!(repr(method(s("  hi "), "lstrip", vec![])), "'hi '");
    assert_eq!(repr(method(s("hi!?"), "rstrip", vec![s("?!")])), "'hi'");
    assert_eq!(repr(method(s("HeLLo"), "lower", vec![])), "'hello'");
    assert_eq!(repr(method(s("hello"), "upper", vec![])), "'HELLO'");
    assert_eq!(
        repr(method(s("they're bill's 2nd"), "title", vec![])),
        "\"They'Re Bill'S 2Nd\""
    );
    assert_eq!(
        repr(method(
            s("research/x"),
            "startswith",
            vec![tuple(vec![s("data/"), s("research/")])]
        )),
        "True"
    );
    assert_eq!(
        repr(method(s("abc"), "startswith", vec![s("b"), int(1)])),
        "True"
    );
    assert_eq!(repr(method(s("a.py"), "endswith", vec![s(".rs")])), "False");
    assert_eq!(
        repr(method(s("aaaa"), "replace", vec![s("a"), s("b"), int(2)])),
        "'bbaa'"
    );
    assert_eq!(
        repr(method(s("ab"), "replace", vec![s(""), s("-")])),
        "'-a-b-'"
    );
    assert_eq!(repr(method(s("hello"), "find", vec![s("l")])), "2");
    assert_eq!(repr(method(s("hello"), "find", vec![s("z")])), "-1");
    assert_eq!(repr(method(s("hello"), "find", vec![s("l"), int(3)])), "3");
    assert_eq!(repr(method(s("banana"), "count", vec![s("an")])), "2");
    assert_eq!(repr(method(s("ab"), "count", vec![s("")])), "3");
    assert_eq!(
        repr(method_kw(
            s("{} {0} {name!r} {:>4}"),
            "format",
            vec![s("a"), int(7)],
            vec![("name", s("n"))]
        )),
        "\"a a 'n'    7\""
    );
    assert_eq!(repr(method(s("{{x}}"), "format", vec![])), "'{x}'");
    assert_eq!(
        repr(method(s("v1.2"), "removeprefix", vec![s("v")])),
        "'1.2'"
    );
    assert_eq!(
        repr(method(s("a.runa"), "removesuffix", vec![s(".runa")])),
        "'a'"
    );
    assert_eq!(repr(method(s("123"), "isdigit", vec![])), "True");
    assert_eq!(repr(method(s("12a"), "isdigit", vec![])), "False");
    assert_eq!(repr(method(s(""), "isdigit", vec![])), "False");
    let unknown = failure(method(s("a"), "capitalize", vec![]));
    assert_eq!(unknown.kind, FailureKind::TypeError);
    assert!(unknown.message.contains("capitalize"));
}

#[test]
fn list_methods_change_the_list_in_place() {
    let assignments = vec![
        (target(0), list(vec![int(3), int(1), int(2)])),
        (target(1), method(slot(0), "append", vec![int(5)])),
        (
            target(1),
            method(slot(0), "extend", vec![tuple(vec![int(0), int(1)])]),
        ),
        (target(1), method(slot(0), "insert", vec![int(-1), int(9)])),
        (target(2), method(slot(0), "pop", vec![])),
        (target(3), method(slot(0), "pop", vec![int(0)])),
        (target(1), method(slot(0), "remove", vec![int(1)])),
    ];
    assert_eq!(run(assignments.clone(), slot(0)).unwrap(), "[2, 5, 0, 9]");
    assert_eq!(run(assignments.clone(), slot(2)).unwrap(), "1");
    assert_eq!(run(assignments.clone(), slot(3)).unwrap(), "3");
    assert_eq!(
        run(assignments.clone(), method(slot(0), "index", vec![int(0)])).unwrap(),
        "2"
    );
    assert_eq!(
        run(assignments.clone(), method(slot(0), "count", vec![int(9)])).unwrap(),
        "1"
    );
    let mut sorted = assignments.clone();
    sorted.push((
        target(1),
        method_kw(slot(0), "sort", vec![], vec![("reverse", boolean(true))]),
    ));
    assert_eq!(run(sorted, slot(0)).unwrap(), "[9, 5, 2, 0]");
    let mut copied = assignments.clone();
    copied.push((target(4), method(slot(0), "copy", vec![])));
    copied.push((target(1), method(slot(0), "reverse", vec![])));
    assert_eq!(run(copied.clone(), slot(0)).unwrap(), "[9, 0, 5, 2]");
    assert_eq!(run(copied, slot(4)).unwrap(), "[2, 5, 0, 9]");
    let mut cleared = assignments;
    cleared.push((target(1), method(slot(0), "clear", vec![])));
    assert_eq!(run(cleared, slot(0)).unwrap(), "[]");
    assert_eq!(
        failure(method(list(vec![]), "remove", vec![int(1)])).message,
        "list.remove(x): x not in list"
    );
    assert_eq!(
        failure(method(list(vec![]), "pop", vec![])).message,
        "pop from empty list"
    );
}

#[test]
fn dict_methods_behave_as_pythons() {
    let d = || dict(vec![(text("a"), int(1)), (text("b"), int(2))]);
    assert_eq!(repr(method(d(), "get", vec![text("a")])), "1");
    assert_eq!(repr(method(d(), "get", vec![text("z")])), "None");
    assert_eq!(repr(method(d(), "get", vec![text("z"), int(0)])), "0");
    assert_eq!(repr(method(d(), "keys", vec![])), "['a', 'b']");
    assert_eq!(repr(method(d(), "values", vec![])), "[1, 2]");
    assert_eq!(repr(method(d(), "pop", vec![text("z"), int(9)])), "9");
    assert_eq!(failure(method(d(), "pop", vec![text("z")])).message, "'z'");
    let assignments = vec![
        (target(0), d()),
        (
            target(1),
            method(slot(0), "setdefault", vec![text("c"), list(vec![])]),
        ),
        (
            target(2),
            method(slot(0), "setdefault", vec![text("a"), int(5)]),
        ),
        (
            target(3),
            method_kw(slot(0), "update", vec![], vec![("e", int(7))]),
        ),
        (target(4), method(slot(0), "copy", vec![])),
        (target(3), method(slot(0), "clear", vec![])),
    ];
    assert_eq!(run(assignments.clone(), slot(2)).unwrap(), "1");
    assert_eq!(run(assignments.clone(), slot(0)).unwrap(), "{}");
    assert_eq!(
        run(assignments, slot(4)).unwrap(),
        "{'a': 1, 'b': 2, 'c': [], 'e': 7}"
    );
}

#[test]
fn builtins_behave_as_pythons() {
    assert_eq!(repr(call(Builtin::Len, vec![text("héllo")])), "5");
    assert_eq!(
        repr(call(
            Builtin::List,
            vec![call(Builtin::Range, vec![int(5), int(0), int(-2)])]
        )),
        "[5, 3, 1]"
    );
    assert_eq!(
        repr(call(
            Builtin::Len,
            vec![call(Builtin::Range, vec![int(0), int(10), int(3)])]
        )),
        "4"
    );
    assert_eq!(repr(call(Builtin::Int, vec![text(" -1_000 ")])), "-1000");
    assert_eq!(repr(call(Builtin::Int, vec![text("ff"), int(16)])), "255");
    assert_eq!(repr(call(Builtin::Int, vec![text("0x1f"), int(0)])), "31");
    assert_eq!(repr(call(Builtin::Int, vec![float(-3.9)])), "-3");
    assert_eq!(repr(call(Builtin::Int, vec![boolean(true)])), "1");
    let bad = failure(call(Builtin::Int, vec![text("3 apples")]));
    assert_eq!(bad.kind, FailureKind::ValueError);
    assert_eq!(
        bad.message,
        "invalid literal for int() with base 10: '3 apples'"
    );
    assert_eq!(repr(call(Builtin::Float, vec![text(" 1e3 ")])), "1000.0");
    assert_eq!(repr(call(Builtin::Float, vec![text("-inf")])), "-inf");
    assert_eq!(repr(call(Builtin::Float, vec![text("nan")])), "nan");
    assert_eq!(
        failure(call(Builtin::Float, vec![text("x")])).message,
        "could not convert string to float: 'x'"
    );
    assert_eq!(repr(call(Builtin::Bool, vec![list(vec![])])), "False");
    assert_eq!(repr(call(Builtin::Tuple, vec![text("ab")])), "('a', 'b')");
    assert_eq!(
        repr(call_kw(
            Builtin::Dict,
            vec![list(vec![tuple(vec![text("a"), int(1)])])],
            vec![("b", int(2))]
        )),
        "{'a': 1, 'b': 2}"
    );
    assert_eq!(
        repr(call_kw(
            Builtin::Enumerate,
            vec![list(vec![text("x"), text("y")])],
            vec![("start", int(1))]
        )),
        "[(1, 'x'), (2, 'y')]"
    );
    assert_eq!(
        repr(call(
            Builtin::Zip,
            vec![list(vec![int(1), int(2), int(3)]), text("ab")]
        )),
        "[(1, 'a'), (2, 'b')]"
    );
    assert_eq!(
        failure(call_kw(
            Builtin::Zip,
            vec![list(vec![int(1)]), list(vec![])],
            vec![("strict", boolean(true))]
        ))
        .kind,
        FailureKind::ValueError
    );
    assert_eq!(repr(call(Builtin::Max, vec![int(3), int(7), int(5)])), "7");
    assert_eq!(
        repr(call(Builtin::Min, vec![list(vec![text("b"), text("a")])])),
        "'a'"
    );
    assert_eq!(
        repr(call_kw(
            Builtin::Max,
            vec![list(vec![])],
            vec![("default", int(0))]
        )),
        "0"
    );
    assert_eq!(
        failure(call(Builtin::Max, vec![list(vec![])])).message,
        "max() arg is an empty sequence"
    );
    assert_eq!(
        repr(call(Builtin::Sum, vec![list(vec![int(1), float(0.5)])])),
        "1.5"
    );
    assert_eq!(
        repr(call(Builtin::Sum, vec![list(vec![int(1)]), int(10)])),
        "11"
    );
    assert_eq!(
        repr(call(
            Builtin::Sorted,
            vec![list(vec![
                tuple(vec![int(2), text("b")]),
                tuple(vec![int(1), text("z")]),
                tuple(vec![int(2), text("a")])
            ])]
        )),
        "[(1, 'z'), (2, 'a'), (2, 'b')]"
    );
    assert_eq!(
        repr(call_kw(
            Builtin::Sorted,
            vec![text("bca")],
            vec![("reverse", boolean(true))]
        )),
        "['c', 'b', 'a']"
    );
    assert_eq!(
        failure(call(Builtin::Sorted, vec![list(vec![int(1), text("a")])])).kind,
        FailureKind::TypeError
    );
    assert_eq!(
        repr(call(Builtin::Reversed, vec![tuple(vec![int(1), int(2)])])),
        "[2, 1]"
    );
    assert_eq!(
        repr(call(Builtin::Any, vec![list(vec![int(0), text("x")])])),
        "True"
    );
    assert_eq!(repr(call(Builtin::All, vec![list(vec![])])), "True");
    assert_eq!(
        repr(call(Builtin::All, vec![list(vec![int(1), int(0)])])),
        "False"
    );
    assert_eq!(repr(call(Builtin::Abs, vec![float(-2.5)])), "2.5");
    assert_eq!(
        repr(call(Builtin::KeyError, vec![text("k")])),
        "KeyError(\"'k'\")"
    );
    assert_eq!(
        repr(call(Builtin::ValueError, vec![text("bad")])),
        "ValueError('bad')"
    );
    assert_eq!(
        repr(call(
            Builtin::Str,
            vec![call(Builtin::Failure, vec![text("why")])]
        )),
        "'why'"
    );
}

#[test]
fn isinstance_and_annotations_check_types() {
    let isinstance = |value: Expr, list_types: Vec<TypeSpec>| {
        repr(Expr::Isinstance {
            value: Box::new(value),
            list_types,
        })
    };
    assert_eq!(isinstance(boolean(true), vec![TypeSpec::Int]), "True");
    assert_eq!(isinstance(int(1), vec![TypeSpec::Float]), "False");
    assert_eq!(
        isinstance(text("a"), vec![TypeSpec::Int, TypeSpec::Str]),
        "True"
    );
    let mut frame = Frame::new(1);
    let mut test_host = host();
    let mut budget = Budget::new();
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    let strings = evaluator.eval(&list(vec![text("a"), text("b")])).unwrap();
    let list_of_str = TypeSpec::List {
        item: Box::new(TypeSpec::Str),
    };
    assert!(evaluator.check_type(&strings, &list_of_str));
    let mixed = evaluator.eval(&list(vec![text("a"), int(1)])).unwrap();
    assert!(!evaluator.check_type(&mixed, &list_of_str));
    assert!(evaluator.check_type(&Value::int(3), &TypeSpec::Float));
    let literal = TypeSpec::Literal {
        list_values: vec![Constant::str("dropped"), Constant::str("kept")],
    };
    assert!(evaluator.check_type(&Value::str("kept"), &literal));
    assert!(!evaluator.check_type(&Value::str("other"), &literal));
    let optional = TypeSpec::Union {
        list_options: vec![TypeSpec::Window, TypeSpec::None],
    };
    assert!(evaluator.check_type(&Value::None, &optional));
    assert!(!evaluator.check_type(&Value::int(1), &optional));
}

#[test]
fn run_arguments_parse_by_their_annotation() {
    type E<'a> = Evaluator<'a, TestHost>;
    assert_eq!(
        E::parse_argument("32", &TypeSpec::Int).unwrap(),
        Constant::Int { value: 32 }
    );
    assert!(E::parse_argument("three", &TypeSpec::Int).is_err());
    assert_eq!(
        E::parse_argument("0.5", &TypeSpec::Float).unwrap(),
        Constant::Float { value: 0.5 }
    );
    assert_eq!(
        E::parse_argument("yes", &TypeSpec::Bool).unwrap(),
        Constant::Bool { value: true }
    );
    assert_eq!(
        E::parse_argument("False", &TypeSpec::Bool).unwrap(),
        Constant::Bool { value: false }
    );
    assert_eq!(
        E::parse_argument(" x ", &TypeSpec::Str).unwrap(),
        Constant::str(" x ")
    );
    assert_eq!(
        E::parse_argument(
            "[\"a\", \"b\"]",
            &TypeSpec::List {
                item: Box::new(TypeSpec::Str)
            }
        )
        .unwrap(),
        Constant::List {
            list_items: vec![Constant::str("a"), Constant::str("b")],
        }
    );
    assert!(
        E::parse_argument(
            "[1]",
            &TypeSpec::List {
                item: Box::new(TypeSpec::Str)
            }
        )
        .is_err()
    );
    assert_eq!(
        E::parse_argument(
            "{\"lint\": 1}",
            &TypeSpec::Dict {
                key: Box::new(TypeSpec::Str),
                value: Box::new(TypeSpec::Int),
            }
        )
        .unwrap(),
        Constant::Dict {
            list_entries: vec![(Constant::str("lint"), Constant::Int { value: 1 })],
        }
    );
    let optional_int = TypeSpec::Union {
        list_options: vec![TypeSpec::Int, TypeSpec::None],
    };
    assert_eq!(
        E::parse_argument("", &optional_int).unwrap(),
        Constant::None
    );
    let literal = TypeSpec::Literal {
        list_values: vec![Constant::str("a"), Constant::Int { value: 2 }],
    };
    assert_eq!(
        E::parse_argument("2", &literal).unwrap(),
        Constant::Int { value: 2 }
    );
    assert!(E::parse_argument("b", &literal).is_err());
}

#[test]
fn comprehensions_walk_nested_generators() {
    let squares = Expr::ListComp {
        element: Box::new(binary(BinaryOp::Mul, slot(0), slot(0))),
        list_generators: vec![Generator {
            target: target(0),
            iterable: call(Builtin::Range, vec![int(6)]),
            list_conditions: vec![compare(
                binary(BinaryOp::Mod, slot(0), int(2)),
                vec![(CompareOp::Eq, int(0))],
            )],
        }],
    };
    assert_eq!(repr(squares), "[0, 4, 16]");
    let pairs = Expr::ListComp {
        element: Box::new(tuple(vec![slot(0), slot(1)])),
        list_generators: vec![
            Generator {
                target: target(0),
                iterable: list(vec![int(1), int(2)]),
                list_conditions: vec![],
            },
            Generator {
                target: target(1),
                iterable: call(Builtin::Range, vec![slot(0)]),
                list_conditions: vec![],
            },
        ],
    };
    assert_eq!(repr(pairs), "[(1, 0), (2, 0), (2, 1)]");
    let inverted = Expr::DictComp {
        key: Box::new(slot(1)),
        value: Box::new(slot(0)),
        list_generators: vec![Generator {
            target: Target::Unpack {
                list_targets: vec![target(0), target(1)],
            },
            iterable: method(
                dict(vec![(text("a"), int(1)), (text("b"), int(2))]),
                "items",
                vec![],
            ),
            list_conditions: vec![],
        }],
    };
    assert_eq!(repr(inverted), "{1: 'a', 2: 'b'}");
    let joined = method(
        text(", "),
        "join",
        vec![Expr::ListComp {
            element: Box::new(format(vec![
                FormatPart::Text("research/".to_string()),
                field(slot(0), ""),
                FormatPart::Text(".json".to_string()),
            ])),
            list_generators: vec![Generator {
                target: target(0),
                iterable: Expr::Global {
                    global: GlobalId(0),
                },
                list_conditions: vec![],
            }],
        }],
    );
    assert_eq!(repr(joined), "'research/api.json, research/web.json'");
}

#[test]
fn format_specs_and_conversions_show_values() {
    let list_cases = [
        (field(float(0.256), ".1%"), "25.6%"),
        (field(int(1234), ">8,"), "   1,234"),
        (field(float(1.23456), "08.3f"), "0001.235"),
        (field(int(255), "#x"), "0xff"),
        (field(text("hi"), "^10"), "    hi    "),
        (field(float(12345.678), "e"), "1.234568e+04"),
        (field(float(12345.678), "g"), "12345.7"),
        (field(int(1000000), "_d"), "1_000_000"),
        (field(none(), ""), ""),
        (field(boolean(true), ""), "True"),
        (field(float(0.5), ""), "0.5"),
    ];
    for (part, expected) in list_cases {
        assert_eq!(repr(format(vec![part])), format!("'{expected}'"));
    }
    let nested = FormatPart::Field(FormatField {
        value: float(2.0 / 3.0),
        conversion: None,
        spec: Some(vec![
            FormatPart::Text(".".to_string()),
            field(int(2), ""),
            FormatPart::Text("f".to_string()),
        ]),
    });
    assert_eq!(repr(format(vec![nested])), "'0.67'");
    let converted = FormatPart::Field(FormatField {
        value: list(vec![text("id"), text("date")]),
        conversion: Some(Conversion::R),
        spec: None,
    });
    assert_eq!(
        repr(format(vec![
            FormatPart::Text("need = ".to_string()),
            converted
        ])),
        "\"need = ['id', 'date']\""
    );
    assert_eq!(
        repr(format(vec![
            field(Expr::Prompt, ""),
            FormatPart::Text("/".to_string()),
            field(
                Expr::Agent {
                    field: AgentField::Harness
                },
                ""
            )
        ])),
        "'the prompt/claude'"
    );
    assert_eq!(
        failure(format(vec![field(list(vec![]), ">3")])).kind,
        FailureKind::TypeError
    );
}

#[test]
fn shown_values_name_skills_jobs_and_windows() {
    let mut frame = Frame::new(1);
    let mut test_host = host();
    let mut budget = Budget::new();
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    assert_eq!(evaluator.show(&Value::None).unwrap(), "");
    assert_eq!(evaluator.str_of(&Value::None), "None");
    let skill = Value::Skill {
        name: "frontend-design".to_string(),
        path: "skills/frontend-design".to_string(),
    };
    assert_eq!(evaluator.show(&skill).unwrap(), "the skill frontend-design");
    let job = Value::Job {
        id: "ok".to_string(),
    };
    assert_eq!(evaluator.show(&job).unwrap(), "done well");
    let window = Value::Window {
        id: "1".to_string(),
        app: "Mail".to_string(),
        title: "Inbox".to_string(),
    };
    assert_eq!(evaluator.show(&window).unwrap(), "the window Inbox of Mail");
    let failed = evaluator
        .eval(&Expr::Field {
            value: Box::new(Expr::constant(Constant::Job {
                id: "bad".to_string(),
            })),
            field: ValueField::Result,
        })
        .unwrap_err();
    assert_eq!(failed.message, "it broke");
    let error = evaluator
        .eval(&Expr::Field {
            value: Box::new(Expr::constant(Constant::Job {
                id: "bad".to_string(),
            })),
            field: ValueField::Error,
        })
        .unwrap();
    assert_eq!(error, Value::str("it broke"));
    let out = evaluator
        .eval(&Expr::Field {
            value: Box::new(Expr::constant(Constant::ShResult {
                ok: false,
                out: "no".to_string(),
                code: 2,
            })),
            field: ValueField::Code,
        })
        .unwrap();
    assert_eq!(out, Value::int(2));
    assert!(!evaluator.truth(&Value::ShResult {
        ok: false,
        out: String::new(),
        code: 1,
    }));
}

#[test]
fn the_step_budget_and_size_limits_bound_the_work() {
    let huge = Expr::ListComp {
        element: Box::new(slot(0)),
        list_generators: vec![Generator {
            target: target(0),
            iterable: call(Builtin::Range, vec![int(2_000_000)]),
            list_conditions: vec![],
        }],
    };
    let past = failure(huge);
    assert_eq!(past.kind, FailureKind::Failure);
    let long = failure(call(
        Builtin::List,
        vec![call(Builtin::Range, vec![int(200_000)])],
    ));
    assert_eq!(long.kind, FailureKind::Failure);
    assert!(long.message.contains("100000"));
    let wide = failure(binary(BinaryOp::Mul, text("0123456789"), int(2_000_000)));
    assert_eq!(wide.kind, FailureKind::Failure);
    let mut frame = Frame::new(1);
    let mut test_host = host();
    let mut budget = Budget::with_steps(10);
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    let spent = evaluator
        .eval(&call(
            Builtin::Sum,
            vec![call(Builtin::Range, vec![int(100)])],
        ))
        .unwrap_err();
    assert_eq!(spent.message, Failure::FAILURE_STEPS);
    budget.reset();
    assert_eq!(budget.steps_left(), Budget::BUDGET_STEPS);
}

#[test]
fn assignment_shares_within_a_frame_and_constants_copy() {
    let assignments = vec![
        (target(0), list(vec![int(1)])),
        (target(1), slot(0)),
        (target(2), method(slot(1), "append", vec![int(2)])),
    ];
    assert_eq!(run(assignments, slot(0)).unwrap(), "[1, 2]");
    let mut frame = Frame::new(2);
    let mut test_host = host();
    let mut budget = Budget::new();
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    let nested = evaluator
        .eval(&dict(vec![(
            text("xs"),
            list(vec![int(1), tuple(vec![text("a"), none()])]),
        )]))
        .unwrap();
    let constant = evaluator.to_constant(&nested);
    let copy = evaluator.from_constant(&constant);
    assert_eq!(evaluator.to_constant(&copy), constant);
    assert_ne!(copy, nested);
    let mut callee = Frame::new(0);
    let mut callee_evaluator = Evaluator::new(&mut callee, &mut test_host, &mut budget);
    let received = callee_evaluator.from_constant(&constant);
    assert_eq!(
        callee_evaluator.repr_of(&received),
        "{'xs': [1, ('a', None)]}"
    );
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    let global = Expr::Global {
        global: GlobalId(0),
    };
    let copied = evaluator_eval(&mut evaluator, &global);
    evaluator.assign(&target(0), copied).unwrap();
    evaluator
        .eval(&method(slot(0), "append", vec![text("x")]))
        .unwrap();
    let fresh = evaluator.eval(&global).unwrap();
    assert_eq!(evaluator.repr_of(&fresh), "['api', 'web']");
}

fn evaluator_eval(evaluator: &mut Evaluator<'_, TestHost>, expr: &Expr) -> Value {
    evaluator.eval(expr).unwrap()
}

#[test]
fn unpacking_and_item_assignment() {
    let assignments = vec![
        (
            Target::Unpack {
                list_targets: vec![
                    target(0),
                    Target::Unpack {
                        list_targets: vec![target(1), target(2)],
                    },
                ],
            },
            tuple(vec![int(1), text("ab")]),
        ),
        (target(3), list(vec![int(0), int(0)])),
        (
            Target::Index {
                value: slot(3),
                index: int(-1),
            },
            int(7),
        ),
    ];
    assert_eq!(
        run(
            assignments.clone(),
            tuple(vec![slot(0), slot(1), slot(2), slot(3)])
        )
        .unwrap(),
        "(1, 'a', 'b', [0, 7])"
    );
    let too_many = run(
        vec![(
            Target::Unpack {
                list_targets: vec![target(0), target(1)],
            },
            list(vec![int(1), int(2), int(3)]),
        )],
        none(),
    )
    .unwrap_err();
    assert_eq!(too_many.message, "too many values to unpack (expected 2)");
    let too_few = run(
        vec![(
            Target::Unpack {
                list_targets: vec![target(0), target(1), target(2)],
            },
            list(vec![int(1), int(2)]),
        )],
        none(),
    )
    .unwrap_err();
    assert_eq!(
        too_few.message,
        "not enough values to unpack (expected 3, got 2)"
    );
    let out_of_range = run(
        vec![
            (target(0), list(vec![])),
            (
                Target::Index {
                    value: slot(0),
                    index: int(0),
                },
                int(1),
            ),
        ],
        none(),
    )
    .unwrap_err();
    assert_eq!(out_of_range.message, "list assignment index out of range");
    let immutable = run(
        vec![
            (target(0), tuple(vec![int(1)])),
            (
                Target::Index {
                    value: slot(0),
                    index: int(0),
                },
                int(2),
            ),
        ],
        none(),
    )
    .unwrap_err();
    assert_eq!(immutable.kind, FailureKind::TypeError);
}

#[test]
fn cursors_walk_lists_live_and_the_rest_as_taken() {
    let mut frame = Frame::new(1);
    let mut test_host = host();
    let mut budget = Budget::new();
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    let items = evaluator.eval(&list(vec![int(1)])).unwrap();
    let mut cursor = evaluator.start_iter(&items).unwrap();
    assert_eq!(
        evaluator.next_item(&mut cursor).unwrap(),
        Some(Value::int(1))
    );
    evaluator.assign(&target(0), items).unwrap();
    evaluator
        .eval(&method(slot(0), "append", vec![int(2)]))
        .unwrap();
    assert_eq!(
        evaluator.next_item(&mut cursor).unwrap(),
        Some(Value::int(2))
    );
    assert_eq!(evaluator.next_item(&mut cursor).unwrap(), None);
    let range = evaluator
        .eval(&call(Builtin::Range, vec![int(3), int(0), int(-1)]))
        .unwrap();
    let mut cursor = evaluator.start_iter(&range).unwrap();
    let mut list_seen = Vec::new();
    while let Some(item) = evaluator.next_item(&mut cursor).unwrap() {
        list_seen.push(item);
    }
    assert_eq!(list_seen, vec![Value::int(3), Value::int(2), Value::int(1)]);
    let not_iterable = evaluator.start_iter(&Value::int(3)).unwrap_err();
    assert_eq!(not_iterable.message, "'int' object is not iterable");
}

#[test]
fn constant_globals_evaluate_without_the_run() {
    let lanes = Constant::List {
        list_items: vec![Constant::str("api"), Constant::str("web")],
    };
    let banner = format(vec![
        FormatPart::Text("bye-world, ".to_string()),
        field(
            call(
                Builtin::Len,
                vec![Expr::Global {
                    global: GlobalId(0),
                }],
            ),
            "",
        ),
        FormatPart::Text(" lanes".to_string()),
    ]);
    let value = Evaluator::eval_constant(&banner, 0, &[Some(lanes)]).unwrap();
    assert_eq!(value, Constant::str("bye-world, 2 lanes"));
    let doubled = Expr::ListComp {
        element: Box::new(binary(BinaryOp::Mul, slot(0), int(2))),
        list_generators: vec![Generator {
            target: target(0),
            iterable: call(Builtin::Range, vec![int(3)]),
            list_conditions: vec![],
        }],
    };
    assert_eq!(
        Evaluator::eval_constant(&doubled, 1, &[]).unwrap(),
        Constant::List {
            list_items: vec![
                Constant::Int { value: 0 },
                Constant::Int { value: 2 },
                Constant::Int { value: 4 }
            ],
        }
    );
    let needs_run = Evaluator::eval_constant(&Expr::Prompt, 0, &[]).unwrap_err();
    assert!(needs_run.message.contains("needs the run"));
}

#[test]
fn frames_serialize_and_collect_garbage() {
    let mut frame = Frame::new(2);
    let mut test_host = host();
    let mut budget = Budget::new();
    let mut evaluator = Evaluator::new(&mut frame, &mut test_host, &mut budget);
    evaluator.eval(&list(vec![int(1)])).unwrap();
    let kept = evaluator
        .eval(&dict(vec![(text("a"), list(vec![int(2)]))]))
        .unwrap();
    evaluator.assign(&target(0), kept).unwrap();
    let json = serde_json::to_string(&frame).unwrap();
    let mut read: Frame = serde_json::from_str(&json).unwrap();
    assert_eq!(read, frame);
    read.collect(&mut []);
    assert_eq!(read.heap.len(), 2);
    let value = read.list_slots[0].clone().unwrap();
    let mut budget = Budget::new();
    let evaluator = Evaluator::new(&mut read, &mut test_host, &mut budget);
    assert_eq!(evaluator.repr_of(&value), "{'a': [2]}");
}
