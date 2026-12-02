use crate::budget::Budget;
use crate::failure::Failure;
use crate::format::{FormatSpec, NumberFormat};
use crate::heap::{Dict, Frame};
use crate::host::{ConstantHost, Host};
use crate::value::{CursorSource, Number, ObjectId, Value};
use runa_bin::{
    BinaryOp, CompareOp, Constant, Conversion, Expr, FormatPart, Generator, Target, UnaryOp,
    ValueField,
};
use std::cmp::Ordering;

/// Evaluates a runa-bin's expressions in one frame, as Python would, within a budget of steps.
pub struct Evaluator<'a, H: Host + ?Sized> {
    pub(crate) frame: &'a mut Frame,
    pub(crate) host: &'a mut H,
    pub(crate) budget: &'a mut Budget,
}

impl Evaluator<'_, ConstantHost<'_>> {
    /// Evaluate a constant expression as the compiler evaluates a global: with the globals
    /// evaluated so far, a frame of the slots its comprehensions write, and no run.
    ///
    /// # Errors
    ///
    /// The failure Python would raise, or one naming what needs the run.
    pub fn eval_constant(
        expr: &Expr,
        slot_count: usize,
        list_globals: &[Option<Constant>],
    ) -> Result<Constant, Failure> {
        let mut frame = Frame::new(slot_count);
        let mut host = ConstantHost::new(list_globals);
        let mut budget = Budget::new();
        let mut evaluator = Evaluator::<ConstantHost<'_>>::new(&mut frame, &mut host, &mut budget);
        let value = evaluator.eval(expr)?;
        Ok(evaluator.to_constant(&value))
    }
}

impl<'a, H: Host + ?Sized> Evaluator<'a, H> {
    /// An evaluator over a frame, reading the rest from a host, spending a budget.
    pub fn new(frame: &'a mut Frame, host: &'a mut H, budget: &'a mut Budget) -> Evaluator<'a, H> {
        Evaluator {
            frame,
            host,
            budget,
        }
    }

    /// Evaluate an expression.
    ///
    /// # Errors
    ///
    /// The failure Python would raise, or a `Failure` past the budget.
    pub fn eval(&mut self, expr: &Expr) -> Result<Value, Failure> {
        self.budget.step()?;
        match expr {
            Expr::Const { value } => Ok(self.from_constant(value)),
            Expr::Slot { slot } => self
                .frame
                .list_slots
                .get(slot.0)
                .cloned()
                .flatten()
                .ok_or_else(|| Failure::base(format!("slot {} is read before it is set", slot.0))),
            Expr::Global { global } => {
                let constant = self.host.global(*global).ok_or_else(|| {
                    Failure::base(format!("global {} has no value yet", global.0))
                })?;
                Ok(self.from_constant(&constant))
            }
            Expr::Prompt => Ok(Value::str(self.host.prompt()?)),
            Expr::Subject => Ok(Value::str(self.host.subject()?)),
            Expr::Error => Ok(Value::str(self.host.error()?)),
            Expr::Agent { field } => Ok(Value::str(self.host.agent(*field)?)),
            Expr::List { list_items } => {
                let list_values = self.eval_all(list_items)?;
                self.new_list(list_values)
            }
            Expr::Tuple { list_items } => {
                let list_values = self.eval_all(list_items)?;
                self.budget.check_items(list_values.len())?;
                Ok(Value::Tuple {
                    list_items: list_values,
                })
            }
            Expr::Dict { list_entries } => {
                let mut dict = Dict::new();
                for entry in list_entries {
                    let key = self.eval(&entry.key)?;
                    let value = self.eval(&entry.value)?;
                    dict.insert(key, value)?;
                }
                self.budget.check_items(dict.len())?;
                Ok(self.frame.heap.new_dict(dict))
            }
            Expr::Unary { op, operand } => {
                let value = self.eval(operand)?;
                self.unary(*op, &value)
            }
            Expr::Binary { op, left, right } => {
                let left = self.eval(left)?;
                let right = self.eval(right)?;
                self.binary(*op, &left, &right)
            }
            Expr::Compare {
                left,
                list_comparisons,
            } => {
                let mut current = self.eval(left)?;
                for comparison in list_comparisons {
                    let right = self.eval(&comparison.right)?;
                    if !self.compare(comparison.op, &current, &right)? {
                        return Ok(Value::bool(false));
                    }
                    current = right;
                }
                Ok(Value::bool(true))
            }
            Expr::And { list_operands } => {
                let mut last = Value::bool(true);
                for operand in list_operands {
                    last = self.eval(operand)?;
                    if !self.truth(&last) {
                        return Ok(last);
                    }
                }
                Ok(last)
            }
            Expr::Or { list_operands } => {
                let mut last = Value::bool(false);
                for operand in list_operands {
                    last = self.eval(operand)?;
                    if self.truth(&last) {
                        return Ok(last);
                    }
                }
                Ok(last)
            }
            Expr::If {
                test,
                then,
                otherwise,
            } => {
                let test = self.eval(test)?;
                if self.truth(&test) {
                    self.eval(then)
                } else {
                    self.eval(otherwise)
                }
            }
            Expr::Call {
                function,
                list_args,
                list_kwargs,
            } => {
                let list_values = self.eval_all(list_args)?;
                let mut list_named = Vec::new();
                for keyword in list_kwargs {
                    list_named.push((keyword.name.clone(), self.eval(&keyword.value)?));
                }
                self.call_builtin(*function, list_values, list_named)
            }
            Expr::Isinstance { value, list_types } => {
                let value = self.eval(value)?;
                let is_instance = list_types.iter().any(|spec| self.is_instance(&value, spec));
                Ok(Value::bool(is_instance))
            }
            Expr::Method {
                receiver,
                method,
                list_args,
                list_kwargs,
            } => {
                let receiver = self.eval(receiver)?;
                let list_values = self.eval_all(list_args)?;
                let mut list_named = Vec::new();
                for keyword in list_kwargs {
                    list_named.push((keyword.name.clone(), self.eval(&keyword.value)?));
                }
                self.call_method(&receiver, method, list_values, list_named)
            }
            Expr::Field { value, field } => {
                let value = self.eval(value)?;
                self.field(&value, *field)
            }
            Expr::Index { value, index } => {
                let value = self.eval(value)?;
                let index = self.eval(index)?;
                self.index(&value, &index)
            }
            Expr::Slice {
                value,
                lower,
                upper,
                step,
            } => {
                let value = self.eval(value)?;
                let lower = self.eval_bound(lower.as_deref())?;
                let upper = self.eval_bound(upper.as_deref())?;
                let step = self.eval_bound(step.as_deref())?;
                self.slice(&value, lower, upper, step)
            }
            Expr::Format { list_parts } => Ok(Value::str(self.format_parts(list_parts)?)),
            Expr::ListComp {
                element,
                list_generators,
            } => {
                let mut list_out = Vec::new();
                self.comprehend(list_generators, &mut |evaluator| {
                    let item = evaluator.eval(element)?;
                    list_out.push(item);
                    evaluator.budget.check_items(list_out.len())
                })?;
                Ok(self.frame.heap.new_list(list_out))
            }
            Expr::DictComp {
                key,
                value,
                list_generators,
            } => {
                let mut dict = Dict::new();
                self.comprehend(list_generators, &mut |evaluator| {
                    let key = evaluator.eval(key)?;
                    let value = evaluator.eval(value)?;
                    dict.insert(key, value)?;
                    evaluator.budget.check_items(dict.len())
                })?;
                Ok(self.frame.heap.new_dict(dict))
            }
        }
    }

    pub(crate) fn eval_all(&mut self, list_exprs: &[Expr]) -> Result<Vec<Value>, Failure> {
        list_exprs.iter().map(|expr| self.eval(expr)).collect()
    }

    fn eval_bound(&mut self, bound: Option<&Expr>) -> Result<Option<i64>, Failure> {
        let Some(bound) = bound else {
            return Ok(None);
        };
        match self.eval(bound)? {
            Value::None => Ok(None),
            value => value.as_int().map(Some).ok_or_else(|| {
                Failure::type_error(
                    "slice indices must be integers or None or have an __index__ method",
                )
            }),
        }
    }

    fn comprehend(
        &mut self,
        list_generators: &[Generator],
        on_item: &mut dyn FnMut(&mut Self) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some((generator, list_rest)) = list_generators.split_first() else {
            return on_item(self);
        };
        let iterable = self.eval(&generator.iterable)?;
        let list_items = self.items_of(&iterable)?;
        'items: for item in list_items {
            self.budget.step()?;
            self.assign(&generator.target, item)?;
            for condition in &generator.list_conditions {
                let truth = self.eval(condition)?;
                if !self.truth(&truth) {
                    continue 'items;
                }
            }
            self.comprehend(list_rest, on_item)?;
        }
        Ok(())
    }

