use crate::failure::Failure;

/// A parsed format spec of Python's mini-language:
/// `[[fill]align][sign][z][#][0][width][grouping][.precision][type]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormatSpec {
    /// The fill character.
    pub fill: Option<char>,
    /// `<`, `>`, `^` or `=`.
    pub align: Option<char>,
    /// `+`, `-` or ` `.
    pub sign: Option<char>,
    /// Whether `z` turns a negative zero positive.
    pub is_zero_coerced: bool,
    /// Whether `#` asks for the alternate form.
    pub is_alternate: bool,
    /// Whether `0` pads with zeros after the sign.
    pub is_zero_padded: bool,
    /// The least width, in characters.
    pub width: Option<usize>,
    /// `,` or `_`.
    pub grouping: Option<char>,
    /// The precision.
    pub precision: Option<usize>,
    /// The presentation type.
    pub kind: Option<char>,
}

/// How Python writes numbers: `repr()` of a float, and the format spec mini-language.
pub struct NumberFormat;

impl NumberFormat {
    const REPR_EXPONENT_HIGH: i32 = 16;
    const REPR_EXPONENT_LOW: i32 = -4;
    const DEFAULT_PRECISION: usize = 6;

    /// A float as Python's `repr()` and `str()` write it: the shortest digits that read back the
    /// same, in fixed notation from 1e-4 to below 1e16, else scientific.
    pub fn float_repr(value: f64) -> String {
        if value.is_nan() {
            return "nan".to_string();
        }
        if value.is_infinite() {
            return if value > 0.0 { "inf" } else { "-inf" }.to_string();
        }
        if value == 0.0 {
            return if value.is_sign_negative() {
                "-0.0"
            } else {
                "0.0"
            }
            .to_string();
        }
        let (is_negative, digits, exponent) = Self::shortest_digits(value);
        let sign = if is_negative { "-" } else { "" };
        if (Self::REPR_EXPONENT_LOW..Self::REPR_EXPONENT_HIGH).contains(&exponent) {
            let body = Self::fixed_from_digits(&digits, exponent);
            let body = if body.contains('.') {
                body
            } else {
                format!("{body}.0")
            };
            format!("{sign}{body}")
        } else {
            let mantissa = if digits.len() > 1 {
                format!("{}.{}", &digits[..1], &digits[1..])
            } else {
                digits
            };
            format!("{sign}{mantissa}{}", Self::exponent_text(exponent))
        }
    }

    /// The shortest round-trip digits of a finite, non-zero float, and its decimal exponent: the
    /// value is `0.d1d2… × 10^(exponent + 1)`, `d1.d2… × 10^exponent`.
    fn shortest_digits(value: f64) -> (bool, String, i32) {
        let text = format!("{:e}", value.abs());
        Self::split_scientific(&text, value.is_sign_negative())
    }

    fn split_scientific(text: &str, is_negative: bool) -> (bool, String, i32) {
        let (mantissa, exponent) = text.split_once('e').unwrap_or((text, "0"));
        let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
        (is_negative, digits, exponent.parse().unwrap_or(0))
    }

    /// Digits `d1d2…` with exponent `e` in fixed notation, with no trailing `.`.
    fn fixed_from_digits(digits: &str, exponent: i32) -> String {
        let count = i32::try_from(digits.len()).unwrap_or(i32::MAX);
        if exponent < 0 {
            let zeros = usize::try_from(-exponent - 1).unwrap_or(0);
            format!("0.{}{digits}", "0".repeat(zeros))
        } else if exponent + 1 >= count {
            let zeros = usize::try_from(exponent + 1 - count).unwrap_or(0);
            format!("{digits}{}", "0".repeat(zeros))
        } else {
            let split = usize::try_from(exponent + 1).unwrap_or(0);
            format!("{}.{}", &digits[..split], &digits[split..])
        }
    }

    fn exponent_text(exponent: i32) -> String {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("e{sign}{:02}", exponent.unsigned_abs())
    }

    /// A float in scientific notation with some digits after the point, as `%e` writes it.
    fn scientific(value: f64, precision: usize, is_upper: bool) -> String {
        let text = format!("{:.precision$e}", value.abs());
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let out = format!("{mantissa}{}", Self::exponent_text(exponent));
        if is_upper { out.to_uppercase() } else { out }
    }

