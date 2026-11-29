use crate::ast::{Ident, Text};
use crate::diagnostic::{Code, Diagnostic};
use crate::lexer::{LogicalLine, Symbol, Token, TokenKind};
use runa_bin::Span;
use std::ops::Range;

/// A statement line being read: its tokens, read in order, saying where a token is not what it
/// should be, and the lines of the body indented under it.
pub struct Cursor<'t> {
    list_tokens: &'t [Token],
    index: usize,
    line_span: Span,
    body: Range<usize>,
}

impl<'t> Cursor<'t> {
    /// A cursor at the first token of a line, whose body is a range of the program's lines.
    pub fn new(line: &'t LogicalLine, body: Range<usize>) -> Cursor<'t> {
        Cursor {
            list_tokens: &line.list_tokens,
            index: 0,
            line_span: line.span,
            body,
        }
    }

    /// The line as written.
    pub fn line_span(&self) -> Span {
        self.line_span
    }

    /// The lines of the body under the line.
    pub fn body(&self) -> Range<usize> {
        self.body.clone()
    }

    /// The next token, if any.
    pub fn peek(&self) -> Option<&'t Token> {
        self.list_tokens.get(self.index)
    }

    /// The next token's word, if it is a word.
    pub fn peek_word(&self) -> Option<&'t str> {
        match &self.peek()?.kind {
            TokenKind::Word(word) => Some(word.as_str()),
            _ => None,
        }
    }

    /// Whether the next token is a text.
    pub fn is_at_text(&self) -> bool {
        matches!(
            self.peek(),
            Some(Token {
                kind: TokenKind::Text(_),
                ..
            })
        )
    }

    /// Whether the next token is a symbol.
    pub fn is_at_symbol(&self, symbol: Symbol) -> bool {
        matches!(
            self.peek(),
            Some(Token { kind: TokenKind::Symbol(found), .. }) if *found == symbol
        )
    }

    /// Whether every token is read.
    pub fn is_at_end(&self) -> bool {
        self.index >= self.list_tokens.len()
    }

    /// The span of the last token read, or of the line's start when none is.
    pub fn last_span(&self) -> Span {
        self.index
            .checked_sub(1)
            .and_then(|index| self.list_tokens.get(index))
            .map_or(self.line_span, |token| token.span)
    }

    /// The span from a token read earlier to the last token read.
    pub fn span_from(&self, start: Span) -> Span {
        start.to(self.last_span())
    }

    /// The next token, a word.
    pub fn word(&mut self, what: &str) -> Result<Ident, Diagnostic> {
        let token = self.take(what)?;
        match &token.kind {
            TokenKind::Word(word) => Ok(Ident {
                name: word.clone(),
                span: token.span,
            }),
            _ => Err(self.unexpected(token, what)),
        }
    }

    /// The next token, a quoted text.
    pub fn text(&mut self, what: &str) -> Result<Text, Diagnostic> {
        let token = self.take(what)?;
        match &token.kind {
            TokenKind::Text(text) => Ok(text.clone()),
            _ => Err(self.unexpected(token, what)),
        }
    }

    /// The next token, a whole number, and where it is.
    pub fn number(&mut self, what: &str) -> Result<(u64, Span), Diagnostic> {
        let token = self.take(what)?;
        match &token.kind {
            TokenKind::Number(number) => Ok((*number, token.span)),
            _ => Err(self.unexpected(token, what)),
        }
    }

    /// The next token, a given symbol.
    pub fn symbol(&mut self, symbol: Symbol) -> Result<Span, Diagnostic> {
        let what = format!("'{}'", Self::symbol_text(symbol));
        let token = self.take(&what)?;
        match &token.kind {
            TokenKind::Symbol(found) if *found == symbol => Ok(token.span),
            _ => Err(self.unexpected(token, &what)),
        }
    }

    /// The next token, a given word.
    pub fn expect_word(&mut self, word: &str) -> Result<Span, Diagnostic> {
        match self.take_word(word) {
            Some(span) => Ok(span),
            None => {
                let what = format!("'{word}'");
                match self.peek() {
                    Some(token) => Err(self.unexpected(token, &what)),
                    None => Err(self.missing(&what)),
                }
            }
        }
    }

    /// Take the next token if it is a given word.
    pub fn take_word(&mut self, word: &str) -> Option<Span> {
        if self.peek_word() == Some(word) {
            self.index += 1;
            return Some(self.last_span());
        }
        None
    }

    /// Take the next token if it is a given symbol.
    pub fn take_symbol(&mut self, symbol: Symbol) -> Option<Span> {
        if self.is_at_symbol(symbol) {
            self.index += 1;
            return Some(self.last_span());
        }
        None
    }

    /// Check that the statement has no more tokens.
    pub fn end(&self) -> Result<(), Diagnostic> {
        match self.peek() {
            None => Ok(()),
            Some(token) => Err(Diagnostic::new(
                Code::TrailingToken,
                token.span,
                format!("unexpected {}", Self::describe(token)),
            )
            .with_label("the statement ends before this")),
        }
    }

    /// The diagnostic for a token that is not what was expected.
    pub fn unexpected(&self, token: &Token, what: &str) -> Diagnostic {
        Diagnostic::new(
            Code::ExpectedToken,
            token.span,
            format!("expected {what}, found {}", Self::describe(token)),
        )
    }

    /// The diagnostic for a line that ends where a token was expected.
    pub fn missing(&self, what: &str) -> Diagnostic {
        let end = self.line_span.end;
        Diagnostic::new(
            Code::ExpectedToken,
            Span { start: end, end },
            format!("expected {what} here"),
        )
    }

    /// A token as a message names it.
    pub fn describe(token: &Token) -> String {
        match &token.kind {
            TokenKind::Word(word) => format!("'{word}'"),
            TokenKind::Number(number) => format!("'{number}'"),
            TokenKind::Text(_) => "a quoted text".to_string(),
            TokenKind::Symbol(symbol) => format!("'{}'", Self::symbol_text(*symbol)),
        }
    }

    /// A symbol as written.
    pub fn symbol_text(symbol: Symbol) -> &'static str {
        match symbol {
            Symbol::EqualsEquals => "==",
            Symbol::NotEquals => "!=",
            Symbol::Equals => "=",
            Symbol::OpenParen => "(",
            Symbol::CloseParen => ")",
            Symbol::OpenBracket => "[",
            Symbol::CloseBracket => "]",
            Symbol::Comma => ",",
            Symbol::Dot => ".",
        }
    }

    fn take(&mut self, what: &str) -> Result<&'t Token, Diagnostic> {
        let Some(token) = self.list_tokens.get(self.index) else {
            return Err(self.missing(what));
        };
        self.index += 1;
        Ok(token)
    }
}
