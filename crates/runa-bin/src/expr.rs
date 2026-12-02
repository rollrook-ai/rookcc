use crate::instruction::{AgentField, GlobalId, Slot};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An expression: a tree runa-rt evaluates at once, deterministically, with no turn of the agent.
/// Agent turns, commands, window queries and task calls are instructions, never expressions; the
/// compiler keeps their results in slots an expression reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Expr {
    /// A constant value, written as a literal or computed by the compiler.
    Const {
        /// The value.
        value: Constant,
    },
    /// The value in a slot of the frame.
    Slot {
        /// The slot.
        slot: Slot,
    },
    /// A global of the program; reading it gives a fresh copy, so a global never changes.
    Global {
        /// The global.
        global: GlobalId,
    },
    /// The run's prompt, a `str`.
    Prompt,
    /// In a handler, what set it off, a `str`.
    Subject,
    /// In a defer region, why the frame is ending, a `str`, `""` when it ran out or returned.
    Error,
    /// A fact about the agent, a `str`.
    Agent {
        /// The fact.
        field: AgentField,
    },
    /// A new list of the items, evaluated left to right.
    List {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Expr>,
    },
    /// A tuple of the items, evaluated left to right.
    Tuple {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Expr>,
    },
    /// A new dict, its entries evaluated key then value, left to right; a later key replaces an
    /// earlier equal one's value, keeping its place.
    Dict {
        /// The entries.
        #[serde(rename = "entries")]
        list_entries: Vec<DictEntry>,
    },
    /// An operator of one operand.
    Unary {
        /// The operator.
        op: UnaryOp,
        /// The operand.
        operand: Box<Expr>,
    },
    /// An arithmetic operator of two operands, both evaluated, left first.
    Binary {
        /// The operator.
        op: BinaryOp,
        /// The left operand.
        left: Box<Expr>,
        /// The right operand.
        right: Box<Expr>,
    },
    /// A chain of comparisons, `a < b <= c`: each operand evaluated once, left to right, stopping at
    /// the first comparison that does not hold.
    Compare {
        /// The first operand.
        left: Box<Expr>,
        /// Each operator with the operand on its right.
        #[serde(rename = "comparisons")]
        list_comparisons: Vec<Comparison>,
    },
    /// `a and b and …`: the first false operand, else the last, evaluating no more than needed.
    And {
        /// The operands, two or more.
        #[serde(rename = "operands")]
        list_operands: Vec<Expr>,
    },
    /// `a or b or …`: the first true operand, else the last, evaluating no more than needed.
    Or {
        /// The operands, two or more.
        #[serde(rename = "operands")]
        list_operands: Vec<Expr>,
    },
    /// `then if test else otherwise`, evaluating only the branch taken.
    If {
        /// The condition.
        test: Box<Expr>,
        /// The value when it holds.
        then: Box<Expr>,
        /// The value when it does not.
        #[serde(rename = "else")]
        otherwise: Box<Expr>,
    },
    /// A call of a Python built-in function or failure kind: positional arguments, then keyword
    /// arguments, each evaluated in the order written.
    Call {
        /// The built-in called.
        function: Builtin,
        /// The positional arguments.
        #[serde(rename = "args")]
        list_args: Vec<Expr>,
        /// The keyword arguments.
        #[serde(rename = "kwargs", default, skip_serializing_if = "Vec::is_empty")]
        list_kwargs: Vec<Keyword>,
    },
    /// `isinstance(value, types)`: whether the value is of one of the types.
    Isinstance {
        /// The value tested.
        value: Box<Expr>,
        /// The types, any of which holds.
        #[serde(rename = "types")]
        list_types: Vec<TypeSpec>,
    },
    /// A method of a `str`, `list` or `dict`, by its Python name: the receiver evaluated first.
    Method {
        /// The value the method is called on.
        receiver: Box<Expr>,
        /// The method's name, as `split` or `append`.
        method: String,
        /// The positional arguments.
        #[serde(rename = "args")]
        list_args: Vec<Expr>,
        /// The keyword arguments.
        #[serde(rename = "kwargs", default, skip_serializing_if = "Vec::is_empty")]
        list_kwargs: Vec<Keyword>,
    },
    /// A field of a value: of a command result, a job, a window or a failure.
    Field {
        /// The value read.
        value: Box<Expr>,
        /// The field.
        field: ValueField,
    },
    /// `value[index]` of a `str`, `list`, `tuple` or `dict`; a negative index counts from the end.
    Index {
        /// The value indexed.
        value: Box<Expr>,
        /// The index or key.
        index: Box<Expr>,
    },
    /// `value[lower:upper:step]` of a `str`, `list` or `tuple`, each bound optional.
    Slice {
        /// The value sliced.
        value: Box<Expr>,
        /// The first index; `null` for the start.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lower: Option<Box<Expr>>,
        /// The index just past the last; `null` for the end.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upper: Option<Box<Expr>>,
        /// The step; `null` for 1.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<Box<Expr>>,
    },
    /// An f-string: its parts shown as text and joined.
    Format {
        /// The parts, in order.
        #[serde(rename = "parts")]
        list_parts: Vec<FormatPart>,
    },
    /// A list comprehension, or a generator expression evaluated at once.
    ListComp {
        /// The item kept for each round that passes every condition.
        element: Box<Expr>,
        /// The `for` clauses, outermost first.
        #[serde(rename = "generators")]
        list_generators: Vec<Generator>,
    },
    /// A dict comprehension.
    DictComp {
        /// The key kept for each round that passes every condition.
        key: Box<Expr>,
        /// The value kept with it.
        value: Box<Expr>,
        /// The `for` clauses, outermost first.
        #[serde(rename = "generators")]
        list_generators: Vec<Generator>,
    },
}

