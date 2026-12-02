use runa_bin::{Constant, FailureKind, TypeSpec};

/// A type as the checker knows a value by: what annotations spell, what the built-ins return, and
/// what inference finds. `Any` is a value checked only as the program runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    /// What the checker cannot know.
    Any,
    /// No value: what `Fail` gives, and an empty list's item.
    Never,
    /// `None`.
    None,
    /// `bool`.
    Bool,
    /// `int`.
    Int,
    /// `float`.
    Float,
    /// `str`.
    Str,
    /// `list[T]`.
    List(Box<Ty>),
    /// `dict[K, V]`.
    Dict(Box<Ty>, Box<Ty>),
    /// `tuple[A, B]`.
    Tuple(Vec<Ty>),
    /// `tuple[T, ...]`.
    TupleOf(Box<Ty>),
    /// `A | B`.
    Union(Vec<Ty>),
    /// `Literal[…]`.
    Literal(Vec<Lit>),
    /// `range`.
    Range,
    /// `ShResult`.
    ShResult,
    /// `Job[R]`.
    Job(Box<Ty>),
    /// `Timer`.
    Timer,
    /// `Window`.
    Window,
    /// `Skill`.
    Skill,
    /// `Failure`, or a kind of it.
    Failure(FailureKind),
}

/// A value of a `Literal`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lit {
    /// A `str`.
    Str(String),
    /// An `int`.
    Int(i64),
    /// A `bool`.
    Bool(bool),
}

impl Ty {
    /// `T | None`.
    pub fn optional(ty: Ty) -> Ty {
        Ty::union(vec![ty, Ty::None])
    }

    /// The union of types, flattened, with repeats and `Never` left out; `Any` absorbs the rest.
    pub fn union(list_types: Vec<Ty>) -> Ty {
        let mut list_flat: Vec<Ty> = Vec::new();
        for ty in list_types {
            let list_members = match ty {
                Ty::Union(list_members) => list_members,
                Ty::Never => Vec::new(),
                other => vec![other],
            };
            for member in list_members {
                if member == Ty::Any {
                    return Ty::Any;
                }
                if let (Ty::Literal(list_new), Some(Ty::Literal(list_known))) = (
                    &member,
                    list_flat
                        .iter_mut()
                        .find(|known| matches!(known, Ty::Literal(_))),
                ) {
                    for lit in list_new {
                        if !list_known.contains(lit) {
                            list_known.push(lit.clone());
                        }
                    }
                    continue;
                }
                if !list_flat.contains(&member) {
                    list_flat.push(member);
                }
            }
        }
        let has_str = list_flat.contains(&Ty::Str);
        if has_str {
            list_flat.retain(|ty| !matches!(ty, Ty::Literal(list) if list.iter().all(|lit| matches!(lit, Lit::Str(_)))));
        }
        match list_flat.len() {
            0 => Ty::Never,
            1 => list_flat.remove(0),
            _ => Ty::Union(list_flat),
        }
    }

    /// The members of a union, or the type alone.
    pub fn members(&self) -> Vec<&Ty> {
        match self {
            Ty::Union(list_members) => list_members.iter().collect(),
            other => vec![other],
        }
    }

    /// The type with `None` left out of it.
    pub fn without_none(&self) -> Ty {
        match self {
            Ty::Union(list_members) => Ty::union(
                list_members
                    .iter()
                    .filter(|member| **member != Ty::None)
                    .cloned()
                    .collect(),
            ),
            Ty::None => Ty::Never,
            other => other.clone(),
        }
    }

    /// Whether `None` is among the values of the type.
    pub fn may_be_none(&self) -> bool {
        match self {
            Ty::None | Ty::Any => true,
            Ty::Union(list_members) => list_members.contains(&Ty::None),
            _ => false,
        }
    }

    /// Whether the type is known, not `Any`.
    pub fn is_known(&self) -> bool {
        !matches!(self, Ty::Any)
    }

