use crate::builtins::CallArgs;
use crate::evaluator::Evaluator;
use crate::failure::Failure;
use crate::format::FormatSpec;
use crate::host::Host;
use crate::value::{ObjectId, Value};

impl<H: Host + ?Sized> Evaluator<'_, H> {
    /// Call a method of a `str`, `list` or `dict`.
    ///
    /// # Errors
    ///
    /// The failure Python would raise; a `TypeError` for a method Runa does not have.
    pub fn call_method(
        &mut self,
        receiver: &Value,
        method: &str,
        list_args: Vec<Value>,
        list_kwargs: Vec<(String, Value)>,
    ) -> Result<Value, Failure> {
        let mut args = CallArgs::new(
            format!("{}.{method}()", receiver.type_name()),
            list_args,
            list_kwargs,
        );
        let result = match receiver {
            Value::Str { value } => self.str_method(value, method, &mut args)?,
            Value::List { object } => self.list_method(*object, method, &mut args)?,
            Value::Dict { object } => self.dict_method(*object, method, &mut args)?,
            other => return Err(Self::no_method(other.type_name(), method)),
        };
        args.finish()?;
        Ok(result)
    }

    fn no_method(type_name: &str, method: &str) -> Failure {
        Failure::type_error(format!(
            "'{type_name}' object has no attribute '{method}' in Runa"
        ))
    }

    fn text_argument(&self, value: &Value, args: &CallArgs) -> Result<String, Failure> {
        match value {
            Value::Str { value } => Ok(value.clone()),
            other => Err(Failure::type_error(format!(
                "{} argument must be str, not {}",
                args.name,
                other.type_name()
            ))),
        }
    }

    fn optional_text(
        &self,
        value: Option<Value>,
        args: &CallArgs,
    ) -> Result<Option<String>, Failure> {
        match value {
            None | Some(Value::None) => Ok(None),
            Some(value) => self.text_argument(&value, args).map(Some),
        }
    }

    fn int_argument(value: Option<Value>, default: i64) -> Result<i64, Failure> {
        match value {
            None | Some(Value::None) => Ok(default),
            Some(value) => value.as_int().ok_or_else(|| {
                Failure::type_error(format!(
                    "'{}' object cannot be interpreted as an integer",
                    value.type_name()
                ))
            }),
        }
    }

    /// The char range `[start, end)` that `start`/`end` arguments name, as slices adjust them.
    fn char_window(
        length: usize,
        start: Option<Value>,
        end: Option<Value>,
    ) -> Result<(usize, usize), Failure> {
        let to_bound = |value: Option<Value>| -> Result<Option<i64>, Failure> {
            match value {
                None | Some(Value::None) => Ok(None),
                Some(value) => value.as_int().map(Some).ok_or_else(|| {
                    Failure::type_error(
                        "slice indices must be integers or None or have an __index__ method",
                    )
                }),
            }
        };
        let length_i = i64::try_from(length).unwrap_or(i64::MAX);
        let adjust = |bound: Option<i64>, default: i64| -> usize {
            let bound = bound.unwrap_or(default);
            let bound = if bound < 0 {
                (bound + length_i).max(0)
            } else {
                bound.min(length_i)
            };
            usize::try_from(bound).unwrap_or(0)
        };
        Ok((
            adjust(to_bound(start)?, 0),
            adjust(to_bound(end)?, length_i),
        ))
    }

    fn str_method(
        &mut self,
        text: &str,
        method: &str,
        args: &mut CallArgs,
    ) -> Result<Value, Failure> {
        self.budget
            .steps(u64::try_from(text.len() / 16 + 1).unwrap_or(u64::MAX))?;
        let value = match method {
            "split" | "rsplit" => {
                let separator = args.argument(0, "sep");
                let max_split = args.argument(1, "maxsplit");
                args.expect_count(0, 2)?;
                let separator = self.optional_text(separator, args)?;
                let max_split = Self::int_argument(max_split, -1)?;
                let list_parts =
                    Self::split_text(text, separator.as_deref(), max_split, method == "rsplit")?;
                let list_values = list_parts.into_iter().map(Value::str).collect();
                self.new_list(list_values)?
            }
            "splitlines" => {
                let keep = args.argument(0, "keepends");
                args.expect_count(0, 1)?;
                let is_kept = keep.is_some_and(|value| self.truth(&value));
                let list_values = Self::split_lines(text, is_kept)
                    .into_iter()
                    .map(Value::str)
                    .collect();
                self.new_list(list_values)?
            }
            "join" => {
                args.expect_count(1, 1)?;
                let list_items = self.items_of(&args.list_positional[0])?;
                let mut list_texts = Vec::with_capacity(list_items.len());
                for (index, item) in list_items.iter().enumerate() {
                    match item {
                        Value::Str { value } => list_texts.push(value.as_str()),
                        other => {
                            return Err(Failure::type_error(format!(
                                "sequence item {index}: expected str instance, {} found",
                                other.type_name()
                            )));
                        }
                    }
                }
                self.new_str(list_texts.join(text))?
            }
            "strip" | "lstrip" | "rstrip" => {
                let chars = args.argument(0, "chars");
                args.expect_count(0, 1)?;
                let chars = self.optional_text(chars, args)?;
                let is_stripped = |character: char| match &chars {
                    Some(chars) => chars.contains(character),
                    None => character.is_whitespace(),
                };
                let stripped = match method {
                    "strip" => text.trim_matches(is_stripped),
                    "lstrip" => text.trim_start_matches(is_stripped),
                    _ => text.trim_end_matches(is_stripped),
                };
                Value::str(stripped)
            }
            "lower" => {
                args.expect_count(0, 0)?;
                Value::str(text.to_lowercase())
            }
            "upper" => {
                args.expect_count(0, 0)?;
                Value::str(text.to_uppercase())
            }
            "title" => {
                args.expect_count(0, 0)?;
                Value::str(Self::title(text))
            }
            "startswith" | "endswith" => {
                let start = args.argument(1, "start");
                let end = args.argument(2, "end");
                args.expect_count(1, 3)?;
                let list_candidates = match &args.list_positional[0] {
                    Value::Str { value } => vec![value.clone()],
                    Value::Tuple { list_items } => {
                        let mut list_texts = Vec::new();
                        for item in list_items {
                            list_texts.push(self.text_argument(item, args)?);
                        }
                        list_texts
                    }
                    other => {
                        return Err(Failure::type_error(format!(
                            "{method} first arg must be str or a tuple of str, not {}",
                            other.type_name()
                        )));
                    }
                };
                let list_chars: Vec<char> = text.chars().collect();
                let (from, to) = Self::char_window(list_chars.len(), start, end)?;
                let window: String = list_chars[from..to.max(from)].iter().collect();
                let is_found = list_candidates.iter().any(|candidate| {
                    if method == "startswith" {
                        window.starts_with(candidate.as_str())
                    } else {
                        window.ends_with(candidate.as_str())
                    }
                });
                Value::bool(is_found)
            }
            "replace" => {
                let count = args.argument(2, "count");
                args.expect_count(2, 3)?;
                let old = self.text_argument(&args.list_positional[0], args)?;
                let new = self.text_argument(&args.list_positional[1], args)?;
                let count = Self::int_argument(count, -1)?;
                let replaced = if count < 0 {
                    text.replace(&old, &new)
                } else if old.is_empty() {
                    let mut out = String::new();
                    let mut left = count;
                    for character in text.chars() {
                        if left > 0 {
                            out.push_str(&new);
                            left -= 1;
                        }
                        out.push(character);
                    }
                    if left > 0 {
                        out.push_str(&new);
                    }
                    out
                } else {
                    text.replacen(&old, &new, usize::try_from(count).unwrap_or(0))
                };
                self.new_str(replaced)?
            }
            "find" | "count" => {
                let start = args.argument(1, "start");
                let end = args.argument(2, "end");
                args.expect_count(1, 3)?;
                let needle = self.text_argument(&args.list_positional[0], args)?;
                let list_chars: Vec<char> = text.chars().collect();
                let (from, to) = Self::char_window(list_chars.len(), start, end)?;
                if from > to {
                    return Ok(Value::int(if method == "find" { -1 } else { 0 }));
                }
                let window: String = list_chars[from..to].iter().collect();
                if method == "find" {
                    match window.find(&needle) {
                        Some(byte) => {
                            let chars_before = window[..byte].chars().count();
                            Value::int(i64::try_from(from + chars_before).unwrap_or(i64::MAX))
                        }
                        None => Value::int(-1),
                    }
                } else if needle.is_empty() {
                    Value::int(i64::try_from(window.chars().count() + 1).unwrap_or(i64::MAX))
                } else {
                    Value::int(i64::try_from(window.matches(&needle).count()).unwrap_or(i64::MAX))
                }
            }
            "format" => {
                let list_positional = std::mem::take(&mut args.list_positional);
                let list_keywords = std::mem::take(&mut args.list_keywords);
                let formatted = self.format_method(text, &list_positional, &list_keywords)?;
                self.new_str(formatted)?
            }
            "removeprefix" => {
                args.expect_count(1, 1)?;
                let prefix = self.text_argument(&args.list_positional[0], args)?;
                Value::str(text.strip_prefix(prefix.as_str()).unwrap_or(text))
            }
            "removesuffix" => {
                args.expect_count(1, 1)?;
                let suffix = self.text_argument(&args.list_positional[0], args)?;
                Value::str(text.strip_suffix(suffix.as_str()).unwrap_or(text))
            }
            "isdigit" => {
                args.expect_count(0, 0)?;
                Value::bool(
                    !text.is_empty() && text.chars().all(|c| c.is_numeric() && !c.is_alphabetic()),
                )
            }
            other => return Err(Self::no_method("str", other)),
        };
        Ok(value)
    }

    /// Python's `str.split` and `str.rsplit`.
    pub(crate) fn split_text(
        text: &str,
        separator: Option<&str>,
        max_split: i64,
        is_from_right: bool,
    ) -> Result<Vec<String>, Failure> {
        let limit = usize::try_from(max_split).ok();
        match separator {
            Some("") => Err(Failure::value_error("empty separator")),
            Some(separator) => {
                let list_parts: Vec<String> = match (limit, is_from_right) {
                    (None, _) => text.split(separator).map(str::to_string).collect(),
                    (Some(limit), false) => text
                        .splitn(limit + 1, separator)
                        .map(str::to_string)
                        .collect(),
                    (Some(limit), true) => {
                        let mut list_parts: Vec<String> = text
                            .rsplitn(limit + 1, separator)
                            .map(str::to_string)
                            .collect();
                        list_parts.reverse();
                        list_parts
                    }
                };
                Ok(list_parts)
            }
            None => {
                let mut list_parts = Vec::new();
                let list_chars: Vec<char> = if is_from_right {
                    text.chars().rev().collect()
                } else {
                    text.chars().collect()
                };
                let mut index = 0;
                let mut splits = 0;
                while index < list_chars.len() {
                    while index < list_chars.len() && list_chars[index].is_whitespace() {
                        index += 1;
                    }
                    if index >= list_chars.len() {
                        break;
                    }
                    if limit.is_some_and(|limit| splits >= limit) {
                        list_parts.push(list_chars[index..].to_vec());
                        break;
                    }
                    let start = index;
                    while index < list_chars.len() && !list_chars[index].is_whitespace() {
                        index += 1;
                    }
                    list_parts.push(list_chars[start..index].to_vec());
                    splits += 1;
                }
                let mut list_texts: Vec<String> = list_parts
                    .into_iter()
                    .map(|mut part| {
                        if is_from_right {
                            part.reverse();
                        }
                        part.into_iter().collect()
                    })
                    .collect();
                if is_from_right {
                    list_texts.reverse();
                }
                Ok(list_texts)
            }
        }
    }

    /// Python's `str.splitlines`.
    pub(crate) fn split_lines(text: &str, is_kept: bool) -> Vec<String> {
        let is_break = |c: char| {
            matches!(
                c,
                '\n' | '\r'
                    | '\u{0b}'
                    | '\u{0c}'
                    | '\u{1c}'
                    | '\u{1d}'
                    | '\u{1e}'
                    | '\u{85}'
                    | '\u{2028}'
                    | '\u{2029}'
            )
        };
        let list_chars: Vec<char> = text.chars().collect();
        let mut list_lines = Vec::new();
        let mut current = String::new();
        let mut index = 0;
        while index < list_chars.len() {
            let character = list_chars[index];
            if is_break(character) {
                let mut ending = character.to_string();
                if character == '\r' && list_chars.get(index + 1) == Some(&'\n') {
                    ending.push('\n');
                    index += 1;
                }
                if is_kept {
                    current.push_str(&ending);
                }
                list_lines.push(std::mem::take(&mut current));
            } else {
                current.push(character);
            }
            index += 1;
        }
        if !current.is_empty() {
            list_lines.push(current);
        }
        list_lines
    }

    /// Python's `str.title`: a letter after a letter lower case, any other letter upper case.
    pub(crate) fn title(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut is_after_cased = false;
        for character in text.chars() {
            if character.is_alphabetic() {
                if is_after_cased {
                    out.extend(character.to_lowercase());
                } else {
                    out.extend(character.to_uppercase());
                }
                is_after_cased = true;
            } else {
                out.push(character);
                is_after_cased = false;
            }
        }
        out
    }

    /// Python's `str.format`: `{}`, `{0}`, `{name}`, each with `!r`/`!s` and a spec.
    fn format_method(
        &mut self,
        template: &str,
        list_positional: &[Value],
        list_keywords: &[(String, Value)],
    ) -> Result<String, Failure> {
        let list_chars: Vec<char> = template.chars().collect();
        let mut out = String::new();
        let mut index = 0;
        let mut next_auto = 0;
        while index < list_chars.len() {
            let character = list_chars[index];
            if character == '{' && list_chars.get(index + 1) == Some(&'{') {
                out.push('{');
                index += 2;
                continue;
            }
            if character == '}' {
                if list_chars.get(index + 1) == Some(&'}') {
                    out.push('}');
                    index += 2;
                    continue;
                }
                return Err(Failure::value_error(
                    "Single '}' encountered in format string",
                ));
            }
            if character != '{' {
                out.push(character);
                index += 1;
                continue;
            }
            let mut depth = 1;
            let mut end = index + 1;
            while end < list_chars.len() {
                match list_chars[end] {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                end += 1;
            }
            if end >= list_chars.len() {
                return Err(Failure::value_error(
                    "Single '{' encountered in format string",
                ));
            }
            let field: String = list_chars[index + 1..end].iter().collect();
            let (head, spec) = match field.split_once(':') {
                Some((head, spec)) => (head.to_string(), spec.to_string()),
                None => (field.clone(), String::new()),
            };
            let (name, conversion) = match head.split_once('!') {
                Some((name, conversion)) => (name.to_string(), Some(conversion.to_string())),
                None => (head, None),
            };
            let value = if name.is_empty() {
                let found = list_positional.get(next_auto).cloned();
                next_auto += 1;
                found.ok_or_else(|| {
                    Failure::index_error(format!(
                        "Replacement index {} out of range for positional args tuple",
                        next_auto - 1
                    ))
                })?
            } else if let Ok(position) = name.parse::<usize>() {
                list_positional.get(position).cloned().ok_or_else(|| {
                    Failure::index_error(format!(
                        "Replacement index {position} out of range for positional args tuple"
                    ))
                })?
            } else {
                list_keywords
                    .iter()
                    .find(|(keyword, _)| *keyword == name)
                    .map(|(_, value)| value.clone())
                    .ok_or_else(|| Failure::key_error(Self::repr_str(&name)))?
            };
            let spec = if spec.contains('{') {
                self.format_method(&spec, list_positional, list_keywords)?
            } else {
                spec
            };
            let shown = match conversion.as_deref() {
                Some("r") => FormatSpec::parse(&spec)?.apply_str(&self.repr_of(&value))?,
                Some("s") => FormatSpec::parse(&spec)?.apply_str(&self.str_of(&value))?,
                Some(other) => {
                    return Err(Failure::value_error(format!(
                        "Unknown conversion specifier {other}"
                    )));
                }
                None if spec.is_empty() => self.str_of(&value),
                None => self.format_value(&value, &spec)?,
            };
            out.push_str(&shown);
            index = end + 1;
        }
        Ok(out)
    }

    fn list_method(
        &mut self,
        object: ObjectId,
        method: &str,
        args: &mut CallArgs,
    ) -> Result<Value, Failure> {
        let length = self.frame.heap.list(object)?.len();
        self.budget
            .steps(u64::try_from(length / 16 + 1).unwrap_or(u64::MAX))?;
        let value = match method {
            "append" => {
                args.expect_count(1, 1)?;
                self.budget.check_items(length + 1)?;
                let item = args.list_positional[0].clone();
                self.frame.heap.list_mut(object)?.push(item);
                Value::None
            }
            "extend" => {
                args.expect_count(1, 1)?;
                let list_items = self.items_of(&args.list_positional[0])?;
                self.budget.check_items(length + list_items.len())?;
                self.frame.heap.list_mut(object)?.extend(list_items);
                Value::None
            }
            "insert" => {
                args.expect_count(2, 2)?;
                self.budget.check_items(length + 1)?;
                let index = Self::int_argument(Some(args.list_positional[0].clone()), 0)?;
                let length_i = i64::try_from(length).unwrap_or(i64::MAX);
                let position = if index < 0 {
                    (index + length_i).max(0)
                } else {
                    index.min(length_i)
                };
                let item = args.list_positional[1].clone();
                self.frame
                    .heap
                    .list_mut(object)?
                    .insert(usize::try_from(position).unwrap_or(0), item);
                Value::None
            }
            "pop" => {
                args.expect_count(0, 1)?;
                if length == 0 {
                    return Err(Failure::index_error("pop from empty list"));
                }
                let index = Self::int_argument(args.list_positional.first().cloned(), -1)?;
                let length_i = i64::try_from(length).unwrap_or(i64::MAX);
                let adjusted = if index < 0 { index + length_i } else { index };
                if adjusted < 0 || adjusted >= length_i {
                    return Err(Failure::index_error("pop index out of range"));
                }
                self.frame
                    .heap
                    .list_mut(object)?
                    .remove(usize::try_from(adjusted).unwrap_or(0))
            }
            "remove" | "index" | "count" => {
                args.expect_count(1, if method == "index" { 3 } else { 1 })?;
                let needle = args.list_positional[0].clone();
                let list_items = self.frame.heap.list(object)?.clone();
                let mut list_found = Vec::new();
                for (position, item) in list_items.iter().enumerate() {
                    if self.equals(item, &needle)? {
                        list_found.push(position);
                        if method != "count" {
                            break;
                        }
                    }
                }
                match method {
                    "count" => Value::int(i64::try_from(list_found.len()).unwrap_or(i64::MAX)),
                    "index" => match list_found.first() {
                        Some(position) => Value::int(i64::try_from(*position).unwrap_or(i64::MAX)),
                        None => {
                            return Err(Failure::value_error(format!(
                                "{} is not in list",
                                self.repr_of(&needle)
                            )));
                        }
                    },
                    _ => match list_found.first() {
                        Some(position) => {
                            self.frame.heap.list_mut(object)?.remove(*position);
                            Value::None
                        }
                        None => {
                            return Err(Failure::value_error("list.remove(x): x not in list"));
                        }
                    },
                }
            }
            "copy" => {
                args.expect_count(0, 0)?;
                let list_items = self.frame.heap.list(object)?.clone();
                self.new_list(list_items)?
            }
            "sort" => {
                args.expect_count(0, 0)?;
                if args.keyword("key").is_some() {
                    return Err(Failure::type_error(
                        "Runa has no function values: list.sort() takes no key",
                    ));
                }
                let is_reverse = args
                    .keyword("reverse")
                    .is_some_and(|value| self.truth(&value));
                let list_items = self.frame.heap.list(object)?.clone();
                let list_sorted = self.sort_values(list_items, is_reverse)?;
                *self.frame.heap.list_mut(object)? = list_sorted;
                Value::None
            }
            "reverse" => {
                args.expect_count(0, 0)?;
                self.frame.heap.list_mut(object)?.reverse();
                Value::None
            }
            "clear" => {
                args.expect_count(0, 0)?;
                self.frame.heap.list_mut(object)?.clear();
                Value::None
            }
            other => return Err(Self::no_method("list", other)),
        };
        Ok(value)
    }

    fn dict_method(
        &mut self,
        object: ObjectId,
        method: &str,
        args: &mut CallArgs,
    ) -> Result<Value, Failure> {
        let length = self.frame.heap.dict(object)?.len();
        self.budget
            .steps(u64::try_from(length / 16 + 1).unwrap_or(u64::MAX))?;
        let value = match method {
            "get" => {
                args.expect_count(1, 2)?;
                let found = self
                    .frame
                    .heap
                    .dict(object)?
                    .get(&args.list_positional[0])?
                    .cloned();
                found.unwrap_or_else(|| args.list_positional.get(1).cloned().unwrap_or(Value::None))
            }
            "keys" | "values" | "items" => {
                args.expect_count(0, 0)?;
                let list_items = self
                    .frame
                    .heap
                    .dict(object)?
                    .entries()
                    .iter()
                    .map(|(key, value)| match method {
                        "keys" => key.clone(),
                        "values" => value.clone(),
                        _ => Value::Tuple {
                            list_items: vec![key.clone(), value.clone()],
                        },
                    })
                    .collect();
                self.new_list(list_items)?
            }
            "pop" => {
                args.expect_count(1, 2)?;
                let key = args.list_positional[0].clone();
                match self.frame.heap.dict_mut(object)?.remove(&key)? {
                    Some(value) => value,
                    None => match args.list_positional.get(1) {
                        Some(default) => default.clone(),
                        None => return Err(Failure::key_error(self.repr_of(&key))),
                    },
                }
            }
            "update" => {
                args.expect_count(0, 1)?;
                let mut dict = self.frame.heap.dict(object)?.clone();
                if let Some(source) = args.list_positional.first().cloned() {
                    self.update_dict(&mut dict, &source)?;
                }
                for (name, value) in std::mem::take(&mut args.list_keywords) {
                    dict.insert(Value::str(name), value)?;
                }
                self.budget.check_items(dict.len())?;
                *self.frame.heap.dict_mut(object)? = dict;
                Value::None
            }
            "setdefault" => {
                args.expect_count(1, 2)?;
                let key = args.list_positional[0].clone();
                let default = args.list_positional.get(1).cloned().unwrap_or(Value::None);
                let dict = self.frame.heap.dict_mut(object)?;
                match dict.get(&key)?.cloned() {
                    Some(value) => value,
                    None => {
                        dict.insert(key, default.clone())?;
                        let length = dict.len();
                        self.budget.check_items(length)?;
                        default
                    }
                }
            }
            "copy" => {
                args.expect_count(0, 0)?;
                let dict = self.frame.heap.dict(object)?.clone();
                self.frame.heap.new_dict(dict)
            }
            "clear" => {
                args.expect_count(0, 0)?;
                self.frame.heap.dict_mut(object)?.clear();
                Value::None
            }
            other => return Err(Self::no_method("dict", other)),
        };
        Ok(value)
    }
}