/// An entry of a dict display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictEntry {
    /// The key.
    pub key: Expr,
    /// The value.
    pub value: Expr,
}

/// A keyword argument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyword {
    /// The parameter's name.
    pub name: String,
    /// The value.
    pub value: Expr,
}

/// One comparison of a chain and the operand on its right.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// The operator.
    pub op: CompareOp,
    /// The operand on its right.
    pub right: Expr,
}

/// One `for` clause of a comprehension, and its `if`s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Generator {
    /// Where each item goes: slots of the frame the compiler set aside for the comprehension.
    pub target: Target,
    /// What is walked.
    pub iterable: Expr,
    /// The conditions an item must pass, in order.
    #[serde(rename = "conditions", default, skip_serializing_if = "Vec::is_empty")]
    pub list_conditions: Vec<Expr>,
}

/// A part of an f-string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatPart {
    /// Text kept as written, braces unescaped.
    Text(String),
    /// A replacement field.
    Field(FormatField),
}

/// A replacement field of an f-string: `{value!conversion:spec}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormatField {
    /// The value shown.
    pub value: Expr,
    /// `r` for `!r`, `s` for `!s`; `null` for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversion: Option<Conversion>,
    /// The format spec, itself parts, as `{ratio:.{digits}%}`; `null` for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Vec<FormatPart>>,
}

/// The conversion of a replacement field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Conversion {
    /// `!r`: Python's `repr()`.
    R,
    /// `!s`: Python's `str()`.
    S,
}

/// Where a value goes: a slot, an item of a list or dict, or several targets a sequence is unpacked
/// into.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// A slot of the frame.
    Slot {
        /// The slot.
        slot: Slot,
    },
    /// `value[index] = …`: an item of a list, or a key of a dict.
    Index {
        /// The list or dict, evaluated after the value assigned.
        value: Expr,
        /// The index or key, evaluated after it.
        index: Expr,
    },
    /// `a, (b, c) = …`: a sequence of exactly as many items, each into its target in order.
    Unpack {
        /// The targets.
        #[serde(rename = "targets")]
        list_targets: Vec<Target>,
    },
}

/// An operator of one operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnaryOp {
    /// `-x`.
    Neg,
    /// `+x`.
    Pos,
    /// `not x`, a `bool`.
    Not,
}

