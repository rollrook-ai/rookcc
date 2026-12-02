use crate::failure::Failure;
use serde::{Deserialize, Serialize};

/// The index of a list or dict in its frame's heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub usize);

/// A value as a frame holds it. Lists and dicts live in the frame's heap, so assignment shares them
/// within a frame; every other value is held whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Value {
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
    /// A double.
    Float {
        /// The number.
        value: f64,
    },
    /// Text.
    Str {
        /// The text.
        value: String,
    },
    /// A list in the heap.
    List {
        /// Its object.
        object: ObjectId,
    },
    /// A dict in the heap.
    Dict {
        /// Its object.
        object: ObjectId,
    },
    /// A tuple.
    Tuple {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Value>,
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
    /// What a command gave.
    ShResult {
        /// Whether it exited 0.
        ok: bool,
        /// What it printed.
        out: String,
        /// Its exit status.
        code: i64,
    },
    /// A job, by its id.
    Job {
        /// The job's id.
        id: String,
    },
    /// A timer, by its id.
    Timer {
        /// The timer's id.
        id: String,
    },
    /// A window.
    Window {
        /// The window host's id for it.
        id: String,
        /// Its app.
        app: String,
        /// Its title when it was selected.
        title: String,
    },
    /// A skill.
    Skill {
        /// Its name.
        name: String,
        /// Its folder.
        path: String,
    },
    /// A failure.
    Failure {
        /// The failure.
        failure: Box<Failure>,
    },
    /// A `for` loop's cursor, which a program never sees.
    Cursor {
        /// What it walks.
        source: Box<CursorSource>,
        /// The index of the next item.
        next: usize,
    },
}

/// What a cursor walks: a list live, as Python does, or a snapshot of items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CursorSource {
    /// A list of the heap, read item by item as it is now.
    List {
        /// The list.
        object: ObjectId,
    },
    /// Items taken when the walk began.
    Items {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Value>,
    },
    /// A range, its numbers made as they are walked.
    Range {
        /// The first number.
        start: i64,
        /// The number it stops before.
        stop: i64,
        /// The step.
        step: i64,
    },
}

impl Value {
    /// A `str` value.
    pub fn str(text: impl Into<String>) -> Value {
        Value::Str { value: text.into() }
    }

    /// An `int` value.
    pub fn int(value: i64) -> Value {
        Value::Int { value }
    }

    /// A `float` value.
    pub fn float(value: f64) -> Value {
        Value::Float { value }
    }

    /// A `bool` value.
    pub fn bool(value: bool) -> Value {
        Value::Bool { value }
    }

    /// The value's Python type name, as error messages give it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::None => "NoneType",
            Value::Bool { .. } => "bool",
            Value::Int { .. } => "int",
            Value::Float { .. } => "float",
            Value::Str { .. } => "str",
            Value::List { .. } => "list",
            Value::Dict { .. } => "dict",
            Value::Tuple { .. } => "tuple",
            Value::Range { .. } => "range",
            Value::ShResult { .. } => "ShResult",
            Value::Job { .. } => "Job",
            Value::Timer { .. } => "Timer",
            Value::Window { .. } => "Window",
            Value::Skill { .. } => "Skill",
            Value::Failure { failure } => failure.kind.as_str(),
            Value::Cursor { .. } => "cursor",
        }
    }

    /// The value as a number, when it is a `bool`, an `int` or a `float`.
    pub fn as_number(&self) -> Option<Number> {
        match self {
            Value::Bool { value } => Some(Number::Int(i64::from(*value))),
            Value::Int { value } => Some(Number::Int(*value)),
            Value::Float { value } => Some(Number::Float(*value)),
            _ => None,
        }
    }

    /// The value as an integer, when it is a `bool` or an `int`.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Bool { value } => Some(i64::from(*value)),
            Value::Int { value } => Some(*value),
            _ => None,
        }
    }

    /// The number of items a range holds.
    pub fn range_len(start: i64, stop: i64, step: i64) -> usize {
        let (low, high, size) = if step > 0 {
            (i128::from(start), i128::from(stop), i128::from(step))
        } else {
            (i128::from(stop), i128::from(start), -i128::from(step))
        };
        if high <= low || size == 0 {
            return 0;
        }
        usize::try_from((high - low + size - 1) / size).unwrap_or(usize::MAX)
    }
}

/// A number: an integer, or a double.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    /// An integer.
    Int(i64),
    /// A double.
    Float(f64),
}

impl Number {
    /// The number as a double.
    pub fn to_f64(self) -> f64 {
        match self {
            Number::Int(value) => value as f64,
            Number::Float(value) => value,
        }
    }

    /// The number as a value.
    pub fn into_value(self) -> Value {
        match self {
            Number::Int(value) => Value::int(value),
            Number::Float(value) => Value::float(value),
        }
    }
}
