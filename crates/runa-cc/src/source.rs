use runa_bin::{Position, Span};
use sha2::{Digest, Sha256};

/// A program's source: its text, the name it is shown under, and where each line begins.
#[derive(Debug, Clone)]
pub struct SourceFile {
    name: Option<String>,
    text: String,
    list_line_starts: Vec<usize>,
}

impl SourceFile {
    /// What a source without a file name is shown as.
    pub const SOURCE_UNNAMED: &'static str = "<source>";

    /// A source from its text, with the file name it came from, if any.
    pub fn new(name: Option<String>, text: impl Into<String>) -> SourceFile {
        let text = text.into();
        let mut list_line_starts = vec![0];
        list_line_starts.extend(
            text.char_indices()
                .filter(|(_, character)| *character == '\n')
                .map(|(offset, _)| offset + 1),
        );
        SourceFile {
            name,
            text,
            list_line_starts,
        }
    }

    /// The name the source is shown under.
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(Self::SOURCE_UNNAMED)
    }

    /// The file name the source came from, if any.
    pub fn file_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// A line's text, from 1, without its line break; empty past the end.
    pub fn line(&self, line: usize) -> &str {
        let Some(start) = line
            .checked_sub(1)
            .and_then(|index| self.list_line_starts.get(index))
        else {
            return "";
        };
        let end = self
            .list_line_starts
            .get(line)
            .map_or(self.text.len(), |next| next - 1);
        self.text
            .get(*start..end)
            .unwrap_or_default()
            .trim_end_matches('\r')
    }

    /// The position of a byte offset: its line and its column in characters, both from 1. An offset
    /// past the end is the end; one inside a character is that character's.
    pub fn position(&self, offset: usize) -> Position {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line_index = self
            .list_line_starts
            .partition_point(|start| *start <= offset)
            .saturating_sub(1);
        let line_start = self.list_line_starts.get(line_index).copied().unwrap_or(0);
        let before = self.text.get(line_start..offset).unwrap_or_default();
        Position {
            line: line_index + 1,
            column: before.chars().count() + 1,
            offset: line_start + before.len(),
        }
    }

    /// The span of a range of byte offsets.
    pub fn span(&self, range: std::ops::Range<usize>) -> Span {
        Span {
            start: self.position(range.start),
            end: self.position(range.end),
        }
    }

    /// `sha256:` and the SHA-256 of the text, in lower-case hex.
    pub fn hash(&self) -> String {
        let digest = Sha256::digest(self.text.as_bytes());
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("sha256:{hex}")
    }
}