    /// Python's truth of a value: zero, empty and `None` are false; a command result is true when
    /// it exited 0; a window, a job, a skill and a failure are true.
    pub fn truth(&self, value: &Value) -> bool {
        match value {
            Value::None => false,
            Value::Bool { value } => *value,
            Value::Int { value } => *value != 0,
            Value::Float { value } => *value != 0.0,
            Value::Str { value } => !value.is_empty(),
            Value::List { object } => self
                .frame
                .heap
                .list(*object)
                .is_ok_and(|list_items| !list_items.is_empty()),
            Value::Dict { object } => self
                .frame
                .heap
                .dict(*object)
                .is_ok_and(|dict| !dict.is_empty()),
            Value::Tuple { list_items } => !list_items.is_empty(),
            Value::Range { start, stop, step } => Value::range_len(*start, *stop, *step) > 0,
            Value::ShResult { ok, .. } => *ok,
            Value::Job { .. }
            | Value::Timer { .. }
            | Value::Window { .. }
            | Value::Skill { .. }
            | Value::Failure { .. }
            | Value::Cursor { .. } => true,
        }
    }

    /// Put a value into a target: a slot, an item of a list or dict, or targets unpacked.
    ///
    /// # Errors
    ///
    /// The failure Python would raise: a wrong index or count, or a value that takes no item.
    pub fn assign(&mut self, target: &Target, value: Value) -> Result<(), Failure> {
        match target {
            Target::Slot { slot } => {
                if self.frame.list_slots.len() <= slot.0 {
                    self.frame.list_slots.resize(slot.0 + 1, None);
                }
                self.frame.list_slots[slot.0] = Some(value);
                Ok(())
            }
            Target::Index {
                value: container,
                index,
            } => {
                let container = self.eval(container)?;
                let index = self.eval(index)?;
                self.store_item(&container, &index, value)
            }
            Target::Unpack { list_targets } => {
                let list_items = self.items_of(&value)?;
                if list_items.len() > list_targets.len() {
                    return Err(Failure::value_error(format!(
                        "too many values to unpack (expected {})",
                        list_targets.len()
                    )));
                }
                if list_items.len() < list_targets.len() {
                    return Err(Failure::value_error(format!(
                        "not enough values to unpack (expected {}, got {})",
                        list_targets.len(),
                        list_items.len()
                    )));
                }
                for (target, item) in list_targets.iter().zip(list_items) {
                    self.assign(target, item)?;
                }
                Ok(())
            }
        }
    }

    fn store_item(
        &mut self,
        container: &Value,
        index: &Value,
        value: Value,
    ) -> Result<(), Failure> {
        match container {
            Value::List { object } => {
                let length = self.frame.heap.list(*object)?.len();
                let position = Self::position(index, length, "list assignment")?;
                let list_items = self.frame.heap.list_mut(*object)?;
                list_items[position] = value;
                Ok(())
            }
            Value::Dict { object } => {
                let dict = self.frame.heap.dict_mut(*object)?;
                dict.insert(index.clone(), value)?;
                let length = dict.len();
                self.budget.check_items(length)
            }
            other => Err(Failure::type_error(format!(
                "'{}' object does not support item assignment",
                other.type_name()
            ))),
        }
    }

    /// The position an index names in a sequence of a length, counting a negative one from the end.
    fn position(index: &Value, length: usize, what: &str) -> Result<usize, Failure> {
        let Some(index) = index.as_int() else {
            let noun = what.split(' ').next().unwrap_or(what);
            return Err(Failure::type_error(format!(
                "{noun} indices must be integers or slices, not {}",
                index.type_name()
            )));
        };
        let length_i = i64::try_from(length).unwrap_or(i64::MAX);
        let adjusted = if index < 0 { index + length_i } else { index };
        if adjusted < 0 || adjusted >= length_i {
            return Err(Failure::index_error(format!("{what} index out of range")));
        }
        usize::try_from(adjusted)
            .map_err(|_| Failure::index_error(format!("{what} index out of range")))
    }

