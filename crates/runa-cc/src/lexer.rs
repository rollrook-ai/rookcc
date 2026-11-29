use crate::ast::{Ident, Reference, Text, TextPart};
use crate::diagnostic::{Code, Diagnostic};
use crate::source::SourceFile;
use runa_bin::{Position, Span};

/// A character of the source and where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceChar {
    /// The character.
    pub character: char,
    /// Where it is.
    pub position: Position,
}

/// A symbol token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    /// `==`.
    EqualsEquals,
    /// `!=`.
    NotEquals,
    /// `=`.
    Equals,
    /// `(`.
    OpenParen,
    /// `)`.
    CloseParen,
    /// `[`.
    OpenBracket,
    /// `]`.
    CloseBracket,
    /// `,`.
    Comma,
    /// `.`.
    Dot,
}

/// What a token is.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// A word: a keyword or a name.
    Word(String),
    /// A whole number.
    Number(u64),
    /// A text literal.
    Text(Text),
    /// A symbol.
    Symbol(Symbol),
}

/// One token of a statement.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// What it is.
    pub kind: TokenKind,
    /// Where it is.
    pub span: Span,
}

/// A line that holds a statement: its indentation and its tokens. A triple-quoted text that spans
/// several lines of source belongs to the line it starts on.
#[derive(Debug, Clone, PartialEq)]
pub struct LogicalLine {
    /// How many characters it is indented by.
    pub indent: usize,
    /// Its tokens, at least one.
    pub list_tokens: Vec<Token>,
    /// From its first token to the end of its last.
    pub span: Span,
}