    /// Whether a value of this type fits where `to` is expected: `bool` is an `int`, an `int` a
    /// `float`, a `Literal` its values' type, every member of a union fits.
    pub fn fits(&self, to: &Ty) -> bool {
        match (self, to) {
            (Ty::Any, _) | (_, Ty::Any) | (Ty::Never, _) => true,
            (Ty::Union(list_members), _) => list_members.iter().all(|member| member.fits(to)),
            (_, Ty::Union(list_options)) => list_options.iter().any(|option| self.fits(option)),
            (Ty::Bool, Ty::Int | Ty::Float) | (Ty::Int, Ty::Float) => true,
            (Ty::Literal(list_lits), Ty::Literal(list_to)) => {
                list_lits.iter().all(|lit| list_to.contains(lit))
            }
            (Ty::Literal(list_lits), _) => list_lits.iter().all(|lit| lit.ty().fits(to)),
            (Ty::List(item), Ty::List(to_item)) => item.fits(to_item),
            (Ty::Dict(key, value), Ty::Dict(to_key, to_value)) => {
                key.fits(to_key) && value.fits(to_value)
            }
            (Ty::Tuple(list_items), Ty::Tuple(list_to)) => {
                list_items.len() == list_to.len()
                    && list_items
                        .iter()
                        .zip(list_to)
                        .all(|(item, to)| item.fits(to))
            }
            (Ty::Tuple(list_items), Ty::TupleOf(to_item)) => {
                list_items.iter().all(|item| item.fits(to_item))
            }
            (Ty::TupleOf(item), Ty::TupleOf(to_item)) => item.fits(to_item),
            (Ty::Job(result), Ty::Job(to_result)) => result.fits(to_result),
            (Ty::Failure(kind), Ty::Failure(to_kind)) => to_kind.catches(*kind),
            _ => self == to,
        }
    }

    /// Whether a value of this type could ever fit `to`: some member of each overlaps.
    pub fn overlaps(&self, to: &Ty) -> bool {
        self.members().into_iter().any(|member| {
            to.members()
                .into_iter()
                .any(|option| member.fits(option) || option.fits(member))
        })
    }

    /// The type of an item walking a value of this type gives, or `None` when it is known not to be
    /// iterable.
    pub fn item(&self) -> Option<Ty> {
        match self {
            Ty::Any | Ty::Never => Some(Ty::Any),
            Ty::Str | Ty::Literal(_) => Some(Ty::Str),
            Ty::List(item) | Ty::TupleOf(item) => Some((**item).clone()),
            Ty::Tuple(list_items) => Some(Ty::union(list_items.clone())),
            Ty::Dict(key, _) => Some((**key).clone()),
            Ty::Range => Some(Ty::Int),
            Ty::Union(list_members) => {
                let mut list_items = Vec::new();
                for member in list_members {
                    list_items.push(member.item()?);
                }
                Some(Ty::union(list_items))
            }
            _ => None,
        }
    }

    /// Whether a value of this type is a number.
    pub fn is_number(&self) -> bool {
        matches!(self, Ty::Bool | Ty::Int | Ty::Float)
            || matches!(self, Ty::Literal(list) if list.iter().all(|lit| !matches!(lit, Lit::Str(_))))
    }

    /// Whether a value of this type is text.
    pub fn is_str(&self) -> bool {
        matches!(self, Ty::Str)
            || matches!(self, Ty::Literal(list) if list.iter().all(|lit| matches!(lit, Lit::Str(_))))
    }

