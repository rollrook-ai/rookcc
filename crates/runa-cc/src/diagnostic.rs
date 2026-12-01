use crate::modules::Unit;
use crate::source::SourceFile;
use runa_bin::Span;
use serde::Serialize;
use std::fmt::Write;
use unicode_width::UnicodeWidthStr;

/// How bad a diagnostic is: an error refuses the program, a warning does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The program is refused.
    Error,
    /// The program is kept, but something in it is likely a mistake.
    Warning,
}

/// The stable code of a diagnostic, `RL` and four digits: `RL00xx` for what does not parse, `RL01xx`
/// for what parses but does not hold together, `RL09xx` for warnings. A code is never reused or
/// renumbered; `docs/diagnostics.md` describes each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    /// The source is longer than a program may be.
    SourceTooLong,
    /// A tab in a line's indentation.
    TabIndent,
    /// A text with no closing quote.
    UnterminatedText,
    /// A backslash before a character that is not an escape.
    UnknownEscape,
    /// A brace in text that does not name a variable.
    StrayBrace,
    /// A character that begins no token.
    UnexpectedCharacter,
    /// A top-level statement that does not start at the left margin.
    IndentedTopLevel,
    /// A line indented unlike the lines before it in its block.
    InconsistentIndent,
    /// A body under a statement that takes none.
    UnexpectedBody,
    /// A block opener with no body under it.
    MissingBody,
    /// A token missing, or of the wrong kind.
    ExpectedToken,
    /// Tokens after a statement's end.
    TrailingToken,
    /// A statement that does not belong at the top level.
    NotTopLevelStatement,
    /// A word that begins no statement.
    NotStatement,
    /// An event `on` does not know.
    UnknownEvent,
    /// `elif` or `else` with no `if` before it.
    OrphanBranch,
    /// A `while` limit out of range.
    LoopLimitOutOfRange,
    /// `ask list` or `ask text` used as a condition.
    AskFormInCondition,
    /// A word where a value belongs.
    NotValue,
    /// A `rule` or a `task` outside the top level and the first level of a task.
    MisplacedRuleOrTask,
    /// A `defer` followed by what it cannot run on its line.
    DeferOneLiner,
    /// A pattern after an event that takes none.
    PatternNotTaken,
    /// `run` or `async run` where a value belongs, outside a `let`.
    CallNotValue,
    /// `stop`, which `return` has replaced.
    StopRemoved,
    /// Two tasks of one name at one level.
    DuplicateTask,
    /// A task inside a task named as a task already seen there.
    TaskNameTaken,
    /// More than one `start`.
    DuplicateStart,
    /// A `start` naming no top-level task.
    UnknownStartTask,
    /// A `run` or `async run` naming no task seen from it.
    UnknownTask,
    /// A task with rules and tasks but no statement.
    EmptyTask,
    /// `break` or `continue` outside a loop.
    JumpOutsideLoop,
    /// A statement a defer cannot hold.
    NotInDefer,
    /// A `return` with a value inside a defer.
    ReturnValueInDefer,
    /// A reference to a name no variable or global has here.
    UnknownName,
    /// A field the value does not have.
    UnknownField,
    /// `for` over a value that is not a list.
    NotAList,
    /// `wait` on a name that does not hold a job.
    NotAJob,
    /// Two globals of one name.
    DuplicateGlobal,
    /// A keyword or a built-in name used as a name.
    ReservedName,
    /// `is empty` on a value that is not text or a list.
    EmptyTestNotText,
    /// A reference inside a handler's pattern.
    ReferenceInPattern,
    /// A reference inside a global.
    ReferenceInGlobal,
    /// A statement that can never run.
    Unreachable,
    /// A `return` with a value in a handler, which nothing reads.
    HandlerReturnValue,
    /// A call that gives a task more or fewer arguments than it has parameters.
    ArityMismatch,
    /// Two parameters of one name.
    DuplicateParameter,
    /// An `import` or a `from` outside the top level.
    ImportNotTopLevel,
    /// A module's name in an import that no file can have: not a name, or a keyword.
    NotModuleName,
    /// A `cookbook.toml` that does not parse as TOML.
    ManifestSyntax,
    /// A name a module binds twice: by two imports, or by an import and its own task or global.
    DuplicateBinding,
    /// A variable or parameter named as a module its module imports.
    NameTakenByModule,
    /// A `start` in a module other than the entry.
    StartOutsideEntry,
    /// A relative import above the cookbook's root.
    ImportAboveRoot,
    /// An import naming no module of the cookbook or of its dependencies.
    UnknownModule,
    /// A `from` import naming what its module does not have.
    UnknownImportName,
    /// A task or a global read through a module name that no import binds here.
    UnboundModule,
    /// A value in `cookbook.toml` of the wrong kind or form.
    ManifestInvalid,
    /// A cookbook whose entry module is not one of its files.
    MissingEntry,
    /// A key `cookbook.toml` does not know.
    ManifestUnknownKey,
    /// A module of the cookbook named as a dependency, which it hides.
    ShadowsDependency,
    /// A file of the cookbook whose path no import can name.
    UnimportableFile,
    /// A global, variable or parameter named as a built-in name it hides, as `prompt`.
    ShadowsBuiltin,
    /// A skill's path naming no folder.
    SkillNotFound,
    /// A skill's folder holding no `SKILL.md`.
    SkillWithoutFile,
    /// A skill's path that is absolute or goes above the cookbook's root.
    SkillOutsideCookbook,
    /// A `[skills]` table in `cookbook.toml`, which modules naming their skills by folder replaced.
    ManifestSkills,
}