    /// A float as `g` writes it, without its sign.
    fn general(value: f64, precision: usize, is_alternate: bool, is_upper: bool) -> String {
        let precision = precision.max(1);
        let value = value.abs();
        if value == 0.0 {
            let mut out = "0".to_string();
            if is_alternate && precision > 1 {
                out = format!("0.{}", "0".repeat(precision - 1));
            }
            return out;
        }
        let rounded = format!("{:.*e}", precision - 1, value);
        let exponent: i32 = rounded
            .split_once('e')
            .and_then(|(_, exponent)| exponent.parse().ok())
            .unwrap_or(0);
        let precision_i = i32::try_from(precision).unwrap_or(i32::MAX);
        let mut out = if exponent >= Self::REPR_EXPONENT_LOW && exponent < precision_i {
            let decimals = usize::try_from(precision_i - 1 - exponent).unwrap_or(0);
            format!("{value:.decimals$}")
        } else {
            Self::scientific(value, precision - 1, is_upper)
        };
        if !is_alternate {
            out = Self::strip_zeros(&out);
        } else if !out.contains('.') {
            match out.find(['e', 'E']) {
                Some(position) => out.insert(position, '.'),
                None => out.push('.'),
            }
        }
        out
    }

    /// Drop the zeros after a point, and the point when nothing is left after it.
    fn strip_zeros(text: &str) -> String {
        let (body, exponent) = match text.find(['e', 'E']) {
            Some(position) => text.split_at(position),
            None => (text, ""),
        };
        let body = if body.contains('.') {
            body.trim_end_matches('0').trim_end_matches('.')
        } else {
            body
        };
        format!("{body}{exponent}")
    }

    /// Group the digits of an integer part, `1,234`.
    fn group(digits: &str, separator: char, size: usize) -> String {
        let list_chars: Vec<char> = digits.chars().collect();
        let mut out = String::new();
        for (index, character) in list_chars.iter().enumerate() {
            if index > 0 && (list_chars.len() - index) % size == 0 {
                out.push(separator);
            }
            out.push(*character);
        }
        out
    }
}

impl FormatSpec {
    /// Parse a spec.
    ///
    /// # Errors
    ///
    /// A `ValueError` for a spec that does not parse.
    pub fn parse(text: &str) -> Result<FormatSpec, Failure> {
        let list_chars: Vec<char> = text.chars().collect();
        let mut spec = FormatSpec::default();
        let mut index = 0;
        let is_align = |character: char| matches!(character, '<' | '>' | '^' | '=');
        if list_chars.len() >= 2 && is_align(list_chars[1]) {
            spec.fill = Some(list_chars[0]);
            spec.align = Some(list_chars[1]);
            index = 2;
        } else if list_chars
            .first()
            .is_some_and(|character| is_align(*character))
        {
            spec.align = list_chars.first().copied();
            index = 1;
        }
        if let Some(sign) = list_chars
            .get(index)
            .filter(|c| matches!(c, '+' | '-' | ' '))
        {
            spec.sign = Some(*sign);
            index += 1;
        }
        if list_chars.get(index) == Some(&'z') {
            spec.is_zero_coerced = true;
            index += 1;
        }
        if list_chars.get(index) == Some(&'#') {
            spec.is_alternate = true;
            index += 1;
        }
        if list_chars.get(index) == Some(&'0') {
            spec.is_zero_padded = true;
            index += 1;
        }
        let width_start = index;
        while list_chars.get(index).is_some_and(char::is_ascii_digit) {
            index += 1;
        }
        if index > width_start {
            let width: String = list_chars[width_start..index].iter().collect();
            spec.width = width.parse().ok();
        }
        if let Some(grouping) = list_chars.get(index).filter(|c| matches!(c, ',' | '_')) {
            spec.grouping = Some(*grouping);
            index += 1;
        }
        if list_chars.get(index) == Some(&'.') {
            index += 1;
            let precision_start = index;
            while list_chars.get(index).is_some_and(char::is_ascii_digit) {
                index += 1;
            }
            if index == precision_start {
                return Err(Failure::value_error("Format specifier missing precision"));
            }
            let precision: String = list_chars[precision_start..index].iter().collect();
            spec.precision = precision.parse().ok();
        }
        if let Some(kind) = list_chars.get(index) {
            spec.kind = Some(*kind);
            index += 1;
        }
        if index != list_chars.len() {
            return Err(Failure::value_error("Invalid format specifier"));
        }
        Ok(spec)
    }

    /// Format text.
    ///
    /// # Errors
    ///
    /// A `ValueError` for a spec text does not take.
    pub fn apply_str(&self, text: &str) -> Result<String, Failure> {
        if !matches!(self.kind, None | Some('s')) {
            return Err(Failure::value_error(format!(
                "Unknown format code '{}' for object of type 'str'",
                self.kind.unwrap_or('s')
            )));
        }
        if self.sign.is_some() {
            return Err(Failure::value_error(
                "Sign not allowed in string format specifier",
            ));
        }
        if self.align == Some('=') {
            return Err(Failure::value_error(
                "'=' alignment not allowed in string format specifier",
            ));
        }
        let body: String = match self.precision {
            Some(precision) => text.chars().take(precision).collect(),
            None => text.to_string(),
        };
        Ok(self.pad("", &body, '<'))
    }

