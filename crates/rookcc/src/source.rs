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

    /// `sha256:` and the SHA-256 of the text, in lower-case hex.
    pub fn hash(&self) -> String {
        let digest = Sha256::digest(self.text.as_bytes());
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("sha256:{hex}")
    }
}