impl Code {
    /// The code as written: `RL` and four digits.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::SourceTooLong => "RL0001",
            Code::TabIndent => "RL0002",
            Code::UnterminatedText => "RL0003",
            Code::UnknownEscape => "RL0004",
            Code::StrayBrace => "RL0005",
            Code::UnexpectedCharacter => "RL0006",
            Code::IndentedTopLevel => "RL0007",
            Code::InconsistentIndent => "RL0008",
            Code::UnexpectedBody => "RL0009",
            Code::MissingBody => "RL0010",
            Code::ExpectedToken => "RL0011",
            Code::TrailingToken => "RL0012",
            Code::NotTopLevelStatement => "RL0013",
            Code::NotStatement => "RL0014",
            Code::UnknownEvent => "RL0015",
            Code::OrphanBranch => "RL0016",
            Code::LoopLimitOutOfRange => "RL0017",
            Code::AskFormInCondition => "RL0018",
            Code::NotValue => "RL0019",
            Code::MisplacedRuleOrTask => "RL0020",
            Code::DeferOneLiner => "RL0021",
            Code::PatternNotTaken => "RL0022",
            Code::CallNotValue => "RL0023",
            Code::StopRemoved => "RL0024",
            Code::DuplicateTask => "RL0101",
            Code::TaskNameTaken => "RL0102",
            Code::DuplicateStart => "RL0103",
            Code::UnknownStartTask => "RL0104",
            Code::UnknownTask => "RL0105",
            Code::EmptyTask => "RL0106",
            Code::JumpOutsideLoop => "RL0107",
            Code::NotInDefer => "RL0108",
            Code::ReturnValueInDefer => "RL0109",
            Code::UnknownName => "RL0110",
            Code::UnknownField => "RL0111",
            Code::NotAList => "RL0112",
            Code::NotAJob => "RL0113",
            Code::DuplicateGlobal => "RL0114",
            Code::ReservedName => "RL0115",
            Code::EmptyTestNotText => "RL0116",
            Code::ReferenceInPattern => "RL0117",
            Code::ReferenceInGlobal => "RL0118",
            Code::ArityMismatch => "RL0119",
            Code::DuplicateParameter => "RL0121",
            Code::ImportNotTopLevel => "RL0025",
            Code::NotModuleName => "RL0026",
            Code::ManifestSyntax => "RL0027",
            Code::DuplicateBinding => "RL0122",
            Code::NameTakenByModule => "RL0123",
            Code::StartOutsideEntry => "RL0124",
            Code::ImportAboveRoot => "RL0125",
            Code::UnknownModule => "RL0126",
            Code::UnknownImportName => "RL0127",
            Code::UnboundModule => "RL0128",
            Code::ManifestInvalid => "RL0129",
            Code::MissingEntry => "RL0130",
            Code::SkillNotFound => "RL0131",
            Code::SkillWithoutFile => "RL0132",
            Code::SkillOutsideCookbook => "RL0133",
            Code::ManifestSkills => "RL0134",
            Code::Unreachable => "RL0901",
            Code::HandlerReturnValue => "RL0902",
            Code::ManifestUnknownKey => "RL0903",
            Code::ShadowsDependency => "RL0904",
            Code::UnimportableFile => "RL0905",
            Code::ShadowsBuiltin => "RL0906",
        }
    }

    /// How bad a diagnostic of this code is.
    pub fn severity(self) -> Severity {
        match self {
            Code::Unreachable
            | Code::HandlerReturnValue
            | Code::ManifestUnknownKey
            | Code::ShadowsDependency
            | Code::UnimportableFile
            | Code::ShadowsBuiltin => Severity::Warning,
            _ => Severity::Error,
        }
    }
}