    /// Format an integer.
    ///
    /// # Errors
    ///
    /// A `ValueError` for a spec an integer does not take.
    pub fn apply_int(&self, value: i64) -> Result<String, Failure> {
        let kind = self.kind.unwrap_or('d');
        if matches!(kind, 'e' | 'E' | 'f' | 'F' | 'g' | 'G' | '%') {
            return self.apply_float(Self::int_to_float(value));
        }
        if self.precision.is_some() {
            return Err(Failure::value_error(
                "Precision not allowed in integer format specifier",
            ));
        }
        let magnitude = value.unsigned_abs();
        let (prefix, digits, group_size) = match kind {
            'd' | 'n' => ("", magnitude.to_string(), 3),
            'b' => ("0b", format!("{magnitude:b}"), 4),
            'o' => ("0o", format!("{magnitude:o}"), 4),
            'x' => ("0x", format!("{magnitude:x}"), 4),
            'X' => ("0X", format!("{magnitude:X}"), 4),
            'c' => {
                let character = u32::try_from(value)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| Failure::value_error("%c arg not in range(0x110000)"))?;
                return Ok(self.pad("", &character.to_string(), '<'));
            }
            other => {
                return Err(Failure::value_error(format!(
                    "Unknown format code '{other}' for object of type 'int'"
                )));
            }
        };
        let digits = match self.grouping {
            Some(separator) => NumberFormat::group(&digits, separator, group_size),
            None => digits,
        };
        let prefix = if self.is_alternate { prefix } else { "" };
        let sign = self.sign_text(value < 0);
        Ok(self.pad(&format!("{sign}{prefix}"), &digits, '>'))
    }

    /// Format a float.
    ///
    /// # Errors
    ///
    /// A `ValueError` for a spec a float does not take.
    pub fn apply_float(&self, value: f64) -> Result<String, Failure> {
        let mut value = value;
        if self.is_zero_coerced && value == 0.0 {
            value = 0.0;
        }
        let is_upper = matches!(self.kind, Some('E' | 'F' | 'G'));
        let body = if value.is_nan() {
            "nan".to_string()
        } else if value.is_infinite() {
            "inf".to_string()
        } else {
            match self.kind {
                Some('f' | 'F') => {
                    let precision = self.precision.unwrap_or(NumberFormat::DEFAULT_PRECISION);
                    let mut out = format!("{:.precision$}", value.abs());
                    if self.is_alternate && precision == 0 {
                        out.push('.');
                    }
                    out
                }
                Some('e' | 'E') => {
                    let precision = self.precision.unwrap_or(NumberFormat::DEFAULT_PRECISION);
                    let mut out = NumberFormat::scientific(value, precision, is_upper);
                    if self.is_alternate && precision == 0 {
                        if let Some(position) = out.find(['e', 'E']) {
                            out.insert(position, '.');
                        }
                    }
                    out
                }
                Some('g' | 'G' | 'n') => NumberFormat::general(
                    value,
                    self.precision.unwrap_or(NumberFormat::DEFAULT_PRECISION),
                    self.is_alternate,
                    is_upper,
                ),
                Some('%') => {
                    let precision = self.precision.unwrap_or(NumberFormat::DEFAULT_PRECISION);
                    format!("{:.precision$}%", (value * 100.0).abs())
                }
                None => match self.precision {
                    Some(precision) => {
                        let out = NumberFormat::general(value, precision, self.is_alternate, false);
                        if out.contains(['.', 'e']) {
                            out
                        } else {
                            format!("{out}.0")
                        }
                    }
                    None => NumberFormat::float_repr(value.abs()),
                },
                Some(other) => {
                    return Err(Failure::value_error(format!(
                        "Unknown format code '{other}' for object of type 'float'"
                    )));
                }
            }
        };
        let body = if is_upper { body.to_uppercase() } else { body };
        let body = match self.grouping {
            Some(separator) if value.is_finite() => {
                let split = body
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(body.len());
                let (integer, rest) = body.split_at(split);
                format!("{}{rest}", NumberFormat::group(integer, separator, 3))
            }
            _ => body,
        };
        let sign = self.sign_text(value.is_sign_negative() && !value.is_nan());
        Ok(self.pad(sign, &body, '>'))
    }

    fn sign_text(&self, is_negative: bool) -> &'static str {
        match (is_negative, self.sign) {
            (true, _) => "-",
            (false, Some('+')) => "+",
            (false, Some(' ')) => " ",
            _ => "",
        }
    }

    /// Pad a sign and a body to the width, by the alignment, or by default to one side.
    fn pad(&self, sign: &str, body: &str, default_align: char) -> String {
        let length = sign.chars().count() + body.chars().count();
        let width = self.width.unwrap_or(0);
        if length >= width {
            return format!("{sign}{body}");
        }
        let (fill, align) = if self.is_zero_padded && self.fill.is_none() && self.align.is_none() {
            ('0', '=')
        } else {
            (
                self.fill.unwrap_or(' '),
                self.align.unwrap_or(default_align),
            )
        };
        let padding = width - length;
        let fill_of = |count: usize| fill.to_string().repeat(count);
        match align {
            '<' => format!("{sign}{body}{}", fill_of(padding)),
            '^' => format!(
                "{}{sign}{body}{}",
                fill_of(padding / 2),
                fill_of(padding - padding / 2)
            ),
            '=' => format!("{sign}{}{body}", fill_of(padding)),
            _ => format!("{}{sign}{body}", fill_of(padding)),
        }
    }

    /// An integer as the nearest double, as Python converts one.
    #[allow(clippy::cast_precision_loss)]
    fn int_to_float(value: i64) -> f64 {
        value as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_repr_as_python_does() {
        let list_cases = [
            (0.1, "0.1"),
            (1e16, "1e+16"),
            (1e-5, "1e-05"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (-0.0, "-0.0"),
            (3.0, "3.0"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
            (2.5e-7, "2.5e-07"),
            (1e15, "1000000000000000.0"),
            (0.0001, "0.0001"),
            (123.456, "123.456"),
            (1.5e300, "1.5e+300"),
        ];
        for (value, expected) in list_cases {
            assert_eq!(NumberFormat::float_repr(value), expected, "{value}");
        }
    }

    #[test]
    fn specs_format_as_python_does() {
        let float = |spec: &str, value: f64| FormatSpec::parse(spec).unwrap().apply_float(value);
        let int = |spec: &str, value: i64| FormatSpec::parse(spec).unwrap().apply_int(value);
        let text = |spec: &str, value: &str| FormatSpec::parse(spec).unwrap().apply_str(value);
        assert_eq!(float(".1%", 0.256).unwrap(), "25.6%");
        assert_eq!(int(">8,", 1234567).unwrap(), "1,234,567");
        assert_eq!(int(">10,", 1234567).unwrap(), " 1,234,567");
        assert_eq!(float("08.3f", 1.23456).unwrap(), "0001.235");
        assert_eq!(float("08.3f", -1.23456).unwrap(), "-001.235");
        assert_eq!(int("#x", 255).unwrap(), "0xff");
        assert_eq!(int("#b", 5).unwrap(), "0b101");
        assert_eq!(int("X", 255).unwrap(), "FF");
        assert_eq!(text("^10", "hi").unwrap(), "    hi    ");
        assert_eq!(text("*<5", "ab").unwrap(), "ab***");
        assert_eq!(text(".2", "abcdef").unwrap(), "ab");
        assert_eq!(float("e", 12345.678).unwrap(), "1.234568e+04");
        assert_eq!(float("E", 0.000123).unwrap(), "1.230000E-04");
        assert_eq!(float("g", 12345.678).unwrap(), "12345.7");
        assert_eq!(float("g", 0.00001234).unwrap(), "1.234e-05");
        assert_eq!(float("g", 1234567.0).unwrap(), "1.23457e+06");
        assert_eq!(float("g", 100.0).unwrap(), "100");
        assert_eq!(int("_d", 1000000).unwrap(), "1_000_000");
        assert_eq!(int("_x", 0xffffff).unwrap(), "ff_ffff");
        assert_eq!(int("+d", 5).unwrap(), "+5");
        assert_eq!(int(" d", 5).unwrap(), " 5");
        assert_eq!(int("05d", -42).unwrap(), "-0042");
        assert_eq!(int("=+6", 42).unwrap(), "+   42");
        assert_eq!(float(".2f", 2.675).unwrap(), "2.67");
        assert_eq!(float(".0f", 2.5).unwrap(), "2");
        assert_eq!(float(".3", 1.0).unwrap(), "1.0");
        assert_eq!(float(".2", 1234.5).unwrap(), "1.2e+03");
        assert_eq!(float("", 1e16).unwrap(), "1e+16");
        assert_eq!(float(",.2f", 1234567.891).unwrap(), "1,234,567.89");
        assert_eq!(float("z.1f", -0.0).unwrap(), "0.0");
        assert_eq!(float(".1f", -0.0).unwrap(), "-0.0");
        assert_eq!(int(".2f", 3).unwrap(), "3.00");
        assert_eq!(int("c", 65).unwrap(), "A");
        assert!(int(".2", 3).is_err());
        assert!(text("d", "x").is_err());
        assert!(FormatSpec::parse("10q5").is_err());
    }
}
