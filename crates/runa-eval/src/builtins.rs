use crate::evaluator::Evaluator;
use crate::failure::Failure;
use crate::heap::Dict;
use crate::host::Host;
use crate::value::{Number, Value};
use runa_bin::{BinaryOp, Builtin};
use std::cmp::Ordering;

/// The arguments of a call: positional, then keyword.
pub(crate) struct CallArgs {
    /// What the call is, as messages name it: `len()`, `str.split()`.
    pub name: String,
    /// The positional arguments, in order.
    pub list_positional: Vec<Value>,
    /// The keyword arguments, in order.
    pub list_keywords: Vec<(String, Value)>,
}

impl CallArgs {
    pub(crate) fn new(
        name: impl Into<String>,
        list_positional: Vec<Value>,
        list_keywords: Vec<(String, Value)>,
    ) -> CallArgs {
        CallArgs {
            name: name.into(),
            list_positional,
            list_keywords,
        }
    }

    /// Take a keyword argument out.
    pub(crate) fn keyword(&mut self, name: &str) -> Option<Value> {
        let position = self
            .list_keywords
            .iter()
            .position(|(keyword, _)| keyword == name)?;
        Some(self.list_keywords.remove(position).1)
    }

    /// The positional argument at a place, else a keyword one of a name.
    pub(crate) fn argument(&mut self, index: usize, name: &str) -> Option<Value> {
        match self.list_positional.get(index) {
            Some(value) => Some(value.clone()),
            None => self.keyword(name),
        }
    }

    /// Refuse more positional arguments than a count, or fewer than another.
    pub(crate) fn expect_count(&self, least: usize, most: usize) -> Result<(), Failure> {
        let count = self.list_positional.len();
        if count < least || count > most {
            let expected = if least == most {
                format!("exactly {least}")
            } else if count < least {
                format!("at least {least}")
            } else {
                format!("at most {most}")
            };
            return Err(Failure::type_error(format!(
                "{} takes {expected} argument{} ({count} given)",
                self.name,
                if least == most && least == 1 { "" } else { "s" }
            )));
        }
        Ok(())
    }

    /// Refuse keyword arguments left untaken.
    pub(crate) fn finish(&self) -> Result<(), Failure> {
        match self.list_keywords.first() {
            Some((name, _)) => Err(Failure::type_error(format!(
                "'{name}' is an invalid keyword argument for {}",
                self.name
            ))),
            None => Ok(()),
        }
    }
}