    /// A new list in the frame's heap, within the budget.
    pub(crate) fn new_list(&mut self, list_items: Vec<Value>) -> Result<Value, Failure> {
        self.budget.check_items(list_items.len())?;
        Ok(self.frame.heap.new_list(list_items))
    }

    /// A new `str`, within the budget.
    pub(crate) fn new_str(&self, text: String) -> Result<Value, Failure> {
        self.budget.check_bytes(text.len())?;
        Ok(Value::str(text))
    }

    /// The items an iterable gives, in order, taken now.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a value that is not iterable; a `Failure` past the budget.
    pub fn items_of(&mut self, value: &Value) -> Result<Vec<Value>, Failure> {
        let list_items = match value {
            Value::Str { value } => value.chars().map(|c| Value::str(c.to_string())).collect(),
            Value::List { object } => self.frame.heap.list(*object)?.clone(),
            Value::Tuple { list_items } => list_items.clone(),
            Value::Dict { object } => self
                .frame
                .heap
                .dict(*object)?
                .entries()
                .iter()
                .map(|(key, _)| key.clone())
                .collect(),
            Value::Range { start, stop, step } => {
                let length = Value::range_len(*start, *stop, *step);
                self.budget.check_items(length)?;
                self.budget
                    .steps(u64::try_from(length).unwrap_or(u64::MAX))?;
                let mut list_numbers = Vec::with_capacity(length);
                let mut current = *start;
                for _ in 0..length {
                    list_numbers.push(Value::int(current));
                    current = current.saturating_add(*step);
                }
                return Ok(list_numbers);
            }
            other => {
                return Err(Failure::type_error(format!(
                    "'{}' object is not iterable",
                    other.type_name()
                )));
            }
        };
        self.budget
            .steps(u64::try_from(list_items.len()).unwrap_or(u64::MAX))?;
        Ok(list_items)
    }

    /// Begin walking an iterable: the cursor a `for` loop keeps. A list is walked live, as Python
    /// walks it; anything else as it is now.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a value that is not iterable.
    pub fn start_iter(&mut self, value: &Value) -> Result<Value, Failure> {
        let source = match value {
            Value::List { object } => CursorSource::List { object: *object },
            Value::Range { start, stop, step } => CursorSource::Range {
                start: *start,
                stop: *stop,
                step: *step,
            },
            other => CursorSource::Items {
                list_items: self.items_of(other)?,
            },
        };
        Ok(Value::Cursor {
            source: Box::new(source),
            next: 0,
        })
    }

    /// The next item of a walk, `None` once it is done.
    ///
    /// # Errors
    ///
    /// A failure when the value is not a cursor.
    pub fn next_item(&mut self, cursor: &mut Value) -> Result<Option<Value>, Failure> {
        let Value::Cursor { source, next } = cursor else {
            return Err(Failure::base("a for loop's cursor is not a cursor"));
        };
        self.budget.step()?;
        let item = match source.as_ref() {
            CursorSource::List { object } => self.frame.heap.list(*object)?.get(*next).cloned(),
            CursorSource::Items { list_items } => list_items.get(*next).cloned(),
            CursorSource::Range { start, stop, step } => {
                if *next < Value::range_len(*start, *stop, *step) {
                    let offset = i64::try_from(*next).unwrap_or(i64::MAX);
                    Some(Value::int(
                        start.saturating_add(offset.saturating_mul(*step)),
                    ))
                } else {
                    None
                }
            }
        };
        if item.is_some() {
            *next += 1;
        }
        Ok(item)
    }

    fn unary(&mut self, op: UnaryOp, value: &Value) -> Result<Value, Failure> {
        match op {
            UnaryOp::Not => Ok(Value::bool(!self.truth(value))),
            UnaryOp::Pos => match value.as_number() {
                Some(number) => Ok(number.into_value()),
                None => Err(Failure::type_error(format!(
                    "bad operand type for unary +: '{}'",
                    value.type_name()
                ))),
            },
            UnaryOp::Neg => match value.as_number() {
                Some(Number::Int(number)) => number
                    .checked_neg()
                    .map(Value::int)
                    .ok_or_else(Failure::overflow),
                Some(Number::Float(number)) => Ok(Value::float(-number)),
                None => Err(Failure::type_error(format!(
                    "bad operand type for unary -: '{}'",
                    value.type_name()
                ))),
            },
        }
    }

    /// An arithmetic operator on two values.
    ///
    /// # Errors
    ///
    /// The failure Python would raise.
    pub fn binary(&mut self, op: BinaryOp, left: &Value, right: &Value) -> Result<Value, Failure> {
        if let (Some(a), Some(b)) = (left.as_number(), right.as_number()) {
            return Self::arithmetic(op, a, b);
        }
        match (op, left, right) {
            (BinaryOp::Add, Value::Str { value: a }, Value::Str { value: b }) => {
                self.new_str(format!("{a}{b}"))
            }
            (BinaryOp::Add, Value::List { object: a }, Value::List { object: b }) => {
                let mut list_items = self.frame.heap.list(*a)?.clone();
                list_items.extend(self.frame.heap.list(*b)?.iter().cloned());
                self.budget
                    .steps(u64::try_from(list_items.len()).unwrap_or(u64::MAX))?;
                self.new_list(list_items)
            }
            (BinaryOp::Add, Value::Tuple { list_items: a }, Value::Tuple { list_items: b }) => {
                let mut list_items = a.clone();
                list_items.extend(b.iter().cloned());
                self.budget.check_items(list_items.len())?;
                Ok(Value::Tuple { list_items })
            }
            (BinaryOp::Add, Value::Str { .. } | Value::List { .. } | Value::Tuple { .. }, _) => {
                Err(Failure::type_error(format!(
                    "can only concatenate {} (not \"{}\") to {}",
                    left.type_name(),
                    right.type_name(),
                    left.type_name()
                )))
            }
            (BinaryOp::Mul, sequence, count) | (BinaryOp::Mul, count, sequence)
                if count.as_int().is_some()
                    && matches!(
                        sequence,
                        Value::Str { .. } | Value::List { .. } | Value::Tuple { .. }
                    ) =>
            {
                let times = usize::try_from(count.as_int().unwrap_or(0).max(0)).unwrap_or(0);
                self.repeat(sequence, times)
            }
            _ => Err(Failure::type_error(format!(
                "unsupported operand type(s) for {}: '{}' and '{}'",
                Self::op_symbol(op),
                left.type_name(),
                right.type_name()
            ))),
        }
    }

