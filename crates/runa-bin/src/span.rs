use serde::{Deserialize, Serialize};

/// A place in a program's source: its line and column, both from 1, and its byte offset from 0.
///
/// The column counts characters (Unicode scalar values), not bytes, so it matches what an editor
/// shows for a line of text in any language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Position {
    /// The line, from 1.
    pub line: usize,
    /// The column, from 1, in characters.
    pub column: usize,
    /// The byte offset into the source, from 0.
    pub offset: usize,
}

/// A stretch of source, from its start to just past its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    /// Where the stretch begins.
    pub start: Position,
    /// Just past where the stretch ends.
    pub end: Position,
}

impl Span {
    /// The stretch from the start of one span to the end of another.
    ///
    /// # Arguments
    ///
    /// * `last` - the span the result ends with; it comes after `self` in the source
    pub fn to(self, last: Span) -> Span {
        Span {
            start: self.start,
            end: last.end,
        }
    }

    /// Whether a line falls within the stretch.
    pub fn covers_line(&self, line: usize) -> bool {
        self.start.line <= line && line <= self.end.line
    }
}