impl Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One thing the compiler found wrong with a program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// The stable code.
    pub code: Code,
    /// Whether it refuses the program.
    pub severity: Severity,
    /// What is wrong, in one sentence.
    pub message: String,
    /// The file it is in, as the program's sources name it; `null` for source from a string.
    pub file: Option<String>,
    /// Where it is wrong, in that file.
    pub span: Span,
    /// A few words shown under the span; `null` for none.
    pub label: Option<Box<str>>,
    /// What else helps: a hint, or a related fact.
    #[serde(rename = "notes")]
    pub list_notes: Vec<String>,
}

impl Diagnostic {
    /// A diagnostic of a code at a span, its severity the code's.
    pub fn new(code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code,
            severity: code.severity(),
            message: message.into(),
            file: None,
            span,
            label: None,
            list_notes: Vec::new(),
        }
    }

    /// The diagnostic with a label under its span.
    pub fn with_label(mut self, label: impl Into<String>) -> Diagnostic {
        self.label = Some(label.into().into_boxed_str());
        self
    }

    /// The diagnostic in a file.
    pub fn in_file(mut self, file: Option<&str>) -> Diagnostic {
        self.file = file.map(str::to_string);
        self
    }

    /// The diagnostic with a note added.
    pub fn with_note(mut self, note: impl Into<String>) -> Diagnostic {
        self.list_notes.push(note.into());
        self
    }

    /// Whether the diagnostic refuses the program.
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// Whether human output is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    /// Plain text.
    Never,
    /// ANSI colours.
    Always,
}

/// Renders diagnostics for a person, in the style of rustc: the code and message, where it is, the
/// source line with carets under the span, and the notes.
pub struct HumanRenderer<'a> {
    list_sources: Vec<&'a SourceFile>,
    name: String,
    root: Option<String>,
    colour: Colour,
}

impl<'a> HumanRenderer<'a> {
    const STYLE_ERROR: &'static str = "\u{1b}[1;31m";
    const STYLE_WARNING: &'static str = "\u{1b}[1;33m";
    const STYLE_BOLD: &'static str = "\u{1b}[1m";
    const STYLE_GUTTER: &'static str = "\u{1b}[1;34m";
    const STYLE_RESET: &'static str = "\u{1b}[0m";

    /// A renderer for diagnostics of one source.
    pub fn new(source: &'a SourceFile, colour: Colour) -> HumanRenderer<'a> {
        HumanRenderer {
            list_sources: vec![source],
            name: source.name().to_string(),
            root: None,
            colour,
        }
    }

    /// A renderer for diagnostics of a cookbook's files, its summary naming the entry.
    pub fn for_unit(unit: &'a Unit, colour: Colour) -> HumanRenderer<'a> {
        let name = unit
            .list_program
            .first()
            .map_or(SourceFile::SOURCE_UNNAMED, |id| unit.source(*id).name())
            .to_string();
        HumanRenderer {
            list_sources: unit.manifest.iter().chain(&unit.list_sources).collect(),
            name,
            root: None,
            colour,
        }
    }

    /// The renderer, showing each file under a directory: the cookbook's, as the command line was
    /// given it.
    pub fn under(mut self, root: &str) -> HumanRenderer<'a> {
        let root = root.trim_end_matches('/');
        self.root = (!root.is_empty() && root != ".").then(|| root.to_string());
        self
    }

    /// The name a file is shown under: under the root, but for a dependency's, named `@<name>/…`.
    fn shown(&self, name: &str) -> String {
        match &self.root {
            Some(root) if name != SourceFile::SOURCE_UNNAMED && !name.starts_with('@') => {
                format!("{root}/{name}")
            }
            _ => name.to_string(),
        }
    }

    /// The source a diagnostic is in, if the renderer has it.
    fn source_of(&self, diagnostic: &Diagnostic) -> Option<&'a SourceFile> {
        match &diagnostic.file {
            Some(file) => self
                .list_sources
                .iter()
                .find(|source| source.file_name() == Some(file.as_str()))
                .copied(),
            None => self
                .list_sources
                .iter()
                .find(|source| source.file_name().is_none())
                .copied(),
        }
    }

