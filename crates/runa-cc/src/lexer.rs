use crate::diagnostic::{Code, Diagnostic};
use crate::source::SourceFile;
use runa_bin::Span;

/// A token of a module, with where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// What the token is.
    pub kind: TokenKind,
    /// Where it is, as byte offsets into the file.
    pub start: usize,
    /// Just past where it ends.
    pub end: usize,
}

/// What a token is, by Python's tokenizer rules.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// A name or a keyword.
    Name(String),
    /// An integer literal.
    Int(i64),
    /// A floating-point literal.
    Float(f64),
    /// A string literal, or an f-string, after Runa's dedent of triple-quoted text.
    Str(StrToken),
    /// An operator or a delimiter, as written.
    Op(&'static str),
    /// The end of a logical line.
    Newline,
    /// A line indented deeper than the one before.
    Indent,
    /// A line indented back out to an enclosing block.
    Dedent,
    /// The end of the file.
    End,
}

/// A string literal's content: plain text, or an f-string's parts.
#[derive(Debug, Clone, PartialEq)]
pub struct StrToken {
    /// The parts: one text part for a plain string.
    pub list_parts: Vec<RawPart>,
    /// Whether it was written `f"…"`.
    pub is_fstring: bool,
    /// Whether it was triple-quoted, and so dedented.
    pub is_triple: bool,
}

/// A part of a string token.
#[derive(Debug, Clone, PartialEq)]
pub enum RawPart {
    /// Text, escapes resolved and `{{` `}}` read as braces in an f-string.
    Text(String),
    /// A replacement field of an f-string, its expression left for the parser to read from the
    /// file.
    Field(RawField),
}

/// A replacement field of an f-string, as the tokenizer finds it.
#[derive(Debug, Clone, PartialEq)]
pub struct RawField {
    /// The byte offsets of the expression in the file.
    pub expr_start: usize,
    /// Just past the expression.
    pub expr_end: usize,
    /// The conversion after `!`, as written.
    pub conversion: Option<char>,
    /// The format spec after `:`, itself parts; `None` for none.
    pub spec: Option<Vec<RawPart>>,
    /// Where the whole field is, braces included.
    pub start: usize,
    /// Just past its closing brace.
    pub end: usize,
}

/// A character of a string's body and its byte offset in the file.
#[derive(Debug, Clone, Copy)]
struct SourceChar {
    character: char,
    offset: usize,
}