    /// The type's Python name, as an annotation spells it.
    pub fn display(&self) -> String {
        match self {
            Ty::Any => "Any".to_string(),
            Ty::Never => "NoReturn".to_string(),
            Ty::None => "None".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::Int => "int".to_string(),
            Ty::Float => "float".to_string(),
            Ty::Str => "str".to_string(),
            Ty::List(item) => format!("list[{}]", item.display()),
            Ty::Dict(key, value) => format!("dict[{}, {}]", key.display(), value.display()),
            Ty::Tuple(list_items) if list_items.is_empty() => "tuple[()]".to_string(),
            Ty::Tuple(list_items) => format!(
                "tuple[{}]",
                list_items
                    .iter()
                    .map(Ty::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Ty::TupleOf(item) => format!("tuple[{}, ...]", item.display()),
            Ty::Union(list_members) => list_members
                .iter()
                .map(Ty::display)
                .collect::<Vec<_>>()
                .join(" | "),
            Ty::Literal(list_lits) => format!(
                "Literal[{}]",
                list_lits
                    .iter()
                    .map(Lit::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Ty::Range => "range".to_string(),
            Ty::ShResult => "ShResult".to_string(),
            Ty::Job(result) => format!("Job[{}]", result.display()),
            Ty::Timer => "Timer".to_string(),
            Ty::Window => "Window".to_string(),
            Ty::Skill => "Skill".to_string(),
            Ty::Failure(kind) => kind.as_str().to_string(),
        }
    }

    /// The type as runa-bin records it.
    pub fn to_spec(&self) -> TypeSpec {
        match self {
            Ty::Any | Ty::Never => TypeSpec::Any,
            Ty::None => TypeSpec::None,
            Ty::Bool => TypeSpec::Bool,
            Ty::Int => TypeSpec::Int,
            Ty::Float => TypeSpec::Float,
            Ty::Str => TypeSpec::Str,
            Ty::List(item) => TypeSpec::List {
                item: Box::new(item.to_spec()),
            },
            Ty::Dict(key, value) => TypeSpec::Dict {
                key: Box::new(key.to_spec()),
                value: Box::new(value.to_spec()),
            },
            Ty::Tuple(list_items) => TypeSpec::Tuple {
                list_items: list_items.iter().map(Ty::to_spec).collect(),
            },
            Ty::TupleOf(item) => TypeSpec::TupleOf {
                item: Box::new(item.to_spec()),
            },
            Ty::Union(list_members) => TypeSpec::Union {
                list_options: list_members.iter().map(Ty::to_spec).collect(),
            },
            Ty::Literal(list_lits) => TypeSpec::Literal {
                list_values: list_lits.iter().map(Lit::to_constant).collect(),
            },
            Ty::Range => TypeSpec::Range,
            Ty::ShResult => TypeSpec::ShResult,
            Ty::Job(result) => TypeSpec::Job {
                result: Box::new(result.to_spec()),
            },
            Ty::Timer => TypeSpec::Timer,
            Ty::Window => TypeSpec::Window,
            Ty::Skill => TypeSpec::Skill,
            Ty::Failure(kind) => TypeSpec::Failure { failure: *kind },
        }
    }

    /// The type of a constant value.
    pub fn of_constant(constant: &Constant) -> Ty {
        match constant {
            Constant::None => Ty::None,
            Constant::Bool { .. } => Ty::Bool,
            Constant::Int { .. } => Ty::Int,
            Constant::Float { .. } => Ty::Float,
            Constant::Str { .. } => Ty::Str,
            Constant::List { list_items } => Ty::List(Box::new(Ty::union(
                list_items.iter().map(Ty::of_constant).collect(),
            ))),
            Constant::Tuple { list_items } => {
                Ty::Tuple(list_items.iter().map(Ty::of_constant).collect())
            }
            Constant::Dict { list_entries } => Ty::Dict(
                Box::new(Ty::union(
                    list_entries
                        .iter()
                        .map(|(key, _)| Ty::of_constant(key))
                        .collect(),
                )),
                Box::new(Ty::union(
                    list_entries
                        .iter()
                        .map(|(_, value)| Ty::of_constant(value))
                        .collect(),
                )),
            ),
            Constant::Range { .. } => Ty::Range,
            Constant::Skill { .. } => Ty::Skill,
            Constant::ShResult { .. } => Ty::ShResult,
            Constant::Job { .. } => Ty::Job(Box::new(Ty::Any)),
            Constant::Timer { .. } => Ty::Timer,
            Constant::Window { .. } => Ty::Window,
            Constant::Failure { failure, .. } => Ty::Failure(*failure),
        }
    }

    /// A list's item type for an empty list literal: unknown, so any item fits.
    pub fn empty_item() -> Ty {
        Ty::Any
    }
}

impl Lit {
    /// The type of the value.
    pub fn ty(&self) -> Ty {
        match self {
            Lit::Str(_) => Ty::Str,
            Lit::Int(_) => Ty::Int,
            Lit::Bool(_) => Ty::Bool,
        }
    }

    /// The value as Python writes it.
    pub fn display(&self) -> String {
        match self {
            Lit::Str(text) => format!("{text:?}"),
            Lit::Int(value) => value.to_string(),
            Lit::Bool(true) => "True".to_string(),
            Lit::Bool(false) => "False".to_string(),
        }
    }

    /// The value as a constant.
    pub fn to_constant(&self) -> Constant {
        match self {
            Lit::Str(text) => Constant::str(text.clone()),
            Lit::Int(value) => Constant::Int { value: *value },
            Lit::Bool(value) => Constant::Bool { value: *value },
        }
    }
}