/// An arithmetic operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BinaryOp {
    /// `+`: numbers added, `str`, `list` or `tuple` joined.
    Add,
    /// `-`.
    Sub,
    /// `*`: numbers multiplied, a `str`, `list` or `tuple` repeated.
    Mul,
    /// `/`: always a `float`.
    Div,
    /// `//`: floor division.
    FloorDiv,
    /// `%`: modulo, with the sign of the divisor.
    Mod,
    /// `**`.
    Pow,
}

/// A comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `<`.
    Lt,
    /// `<=`.
    Le,
    /// `>`.
    Gt,
    /// `>=`.
    Ge,
    /// `in`: a substring, an equal item, or a key.
    In,
    /// `not in`.
    NotIn,
    /// `is`, only ever against `None`.
    Is,
    /// `is not`, only ever against `None`.
    IsNot,
}

/// A field of a value of one of Runa's own types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueField {
    /// A command result's: whether it exited 0, a `bool`.
    Ok,
    /// A command result's: what it printed, a `str`.
    Out,
    /// A command result's: its exit status, an `int`.
    Code,
    /// A job's: the value its task returned; reading it of a failed job raises the job's failure.
    Result,
    /// A job's: why it failed, `""` when it did not, or has not ended.
    Error,
    /// A job's: whether it has ended, a `bool`.
    Done,
    /// A window's: its app, as the Dock names it.
    App,
    /// A window's: its title, as it was when the window was selected.
    Title,
    /// A failure's: its message.
    Message,
}

/// A Python built-in function, or a failure kind called to make a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Builtin {
    /// `len(x)`.
    #[serde(rename = "len")]
    Len,
    /// `range(stop)`, `range(start, stop[, step])`.
    #[serde(rename = "range")]
    Range,
    /// `str(x)`.
    #[serde(rename = "str")]
    Str,
    /// `int(x[, base])`.
    #[serde(rename = "int")]
    Int,
    /// `float(x)`.
    #[serde(rename = "float")]
    Float,
    /// `bool(x)`.
    #[serde(rename = "bool")]
    Bool,
    /// `list(x)`.
    #[serde(rename = "list")]
    List,
    /// `dict(x)`, `dict(a=1)`.
    #[serde(rename = "dict")]
    Dict,
    /// `tuple(x)`.
    #[serde(rename = "tuple")]
    Tuple,
    /// `enumerate(x[, start])`, a list of `(index, item)` tuples.
    #[serde(rename = "enumerate")]
    Enumerate,
    /// `zip(a, b, …[, strict=…])`, a list of tuples.
    #[serde(rename = "zip")]
    Zip,
    /// `min(…[, default=…])`.
    #[serde(rename = "min")]
    Min,
    /// `max(…[, default=…])`.
    #[serde(rename = "max")]
    Max,
    /// `sum(x[, start])`.
    #[serde(rename = "sum")]
    Sum,
    /// `sorted(x[, reverse=…])`, a new list.
    #[serde(rename = "sorted")]
    Sorted,
    /// `reversed(x)`, a new list.
    #[serde(rename = "reversed")]
    Reversed,
    /// `any(x)`.
    #[serde(rename = "any")]
    Any,
    /// `all(x)`.
    #[serde(rename = "all")]
    All,
    /// `abs(x)`.
    #[serde(rename = "abs")]
    Abs,
    /// `round(x[, n])`, rounding half to even.
    #[serde(rename = "round")]
    Round,
    /// `repr(x)`, as `!r` shows a value.
    #[serde(rename = "repr")]
    Repr,
    /// `Failure(message)`, the base kind of every failure.
    #[serde(rename = "Failure")]
    Failure,
    /// `ValueError(message)`.
    #[serde(rename = "ValueError")]
    ValueError,
    /// `TypeError(message)`.
    #[serde(rename = "TypeError")]
    TypeError,
    /// `KeyError(key)`.
    #[serde(rename = "KeyError")]
    KeyError,
    /// `IndexError(message)`.
    #[serde(rename = "IndexError")]
    IndexError,
    /// `ZeroDivisionError(message)`.
    #[serde(rename = "ZeroDivisionError")]
    ZeroDivisionError,
}