/// Reads a module, or an f-string field's expression, into tokens, reporting what does not lex.
pub struct Lexer<'a> {
    source: &'a SourceFile,
    text: &'a str,
    position: usize,
    limit: usize,
    list_indents: Vec<usize>,
    bracket_depth: usize,
    is_expression: bool,
    list_tokens: Vec<Token>,
    list_diagnostics: &'a mut Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    const LEXER_OPERATORS: [&'static str; 47] = [
        "**=", "//=", ">>=", "<<=", "...", "->", "**", "//", "==", "!=", "<=", ">=", "<<", ">>",
        "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "@=", ":=", "+", "-", "*", "/", "%", "@",
        "&", "|", "^", "~", "<", ">", "(", ")", "[", "]", "{", "}", ",", ":", ".", ";", "=",
    ];
    const LEXER_TAB_WIDTH: usize = 8;
    const LEXER_STRING_PREFIXES: [&'static str; 14] = [
        "rb", "br", "Rb", "bR", "RB", "BR", "rf", "fr", "Rf", "fR", "RF", "FR", "rB", "Br",
    ];

    /// A lexer of a whole module.
    pub fn new(source: &'a SourceFile, list_diagnostics: &'a mut Vec<Diagnostic>) -> Lexer<'a> {
        Lexer {
            source,
            text: source.text(),
            position: 0,
            limit: source.text().len(),
            list_indents: vec![0],
            bracket_depth: 0,
            is_expression: false,
            list_tokens: Vec::new(),
            list_diagnostics,
        }
    }

    /// A lexer of an f-string field's expression: the bytes `start..end` of the file, read as if
    /// inside brackets, so line breaks join and no indentation is read.
    pub fn for_expression(
        source: &'a SourceFile,
        start: usize,
        end: usize,
        list_diagnostics: &'a mut Vec<Diagnostic>,
    ) -> Lexer<'a> {
        Lexer {
            source,
            text: source.text(),
            position: start,
            limit: end,
            list_indents: vec![0],
            bracket_depth: 1,
            is_expression: true,
            list_tokens: Vec::new(),
            list_diagnostics,
        }
    }

    /// Read every token, ending with `End`.
    pub fn lex(mut self) -> Vec<Token> {
        let mut is_line_start = !self.is_expression;
        while self.position < self.limit {
            if is_line_start {
                if self.line_start() {
                    continue;
                }
                is_line_start = false;
            }
            let Some(character) = self.peek() else {
                break;
            };
            match character {
                ' ' | '\t' | '\u{c}' => self.position += character.len_utf8(),
                '\r' => self.position += 1,
                '\n' => {
                    self.position += 1;
                    if self.bracket_depth == 0 && !self.is_expression {
                        self.push_at(TokenKind::Newline, self.position - 1, self.position);
                        is_line_start = true;
                    }
                }
                '#' => self.skip_comment(),
                '\\' => self.continuation(),
                _ => self.token(character),
            }
        }
        if !self.is_expression {
            let is_after_newline = matches!(
                self.list_tokens.last().map(|token| &token.kind),
                None | Some(TokenKind::Newline)
            );
            if !is_after_newline {
                self.push_at(TokenKind::Newline, self.limit, self.limit);
            }
            while self.list_indents.len() > 1 {
                self.list_indents.pop();
                self.push_at(TokenKind::Dedent, self.limit, self.limit);
            }
        }
        self.push_at(TokenKind::End, self.limit, self.limit);
        self.list_tokens
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.position..self.limit)?.chars().next()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.text.get(offset..self.limit)?.chars().next()
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.position..self.limit).unwrap_or_default()
    }

    fn span(&self, start: usize, end: usize) -> Span {
        self.source.span(start..end)
    }

    fn push_at(&mut self, kind: TokenKind, start: usize, end: usize) {
        self.list_tokens.push(Token { kind, start, end });
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        self.list_diagnostics.push(diagnostic);
    }

    /// Read a line's indentation. Returns whether the line is blank or a comment, and so read whole.
    fn line_start(&mut self) -> bool {
        let start = self.position;
        let mut width = 0;
        let mut tab_at = None;
        while let Some(character) = self.peek() {
            match character {
                ' ' => width += 1,
                '\t' => {
                    tab_at.get_or_insert(self.position);
                    width += Self::LEXER_TAB_WIDTH;
                }
                '\u{c}' => {}
                _ => break,
            }
            self.position += 1;
        }
        match self.peek() {
            None | Some('\n') | Some('\r') | Some('#') => {
                if self.peek() == Some('#') {
                    self.skip_comment();
                }
                if self.peek() == Some('\r') {
                    self.position += 1;
                }
                if self.peek() == Some('\n') {
                    self.position += 1;
                }
                return true;
            }
            _ => {}
        }
        if let Some(tab) = tab_at {
            self.report(
                Diagnostic::new(
                    Code::TabIndent,
                    self.span(tab, tab + 1),
                    "a tab in the indentation",
                )
                .with_note("indent with spaces; 4 a level is usual"),
            );
        }
        let current = self.list_indents.last().copied().unwrap_or(0);
        if width > current {
            self.list_indents.push(width);
            self.push_at(TokenKind::Indent, start, self.position);
        } else if width < current {
            while self
                .list_indents
                .last()
                .is_some_and(|indent| *indent > width)
            {
                self.list_indents.pop();
                self.push_at(TokenKind::Dedent, self.position, self.position);
            }
            if self.list_indents.last().copied().unwrap_or(0) != width {
                self.report(
                    Diagnostic::new(
                        Code::InconsistentIndent,
                        self.span(start, self.position),
                        "this line is indented unlike any block around it",
                    )
                    .with_note("indent a line as far as the lines before it in its block"),
                );
                self.list_indents.push(width);
            }
        }
        false
    }

    fn skip_comment(&mut self) {
        while let Some(character) = self.peek() {
            if character == '\n' {
                break;
            }
            self.position += character.len_utf8();
        }
    }

    fn continuation(&mut self) {
        let start = self.position;
        self.position += 1;
        if self.peek() == Some('\r') {
            self.position += 1;
        }
        if self.peek() == Some('\n') {
            self.position += 1;
            return;
        }
        self.report(Diagnostic::new(
            Code::UnexpectedCharacter,
            self.span(start, start + 1),
            "a backslash outside text ends a line it continues; nothing may follow it",
        ));
    }

    fn token(&mut self, character: char) {
        let start = self.position;
        if character.is_ascii_digit()
            || (character == '.' && self.peek_at(start + 1).is_some_and(|c| c.is_ascii_digit()))
        {
            self.number();
            return;
        }
        if character == '"' || character == '\'' {
            self.string(start, start, "");
            return;
        }
        if Self::is_name_start(character) {
            let mut end = start;
            for (offset, next) in self.rest().char_indices() {
                if !Self::is_name_char(next) {
                    break;
                }
                end = start + offset + next.len_utf8();
            }
            let word = &self.text[start..end];
            let is_prefix = word.len() <= 2
                && (["r", "R", "f", "F", "b", "B", "u", "U"].contains(&word)
                    || Self::LEXER_STRING_PREFIXES.contains(&word));
            if is_prefix && matches!(self.peek_at(end), Some('"') | Some('\'')) {
                self.string(start, end, word);
                return;
            }
            self.position = end;
            self.push_at(TokenKind::Name(word.to_string()), start, end);
            return;
        }
        for operator in Self::LEXER_OPERATORS {
            if self.rest().starts_with(operator) {
                self.position += operator.len();
                match operator {
                    "(" | "[" | "{" => self.bracket_depth += 1,
                    ")" | "]" | "}" => self.bracket_depth = self.bracket_depth.saturating_sub(1),
                    _ => {}
                }
                self.push_at(TokenKind::Op(operator), start, self.position);
                return;
            }
        }
        self.position += character.len_utf8();
        self.report(Diagnostic::new(
            Code::UnexpectedCharacter,
            self.span(start, self.position),
            format!("{character:?} begins no token"),
        ));
    }

    /// Whether a character may begin a name: a letter, of any script, or `_`.
    pub fn is_name_start(character: char) -> bool {
        character == '_' || character.is_alphabetic()
    }

    /// Whether a character may continue a name.
    pub fn is_name_char(character: char) -> bool {
        character == '_' || character.is_alphanumeric()
    }

    fn number(&mut self) {
        let start = self.position;
        let rest = self.rest();
        let mut end = 0;
        let bytes = rest.as_bytes();
        let is_radix = bytes.len() > 1
            && bytes[0] == b'0'
            && matches!(bytes[1], b'x' | b'X' | b'o' | b'O' | b'b' | b'B');
        if is_radix {
            end = 2;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            let radix = match bytes[1] {
                b'x' | b'X' => 16,
                b'o' | b'O' => 8,
                _ => 2,
            };
            let digits: String = rest[2..end].chars().filter(|c| *c != '_').collect();
            self.position = start + end;
            match i64::from_str_radix(&digits, radix) {
                Ok(value) => self.push_at(TokenKind::Int(value), start, start + end),
                Err(_) => self.number_fault(start, start + end, "this number does not read"),
            }
            return;
        }
        let mut is_float = false;
        let digits_while = |from: usize| {
            let mut index = from;
            while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'_') {
                index += 1;
            }
            index
        };
        end = digits_while(end);
        if end < bytes.len() && bytes[end] == b'.' {
            is_float = true;
            end = digits_while(end + 1);
        }
        if end < bytes.len() && (bytes[end] == b'e' || bytes[end] == b'E') {
            let mut exponent = end + 1;
            if exponent < bytes.len() && (bytes[exponent] == b'+' || bytes[exponent] == b'-') {
                exponent += 1;
            }
            if exponent < bytes.len() && bytes[exponent].is_ascii_digit() {
                is_float = true;
                end = digits_while(exponent);
            }
        }
        let is_imaginary = end < bytes.len() && (bytes[end] == b'j' || bytes[end] == b'J');
        if is_imaginary {
            end += 1;
        }
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        self.position = start + end;
        let written = &rest[..end];
        if is_imaginary {
            self.report(
                Diagnostic::new(
                    Code::NotYetSupported,
                    self.span(start, start + end),
                    "Runa has no complex numbers",
                )
                .with_note("use a float, or a tuple of two"),
            );
            self.push_at(TokenKind::Int(0), start, start + end);
            return;
        }
        let cleaned: String = written.chars().filter(|c| *c != '_').collect();
        if is_float {
            match cleaned.parse::<f64>() {
                Ok(value) => self.push_at(TokenKind::Float(value), start, start + end),
                Err(_) => self.number_fault(start, start + end, "this number does not read"),
            }
            return;
        }
        let is_leading_zero =
            cleaned.len() > 1 && cleaned.starts_with('0') && cleaned.chars().any(|c| c != '0');
        if is_leading_zero {
            self.number_fault(
                start,
                start + end,
                "a number other than 0 does not begin with 0; write 0o for an octal one",
            );
            return;
        }
        match cleaned.parse::<i64>() {
            Ok(value) => self.push_at(TokenKind::Int(value), start, start + end),
            Err(_) if cleaned.chars().all(|c| c.is_ascii_digit()) => self.number_fault(
                start,
                start + end,
                "this integer does not fit in 64 bits, as every Runa int must",
            ),
            Err(_) => self.number_fault(start, start + end, "this number does not read"),
        }
    }

    fn number_fault(&mut self, start: usize, end: usize, message: &str) {
        self.report(Diagnostic::new(
            Code::UnexpectedCharacter,
            self.span(start, end),
            message,
        ));
        self.push_at(TokenKind::Int(0), start, end);
    }

    /// A string literal: `start` where its prefix begins, `quote_at` its opening quote.
    fn string(&mut self, start: usize, quote_at: usize, prefix: &str) {
        let lower = prefix.to_ascii_lowercase();
        let is_raw = lower.contains('r');
        let is_fstring = lower.contains('f');
        let is_bytes = lower.contains('b');
        let quote = self.peek_at(quote_at).unwrap_or('"');
        let triple: String = std::iter::repeat_n(quote, 3).collect();
        let is_triple = self.text[quote_at..self.limit].starts_with(&triple);
        let body_start = quote_at + if is_triple { 3 } else { 1 };
        let mut list_chars: Vec<SourceChar> = Vec::new();
        let mut index = body_start;
        let mut close = None;
        while index < self.limit {
            let Some(character) = self.peek_at(index) else {
                break;
            };
            if character == '\\' {
                let next = self.peek_at(index + 1);
                list_chars.push(SourceChar {
                    character,
                    offset: index,
                });
                if let Some(next) = next {
                    if next == '\n' && !is_triple && !is_raw {
                        index += 2;
                        list_chars.pop();
                        continue;
                    }
                    list_chars.push(SourceChar {
                        character: next,
                        offset: index + 1,
                    });
                    index += 1 + next.len_utf8();
                } else {
                    index += 1;
                }
                continue;
            }
            if is_triple {
                if self.text[index..self.limit].starts_with(&triple) {
                    close = Some(index);
                    break;
                }
            } else if character == quote {
                close = Some(index);
                break;
            } else if character == '\n' {
                break;
            }
            list_chars.push(SourceChar {
                character,
                offset: index,
            });
            index += character.len_utf8();
        }
        let Some(close) = close else {
            let closing = if is_triple { triple.as_str() } else { "\"" };
            self.report(
                Diagnostic::new(
                    Code::UnterminatedText,
                    self.span(start, body_start),
                    format!("this text never ends: close it with {closing}"),
                )
                .with_label("the text begins here"),
            );
            self.position = if is_triple { self.limit } else { index };
            if !is_triple {
                self.bracket_depth = usize::from(self.is_expression);
            }
            self.push_at(
                TokenKind::Str(StrToken {
                    list_parts: Vec::new(),
                    is_fstring,
                    is_triple,
                }),
                start,
                self.position,
            );
            return;
        };
        let end = close + if is_triple { 3 } else { 1 };
        self.position = end;
        if is_bytes {
            self.report(
                Diagnostic::new(
                    Code::NotYetSupported,
                    self.span(start, end),
                    "Runa has no bytes",
                )
                .with_note("use a str"),
            );
        }
        if is_triple {
            list_chars = Self::dedent(&list_chars);
        }
        let list_parts = if is_fstring {
            self.fstring_parts(&list_chars, is_raw, end)
        } else {
            vec![RawPart::Text(self.unescape(&list_chars, is_raw))]
        };
        self.push_at(
            TokenKind::Str(StrToken {
                list_parts,
                is_fstring,
                is_triple,
            }),
            start,
            end,
        );
    }

    /// Runa's dedent of triple-quoted text: the first line trimmed, the later lines' shared
    /// indentation removed and their trailing spaces dropped, and blank lines at either end dropped.
    fn dedent(list_chars: &[SourceChar]) -> Vec<SourceChar> {
        let mut list_lines: Vec<&[SourceChar]> = list_chars
            .split(|source_char| source_char.character == '\n')
            .collect();
        let list_head = if list_lines.is_empty() {
            &[][..]
        } else {
            list_lines.remove(0)
        };
        let common = list_lines
            .iter()
            .filter(|line| line.iter().any(|c| !c.character.is_whitespace()))
            .map(|line| line.iter().take_while(|c| c.character == ' ').count())
            .min()
            .unwrap_or(0);
        let mut list_text_lines: Vec<&[SourceChar]> = vec![Self::trim(list_head, true)];
        for line in list_lines {
            list_text_lines.push(Self::trim(line.get(common..).unwrap_or_default(), false));
        }
        while list_text_lines.first().is_some_and(|line| line.is_empty()) {
            list_text_lines.remove(0);
        }
        while list_text_lines.last().is_some_and(|line| line.is_empty()) {
            list_text_lines.pop();
        }
        let mut list_content = Vec::new();
        for (line_number, line) in list_text_lines.iter().enumerate() {
            if line_number > 0 {
                let offset = list_content
                    .last()
                    .map_or(0, |c: &SourceChar| c.offset + c.character.len_utf8());
                list_content.push(SourceChar {
                    character: '\n',
                    offset,
                });
            }
            list_content.extend_from_slice(line);
        }
        list_content
    }

    fn trim(list_chars: &[SourceChar], is_both_ends: bool) -> &[SourceChar] {
        let mut start = 0;
        if is_both_ends {
            while list_chars
                .get(start)
                .is_some_and(|c| c.character.is_whitespace())
            {
                start += 1;
            }
        }
        let mut end = list_chars.len();
        while end > start && list_chars[end - 1].character.is_whitespace() {
            end -= 1;
        }
        &list_chars[start..end]
    }

    /// Text with Python's escapes resolved, unless raw; an unknown escape is refused.
    fn unescape(&mut self, list_chars: &[SourceChar], is_raw: bool) -> String {
        let mut text = String::new();
        let mut index = 0;
        while index < list_chars.len() {
            let source_char = list_chars[index];
            if source_char.character != '\\' || is_raw {
                text.push(source_char.character);
                index += 1;
                continue;
            }
            let Some(next) = list_chars.get(index + 1).map(|c| c.character) else {
                text.push('\\');
                index += 1;
                continue;
            };
            index += 2;
            match next {
                '\n' => {}
                '\\' => text.push('\\'),
                '\'' => text.push('\''),
                '"' => text.push('"'),
                'n' => text.push('\n'),
                't' => text.push('\t'),
                'r' => text.push('\r'),
                'a' => text.push('\u{7}'),
                'b' => text.push('\u{8}'),
                'f' => text.push('\u{c}'),
                'v' => text.push('\u{b}'),
                '0'..='7' => {
                    let mut value = next.to_digit(8).unwrap_or(0);
                    let mut count = 1;
                    while count < 3 {
                        let Some(digit) =
                            list_chars.get(index).and_then(|c| c.character.to_digit(8))
                        else {
                            break;
                        };
                        value = value * 8 + digit;
                        index += 1;
                        count += 1;
                    }
                    text.push(char::from_u32(value).unwrap_or('\u{fffd}'));
                }
                'x' | 'u' | 'U' => {
                    let width = match next {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let digits: String = list_chars
                        .get(index..index + width)
                        .unwrap_or_default()
                        .iter()
                        .map(|c| c.character)
                        .collect();
                    match u32::from_str_radix(&digits, 16)
                        .ok()
                        .and_then(char::from_u32)
                    {
                        Some(character) if digits.len() == width => {
                            text.push(character);
                            index += width;
                        }
                        _ => self.unknown_escape(source_char.offset, next),
                    }
                }
                'N' => self.unknown_escape(source_char.offset, next),
                other => self.unknown_escape(source_char.offset, other),
            }
        }
        text
    }

    fn unknown_escape(&mut self, offset: usize, character: char) {
        self.report(
            Diagnostic::new(
                Code::UnknownEscape,
                self.span(offset, offset + 1 + character.len_utf8()),
                format!("\\{character} is not an escape"),
            )
            .with_note(
                "write \\\\ for a backslash, or a raw string r\"…\" to keep backslashes as written",
            ),
        );
    }

    /// The parts of an f-string's body.
    fn fstring_parts(
        &mut self,
        list_chars: &[SourceChar],
        is_raw: bool,
        end: usize,
    ) -> Vec<RawPart> {
        let mut index = 0;
        self.fstring_until(list_chars, &mut index, is_raw, false, end)
    }

    /// Read f-string parts from `index` to the end, or, inside a format spec, to its closing `}`.
    fn fstring_until(
        &mut self,
        list_chars: &[SourceChar],
        index: &mut usize,
        is_raw: bool,
        is_spec: bool,
        end: usize,
    ) -> Vec<RawPart> {
        let mut list_parts = Vec::new();
        let mut list_text: Vec<SourceChar> = Vec::new();
        while *index < list_chars.len() {
            let source_char = list_chars[*index];
            let next = list_chars.get(*index + 1).map(|c| c.character);
            match source_char.character {
                '{' if next == Some('{') && !is_spec => {
                    list_text.push(source_char);
                    *index += 2;
                }
                '}' if next == Some('}') && !is_spec => {
                    list_text.push(source_char);
                    *index += 2;
                }
                '}' if is_spec => break,
                '}' => {
                    self.report(
                        Diagnostic::new(
                            Code::StrayBrace,
                            self.span(source_char.offset, source_char.offset + 1),
                            "a } in an f-string closes no field",
                        )
                        .with_note("write }} for a brace"),
                    );
                    *index += 1;
                }
                '{' => {
                    if !list_text.is_empty() {
                        let text = self.unescape(&list_text, is_raw);
                        list_parts.push(RawPart::Text(text));
                        list_text.clear();
                    }
                    if let Some(field) = self.fstring_field(list_chars, index, is_raw, end) {
                        list_parts.push(RawPart::Field(field));
                    }
                }
                _ => {
                    list_text.push(source_char);
                    *index += 1;
                }
            }
        }
        if !list_text.is_empty() {
            let text = self.unescape(&list_text, is_raw);
            list_parts.push(RawPart::Text(text));
        }
        list_parts
    }

    /// A replacement field starting at its `{`, leaving `index` just past its `}`.
    fn fstring_field(
        &mut self,
        list_chars: &[SourceChar],
        index: &mut usize,
        is_raw: bool,
        end: usize,
    ) -> Option<RawField> {
        let open = list_chars[*index];
        *index += 1;
        let expr_start_index = *index;
        let mut depth = 0usize;
        let mut quote: Option<char> = None;
        let mut expr_end_index = None;
        while *index < list_chars.len() {
            let character = list_chars[*index].character;
            let next = list_chars.get(*index + 1).map(|c| c.character);
            if let Some(open_quote) = quote {
                if character == open_quote {
                    quote = None;
                }
                *index += 1;
                continue;
            }
            match character {
                '\'' | '"' => quote = Some(character),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                '}' if depth > 0 => depth -= 1,
                '}' => {
                    expr_end_index = Some(*index);
                    break;
                }
                '!' if depth == 0 && next != Some('=') => {
                    expr_end_index = Some(*index);
                    break;
                }
                ':' if depth == 0 => {
                    expr_end_index = Some(*index);
                    break;
                }
                '=' if depth == 0
                    && matches!(next, Some('}') | Some('!') | Some(':'))
                    && !matches!(
                        list_chars.get(index.wrapping_sub(1)).map(|c| c.character),
                        Some('=') | Some('!') | Some('<') | Some('>')
                    ) =>
                {
                    let at = list_chars[*index].offset;
                    self.report(
                        Diagnostic::new(
                            Code::NotSupported,
                            self.span(at, at + 1),
                            "Runa has no self-documenting f-string fields",
                        )
                        .with_note("write the name before the field: f\"x={x}\""),
                    );
                    expr_end_index = Some(*index);
                    *index += 1;
                    break;
                }
                _ => {}
            }
            *index += 1;
        }
        let Some(expr_end_index) = expr_end_index else {
            self.report(
                Diagnostic::new(
                    Code::StrayBrace,
                    self.span(open.offset, open.offset + 1),
                    "this { in an f-string never closes",
                )
                .with_note("close the field with }, or write {{ for a brace"),
            );
            return None;
        };
        let expr_start = list_chars
            .get(expr_start_index)
            .map_or(open.offset + 1, |c| c.offset);
        let expr_end = if expr_end_index > expr_start_index {
            let last = list_chars[expr_end_index - 1];
            last.offset + last.character.len_utf8()
        } else {
            expr_start
        };
        let is_empty = list_chars[expr_start_index..expr_end_index]
            .iter()
            .all(|c| c.character.is_whitespace());
        if is_empty {
            self.report(
                Diagnostic::new(
                    Code::StrayBrace,
                    self.span(open.offset, expr_end + 1),
                    "an f-string field holds no expression",
                )
                .with_note("write {{ and }} for braces"),
            );
        }
        let mut conversion = None;
        if list_chars.get(*index).map(|c| c.character) == Some('!') {
            conversion = list_chars.get(*index + 1).map(|c| c.character);
            *index += 2;
        }
        let mut spec = None;
        if list_chars.get(*index).map(|c| c.character) == Some(':') {
            *index += 1;
            spec = Some(self.fstring_until(list_chars, index, is_raw, true, end));
        }
        let close = list_chars.get(*index).copied();
        let field_end = match close {
            Some(source_char) if source_char.character == '}' => {
                *index += 1;
                source_char.offset + 1
            }
            _ => {
                self.report(
                    Diagnostic::new(
                        Code::StrayBrace,
                        self.span(open.offset, open.offset + 1),
                        "this { in an f-string never closes",
                    )
                    .with_note("close the field with }"),
                );
                end
            }
        };
        (!is_empty).then_some(RawField {
            expr_start,
            expr_end,
            conversion,
            spec,
            start: open.offset,
            end: field_end,
        })
    }
}