/// Splits a program's source into the lines that hold statements and their tokens, reporting what
/// is not a token.
pub struct Lexer<'a> {
    list_lines: Vec<Vec<SourceChar>>,
    list_line_ends: Vec<Position>,
    list_diagnostics: &'a mut Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    const LEXER_TRIPLE_QUOTE: [char; 3] = ['"', '"', '"'];
    /// How far a tab in the indentation, reported, counts for, so the lines after it still parse.
    const LEXER_TAB_WIDTH: usize = 2;
    const LEXER_TEXT_NOTE: &'static str = "write \\{ or \\} for a brace itself";

    /// A lexer over a source, reporting into a list of diagnostics.
    pub fn new(source: &SourceFile, list_diagnostics: &'a mut Vec<Diagnostic>) -> Lexer<'a> {
        let mut list_lines = Vec::new();
        let mut list_line_ends = Vec::new();
        let mut list_current = Vec::new();
        let mut position = Position {
            line: 1,
            column: 1,
            offset: 0,
        };
        for character in source.text().chars() {
            if character == '\n' {
                if list_current
                    .last()
                    .is_some_and(|last: &SourceChar| last.character == '\r')
                {
                    list_current.pop();
                }
                let end = list_current
                    .last()
                    .map_or(position, |last: &SourceChar| last.end());
                list_lines.push(std::mem::take(&mut list_current));
                list_line_ends.push(end);
                position = Position {
                    line: position.line + 1,
                    column: 1,
                    offset: position.offset + 1,
                };
                continue;
            }
            list_current.push(SourceChar {
                character,
                position,
            });
            position = Position {
                line: position.line,
                column: position.column + 1,
                offset: position.offset + character.len_utf8(),
            };
        }
        list_lines.push(list_current);
        list_line_ends.push(position);
        Lexer {
            list_lines,
            list_line_ends,
            list_diagnostics,
        }
    }

    /// Split the source into its statement lines.
    pub fn lex(mut self) -> Vec<LogicalLine> {
        let mut list_logical = Vec::new();
        let mut line_index = 0;
        while line_index < self.list_lines.len() {
            let (logical, next_index) = self.logical_line(line_index);
            if let Some(logical) = logical {
                list_logical.push(logical);
            }
            line_index = next_index;
        }
        list_logical
    }

    /// The statement line starting at a line of source, if it holds one, and the line after it.
    fn logical_line(&mut self, line_index: usize) -> (Option<LogicalLine>, usize) {
        let list_chars = self.list_lines[line_index].clone();
        let mut indent = 0;
        let mut index = 0;
        while let Some(source_char) = list_chars.get(index) {
            match source_char.character {
                ' ' => {
                    indent += 1;
                    index += 1;
                }
                '\t' => {
                    self.list_diagnostics.push(
                        Diagnostic::new(
                            Code::TabIndent,
                            source_char.span(),
                            "indent with spaces, not tabs",
                        )
                        .with_label("a tab"),
                    );
                    indent += Self::LEXER_TAB_WIDTH;
                    index += 1;
                }
                _ => break,
            }
        }
        if list_chars
            .get(index)
            .is_none_or(|first| first.character == '#')
        {
            return (None, line_index + 1);
        }
        let mut list_tokens = Vec::new();
        let mut current_line = line_index;
        let mut list_current = list_chars;
        while index < list_current.len() {
            let source_char = list_current[index];
            match source_char.character {
                ' ' | '\t' => index += 1,
                '#' => break,
                '"' if Self::starts_with(&list_current, index, &Self::LEXER_TRIPLE_QUOTE) => {
                    let Some((token, line_after, index_after)) =
                        self.triple_text(current_line, index)
                    else {
                        return (Self::logical(indent, list_tokens), self.list_lines.len());
                    };
                    list_tokens.push(token);
                    if line_after != current_line {
                        current_line = line_after;
                        list_current = self.list_lines[current_line].clone();
                    }
                    index = index_after;
                }
                '"' => {
                    let (token, index_after) = self.text(&list_current, index, current_line);
                    list_tokens.extend(token);
                    index = index_after;
                }
                character if character.is_ascii_alphabetic() || character == '_' => {
                    let end = Self::word_end(&list_current, index);
                    let word: String = list_current[index..end]
                        .iter()
                        .map(|source_char| source_char.character)
                        .collect();
                    list_tokens.push(Token {
                        kind: TokenKind::Word(word),
                        span: Self::span_of(&list_current[index..end]),
                    });
                    index = end;
                }
                character if character.is_ascii_digit() => {
                    let mut end = index;
                    while list_current
                        .get(end)
                        .is_some_and(|digit| digit.character.is_ascii_digit())
                    {
                        end += 1;
                    }
                    let number = list_current[index..end].iter().fold(0u64, |total, digit| {
                        total
                            .saturating_mul(10)
                            .saturating_add(u64::from(digit.character.to_digit(10).unwrap_or(0)))
                    });
                    list_tokens.push(Token {
                        kind: TokenKind::Number(number),
                        span: Self::span_of(&list_current[index..end]),
                    });
                    index = end;
                }
                _ => {
                    if let Some((symbol, length)) = Self::symbol_at(&list_current, index) {
                        list_tokens.push(Token {
                            kind: TokenKind::Symbol(symbol),
                            span: Self::span_of(&list_current[index..index + length]),
                        });
                        index += length;
                    } else {
                        self.list_diagnostics.push(Diagnostic::new(
                            Code::UnexpectedCharacter,
                            source_char.span(),
                            format!("unexpected {:?}", source_char.character),
                        ));
                        index += 1;
                    }
                }
            }
        }
        (Self::logical(indent, list_tokens), current_line + 1)
    }

    fn logical(indent: usize, list_tokens: Vec<Token>) -> Option<LogicalLine> {
        let first = list_tokens.first()?.span;
        let last = list_tokens.last()?.span;
        Some(LogicalLine {
            indent,
            span: first.to(last),
            list_tokens,
        })
    }

    /// A one-line text starting at its opening quote, and the index just past it.
    fn text(
        &mut self,
        list_chars: &[SourceChar],
        start: usize,
        line_index: usize,
    ) -> (Option<Token>, usize) {
        let mut index = start + 1;
        while index < list_chars.len() {
            match list_chars[index].character {
                '"' => {
                    let span = Self::span_of(&list_chars[start..=index]);
                    let text = self.template(&list_chars[start + 1..index], span);
                    return (
                        Some(Token {
                            kind: TokenKind::Text(text),
                            span,
                        }),
                        index + 1,
                    );
                }
                '\\' => index += 2,
                _ => index += 1,
            }
        }
        let span = Span {
            start: list_chars[start].position,
            end: self.list_line_ends[line_index],
        };
        self.list_diagnostics.push(
            Diagnostic::new(
                Code::UnterminatedText,
                list_chars[start].span(),
                "this text never ends: close it with \"",
            )
            .with_label("the text begins here"),
        );
        (
            Some(Token {
                kind: TokenKind::Text(Text {
                    list_parts: Vec::new(),
                    span,
                }),
                span,
            }),
            list_chars.len(),
        )
    }

    /// A triple-quoted text starting at its opening quotes: the token, the line it ends on and the
    /// index just past its closing quotes there; `None` when it never ends.
    fn triple_text(&mut self, line_index: usize, start: usize) -> Option<(Token, usize, usize)> {
        let list_first = &self.list_lines[line_index];
        let content_start = start + Self::LEXER_TRIPLE_QUOTE.len();
        if let Some(close) = Self::find_triple(list_first, content_start) {
            let list_content = Self::dedent(&list_first[content_start..close], &[]);
            let span = Self::span_of(&list_first[start..close + Self::LEXER_TRIPLE_QUOTE.len()]);
            let text = self.template(&list_content, span);
            return Some((
                Token {
                    kind: TokenKind::Text(text),
                    span,
                },
                line_index,
                close + Self::LEXER_TRIPLE_QUOTE.len(),
            ));
        }
        let list_head = list_first[content_start..].to_vec();
        let opening = list_first[start];
        let mut list_inner: Vec<Vec<SourceChar>> = Vec::new();
        for later_index in line_index + 1..self.list_lines.len() {
            let list_later = &self.list_lines[later_index];
            if let Some(close) = Self::find_triple(list_later, 0) {
                list_inner.push(list_later[..close].to_vec());
                let after = close + Self::LEXER_TRIPLE_QUOTE.len();
                let span = Span {
                    start: opening.position,
                    end: list_later[after - 1].end(),
                };
                let list_content = Self::dedent(&list_head, &list_inner);
                let text = self.template(&list_content, span);
                return Some((
                    Token {
                        kind: TokenKind::Text(text),
                        span,
                    },
                    later_index,
                    after,
                ));
            }
            list_inner.push(list_later.clone());
        }
        self.list_diagnostics.push(
            Diagnostic::new(
                Code::UnterminatedText,
                Self::span_of(&list_first[start..content_start]),
                "this text never ends: close it with \"\"\"",
            )
            .with_label("the text begins here"),
        );
        None
    }

    /// The text of a triple-quoted literal: its first line's rest trimmed, then its later lines
    /// without the indentation they share, with blank lines at either end dropped.
    fn dedent(list_head: &[SourceChar], list_inner: &[Vec<SourceChar>]) -> Vec<SourceChar> {
        let common = list_inner
            .iter()
            .filter(|list_line| {
                list_line
                    .iter()
                    .any(|source_char| !source_char.character.is_whitespace())
            })
            .map(|list_line| {
                list_line
                    .iter()
                    .take_while(|source_char| source_char.character == ' ')
                    .count()
            })
            .min()
            .unwrap_or(0);
        let mut list_text_lines: Vec<&[SourceChar]> = vec![Self::trim(list_head, true)];
        for list_line in list_inner {
            let list_rest = list_line.get(common..).unwrap_or_default();
            list_text_lines.push(Self::trim(list_rest, false));
        }
        while list_text_lines.first().is_some_and(|line| line.is_empty()) {
            list_text_lines.remove(0);
        }
        while list_text_lines.last().is_some_and(|line| line.is_empty()) {
            list_text_lines.pop();
        }
        let mut list_content = Vec::new();
        for (line_number, list_line) in list_text_lines.iter().enumerate() {
            if line_number > 0 {
                let position = list_content
                    .last()
                    .map_or(list_line.first().map(|c| c.position), |c: &SourceChar| {
                        Some(c.end())
                    });
                if let Some(position) = position {
                    list_content.push(SourceChar {
                        character: '\n',
                        position,
                    });
                }
            }
            list_content.extend_from_slice(list_line);
        }
        list_content
    }

    fn trim(list_chars: &[SourceChar], is_both_ends: bool) -> &[SourceChar] {
        let mut start = 0;
        if is_both_ends {
            while list_chars
                .get(start)
                .is_some_and(|source_char| source_char.character.is_whitespace())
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

    /// The pieces of a text's content: escapes resolved, `{name}` and `{name.field}` taken as
    /// references, and a stray brace reported.
    fn template(&mut self, list_raw: &[SourceChar], span: Span) -> Text {
        let mut list_parts = Vec::new();
        let mut literal = String::new();
        let mut index = 0;
        while index < list_raw.len() {
            let source_char = list_raw[index];
            match source_char.character {
                '\\' => {
                    let escaped = list_raw.get(index + 1).map(|next| next.character);
                    let resolved = match escaped {
                        Some('"') => Some('"'),
                        Some('\\') => Some('\\'),
                        Some('n') => Some('\n'),
                        Some('t') => Some('\t'),
                        Some('{') => Some('{'),
                        Some('}') => Some('}'),
                        _ => None,
                    };
                    if let Some(resolved) = resolved {
                        literal.push(resolved);
                    } else {
                        let end = list_raw.get(index + 1).unwrap_or(&source_char).end();
                        let shown = escaped.map(String::from).unwrap_or_default();
                        self.list_diagnostics.push(
                            Diagnostic::new(
                                Code::UnknownEscape,
                                Span {
                                    start: source_char.position,
                                    end,
                                },
                                format!("unknown escape \\{shown}"),
                            )
                            .with_note(
                                "the escapes are \\\" \\\\ \\n \\t \\{ and \\}; write \\\\ for a backslash itself",
                            ),
                        );
                        literal.push('\\');
                        literal.extend(escaped);
                    }
                    index += 2;
                }
                '{' => {
                    if let Some((reference, end)) = Self::reference(list_raw, index) {
                        if !literal.is_empty() {
                            list_parts.push(TextPart::Literal {
                                text: std::mem::take(&mut literal),
                            });
                        }
                        list_parts.push(TextPart::Reference(reference));
                        index = end;
                    } else if let Some(close) = Self::closing_brace(list_raw, index) {
                        self.stray_brace(Span {
                            start: source_char.position,
                            end: list_raw[close].end(),
                        });
                        literal.extend(list_raw[index..=close].iter().map(|c| c.character));
                        index = close + 1;
                    } else {
                        self.stray_brace(source_char.span());
                        literal.push('{');
                        index += 1;
                    }
                }
                '}' => {
                    self.stray_brace(source_char.span());
                    literal.push('}');
                    index += 1;
                }
                character => {
                    literal.push(character);
                    index += 1;
                }
            }
        }
        if !literal.is_empty() {
            list_parts.push(TextPart::Literal { text: literal });
        }
        Text { list_parts, span }
    }

    /// The `}` that closes a brace which names no variable, as in `{1abc}`, so the pair is one fault.
    fn closing_brace(list_raw: &[SourceChar], open: usize) -> Option<usize> {
        list_raw
            .iter()
            .enumerate()
            .skip(open + 1)
            .take_while(|(_, c)| !matches!(c.character, '{' | '\\' | '\n' | '"'))
            .find(|(_, c)| c.character == '}')
            .map(|(index, _)| index)
    }

    fn stray_brace(&mut self, span: Span) {
        self.list_diagnostics.push(
            Diagnostic::new(
                Code::StrayBrace,
                span,
                "a brace in text names a variable, as {name} or {name.field}",
            )
            .with_note(Self::LEXER_TEXT_NOTE),
        );
    }

    /// The reference `{name}` or `{name.field}` starting at a brace, and the index past it.
    fn reference(list_raw: &[SourceChar], open: usize) -> Option<(Reference, usize)> {
        let name = Self::ident_at(list_raw, open + 1)?;
        let mut index = open + 1 + name.name.chars().count();
        let mut field = None;
        if list_raw.get(index).is_some_and(|c| c.character == '.') {
            let field_ident = Self::ident_at(list_raw, index + 1)?;
            index += 1 + field_ident.name.chars().count();
            field = Some(field_ident);
        }
        let close = list_raw.get(index).filter(|c| c.character == '}')?;
        Some((
            Reference {
                name,
                field,
                span: Span {
                    start: list_raw[open].position,
                    end: close.end(),
                },
            },
            index + 1,
        ))
    }

    fn ident_at(list_raw: &[SourceChar], start: usize) -> Option<Ident> {
        let first = list_raw.get(start)?;
        if !(first.character.is_ascii_alphabetic() || first.character == '_') {
            return None;
        }
        let end = Self::word_end(list_raw, start);
        Some(Ident {
            name: list_raw[start..end].iter().map(|c| c.character).collect(),
            span: Self::span_of(&list_raw[start..end]),
        })
    }

    fn word_end(list_chars: &[SourceChar], start: usize) -> usize {
        let mut end = start + 1;
        while list_chars.get(end).is_some_and(|source_char| {
            source_char.character.is_ascii_alphanumeric()
                || source_char.character == '_'
                || source_char.character == '-'
        }) {
            end += 1;
        }
        end
    }

    fn symbol_at(list_chars: &[SourceChar], index: usize) -> Option<(Symbol, usize)> {
        let first = list_chars.get(index)?.character;
        let second = list_chars.get(index + 1).map(|c| c.character);
        match (first, second) {
            ('=', Some('=')) => Some((Symbol::EqualsEquals, 2)),
            ('!', Some('=')) => Some((Symbol::NotEquals, 2)),
            ('=', _) => Some((Symbol::Equals, 1)),
            ('(', _) => Some((Symbol::OpenParen, 1)),
            (')', _) => Some((Symbol::CloseParen, 1)),
            ('[', _) => Some((Symbol::OpenBracket, 1)),
            (']', _) => Some((Symbol::CloseBracket, 1)),
            (',', _) => Some((Symbol::Comma, 1)),
            ('.', _) => Some((Symbol::Dot, 1)),
            _ => None,
        }
    }

    fn starts_with(list_chars: &[SourceChar], index: usize, pattern: &[char]) -> bool {
        pattern.iter().enumerate().all(|(offset, expected)| {
            list_chars
                .get(index + offset)
                .is_some_and(|source_char| source_char.character == *expected)
        })
    }

    fn find_triple(list_chars: &[SourceChar], from: usize) -> Option<usize> {
        (from..list_chars.len())
            .find(|index| Self::starts_with(list_chars, *index, &Self::LEXER_TRIPLE_QUOTE))
    }

    fn span_of(list_chars: &[SourceChar]) -> Span {
        match (list_chars.first(), list_chars.last()) {
            (Some(first), Some(last)) => Span {
                start: first.position,
                end: last.end(),
            },
            _ => Span {
                start: Position {
                    line: 1,
                    column: 1,
                    offset: 0,
                },
                end: Position {
                    line: 1,
                    column: 1,
                    offset: 0,
                },
            },
        }
    }
}

impl SourceChar {
    /// The position just past the character.
    pub fn end(&self) -> Position {
        Position {
            line: self.position.line,
            column: self.position.column + 1,
            offset: self.position.offset + self.character.len_utf8(),
        }
    }

    /// The span of the character alone.
    pub fn span(&self) -> Span {
        Span {
            start: self.position,
            end: self.end(),
        }
    }
}