/// The kind of a failure: `Failure`, the base, or one of the kinds the evaluator raises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FailureKind {
    /// The base kind: `Fail(…)`, `raise Failure(…)`, an unanswered ask, a declined action, a limit.
    Failure,
    /// A value of the right type but the wrong content, as `int("three")`.
    ValueError,
    /// An operation on a value of the wrong type.
    TypeError,
    /// A dict key that is not there.
    KeyError,
    /// An index out of range.
    IndexError,
    /// Division or modulo by zero.
    ZeroDivisionError,
}

/// A value fixed at compile time, or a value carried between frames: a global, a literal, a
/// parameter's default, and the copy a call, a return, a job or an inline defer takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Constant {
    /// `None`.
    None,
    /// `True` or `False`.
    Bool {
        /// The truth.
        value: bool,
    },
    /// A 64-bit integer.
    Int {
        /// The integer.
        value: i64,
    },
    /// A double; `inf`, `-inf` and `nan` are written as those strings.
    Float {
        /// The number.
        #[serde(
            serialize_with = "Constant::write_float",
            deserialize_with = "Constant::read_float"
        )]
        value: f64,
    },
    /// Text.
    Str {
        /// The text.
        value: String,
    },
    /// A list.
    List {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Constant>,
    },
    /// A tuple.
    Tuple {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Constant>,
    },
    /// A dict, in insertion order; keys are `str`, `int` or `bool`.
    Dict {
        /// The entries, each `[key, value]`.
        #[serde(rename = "entries")]
        list_entries: Vec<(Constant, Constant)>,
    },
    /// `range(start, stop, step)`.
    Range {
        /// The first number.
        start: i64,
        /// The number it stops before.
        stop: i64,
        /// The step, never 0.
        step: i64,
    },
    /// A skill of the cookbook.
    Skill {
        /// The skill's name, its `SKILL.md`'s `name`, else its folder's.
        name: String,
        /// Its folder from the cookbook root, a dependency's after `@<dependency>/`.
        path: String,
    },
    /// What a command run by `Sh` gave.
    ShResult {
        /// Whether it exited 0.
        ok: bool,
        /// What it printed.
        out: String,
        /// Its exit status; -1 when it did not exit on its own.
        code: i64,
    },
    /// A job, by the run's id for it.
    Job {
        /// The job's id.
        id: String,
    },
    /// A timer `After` or `Every` set, by the run's id for it.
    Timer {
        /// The timer's id.
        id: String,
    },
    /// A window, as the window host selected it.
    Window {
        /// The window host's id for it.
        id: String,
        /// Its app, as the Dock names it.
        app: String,
        /// Its title when it was selected.
        title: String,
    },
    /// A failure.
    Failure {
        /// Its kind.
        failure: FailureKind,
        /// Its message.
        message: String,
        /// The failure it was raised from, by `raise … from …`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<Box<Constant>>,
    },
}

/// A type as an annotation spells it: what runa-rt checks a task's arguments and return value
/// against, and parses a run's arguments by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TypeSpec {
    /// `Any`: every value.
    Any,
    /// `None`.
    None,
    /// `bool`.
    Bool,
    /// `int`; a `bool` is one.
    Int,
    /// `float`; an `int` or a `bool` is one.
    Float,
    /// `str`.
    Str,
    /// `list[item]`.
    List {
        /// The type of every item.
        item: Box<TypeSpec>,
    },
    /// `dict[key, value]`.
    Dict {
        /// The type of every key.
        key: Box<TypeSpec>,
        /// The type of every value.
        value: Box<TypeSpec>,
    },
    /// `tuple[a, b]`: exactly these items.
    Tuple {
        /// The type of each item, in order.
        #[serde(rename = "items")]
        list_items: Vec<TypeSpec>,
    },
    /// `tuple[item, ...]`: any number of items of one type.
    TupleOf {
        /// The type of every item.
        item: Box<TypeSpec>,
    },
    /// `A | B`, `Optional[A]`, `Union[A, B]`: any of them.
    Union {
        /// The types.
        #[serde(rename = "options")]
        list_options: Vec<TypeSpec>,
    },
    /// `Literal["a", 1]`: one of the values.
    Literal {
        /// The values.
        #[serde(rename = "values")]
        list_values: Vec<Constant>,
    },
    /// `range`, as `range(…)` gives.
    Range,
    /// `ShResult`.
    ShResult,
    /// `Job[result]`.
    Job {
        /// The type of the value its task returns.
        result: Box<TypeSpec>,
    },
    /// `Window`.
    Window,
    /// `Skill`.
    Skill,
    /// `Timer`.
    Timer,
    /// `Failure`, or one of its kinds.
    Failure {
        /// The kind; `Failure` for every failure.
        failure: FailureKind,
    },
}