impl<H: Host + ?Sized> Evaluator<'_, H> {
    const ROUND_MAX_DIGITS: i64 = 340;
    const INT_BASE_MAX: u32 = 36;

    /// Call a built-in function.
    ///
    /// # Errors
    ///
    /// The failure Python would raise.
    pub fn call_builtin(
        &mut self,
        function: Builtin,
        list_args: Vec<Value>,
        list_kwargs: Vec<(String, Value)>,
    ) -> Result<Value, Failure> {
        let mut args = CallArgs::new(format!("{}()", function.as_str()), list_args, list_kwargs);
        if let Some(kind) = function.failure_kind() {
            args.finish()?;
            let message = match args.list_positional.as_slice() {
                [] => String::new(),
                [only] if kind == runa_bin::FailureKind::KeyError => self.repr_of(only),
                [only] => self.str_of(only),
                list_many => {
                    let tuple = Value::Tuple {
                        list_items: list_many.to_vec(),
                    };
                    self.repr_of(&tuple)
                }
            };
            return Ok(Value::Failure {
                failure: Box::new(Failure::new(kind, message)),
            });
        }
        let result = match function {
            Builtin::Len => {
                args.expect_count(1, 1)?;
                let length = self.length(&args.list_positional[0])?;
                Value::int(i64::try_from(length).unwrap_or(i64::MAX))
            }
            Builtin::Range => self.range(&args)?,
            Builtin::Str => {
                args.expect_count(0, 1)?;
                match args.list_positional.first() {
                    Some(value) => {
                        let text = self.str_of(value);
                        self.new_str(text)?
                    }
                    None => Value::str(""),
                }
            }
            Builtin::Int => {
                let base = args.argument(1, "base");
                args.expect_count(0, 2)?;
                let value = args.list_positional.first().cloned();
                args.finish()?;
                self.int_of(value, base)?
            }
            Builtin::Float => {
                args.expect_count(0, 1)?;
                match args.list_positional.first() {
                    Some(value) => Value::float(self.float_of(value)?),
                    None => Value::float(0.0),
                }
            }
            Builtin::Bool => {
                args.expect_count(0, 1)?;
                Value::bool(
                    args.list_positional
                        .first()
                        .is_some_and(|value| self.truth(value)),
                )
            }
            Builtin::List => {
                args.expect_count(0, 1)?;
                let list_items = match args.list_positional.first() {
                    Some(value) => self.items_of(value)?,
                    None => Vec::new(),
                };
                self.new_list(list_items)?
            }
            Builtin::Tuple => {
                args.expect_count(0, 1)?;
                let list_items = match args.list_positional.first() {
                    Some(value) => self.items_of(value)?,
                    None => Vec::new(),
                };
                self.budget.check_items(list_items.len())?;
                Value::Tuple { list_items }
            }
            Builtin::Dict => {
                args.expect_count(0, 1)?;
                let mut dict = Dict::new();
                if let Some(source) = args.list_positional.first().cloned() {
                    self.update_dict(&mut dict, &source)?;
                }
                for (name, value) in std::mem::take(&mut args.list_keywords) {
                    dict.insert(Value::str(name), value)?;
                }
                self.budget.check_items(dict.len())?;
                self.frame.heap.new_dict(dict)
            }
            Builtin::Enumerate => {
                let start = args.argument(1, "start");
                args.expect_count(1, 2)?;
                args.finish()?;
                let mut index = match start {
                    Some(start) => start.as_int().ok_or_else(|| {
                        Failure::type_error(format!(
                            "'{}' object cannot be interpreted as an integer",
                            start.type_name()
                        ))
                    })?,
                    None => 0,
                };
                let list_items = self.items_of(&args.list_positional[0])?;
                let mut list_pairs = Vec::with_capacity(list_items.len());
                for item in list_items {
                    list_pairs.push(Value::Tuple {
                        list_items: vec![Value::int(index), item],
                    });
                    index = index.checked_add(1).ok_or_else(Failure::overflow)?;
                }
                self.new_list(list_pairs)?
            }
            Builtin::Zip => {
                let is_strict = args
                    .keyword("strict")
                    .is_some_and(|value| self.truth(&value));
                args.finish()?;
                let mut list_columns = Vec::new();
                for value in &args.list_positional {
                    list_columns.push(self.items_of(value)?);
                }
                let shortest = list_columns.iter().map(Vec::len).min().unwrap_or(0);
                if is_strict {
                    if let Some((index, _)) = list_columns
                        .iter()
                        .enumerate()
                        .find(|(_, column)| column.len() != shortest)
                    {
                        let first = list_columns.first().map_or(0, Vec::len);
                        let relation = if first == shortest {
                            "longer"
                        } else {
                            "shorter"
                        };
                        let culprit = if first == shortest { index + 1 } else { 2 };
                        return Err(Failure::value_error(format!(
                            "zip() argument {culprit} is {relation} than argument{}",
                            if culprit == 2 { " 1" } else { "s 1" }
                        )));
                    }
                }
                let list_rows = (0..shortest)
                    .map(|row| Value::Tuple {
                        list_items: list_columns
                            .iter()
                            .map(|column| column[row].clone())
                            .collect(),
                    })
                    .collect();
                self.new_list(list_rows)?
            }
            Builtin::Min | Builtin::Max => self.extreme(function, &mut args)?,
            Builtin::Sum => {
                let start = args.argument(1, "start");
                args.expect_count(1, 2)?;
                args.finish()?;
                let mut total = start.unwrap_or(Value::int(0));
                if matches!(total, Value::Str { .. }) {
                    return Err(Failure::type_error(
                        "sum() can't sum strings [use ''.join(seq) instead]",
                    ));
                }
                for item in self.items_of(&args.list_positional[0])? {
                    total = self.binary(BinaryOp::Add, &total, &item)?;
                }
                total
            }
            Builtin::Sorted => {
                let is_reverse = args
                    .keyword("reverse")
                    .is_some_and(|value| self.truth(&value));
                if args.keyword("key").is_some() {
                    return Err(Failure::type_error(
                        "Runa has no function values: sorted() takes no key",
                    ));
                }
                args.expect_count(1, 1)?;
                args.finish()?;
                let list_items = self.items_of(&args.list_positional[0])?;
                let list_sorted = self.sort_values(list_items, is_reverse)?;
                self.new_list(list_sorted)?
            }
            Builtin::Reversed => {
                args.expect_count(1, 1)?;
                let mut list_items = self.items_of(&args.list_positional[0])?;
                list_items.reverse();
                self.new_list(list_items)?
            }
            Builtin::Any | Builtin::All => {
                args.expect_count(1, 1)?;
                let is_any = function == Builtin::Any;
                let list_items = self.items_of(&args.list_positional[0])?;
                let found = list_items.iter().any(|item| self.truth(item) == is_any);
                Value::bool(if is_any { found } else { !found })
            }
            Builtin::Abs => {
                args.expect_count(1, 1)?;
                match args.list_positional[0].as_number() {
                    Some(Number::Int(value)) => {
                        Value::int(value.checked_abs().ok_or_else(Failure::overflow)?)
                    }
                    Some(Number::Float(value)) => Value::float(value.abs()),
                    None => {
                        return Err(Failure::type_error(format!(
                            "bad operand type for abs(): '{}'",
                            args.list_positional[0].type_name()
                        )));
                    }
                }
            }
            Builtin::Round => {
                let digits = args.argument(1, "ndigits");
                args.expect_count(1, 2)?;
                args.finish()?;
                self.round(&args.list_positional[0], digits)?
            }
            Builtin::Repr => {
                args.expect_count(1, 1)?;
                Value::str(self.repr_of(&args.list_positional[0]))
            }
            Builtin::Failure
            | Builtin::ValueError
            | Builtin::TypeError
            | Builtin::KeyError
            | Builtin::IndexError
            | Builtin::ZeroDivisionError => {
                return Err(Failure::type_error(format!(
                    "{} is not a function",
                    function.as_str()
                )));
            }
        };
        args.finish()?;
        Ok(result)
    }

    /// The length of a value, as `len()` gives it.
    pub(crate) fn length(&self, value: &Value) -> Result<usize, Failure> {
        match value {
            Value::Str { value } => Ok(value.chars().count()),
            Value::List { object } => Ok(self.frame.heap.list(*object)?.len()),
            Value::Dict { object } => Ok(self.frame.heap.dict(*object)?.len()),
            Value::Tuple { list_items } => Ok(list_items.len()),
            Value::Range { start, stop, step } => Ok(Value::range_len(*start, *stop, *step)),
            other => Err(Failure::type_error(format!(
                "object of type '{}' has no len()",
                other.type_name()
            ))),
        }
    }

    fn range(&mut self, args: &CallArgs) -> Result<Value, Failure> {
        args.expect_count(1, 3)?;
        args.finish()?;
        let mut list_numbers = Vec::new();
        for value in &args.list_positional {
            list_numbers.push(value.as_int().ok_or_else(|| {
                Failure::type_error(format!(
                    "'{}' object cannot be interpreted as an integer",
                    value.type_name()
                ))
            })?);
        }
        let (start, stop, step) = match list_numbers.as_slice() {
            [stop] => (0, *stop, 1),
            [start, stop] => (*start, *stop, 1),
            [start, stop, step] => (*start, *stop, *step),
            _ => (0, 0, 1),
        };
        if step == 0 {
            return Err(Failure::value_error("range() arg 3 must not be zero"));
        }
        Ok(Value::Range { start, stop, step })
    }

    fn int_of(&mut self, value: Option<Value>, base: Option<Value>) -> Result<Value, Failure> {
        let Some(value) = value else {
            return Ok(Value::int(0));
        };
        if let Some(base) = base {
            let Value::Str { value: text } = &value else {
                return Err(Failure::type_error(
                    "int() can't convert non-string with explicit base",
                ));
            };
            let base = base
                .as_int()
                .and_then(|base| u32::try_from(base).ok())
                .filter(|base| *base == 0 || (2..=Self::INT_BASE_MAX).contains(base))
                .ok_or_else(|| Failure::value_error("int() base must be >= 2 and <= 36, or 0"))?;
            return Self::parse_int(text, base).map(Value::int);
        }
        match &value {
            Value::Bool { .. } | Value::Int { .. } => Ok(Value::int(value.as_int().unwrap_or(0))),
            Value::Float { value } => Self::float_to_int(*value).map(Value::int),
            Value::Str { value } => Self::parse_int(value, 10).map(Value::int),
            other => Err(Failure::type_error(format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                other.type_name()
            ))),
        }
    }

    /// A float truncated toward zero, as `int()` does.
    pub(crate) fn float_to_int(value: f64) -> Result<i64, Failure> {
        if value.is_nan() {
            return Err(Failure::value_error("cannot convert float NaN to integer"));
        }
        if value.is_infinite() {
            return Err(Failure::value_error(
                "cannot convert float infinity to integer",
            ));
        }
        let truncated = value.trunc();
        if truncated.abs() >= 9.223_372_036_854_775e18 {
            return Err(Failure::overflow());
        }
        format!("{truncated:.0}")
            .parse::<i64>()
            .map_err(|_| Failure::overflow())
    }

    /// Text read as an integer, as `int(text, base)` reads it.
    pub(crate) fn parse_int(text: &str, base: u32) -> Result<i64, Failure> {
        let invalid = || {
            Failure::value_error(format!(
                "invalid literal for int() with base {base}: {}",
                Self::repr_str(text)
            ))
        };
        let trimmed = text.trim();
        let (is_negative, body) = match trimmed.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
        };
        let lower = body.to_ascii_lowercase();
        let prefix_base = |prefix: &str| lower.starts_with(prefix);
        let (base, digits) = if (base == 16 || base == 0) && prefix_base("0x") {
            (16, &body[2..])
        } else if (base == 8 || base == 0) && prefix_base("0o") {
            (8, &body[2..])
        } else if (base == 2 || base == 0) && prefix_base("0b") {
            (2, &body[2..])
        } else if base == 0 {
            if body.len() > 1 && body.starts_with('0') && body.chars().any(|c| c != '0' && c != '_')
            {
                return Err(invalid());
            }
            (10, body)
        } else {
            (base, body)
        };
        let digits = if digits.len() < body.len() {
            digits.strip_prefix('_').unwrap_or(digits)
        } else {
            digits
        };
        if digits.is_empty()
            || digits.starts_with('_')
            || digits.ends_with('_')
            || digits.contains("__")
        {
            return Err(invalid());
        }
        let mut total: i128 = 0;
        for character in digits.chars().filter(|c| *c != '_') {
            let digit = character.to_digit(base).ok_or_else(invalid)?;
            total = total * i128::from(base) + i128::from(digit);
            if total > i128::from(i64::MAX) + 1 {
                return Err(Failure::overflow());
            }
        }
        let total = if is_negative { -total } else { total };
        i64::try_from(total).map_err(|_| Failure::overflow())
    }

    /// A value as a float, as `float()` reads it.
    pub(crate) fn float_of(&self, value: &Value) -> Result<f64, Failure> {
        if let Some(number) = value.as_number() {
            return Ok(number.to_f64());
        }
        let Value::Str { value: text } = value else {
            return Err(Failure::type_error(format!(
                "float() argument must be a string or a real number, not '{}'",
                value.type_name()
            )));
        };
        Self::parse_float(text)
    }

    /// Text read as a float, as `float(text)` reads it.
    pub(crate) fn parse_float(text: &str) -> Result<f64, Failure> {
        let invalid = || {
            Failure::value_error(format!(
                "could not convert string to float: {}",
                Self::repr_str(text)
            ))
        };
        let trimmed = text.trim();
        let (sign, body) = match trimmed.strip_prefix('-') {
            Some(rest) => (-1.0, rest),
            None => (1.0, trimmed.strip_prefix('+').unwrap_or(trimmed)),
        };
        let lower = body.to_ascii_lowercase();
        if lower == "inf" || lower == "infinity" {
            return Ok(sign * f64::INFINITY);
        }
        if lower == "nan" {
            return Ok(f64::NAN);
        }
        let list_chars: Vec<char> = body.chars().collect();
        for (index, character) in list_chars.iter().enumerate() {
            if *character == '_' {
                let is_between = index > 0
                    && list_chars[index - 1].is_ascii_digit()
                    && list_chars.get(index + 1).is_some_and(char::is_ascii_digit);
                if !is_between {
                    return Err(invalid());
                }
            } else if !(character.is_ascii_digit()
                || matches!(character, '.' | 'e' | 'E' | '+' | '-'))
            {
                return Err(invalid());
            }
        }
        let cleaned: String = list_chars.iter().filter(|c| **c != '_').collect();
        cleaned
            .parse::<f64>()
            .map(|number| sign * number)
            .map_err(|_| invalid())
    }

    /// Fill a dict from a dict or an iterable of pairs.
    pub(crate) fn update_dict(&mut self, dict: &mut Dict, source: &Value) -> Result<(), Failure> {
        if let Value::Dict { object } = source {
            for (key, value) in self.frame.heap.dict(*object)?.entries().to_vec() {
                dict.insert(key, value)?;
            }
            return Ok(());
        }
        for (index, pair) in self.items_of(source)?.into_iter().enumerate() {
            let list_pair = self.items_of(&pair).map_err(|_| {
                Failure::type_error(format!(
                    "cannot convert dictionary update sequence element #{index} to a sequence"
                ))
            })?;
            let [key, value] = <[Value; 2]>::try_from(list_pair).map_err(|list_pair| {
                Failure::value_error(format!(
                    "dictionary update sequence element #{index} has length {}; 2 is required",
                    list_pair.len()
                ))
            })?;
            dict.insert(key, value)?;
        }
        Ok(())
    }

    fn extreme(&mut self, function: Builtin, args: &mut CallArgs) -> Result<Value, Failure> {
        let default = args.keyword("default");
        if args.keyword("key").is_some() {
            return Err(Failure::type_error(format!(
                "Runa has no function values: {} takes no key",
                args.name
            )));
        }
        args.finish()?;
        let list_items = match args.list_positional.as_slice() {
            [] => {
                return Err(Failure::type_error(format!(
                    "{} expected at least 1 argument, got 0",
                    function.as_str()
                )));
            }
            [only] => self.items_of(only)?,
            list_many => {
                if default.is_some() {
                    return Err(Failure::type_error(format!(
                        "Cannot specify a default for {} with multiple positional arguments",
                        args.name
                    )));
                }
                list_many.to_vec()
            }
        };
        let mut best: Option<Value> = None;
        for item in list_items {
            best = match best {
                None => Some(item),
                Some(current) => {
                    let ordering = self.order(
                        &item,
                        &current,
                        if function == Builtin::Max { ">" } else { "<" },
                    )?;
                    let is_better = match function {
                        Builtin::Max => ordering == Some(Ordering::Greater),
                        _ => ordering == Some(Ordering::Less),
                    };
                    Some(if is_better { item } else { current })
                }
            };
        }
        match (best, default) {
            (Some(best), _) => Ok(best),
            (None, Some(default)) => Ok(default),
            (None, None) => Err(Failure::value_error(format!(
                "{} arg is an empty sequence",
                args.name
            ))),
        }
    }

    /// Sort values stably by `<`, reversed when asked, keeping equal values in their order.
    pub(crate) fn sort_values(
        &mut self,
        list_items: Vec<Value>,
        is_reverse: bool,
    ) -> Result<Vec<Value>, Failure> {
        if list_items.len() <= 1 {
            return Ok(list_items);
        }
        let middle = list_items.len() / 2;
        let mut list_left = list_items;
        let list_right_half = list_left.split_off(middle);
        let list_left = self.sort_values(list_left, is_reverse)?;
        let list_right = self.sort_values(list_right_half, is_reverse)?;
        let mut list_merged = Vec::with_capacity(list_left.len() + list_right.len());
        let mut left_iter = list_left.into_iter().peekable();
        let mut right_iter = list_right.into_iter().peekable();
        while let (Some(left), Some(right)) = (left_iter.peek(), right_iter.peek()) {
            let ordering = self.order(right, left, "<")?;
            let is_right_first = if is_reverse {
                ordering == Some(Ordering::Greater)
            } else {
                ordering == Some(Ordering::Less)
            };
            let next = if is_right_first {
                right_iter.next()
            } else {
                left_iter.next()
            };
            list_merged.extend(next);
        }
        list_merged.extend(left_iter);
        list_merged.extend(right_iter);
        Ok(list_merged)
    }

    fn round(&mut self, value: &Value, digits: Option<Value>) -> Result<Value, Failure> {
        let digits = match digits {
            None | Some(Value::None) => None,
            Some(digits) => Some(digits.as_int().ok_or_else(|| {
                Failure::type_error(format!(
                    "'{}' object cannot be interpreted as an integer",
                    digits.type_name()
                ))
            })?),
        };
        match (value.as_number(), digits) {
            (Some(Number::Int(number)), None) => Ok(Value::int(number)),
            (Some(Number::Int(number)), Some(digits)) => {
                if digits >= 0 {
                    return Ok(Value::int(number));
                }
                let Some(unit) = u32::try_from(-digits)
                    .ok()
                    .and_then(|power| 10_i128.checked_pow(power))
                else {
                    return Ok(Value::int(0));
                };
                let number = i128::from(number);
                let quotient = number.div_euclid(unit);
                let remainder = number.rem_euclid(unit);
                let doubled = remainder * 2;
                let rounded = if doubled > unit || (doubled == unit && quotient % 2 != 0) {
                    quotient + 1
                } else {
                    quotient
                };
                i64::try_from(rounded * unit)
                    .map(Value::int)
                    .map_err(|_| Failure::overflow())
            }
            (Some(Number::Float(number)), None) => {
                Self::float_to_int(number.round_ties_even()).map(Value::int)
            }
            (Some(Number::Float(number)), Some(digits)) => {
                if !number.is_finite() {
                    return Ok(Value::float(number));
                }
                if digits >= 0 {
                    if digits > Self::ROUND_MAX_DIGITS {
                        return Ok(Value::float(number));
                    }
                    let precision = usize::try_from(digits).unwrap_or(0);
                    let text = format!("{number:.precision$}");
                    return Ok(Value::float(text.parse::<f64>().unwrap_or(number)));
                }
                if -digits > Self::ROUND_MAX_DIGITS {
                    return Ok(Value::float(0.0_f64.copysign(number)));
                }
                let unit = 10_f64.powi(i32::try_from(-digits).unwrap_or(0));
                let rounded = (number / unit).round_ties_even() * unit;
                Ok(Value::float(if rounded == 0.0 {
                    0.0_f64.copysign(number)
                } else {
                    rounded
                }))
            }
            (None, _) => Err(Failure::type_error(format!(
                "type {} doesn't define __round__ method",
                value.type_name()
            ))),
        }
    }
}