    /// Render diagnostics, each followed by a blank line, then a summary line when any is an error
    /// or a warning.
    pub fn render_all(&self, list_diagnostics: &[Diagnostic]) -> String {
        let mut output = String::new();
        for diagnostic in list_diagnostics {
            output.push_str(&self.render(diagnostic));
            output.push('\n');
        }
        let error_count = list_diagnostics.iter().filter(|d| d.is_error()).count();
        let warning_count = list_diagnostics.len() - error_count;
        if error_count > 0 {
            let _ = writeln!(
                output,
                "{}: {} refused: {} {}{}",
                self.paint(Self::STYLE_ERROR, "error"),
                self.shown(&self.name),
                error_count,
                Self::plural(error_count, "error"),
                Self::warnings_suffix(warning_count),
            );
        } else if warning_count > 0 {
            let _ = writeln!(
                output,
                "{}: {}: {} {}",
                self.paint(Self::STYLE_WARNING, "warning"),
                self.shown(&self.name),
                warning_count,
                Self::plural(warning_count, "warning"),
            );
        }
        output
    }

    /// Render one diagnostic.
    pub fn render(&self, diagnostic: &Diagnostic) -> String {
        let (severity_word, style) = match diagnostic.severity {
            Severity::Error => ("error", Self::STYLE_ERROR),
            Severity::Warning => ("warning", Self::STYLE_WARNING),
        };
        let start = diagnostic.span.start;
        let source = self.source_of(diagnostic);
        let line_text = source.map_or("", |source| source.line(start.line));
        let file_name = diagnostic.file.as_deref().map_or_else(
            || self.shown(SourceFile::SOURCE_UNNAMED),
            |file| self.shown(file),
        );
        let gutter_width = start.line.to_string().len();
        let gutter_pad = " ".repeat(gutter_width);
        let mut output = String::new();
        let _ = writeln!(
            output,
            "{}{}",
            self.paint(
                style,
                &format!("{severity_word}[{}]", diagnostic.code.as_str())
            ),
            self.paint(Self::STYLE_BOLD, &format!(": {}", diagnostic.message)),
        );
        let _ = writeln!(
            output,
            "{gutter_pad}{} {}:{}:{}",
            self.paint(Self::STYLE_GUTTER, "-->"),
            file_name,
            start.line,
            start.column,
        );
        let bar = self.paint(Self::STYLE_GUTTER, "|");
        let _ = writeln!(output, "{gutter_pad} {bar}");
        let _ = writeln!(
            output,
            "{} {bar} {}",
            self.paint(Self::STYLE_GUTTER, &start.line.to_string()),
            line_text,
        );
        let before: String = line_text
            .chars()
            .take(start.column.saturating_sub(1))
            .collect();
        let caret_end_column = if diagnostic.span.end.line == start.line {
            diagnostic.span.end.column
        } else {
            line_text.chars().count() + 1
        };
        let underlined: String = line_text
            .chars()
            .skip(start.column.saturating_sub(1))
            .take(caret_end_column.saturating_sub(start.column))
            .collect();
        let caret_count = underlined.width().max(1);
        let mut carets = "^".repeat(caret_count);
        if let Some(label) = &diagnostic.label {
            carets.push(' ');
            carets.push_str(label);
        }
        let _ = writeln!(
            output,
            "{gutter_pad} {bar} {}{}",
            " ".repeat(before.width()),
            self.paint(style, &carets),
        );
        if !diagnostic.list_notes.is_empty() {
            let _ = writeln!(output, "{gutter_pad} {bar}");
        }
        for note in &diagnostic.list_notes {
            let _ = writeln!(
                output,
                "{gutter_pad} {} {}",
                self.paint(Self::STYLE_GUTTER, "="),
                self.paint(Self::STYLE_BOLD, &format!("note: {note}")),
            );
        }
        output
    }

    fn paint(&self, style: &str, text: &str) -> String {
        match self.colour {
            Colour::Never => text.to_string(),
            Colour::Always => format!("{style}{text}{}", Self::STYLE_RESET),
        }
    }

    fn plural(count: usize, word: &str) -> String {
        if count == 1 {
            word.to_string()
        } else {
            format!("{word}s")
        }
    }

    fn warnings_suffix(warning_count: usize) -> String {
        if warning_count == 0 {
            String::new()
        } else {
            format!(
                ", {warning_count} {}",
                Self::plural(warning_count, "warning")
            )
        }
    }
}