impl FailureKind {
    /// The kind's Python name.
    pub fn as_str(self) -> &'static str {
        match self {
            FailureKind::Failure => "Failure",
            FailureKind::ValueError => "ValueError",
            FailureKind::TypeError => "TypeError",
            FailureKind::KeyError => "KeyError",
            FailureKind::IndexError => "IndexError",
            FailureKind::ZeroDivisionError => "ZeroDivisionError",
        }
    }

    /// The kind of a Python name, if it names one.
    pub fn from_name(name: &str) -> Option<FailureKind> {
        match name {
            "Failure" => Some(FailureKind::Failure),
            "ValueError" => Some(FailureKind::ValueError),
            "TypeError" => Some(FailureKind::TypeError),
            "KeyError" => Some(FailureKind::KeyError),
            "IndexError" => Some(FailureKind::IndexError),
            "ZeroDivisionError" => Some(FailureKind::ZeroDivisionError),
            _ => None,
        }
    }

    /// Whether an `except` naming this kind catches a failure of another: the same kind, or any
    /// failure for `Failure`.
    pub fn catches(self, raised: FailureKind) -> bool {
        self == FailureKind::Failure || self == raised
    }
}

impl Builtin {
    /// The built-in's Python name.
    pub fn as_str(self) -> &'static str {
        match self {
            Builtin::Len => "len",
            Builtin::Range => "range",
            Builtin::Str => "str",
            Builtin::Int => "int",
            Builtin::Float => "float",
            Builtin::Bool => "bool",
            Builtin::List => "list",
            Builtin::Dict => "dict",
            Builtin::Tuple => "tuple",
            Builtin::Enumerate => "enumerate",
            Builtin::Zip => "zip",
            Builtin::Min => "min",
            Builtin::Max => "max",
            Builtin::Sum => "sum",
            Builtin::Sorted => "sorted",
            Builtin::Reversed => "reversed",
            Builtin::Any => "any",
            Builtin::All => "all",
            Builtin::Abs => "abs",
            Builtin::Round => "round",
            Builtin::Repr => "repr",
            Builtin::Failure => "Failure",
            Builtin::ValueError => "ValueError",
            Builtin::TypeError => "TypeError",
            Builtin::KeyError => "KeyError",
            Builtin::IndexError => "IndexError",
            Builtin::ZeroDivisionError => "ZeroDivisionError",
        }
    }

    /// Every built-in, in the order of the language's table.
    pub const BUILTIN_ALL: [Builtin; 27] = [
        Builtin::Len,
        Builtin::Range,
        Builtin::Str,
        Builtin::Int,
        Builtin::Float,
        Builtin::Bool,
        Builtin::List,
        Builtin::Dict,
        Builtin::Tuple,
        Builtin::Enumerate,
        Builtin::Zip,
        Builtin::Min,
        Builtin::Max,
        Builtin::Sum,
        Builtin::Sorted,
        Builtin::Reversed,
        Builtin::Any,
        Builtin::All,
        Builtin::Abs,
        Builtin::Round,
        Builtin::Repr,
        Builtin::Failure,
        Builtin::ValueError,
        Builtin::TypeError,
        Builtin::KeyError,
        Builtin::IndexError,
        Builtin::ZeroDivisionError,
    ];

    /// The built-in of a Python name, if it names one.
    pub fn from_name(name: &str) -> Option<Builtin> {
        Self::BUILTIN_ALL
            .iter()
            .copied()
            .find(|builtin| builtin.as_str() == name)
    }

    /// The failure kind a built-in makes, if it is one.
    pub fn failure_kind(self) -> Option<FailureKind> {
        FailureKind::from_name(self.as_str())
    }
}