    fn repeat(&mut self, sequence: &Value, times: usize) -> Result<Value, Failure> {
        match sequence {
            Value::Str { value } => {
                self.budget.check_bytes(value.len().saturating_mul(times))?;
                Ok(Value::str(value.repeat(times)))
            }
            Value::List { object } => {
                let list_items = self.frame.heap.list(*object)?.clone();
                self.budget
                    .check_items(list_items.len().saturating_mul(times))?;
                let list_repeated: Vec<Value> = list_items
                    .iter()
                    .cycle()
                    .take(list_items.len() * times)
                    .cloned()
                    .collect();
                self.new_list(list_repeated)
            }
            Value::Tuple { list_items } => {
                self.budget
                    .check_items(list_items.len().saturating_mul(times))?;
                Ok(Value::Tuple {
                    list_items: list_items
                        .iter()
                        .cycle()
                        .take(list_items.len() * times)
                        .cloned()
                        .collect(),
                })
            }
            _ => Ok(sequence.clone()),
        }
    }

    fn op_symbol(op: BinaryOp) -> &'static str {
        match op {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::FloorDiv => "//",
            BinaryOp::Mod => "%",
            BinaryOp::Pow => "** or pow()",
        }
    }

    /// An arithmetic operator on two numbers, as Python computes it.
    fn arithmetic(op: BinaryOp, left: Number, right: Number) -> Result<Value, Failure> {
        if let (Number::Int(a), Number::Int(b)) = (left, right) {
            return Self::int_arithmetic(op, a, b);
        }
        let (a, b) = (left.to_f64(), right.to_f64());
        match op {
            BinaryOp::Add => Ok(Value::float(a + b)),
            BinaryOp::Sub => Ok(Value::float(a - b)),
            BinaryOp::Mul => Ok(Value::float(a * b)),
            BinaryOp::Div => {
                if b == 0.0 {
                    return Err(Failure::zero_division("division by zero"));
                }
                Ok(Value::float(a / b))
            }
            BinaryOp::FloorDiv => {
                if b == 0.0 {
                    return Err(Failure::zero_division("float floor division by zero"));
                }
                Ok(Value::float(Self::float_divmod(a, b).0))
            }
            BinaryOp::Mod => {
                if b == 0.0 {
                    return Err(Failure::zero_division("float modulo"));
                }
                Ok(Value::float(Self::float_divmod(a, b).1))
            }
            BinaryOp::Pow => {
                if a == 0.0 && b < 0.0 {
                    return Err(Failure::zero_division(
                        "0.0 cannot be raised to a negative power",
                    ));
                }
                if a < 0.0 && b.fract() != 0.0 {
                    return Err(Failure::value_error(
                        "a negative number cannot be raised to a fractional power",
                    ));
                }
                let result = a.powf(b);
                if result.is_infinite() && a.is_finite() && b.is_finite() {
                    return Err(Failure::value_error("float overflow"));
                }
                Ok(Value::float(result))
            }
        }
    }

    /// Python's float floor division and modulo, the modulo taking the divisor's sign.
    pub(crate) fn float_divmod(a: f64, b: f64) -> (f64, f64) {
        let mut modulo = a % b;
        let mut division = (a - modulo) / b;
        if modulo != 0.0 {
            if (b < 0.0) != (modulo < 0.0) {
                modulo += b;
                division -= 1.0;
            }
        } else {
            modulo = 0.0_f64.copysign(b);
        }
        let floor_division = if division != 0.0 {
            let mut floored = division.floor();
            if division - floored > 0.5 {
                floored += 1.0;
            }
            floored
        } else {
            0.0_f64.copysign(a / b)
        };
        (floor_division, modulo)
    }

    fn int_arithmetic(op: BinaryOp, a: i64, b: i64) -> Result<Value, Failure> {
        let overflow = Failure::overflow;
        match op {
            BinaryOp::Add => a.checked_add(b).map(Value::int).ok_or_else(overflow),
            BinaryOp::Sub => a.checked_sub(b).map(Value::int).ok_or_else(overflow),
            BinaryOp::Mul => a.checked_mul(b).map(Value::int).ok_or_else(overflow),
            BinaryOp::Div => {
                if b == 0 {
                    return Err(Failure::zero_division("division by zero"));
                }
                Ok(Value::float(
                    Number::Int(a).to_f64() / Number::Int(b).to_f64(),
                ))
            }
            BinaryOp::FloorDiv => {
                if b == 0 {
                    return Err(Failure::zero_division("integer division or modulo by zero"));
                }
                let quotient = a.checked_div(b).ok_or_else(overflow)?;
                let is_inexact = a.checked_rem(b).ok_or_else(overflow)? != 0;
                if is_inexact && ((a < 0) != (b < 0)) {
                    Ok(Value::int(quotient - 1))
                } else {
                    Ok(Value::int(quotient))
                }
            }
            BinaryOp::Mod => {
                if b == 0 {
                    return Err(Failure::zero_division("integer modulo by zero"));
                }
                let remainder = a.checked_rem(b).unwrap_or(0);
                if remainder != 0 && ((remainder < 0) != (b < 0)) {
                    Ok(Value::int(remainder + b))
                } else {
                    Ok(Value::int(remainder))
                }
            }
            BinaryOp::Pow => {
                if b < 0 {
                    if a == 0 {
                        return Err(Failure::zero_division(
                            "0.0 cannot be raised to a negative power",
                        ));
                    }
                    return Ok(Value::float(
                        Number::Int(a).to_f64().powf(Number::Int(b).to_f64()),
                    ));
                }
                let exponent = u32::try_from(b).map_err(|_| Failure::overflow())?;
                a.checked_pow(exponent).map(Value::int).ok_or_else(overflow)
            }
        }
    }

    /// A comparison of two values.
    ///
    /// # Errors
    ///
    /// A `TypeError` for an ordering of values that have none between them.
    pub fn compare(&mut self, op: CompareOp, left: &Value, right: &Value) -> Result<bool, Failure> {
        match op {
            CompareOp::Eq => self.equals(left, right),
            CompareOp::Ne => Ok(!self.equals(left, right)?),
            CompareOp::In => self.contains(right, left),
            CompareOp::NotIn => Ok(!self.contains(right, left)?),
            CompareOp::Is => Ok(Self::is_same(left, right)),
            CompareOp::IsNot => Ok(!Self::is_same(left, right)),
            CompareOp::Lt | CompareOp::Le | CompareOp::Gt | CompareOp::Ge => {
                let symbol = match op {
                    CompareOp::Lt => "<",
                    CompareOp::Le => "<=",
                    CompareOp::Gt => ">",
                    _ => ">=",
                };
                let Some(ordering) = self.order(left, right, symbol)? else {
                    return Ok(false);
                };
                Ok(match op {
                    CompareOp::Lt => ordering == Ordering::Less,
                    CompareOp::Le => ordering != Ordering::Greater,
                    CompareOp::Gt => ordering == Ordering::Greater,
                    _ => ordering != Ordering::Less,
                })
            }
        }
    }

    fn is_same(left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::None, Value::None) => true,
            (Value::Bool { value: a }, Value::Bool { value: b }) => a == b,
            (Value::List { object: a }, Value::List { object: b })
            | (Value::Dict { object: a }, Value::Dict { object: b }) => a == b,
            _ => false,
        }
    }

    /// Python's `==`.
    ///
    /// # Errors
    ///
    /// A failure when a list or dict is not in the frame.
    pub fn equals(&mut self, left: &Value, right: &Value) -> Result<bool, Failure> {
        self.budget.step()?;
        if let (Some(a), Some(b)) = (left.as_number(), right.as_number()) {
            return Ok(Self::number_order(a, b) == Some(Ordering::Equal));
        }
        Ok(match (left, right) {
            (Value::None, Value::None) => true,
            (Value::Str { value: a }, Value::Str { value: b }) => a == b,
            (Value::List { object: a }, Value::List { object: b }) => {
                if a == b {
                    return Ok(true);
                }
                let list_a = self.frame.heap.list(*a)?.clone();
                let list_b = self.frame.heap.list(*b)?.clone();
                self.sequences_equal(&list_a, &list_b)?
            }
            (Value::Tuple { list_items: a }, Value::Tuple { list_items: b }) => {
                self.sequences_equal(a, b)?
            }
            (Value::Dict { object: a }, Value::Dict { object: b }) => {
                if a == b {
                    return Ok(true);
                }
                let dict_a = self.frame.heap.dict(*a)?.clone();
                let dict_b = self.frame.heap.dict(*b)?.clone();
                if dict_a.len() != dict_b.len() {
                    return Ok(false);
                }
                for (key, value) in dict_a.entries() {
                    let Some(other) = dict_b.get(key)? else {
                        return Ok(false);
                    };
                    if !self.equals(value, other)? {
                        return Ok(false);
                    }
                }
                true
            }
            (Value::Range { .. }, Value::Range { .. }) => {
                let list_a = self.items_of(left)?;
                let list_b = self.items_of(right)?;
                self.sequences_equal(&list_a, &list_b)?
            }
            (Value::Window { id: a, .. }, Value::Window { id: b, .. })
            | (Value::Job { id: a }, Value::Job { id: b })
            | (Value::Timer { id: a }, Value::Timer { id: b }) => a == b,
            (Value::Skill { path: a, .. }, Value::Skill { path: b, .. }) => a == b,
            (
                Value::ShResult {
                    ok: ok_a,
                    out: out_a,
                    code: code_a,
                },
                Value::ShResult {
                    ok: ok_b,
                    out: out_b,
                    code: code_b,
                },
            ) => ok_a == ok_b && out_a == out_b && code_a == code_b,
            (Value::Failure { failure: a }, Value::Failure { failure: b }) => a == b,
            _ => false,
        })
    }

    fn sequences_equal(&mut self, list_a: &[Value], list_b: &[Value]) -> Result<bool, Failure> {
        if list_a.len() != list_b.len() {
            return Ok(false);
        }
        for (a, b) in list_a.iter().zip(list_b) {
            if !self.equals(a, b)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// How two numbers order; `None` when one is NaN.
    pub(crate) fn number_order(a: Number, b: Number) -> Option<Ordering> {
        match (a, b) {
            (Number::Int(a), Number::Int(b)) => Some(a.cmp(&b)),
            (Number::Int(a), Number::Float(b)) => Self::int_float_order(a, b),
            (Number::Float(a), Number::Int(b)) => {
                Self::int_float_order(b, a).map(Ordering::reverse)
            }
            (Number::Float(a), Number::Float(b)) => a.partial_cmp(&b),
        }
    }

    fn int_float_order(a: i64, b: f64) -> Option<Ordering> {
        if b.is_nan() {
            return None;
        }
        let a_float = Number::Int(a).to_f64();
        match a_float.partial_cmp(&b) {
            Some(Ordering::Equal) if b.fract() == 0.0 && b.abs() < 9.0e18 => {
                let b_int = b.to_string().parse::<i64>().ok()?;
                Some(a.cmp(&b_int))
            }
            ordering => ordering,
        }
    }

    /// How two values order, as `<` compares them; `None` when they are unordered (NaN).
    ///
    /// # Errors
    ///
    /// A `TypeError` for values that have no order between them.
    pub fn order(
        &mut self,
        left: &Value,
        right: &Value,
        symbol: &str,
    ) -> Result<Option<Ordering>, Failure> {
        self.budget.step()?;
        if let (Some(a), Some(b)) = (left.as_number(), right.as_number()) {
            return Ok(Self::number_order(a, b));
        }
        match (left, right) {
            (Value::Str { value: a }, Value::Str { value: b }) => Ok(Some(a.cmp(b))),
            (Value::List { object: a }, Value::List { object: b }) => {
                let list_a = self.frame.heap.list(*a)?.clone();
                let list_b = self.frame.heap.list(*b)?.clone();
                self.sequence_order(&list_a, &list_b, symbol)
            }
            (Value::Tuple { list_items: a }, Value::Tuple { list_items: b }) => {
                self.sequence_order(a, b, symbol)
            }
            _ => Err(Failure::type_error(format!(
                "'{symbol}' not supported between instances of '{}' and '{}'",
                left.type_name(),
                right.type_name()
            ))),
        }
    }

    fn sequence_order(
        &mut self,
        list_a: &[Value],
        list_b: &[Value],
        symbol: &str,
    ) -> Result<Option<Ordering>, Failure> {
        for (a, b) in list_a.iter().zip(list_b) {
            if !self.equals(a, b)? {
                return self.order(a, b, symbol);
            }
        }
        Ok(Some(list_a.len().cmp(&list_b.len())))
    }

    /// Python's `item in container`.
    ///
    /// # Errors
    ///
    /// A `TypeError` for a container `in` does not take.
    pub fn contains(&mut self, container: &Value, item: &Value) -> Result<bool, Failure> {
        match container {
            Value::Str { value } => match item {
                Value::Str { value: needle } => Ok(value.contains(needle.as_str())),
                other => Err(Failure::type_error(format!(
                    "'in <string>' requires string as left operand, not {}",
                    other.type_name()
                ))),
            },
            Value::Dict { object } => self.frame.heap.dict(*object)?.contains(item),
            Value::Range { start, stop, step } => {
                let Some(number) = item.as_int() else {
                    return Ok(false);
                };
                let is_within = if *step > 0 {
                    *start <= number && number < *stop
                } else {
                    *stop < number && number <= *start
                };
                Ok(is_within && (i128::from(number) - i128::from(*start)) % i128::from(*step) == 0)
            }
            Value::List { .. } | Value::Tuple { .. } => {
                for candidate in self.items_of(container)? {
                    if self.equals(&candidate, item)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            other => Err(Failure::type_error(format!(
                "argument of type '{}' is not iterable",
                other.type_name()
            ))),
        }
    }

    /// `value[index]`.
    ///
    /// # Errors
    ///
    /// The `IndexError`, `KeyError` or `TypeError` Python would raise.
    pub fn index(&mut self, value: &Value, index: &Value) -> Result<Value, Failure> {
        match value {
            Value::List { object } => {
                let list_items = self.frame.heap.list(*object)?;
                let position = Self::position(index, list_items.len(), "list")?;
                Ok(list_items[position].clone())
            }
            Value::Tuple { list_items } => {
                let position = Self::position(index, list_items.len(), "tuple")?;
                Ok(list_items[position].clone())
            }
            Value::Str { value } => {
                let list_chars: Vec<char> = value.chars().collect();
                let position = Self::position(index, list_chars.len(), "string")?;
                Ok(Value::str(list_chars[position].to_string()))
            }
            Value::Range { start, stop, step } => {
                let length = Value::range_len(*start, *stop, *step);
                let position = Self::position(index, length, "range object")?;
                let offset = i64::try_from(position).unwrap_or(i64::MAX);
                Ok(Value::int(
                    start.saturating_add(offset.saturating_mul(*step)),
                ))
            }
            Value::Dict { object } => {
                let found = self.frame.heap.dict(*object)?.get(index)?.cloned();
                match found {
                    Some(found) => Ok(found),
                    None => Err(Failure::key_error(self.repr_of(index))),
                }
            }
            other => Err(Failure::type_error(format!(
                "'{}' object is not subscriptable",
                other.type_name()
            ))),
        }
    }

    /// The positions a slice takes from a sequence of a length, as Python adjusts its bounds.
    pub(crate) fn slice_positions(
        length: usize,
        lower: Option<i64>,
        upper: Option<i64>,
        step: Option<i64>,
    ) -> Result<Vec<usize>, Failure> {
        let step = i128::from(step.unwrap_or(1));
        if step == 0 {
            return Err(Failure::value_error("slice step cannot be zero"));
        }
        let length = i128::try_from(length).unwrap_or(i128::MAX);
        let adjust = |bound: Option<i64>, default: i128| -> i128 {
            let Some(bound) = bound else {
                return default;
            };
            let mut bound = i128::from(bound);
            if bound < 0 {
                bound += length;
                if bound < 0 {
                    bound = if step < 0 { -1 } else { 0 };
                }
            } else if bound >= length {
                bound = if step < 0 { length - 1 } else { length };
            }
            bound
        };
        let (start, stop) = if step > 0 {
            (adjust(lower, 0), adjust(upper, length))
        } else {
            (adjust(lower, length - 1), adjust(upper, -1))
        };
        let mut list_positions = Vec::new();
        let mut current = start;
        while (step > 0 && current < stop) || (step < 0 && current > stop) {
            if let Ok(position) = usize::try_from(current) {
                list_positions.push(position);
            }
            current += step;
        }
        Ok(list_positions)
    }

    fn slice(
        &mut self,
        value: &Value,
        lower: Option<i64>,
        upper: Option<i64>,
        step: Option<i64>,
    ) -> Result<Value, Failure> {
        match value {
            Value::Str { value } => {
                let list_chars: Vec<char> = value.chars().collect();
                let list_positions = Self::slice_positions(list_chars.len(), lower, upper, step)?;
                Ok(Value::str(
                    list_positions
                        .iter()
                        .map(|position| list_chars[*position])
                        .collect::<String>(),
                ))
            }
            Value::List { object } => {
                let list_items = self.frame.heap.list(*object)?;
                let list_positions = Self::slice_positions(list_items.len(), lower, upper, step)?;
                let list_sliced = list_positions
                    .iter()
                    .map(|position| list_items[*position].clone())
                    .collect();
                self.new_list(list_sliced)
            }
            Value::Tuple { list_items } => {
                let list_positions = Self::slice_positions(list_items.len(), lower, upper, step)?;
                Ok(Value::Tuple {
                    list_items: list_positions
                        .iter()
                        .map(|position| list_items[*position].clone())
                        .collect(),
                })
            }
            Value::Range { .. } => {
                let list_items = self.items_of(value)?;
                let list_positions = Self::slice_positions(list_items.len(), lower, upper, step)?;
                let list_sliced = list_positions
                    .iter()
                    .map(|position| list_items[*position].clone())
                    .collect();
                self.new_list(list_sliced)
            }
            other => Err(Failure::type_error(format!(
                "'{}' object is not subscriptable",
                other.type_name()
            ))),
        }
    }

    fn field(&mut self, value: &Value, field: ValueField) -> Result<Value, Failure> {
        match (value, field) {
            (Value::ShResult { ok, .. }, ValueField::Ok) => Ok(Value::bool(*ok)),
            (Value::ShResult { out, .. }, ValueField::Out) => Ok(Value::str(out.clone())),
            (Value::ShResult { code, .. }, ValueField::Code) => Ok(Value::int(*code)),
            (Value::Job { id }, ValueField::Result | ValueField::Error | ValueField::Done) => {
                let id = id.clone();
                let constant = self.host.job(&id, field)?;
                Ok(self.from_constant(&constant))
            }
            (Value::Window { app, .. }, ValueField::App) => Ok(Value::str(app.clone())),
            (Value::Window { title, .. }, ValueField::Title) => Ok(Value::str(title.clone())),
            (Value::Failure { failure }, ValueField::Message) => {
                Ok(Value::str(failure.message.clone()))
            }
            _ => Err(Failure::type_error(format!(
                "'{}' object has no attribute '{}'",
                value.type_name(),
                Self::field_name(field)
            ))),
        }
    }

    fn field_name(field: ValueField) -> &'static str {
        match field {
            ValueField::Ok => "ok",
            ValueField::Out => "out",
            ValueField::Code => "code",
            ValueField::Result => "result",
            ValueField::Error => "error",
            ValueField::Done => "done",
            ValueField::App => "app",
            ValueField::Title => "title",
            ValueField::Message => "message",
        }
    }

    fn format_parts(&mut self, list_parts: &[FormatPart]) -> Result<String, Failure> {
        let mut out = String::new();
        for part in list_parts {
            match part {
                FormatPart::Text(text) => out.push_str(text),
                FormatPart::Field(field) => {
                    let value = self.eval(&field.value)?;
                    let spec = match &field.spec {
                        Some(list_spec) => self.format_parts(list_spec)?,
                        None => String::new(),
                    };
                    let shown = match field.conversion {
                        Some(Conversion::R) => {
                            let text = self.repr_of(&value);
                            FormatSpec::parse(&spec)?.apply_str(&text)?
                        }
                        Some(Conversion::S) => {
                            let text = self.str_of(&value);
                            FormatSpec::parse(&spec)?.apply_str(&text)?
                        }
                        None => self.format_value(&value, &spec)?,
                    };
                    out.push_str(&shown);
                }
            }
            self.budget.check_bytes(out.len())?;
        }
        Ok(out)
    }

    /// A value formatted by a spec, as an f-string field or `format` shows it; with no spec, as
    /// [`Evaluator::show`] does.
    ///
    /// # Errors
    ///
    /// A `ValueError` or `TypeError` for a spec the value does not take.
    pub fn format_value(&mut self, value: &Value, spec: &str) -> Result<String, Failure> {
        if spec.is_empty() {
            return self.show(value);
        }
        let parsed = FormatSpec::parse(spec)?;
        match value {
            Value::Bool { value } => parsed.apply_int(i64::from(*value)),
            Value::Int { value } => parsed.apply_int(*value),
            Value::Float { value } => parsed.apply_float(*value),
            Value::Str { value } => parsed.apply_str(value),
            Value::None
            | Value::Window { .. }
            | Value::Skill { .. }
            | Value::Job { .. }
            | Value::Timer { .. } => {
                let text = self.show(value)?;
                parsed.apply_str(&text)
            }
            other => Err(Failure::type_error(format!(
                "unsupported format string passed to {}.__format__",
                other.type_name()
            ))),
        }
    }

    /// How a step's text shows a value: as `str()` does, except `None` as `""`, a skill as the host
    /// names it to the agent, a job as its result, and a window by its title and app.
    ///
    /// # Errors
    ///
    /// The failure of a failed job whose result is shown.
    pub fn show(&mut self, value: &Value) -> Result<String, Failure> {
        match value {
            Value::None => Ok(String::new()),
            Value::Skill { name, path } => Ok(self.host.skill_text(name, path)),
            Value::Job { id } => {
                let id = id.clone();
                let constant = self.host.job(&id, ValueField::Result)?;
                let result = self.from_constant(&constant);
                self.show(&result)
            }
            Value::Window { app, title, .. } => Ok(format!("the window {title} of {app}")),
            other => Ok(self.str_of(other)),
        }
    }

    /// Python's `str()` of a value.
    pub fn str_of(&self, value: &Value) -> String {
        match value {
            Value::Str { value } => value.clone(),
            Value::Failure { failure } => failure.message.clone(),
            other => self.repr_of(other),
        }
    }

    /// Python's `repr()` of a value.
    pub fn repr_of(&self, value: &Value) -> String {
        let mut list_path = Vec::new();
        self.repr_within(value, &mut list_path)
    }

    fn repr_within(&self, value: &Value, list_path: &mut Vec<ObjectId>) -> String {
        match value {
            Value::None => "None".to_string(),
            Value::Bool { value } => if *value { "True" } else { "False" }.to_string(),
            Value::Int { value } => value.to_string(),
            Value::Float { value } => NumberFormat::float_repr(*value),
            Value::Str { value } => Self::repr_str(value),
            Value::List { object } => {
                if list_path.contains(object) {
                    return "[...]".to_string();
                }
                list_path.push(*object);
                let list_shown: Vec<String> = self
                    .frame
                    .heap
                    .list(*object)
                    .map(|list_items| {
                        list_items
                            .iter()
                            .map(|item| self.repr_within(item, list_path))
                            .collect()
                    })
                    .unwrap_or_default();
                list_path.pop();
                format!("[{}]", list_shown.join(", "))
            }
            Value::Dict { object } => {
                if list_path.contains(object) {
                    return "{...}".to_string();
                }
                list_path.push(*object);
                let list_shown: Vec<String> = self
                    .frame
                    .heap
                    .dict(*object)
                    .map(|dict| {
                        dict.entries()
                            .iter()
                            .map(|(key, value)| {
                                format!(
                                    "{}: {}",
                                    self.repr_within(key, list_path),
                                    self.repr_within(value, list_path)
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                list_path.pop();
                format!("{{{}}}", list_shown.join(", "))
            }
            Value::Tuple { list_items } => {
                let list_shown: Vec<String> = list_items
                    .iter()
                    .map(|item| self.repr_within(item, list_path))
                    .collect();
                if list_shown.len() == 1 {
                    format!("({},)", list_shown.join(""))
                } else {
                    format!("({})", list_shown.join(", "))
                }
            }
            Value::Range { start, stop, step } => {
                if *step == 1 {
                    format!("range({start}, {stop})")
                } else {
                    format!("range({start}, {stop}, {step})")
                }
            }
            Value::ShResult { ok, out, code } => format!(
                "ShResult(ok={}, out={}, code={code})",
                if *ok { "True" } else { "False" },
                Self::repr_str(out)
            ),
            Value::Job { id } => format!("Job({})", Self::repr_str(id)),
            Value::Timer { id } => format!("Timer({})", Self::repr_str(id)),
            Value::Window { app, title, .. } => format!(
                "Window(app={}, title={})",
                Self::repr_str(app),
                Self::repr_str(title)
            ),
            Value::Skill { name, .. } => format!("Skill({})", Self::repr_str(name)),
            Value::Failure { failure } => format!(
                "{}({})",
                failure.kind.as_str(),
                Self::repr_str(&failure.message)
            ),
            Value::Cursor { .. } => "<cursor>".to_string(),
        }
    }

    /// A text as Python's `repr()` writes it: in single quotes, or double when it holds a single
    /// quote and no double one.
    pub fn repr_str(text: &str) -> String {
        let quote = if text.contains('\'') && !text.contains('"') {
            '"'
        } else {
            '\''
        };
        let mut out = String::with_capacity(text.len() + 2);
        out.push(quote);
        for character in text.chars() {
            match character {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c == quote => {
                    out.push('\\');
                    out.push(c);
                }
                c if u32::from(c) < 0x20 || u32::from(c) == 0x7f => {
                    out.push_str(&format!("\\x{:02x}", u32::from(c)));
                }
                c => out.push(c),
            }
        }
        out.push(quote);
        out
    }

    /// A value as a constant: a deep copy out of the frame's heap, as a call, a return, a job or an
    /// inline defer carries it.
    pub fn to_constant(&self, value: &Value) -> Constant {
        let mut list_path = Vec::new();
        self.constant_within(value, &mut list_path)
    }

    fn constant_within(&self, value: &Value, list_path: &mut Vec<ObjectId>) -> Constant {
        match value {
            Value::None | Value::Cursor { .. } => Constant::None,
            Value::Bool { value } => Constant::Bool { value: *value },
            Value::Int { value } => Constant::Int { value: *value },
            Value::Float { value } => Constant::Float { value: *value },
            Value::Str { value } => Constant::Str {
                value: value.clone(),
            },
            Value::List { object } => {
                if list_path.contains(object) {
                    return Constant::List {
                        list_items: Vec::new(),
                    };
                }
                list_path.push(*object);
                let list_items = self
                    .frame
                    .heap
                    .list(*object)
                    .map(|list_items| {
                        list_items
                            .iter()
                            .map(|item| self.constant_within(item, list_path))
                            .collect()
                    })
                    .unwrap_or_default();
                list_path.pop();
                Constant::List { list_items }
            }
            Value::Dict { object } => {
                if list_path.contains(object) {
                    return Constant::Dict {
                        list_entries: Vec::new(),
                    };
                }
                list_path.push(*object);
                let list_entries = self
                    .frame
                    .heap
                    .dict(*object)
                    .map(|dict| {
                        dict.entries()
                            .iter()
                            .map(|(key, value)| {
                                (
                                    self.constant_within(key, list_path),
                                    self.constant_within(value, list_path),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                list_path.pop();
                Constant::Dict { list_entries }
            }
            Value::Tuple { list_items } => Constant::Tuple {
                list_items: list_items
                    .iter()
                    .map(|item| self.constant_within(item, list_path))
                    .collect(),
            },
            Value::Range { start, stop, step } => Constant::Range {
                start: *start,
                stop: *stop,
                step: *step,
            },
            Value::ShResult { ok, out, code } => Constant::ShResult {
                ok: *ok,
                out: out.clone(),
                code: *code,
            },
            Value::Job { id } => Constant::Job { id: id.clone() },
            Value::Timer { id } => Constant::Timer { id: id.clone() },
            Value::Window { id, app, title } => Constant::Window {
                id: id.clone(),
                app: app.clone(),
                title: title.clone(),
            },
            Value::Skill { name, path } => Constant::Skill {
                name: name.clone(),
                path: path.clone(),
            },
            Value::Failure { failure } => Self::failure_constant(failure),
        }
    }

    /// A failure as a constant.
    pub fn failure_constant(failure: &Failure) -> Constant {
        Constant::Failure {
            failure: failure.kind,
            message: failure.message.clone(),
            cause: failure
                .cause
                .as_ref()
                .map(|cause| Box::new(Self::failure_constant(cause))),
        }
    }

    /// A failure of a constant, if it is one.
    pub fn failure_of(constant: &Constant) -> Option<Failure> {
        match constant {
            Constant::Failure {
                failure,
                message,
                cause,
            } => Some(Failure {
                kind: *failure,
                message: message.clone(),
                cause: cause
                    .as_ref()
                    .and_then(|cause| Self::failure_of(cause))
                    .map(Box::new),
            }),
            _ => None,
        }
    }

    /// A constant as a value of this frame: lists and dicts copied into its heap.
    pub fn from_constant(&mut self, constant: &Constant) -> Value {
        match constant {
            Constant::None => Value::None,
            Constant::Bool { value } => Value::bool(*value),
            Constant::Int { value } => Value::int(*value),
            Constant::Float { value } => Value::float(*value),
            Constant::Str { value } => Value::str(value.clone()),
            Constant::List { list_items } => {
                let list_values = list_items
                    .iter()
                    .map(|item| self.from_constant(item))
                    .collect();
                self.frame.heap.new_list(list_values)
            }
            Constant::Tuple { list_items } => Value::Tuple {
                list_items: list_items
                    .iter()
                    .map(|item| self.from_constant(item))
                    .collect(),
            },
            Constant::Dict { list_entries } => {
                let mut dict = Dict::new();
                for (key, value) in list_entries {
                    let key = self.from_constant(key);
                    let value = self.from_constant(value);
                    if dict.insert(key, value).is_err() {
                        continue;
                    }
                }
                self.frame.heap.new_dict(dict)
            }
            Constant::Range { start, stop, step } => Value::Range {
                start: *start,
                stop: *stop,
                step: *step,
            },
            Constant::Skill { name, path } => Value::Skill {
                name: name.clone(),
                path: path.clone(),
            },
            Constant::ShResult { ok, out, code } => Value::ShResult {
                ok: *ok,
                out: out.clone(),
                code: *code,
            },
            Constant::Job { id } => Value::Job { id: id.clone() },
            Constant::Timer { id } => Value::Timer { id: id.clone() },
            Constant::Window { id, app, title } => Value::Window {
                id: id.clone(),
                app: app.clone(),
                title: title.clone(),
            },
            Constant::Failure { .. } => match Self::failure_of(constant) {
                Some(failure) => Value::Failure {
                    failure: Box::new(failure),
                },
                None => Value::None,
            },
        }
    }
}
