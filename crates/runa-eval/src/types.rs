use crate::evaluator::Evaluator;
use crate::failure::Failure;
use crate::host::Host;
use crate::value::Value;
use runa_bin::{Constant, TypeSpec};

impl<H: Host + ?Sized> Evaluator<'_, H> {
    /// Whether a value is of a type as `isinstance` tests it: by its own type alone, a `bool`
    /// being an `int`, but an `int` not a `float`.
    pub fn is_instance(&self, value: &Value, spec: &TypeSpec) -> bool {
        match spec {
            TypeSpec::Any => true,
            TypeSpec::None => matches!(value, Value::None),
            TypeSpec::Bool => matches!(value, Value::Bool { .. }),
            TypeSpec::Int => matches!(value, Value::Bool { .. } | Value::Int { .. }),
            TypeSpec::Float => matches!(value, Value::Float { .. }),
            TypeSpec::Str => matches!(value, Value::Str { .. }),
            TypeSpec::List { .. } => matches!(value, Value::List { .. }),
            TypeSpec::Dict { .. } => matches!(value, Value::Dict { .. }),
            TypeSpec::Tuple { .. } | TypeSpec::TupleOf { .. } => {
                matches!(value, Value::Tuple { .. })
            }
            TypeSpec::Union { list_options } => list_options
                .iter()
                .any(|option| self.is_instance(value, option)),
            TypeSpec::Literal { .. } => self.check_type(value, spec),
            TypeSpec::Range => matches!(value, Value::Range { .. }),
            TypeSpec::ShResult => matches!(value, Value::ShResult { .. }),
            TypeSpec::Job { .. } => matches!(value, Value::Job { .. }),
            TypeSpec::Timer => matches!(value, Value::Timer { .. }),
            TypeSpec::Window => matches!(value, Value::Window { .. }),
            TypeSpec::Skill => matches!(value, Value::Skill { .. }),
            TypeSpec::Failure { failure } => {
                matches!(value, Value::Failure { failure: raised } if failure.catches(raised.kind))
            }
        }
    }

    /// Whether a value holds to an annotation, item by item: a `bool` is an `int`, an `int` a
    /// `float`.
    pub fn check_type(&self, value: &Value, spec: &TypeSpec) -> bool {
        match spec {
            TypeSpec::Float => matches!(
                value,
                Value::Bool { .. } | Value::Int { .. } | Value::Float { .. }
            ),
            TypeSpec::List { item } => match value {
                Value::List { object } => self.frame.heap.list(*object).is_ok_and(|list_items| {
                    list_items.iter().all(|entry| self.check_type(entry, item))
                }),
                _ => false,
            },
            TypeSpec::Dict {
                key,
                value: value_spec,
            } => match value {
                Value::Dict { object } => self.frame.heap.dict(*object).is_ok_and(|dict| {
                    dict.entries().iter().all(|(entry_key, entry_value)| {
                        self.check_type(entry_key, key) && self.check_type(entry_value, value_spec)
                    })
                }),
                _ => false,
            },
            TypeSpec::Tuple {
                list_items: list_specs,
            } => match value {
                Value::Tuple { list_items } => {
                    list_items.len() == list_specs.len()
                        && list_items
                            .iter()
                            .zip(list_specs)
                            .all(|(entry, entry_spec)| self.check_type(entry, entry_spec))
                }
                _ => false,
            },
            TypeSpec::TupleOf { item } => match value {
                Value::Tuple { list_items } => {
                    list_items.iter().all(|entry| self.check_type(entry, item))
                }
                _ => false,
            },
            TypeSpec::Union { list_options } => list_options
                .iter()
                .any(|option| self.check_type(value, option)),
            TypeSpec::Literal { list_values } => {
                let constant = self.to_constant(value);
                list_values
                    .iter()
                    .any(|literal| match (literal, &constant) {
                        (Constant::Bool { value: a }, Constant::Bool { value: b }) => a == b,
                        (Constant::Bool { .. }, _) | (_, Constant::Bool { .. }) => false,
                        (a, b) => a == b,
                    })
            }
            other => self.is_instance(value, other),
        }
    }

    /// A run's argument, given as text at launch, read as the annotation of its parameter says:
    /// `int`, `float` and `bool` parsed, `list`, `dict` and `tuple` read as JSON, `str` kept.
    ///
    /// # Errors
    ///
    /// A `ValueError` naming what the text is not.
    pub fn parse_argument(text: &str, spec: &TypeSpec) -> Result<Constant, Failure> {
        let not_a =
            |what: &str| Failure::value_error(format!("{} is not {what}", Self::repr_str(text)));
        match spec {
            TypeSpec::Any | TypeSpec::Str => Ok(Constant::str(text)),
            TypeSpec::None => match text.trim() {
                "" | "None" | "null" => Ok(Constant::None),
                _ => Err(not_a("None")),
            },
            TypeSpec::Bool => match text.trim() {
                "true" | "True" | "1" | "yes" => Ok(Constant::Bool { value: true }),
                "false" | "False" | "0" | "no" => Ok(Constant::Bool { value: false }),
                _ => Err(not_a("a bool")),
            },
            TypeSpec::Int => Self::parse_int(text, 10)
                .map(|value| Constant::Int { value })
                .map_err(|_| not_a("an int")),
            TypeSpec::Float => Self::parse_float(text)
                .map(|value| Constant::Float { value })
                .map_err(|_| not_a("a float")),
            TypeSpec::Union { list_options } => list_options
                .iter()
                .find_map(|option| Self::parse_argument(text, option).ok())
                .ok_or_else(|| not_a("any of the types its parameter takes")),
            TypeSpec::Literal { list_values } => list_values
                .iter()
                .find(|literal| match literal {
                    Constant::Str { value } => value == text,
                    other => Self::parse_argument(text, &Self::spec_of_literal(other))
                        .is_ok_and(|parsed| parsed == **other),
                })
                .cloned()
                .ok_or_else(|| not_a("one of the values its parameter takes")),
            TypeSpec::List { .. }
            | TypeSpec::Dict { .. }
            | TypeSpec::Tuple { .. }
            | TypeSpec::TupleOf { .. } => {
                let json: serde_json::Value =
                    serde_json::from_str(text).map_err(|_| not_a("JSON"))?;
                let constant = Self::constant_of_json(&json, spec)
                    .ok_or_else(|| not_a("JSON of the type its parameter takes"))?;
                Ok(constant)
            }
            TypeSpec::Range
            | TypeSpec::ShResult
            | TypeSpec::Job { .. }
            | TypeSpec::Timer
            | TypeSpec::Window
            | TypeSpec::Skill
            | TypeSpec::Failure { .. } => Err(Failure::value_error(
                "a run's argument cannot be of this type",
            )),
        }
    }

    fn spec_of_literal(literal: &Constant) -> TypeSpec {
        match literal {
            Constant::Bool { .. } => TypeSpec::Bool,
            Constant::Int { .. } => TypeSpec::Int,
            Constant::Float { .. } => TypeSpec::Float,
            Constant::None => TypeSpec::None,
            _ => TypeSpec::Str,
        }
    }

    fn constant_of_json(json: &serde_json::Value, spec: &TypeSpec) -> Option<Constant> {
        match (spec, json) {
            (TypeSpec::Any, _) => Self::constant_of_any_json(json),
            (TypeSpec::None, serde_json::Value::Null) => Some(Constant::None),
            (TypeSpec::Bool, serde_json::Value::Bool(value)) => {
                Some(Constant::Bool { value: *value })
            }
            (TypeSpec::Int, serde_json::Value::Number(number)) => {
                number.as_i64().map(|value| Constant::Int { value })
            }
            (TypeSpec::Float, serde_json::Value::Number(number)) => {
                number.as_f64().map(|value| Constant::Float { value })
            }
            (TypeSpec::Str, serde_json::Value::String(text)) => Some(Constant::str(text.clone())),
            (TypeSpec::List { item }, serde_json::Value::Array(list_items)) => {
                Some(Constant::List {
                    list_items: list_items
                        .iter()
                        .map(|entry| Self::constant_of_json(entry, item))
                        .collect::<Option<Vec<_>>>()?,
                })
            }
            (TypeSpec::TupleOf { item }, serde_json::Value::Array(list_items)) => {
                Some(Constant::Tuple {
                    list_items: list_items
                        .iter()
                        .map(|entry| Self::constant_of_json(entry, item))
                        .collect::<Option<Vec<_>>>()?,
                })
            }
            (
                TypeSpec::Tuple {
                    list_items: list_specs,
                },
                serde_json::Value::Array(list_items),
            ) if list_specs.len() == list_items.len() => Some(Constant::Tuple {
                list_items: list_items
                    .iter()
                    .zip(list_specs)
                    .map(|(entry, entry_spec)| Self::constant_of_json(entry, entry_spec))
                    .collect::<Option<Vec<_>>>()?,
            }),
            (TypeSpec::Dict { key, value }, serde_json::Value::Object(map_entries)) => {
                let mut list_entries = Vec::new();
                for (entry_key, entry_value) in map_entries {
                    let key_constant = match key.as_ref() {
                        TypeSpec::Int => Constant::Int {
                            value: entry_key.parse().ok()?,
                        },
                        _ => Constant::str(entry_key.clone()),
                    };
                    list_entries.push((key_constant, Self::constant_of_json(entry_value, value)?));
                }
                Some(Constant::Dict { list_entries })
            }
            (TypeSpec::Union { list_options }, _) => list_options
                .iter()
                .find_map(|option| Self::constant_of_json(json, option)),
            (TypeSpec::Literal { list_values }, _) => {
                let constant = Self::constant_of_any_json(json)?;
                list_values.contains(&constant).then_some(constant)
            }
            _ => None,
        }
    }

    fn constant_of_any_json(json: &serde_json::Value) -> Option<Constant> {
        Some(match json {
            serde_json::Value::Null => Constant::None,
            serde_json::Value::Bool(value) => Constant::Bool { value: *value },
            serde_json::Value::Number(number) => match number.as_i64() {
                Some(value) => Constant::Int { value },
                None => Constant::Float {
                    value: number.as_f64()?,
                },
            },
            serde_json::Value::String(text) => Constant::str(text.clone()),
            serde_json::Value::Array(list_items) => Constant::List {
                list_items: list_items
                    .iter()
                    .map(Self::constant_of_any_json)
                    .collect::<Option<Vec<_>>>()?,
            },
            serde_json::Value::Object(map_entries) => Constant::Dict {
                list_entries: map_entries
                    .iter()
                    .map(|(key, value)| {
                        Some((
                            Constant::str(key.clone()),
                            Self::constant_of_any_json(value)?,
                        ))
                    })
                    .collect::<Option<Vec<_>>>()?,
            },
        })
    }
}