impl Constant {
    const FLOAT_INFINITY: &'static str = "inf";
    const FLOAT_NEG_INFINITY: &'static str = "-inf";
    const FLOAT_NAN: &'static str = "nan";

    /// A `str` constant.
    pub fn str(text: impl Into<String>) -> Constant {
        Constant::Str { value: text.into() }
    }

    fn write_float<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        if value.is_nan() {
            serializer.serialize_str(Self::FLOAT_NAN)
        } else if value.is_infinite() && *value > 0.0 {
            serializer.serialize_str(Self::FLOAT_INFINITY)
        } else if value.is_infinite() {
            serializer.serialize_str(Self::FLOAT_NEG_INFINITY)
        } else {
            serializer.serialize_f64(*value)
        }
    }

    fn read_float<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        match &value {
            serde_json::Value::Number(number) => number
                .as_f64()
                .ok_or_else(|| serde::de::Error::custom("a float out of range")),
            serde_json::Value::String(text) if text == Self::FLOAT_INFINITY => Ok(f64::INFINITY),
            serde_json::Value::String(text) if text == Self::FLOAT_NEG_INFINITY => {
                Ok(f64::NEG_INFINITY)
            }
            serde_json::Value::String(text) if text == Self::FLOAT_NAN => Ok(f64::NAN),
            _ => Err(serde::de::Error::custom(
                "a float is a number, inf, -inf or nan",
            )),
        }
    }
}

impl Expr {
    /// A constant expression.
    pub fn constant(value: Constant) -> Expr {
        Expr::Const { value }
    }

    /// Call a function on this expression and every expression inside it, outermost first.
    pub fn visit(&self, visitor: &mut impl FnMut(&Expr)) {
        visitor(self);
        match self {
            Expr::Const { .. }
            | Expr::Slot { .. }
            | Expr::Global { .. }
            | Expr::Prompt
            | Expr::Subject
            | Expr::Error
            | Expr::Agent { .. } => {}
            Expr::List { list_items } | Expr::Tuple { list_items } => {
                list_items.iter().for_each(|item| item.visit(visitor));
            }
            Expr::Dict { list_entries } => {
                for entry in list_entries {
                    entry.key.visit(visitor);
                    entry.value.visit(visitor);
                }
            }
            Expr::Unary { operand, .. } => operand.visit(visitor),
            Expr::Binary { left, right, .. } => {
                left.visit(visitor);
                right.visit(visitor);
            }
            Expr::Compare {
                left,
                list_comparisons,
            } => {
                left.visit(visitor);
                for comparison in list_comparisons {
                    comparison.right.visit(visitor);
                }
            }
            Expr::And { list_operands } | Expr::Or { list_operands } => {
                list_operands
                    .iter()
                    .for_each(|operand| operand.visit(visitor));
            }
            Expr::If {
                test,
                then,
                otherwise,
            } => {
                test.visit(visitor);
                then.visit(visitor);
                otherwise.visit(visitor);
            }
            Expr::Call {
                list_args,
                list_kwargs,
                ..
            } => {
                list_args.iter().for_each(|arg| arg.visit(visitor));
                list_kwargs
                    .iter()
                    .for_each(|kwarg| kwarg.value.visit(visitor));
            }
            Expr::Isinstance { value, .. } | Expr::Field { value, .. } => value.visit(visitor),
            Expr::Method {
                receiver,
                list_args,
                list_kwargs,
                ..
            } => {
                receiver.visit(visitor);
                list_args.iter().for_each(|arg| arg.visit(visitor));
                list_kwargs
                    .iter()
                    .for_each(|kwarg| kwarg.value.visit(visitor));
            }
            Expr::Index { value, index } => {
                value.visit(visitor);
                index.visit(visitor);
            }
            Expr::Slice {
                value,
                lower,
                upper,
                step,
            } => {
                value.visit(visitor);
                for bound in [lower, upper, step].into_iter().flatten() {
                    bound.visit(visitor);
                }
            }
            Expr::Format { list_parts } => FormatPart::visit_all(list_parts, visitor),
            Expr::ListComp {
                element,
                list_generators,
            } => {
                Generator::visit_all(list_generators, visitor);
                element.visit(visitor);
            }
            Expr::DictComp {
                key,
                value,
                list_generators,
            } => {
                Generator::visit_all(list_generators, visitor);
                key.visit(visitor);
                value.visit(visitor);
            }
        }
    }

    /// Whether this expression reads the run's prompt.
    pub fn reads_prompt(&self) -> bool {
        let mut is_read = false;
        self.visit(&mut |expr| is_read |= matches!(expr, Expr::Prompt));
        is_read
    }

    /// Add the slots this expression reads or writes (a comprehension's) to a list.
    pub fn collect_slots(&self, list_slots: &mut Vec<Slot>) {
        self.visit(&mut |expr| expr.collect_own_slots(list_slots));
    }

    /// Add the slots this node itself reads or writes, not those of the expressions inside it.
    fn collect_own_slots(&self, list_slots: &mut Vec<Slot>) {
        match self {
            Expr::Slot { slot } => list_slots.push(*slot),
            Expr::ListComp {
                list_generators, ..
            }
            | Expr::DictComp {
                list_generators, ..
            } => {
                for generator in list_generators {
                    generator.target.collect_own_slots(list_slots);
                }
            }
            _ => {}
        }
    }

    /// Add the globals this expression reads to a list.
    pub fn collect_globals(&self, list_globals: &mut Vec<GlobalId>) {
        self.visit(&mut |expr| {
            if let Expr::Global { global } = expr {
                list_globals.push(*global);
            }
        });
    }
}

impl FormatPart {
    fn visit_all(list_parts: &[FormatPart], visitor: &mut impl FnMut(&Expr)) {
        for part in list_parts {
            if let FormatPart::Field(field) = part {
                field.value.visit(visitor);
                if let Some(list_spec) = &field.spec {
                    FormatPart::visit_all(list_spec, visitor);
                }
            }
        }
    }
}

impl Generator {
    fn visit_all(list_generators: &[Generator], visitor: &mut impl FnMut(&Expr)) {
        for generator in list_generators {
            generator.iterable.visit(visitor);
            generator.target.visit_exprs(visitor);
            generator
                .list_conditions
                .iter()
                .for_each(|condition| condition.visit(visitor));
        }
    }
}

impl Target {
    /// Call a function on every expression the target evaluates: an index target's list and key.
    pub fn visit_exprs(&self, visitor: &mut impl FnMut(&Expr)) {
        match self {
            Target::Slot { .. } => {}
            Target::Index { value, index } => {
                value.visit(visitor);
                index.visit(visitor);
            }
            Target::Unpack { list_targets } => {
                list_targets
                    .iter()
                    .for_each(|target| target.visit_exprs(visitor));
            }
        }
    }

    /// Add the slots the target writes, not those its expressions read, to a list.
    pub fn collect_own_slots(&self, list_slots: &mut Vec<Slot>) {
        match self {
            Target::Slot { slot } => list_slots.push(*slot),
            Target::Index { .. } => {}
            Target::Unpack { list_targets } => {
                list_targets
                    .iter()
                    .for_each(|target| target.collect_own_slots(list_slots));
            }
        }
    }

    /// Add every slot the target writes or reads to a list.
    pub fn collect_slots(&self, list_slots: &mut Vec<Slot>) {
        self.collect_own_slots(list_slots);
        self.visit_exprs(&mut |expr| expr.collect_own_slots(list_slots));
    }

    /// Whether the target reads the run's prompt.
    pub fn reads_prompt(&self) -> bool {
        let mut is_read = false;
        self.visit_exprs(&mut |expr| is_read |= expr.reads_prompt());
        is_read
    }
}
