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

/// The stable code of a diagnostic, `RL` and four digits: `RL00xx` for what does not parse or is
/// outside Runa's subset of Python, `RL01xx` for what parses but does not hold together, `RL09xx`
/// for warnings. A code is never reused or renumbered; `docs/diagnostics.md` describes each.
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
    /// A brace in an f-string that opens or closes no field, or a field with no expression.
    StrayBrace,
    /// A character that begins no token, or a number that does not read.
    UnexpectedCharacter,
    /// A top-level statement that does not start at the left margin.
    IndentedTopLevel,
    /// A line indented unlike any block around it.
    InconsistentIndent,
    /// A line indented as if under a block that nothing opens.
    UnexpectedBody,
    /// A block opener with no body under it.
    MissingBody,
    /// A token missing, or of the wrong kind.
    ExpectedToken,
    /// Tokens after a statement's end.
    TrailingToken,
    /// A statement that does not belong at the top level of a module.
    NotTopLevelStatement,
    /// `elif`, `else`, `except` or `finally` with no `if` or `try` before it.
    OrphanBranch,
    /// A `MaxRounds` limit out of range.
    LoopLimitOutOfRange,
    /// A keyword or a token where a value or a statement belongs.
    NotValue,
    /// A `Rule` or a `def` outside the top level and the first level of a task.
    MisplacedRuleOrTask,
    /// A pattern given to a handler decorator that takes none, or none to one that needs one.
    PatternNotTaken,
    /// An `import` or a `from` outside the top level.
    ImportNotTopLevel,
    /// A module's name in an import that no file can have.
    NotModuleName,
    /// A `cookbook.toml` that does not parse as TOML.
    ManifestSyntax,
    /// An agent turn, a task call, `Sh` or a window query inside an f-string's braces.
    HiddenStep,
    /// A `Rule` or an inner `def` after a task's first other statement.
    RuleAfterStep,
    /// `*args`, `**kwargs`, `/` or `*` in a `def`, a default that is mutable or not constant, or a handler with parameters.
    ParameterForm,
    /// A string statement that is not a module's or a task's docstring.
    TextDoesNothing,
    /// `if __name__ == "__main__":`.
    MainGuard,
    /// An `Ask`, `AskText`, `AskList`, `AskChoice`, `AskWindow` or `AskWindows` whose answer is not used.
    AnswerUnused,
    /// Chained assignment, `:=`, or a starred value.
    AssignmentForm,
    /// A variable read where it may not have been set.
    PossiblyUnset,
    /// A `for` variable read after its loop.
    LoopVariableAfterLoop,
    /// `is` or `is not` against anything but `None`.
    IsNotNone,
    /// `else` on a `for` or a `while`.
    LoopElse,
    /// `MaxRounds` anywhere but as the first operand of a `while` condition's `and`.
    MaxRoundsPlace,
    /// A bare `except:`, or `except Exception` or `BaseException`.
    BroadExcept,
    /// `Defer`, `Async`, `After` or `Every` given a call, which runs now, instead of what to call; or `Defer` of what it cannot keep.
    CallsNow,
    /// `error` read outside a block defer.
    ErrorOutsideDefer,
    /// `async def`, `await`, `async for` or `async with`.
    AsyncSyntax,
    /// Python that Runa does not have: classes, `lambda`, function values, generators, `with`, `global`, `nonlocal`, `del`, `assert`, `match`.
    NotSupported,
    /// Python that Runa does not have yet: sets, `%`-formatting of text, bytes, complex numbers, bitwise operators.
    NotYetSupported,
    /// A built-in function, method or name that Runa does not have.
    NotBuiltin,
    /// `import *`, a decorator Runa does not know, or `;` between statements.
    NotInRuna,
    /// An agent turn, a task call, `Sh` or a window query inside a comprehension, or a generator expression outside the calls that take one.
    StepInComprehension,
    /// A name from `typing` that Runa does not have.
    TypingName,
    /// A value of a type that does not fit where it is used.
    TypeMismatch,
    /// A `return` inside a `finally`.
    ReturnInFinally,
    /// Two tasks or handlers of one name at one level.
    DuplicateTask,
    /// A task inside a task named as a task already seen there.
    TaskNameTaken,
    /// More than one `Start`.
    DuplicateStart,
    /// A `Start` naming no top-level task of the entry.
    UnknownStartTask,
    /// A call of what is not a task: a handler, or a name of a module that has no such task.
    UnknownTask,
    /// `break` or `continue` outside a loop.
    JumpOutsideLoop,
    /// A statement a defer cannot hold.
    NotInDefer,
    /// A `return` with a value inside a defer.
    ReturnValueInDefer,
    /// A name nothing defines here.
    UnknownName,
    /// A field the value does not have.
    UnknownField,
    /// A `for`, a comprehension or a built-in walking a value that is not iterable.
    NotIterable,
    /// `Wait` on a value that is not a job.
    NotAJob,
    /// A global assigned twice.
    DuplicateGlobal,
    /// A keyword, a built-in name or a Runa name bound as a name.
    ReservedName,
    /// A job tested as a condition.
    JobAsCondition,
    /// A handler's pattern that is not a plain string.
    ReferenceInPattern,
    /// A call giving a task or a built-in more, fewer or other arguments than it takes.
    ArityMismatch,
    /// Two parameters of one name.
    DuplicateParameter,
    /// A name a module binds twice.
    DuplicateBinding,
    /// A variable or parameter named as a module its module imports.
    NameTakenByModule,
    /// A `Start` in a module other than the entry, or not at the top level.
    StartOutsideEntry,
    /// A relative import above the cookbook's root.
    ImportAboveRoot,
    /// An import naming no module of the cookbook or of its dependencies, a package, or a Python library.
    UnknownModule,
    /// A `from` import naming what its module, package, `runa`, `rollrook` or `typing` does not
    /// have.
    UnknownImportName,
    /// A value in `cookbook.toml` of the wrong kind or form, or no `cookbook.name`.
    ManifestInvalid,
    /// A cookbook whose entry module is not one of its files.
    MissingEntry,
    /// A skill's path naming no folder.
    SkillNotFound,
    /// A skill's folder holding no `SKILL.md`.
    SkillWithoutFile,
    /// A skill's path that is absolute or goes above the cookbook's root.
    SkillOutsideCookbook,
    /// A `[skills]` table in `cookbook.toml`; modules declare their skills instead.
    ManifestSkills,
    /// Globals whose values depend on each other in a cycle.
    GlobalCycle,
    /// A global, a default or a pattern whose value needs the run: an agent turn, a task call, `Sh`, a window, `prompt`, or a failing computation.
    GlobalNeedsRun,
    /// A global changed: assigned in a task, or mutated by a method or an item assignment.
    GlobalMutated,
    /// `Skill(path)` anywhere but as a global's whole value, or with a path that is not a plain string.
    SkillOutsideGlobal,
    /// `Cancel` of a value that is not a timer.
    NotATimer,
    /// The seconds of `Sleep`, `After` or `Every` not a number, or the task named before them.
    SecondsNotNumber,
    /// Constant seconds below what `Sleep`, `After` or `Every` takes: below 0, or below 1 for `Every`.
    SecondsOutOfRange,
    /// A statement that can never run.
    Unreachable,
    /// A `return` with a value in a handler, which nothing reads.
    HandlerReturnValue,
    /// A key `cookbook.toml` does not know.
    ManifestUnknownKey,
    /// A module or package of the cookbook named as a dependency, which it hides.
    ShadowsDependency,
    /// A file of the cookbook, other than its entry, whose path no import can name.
    UnimportableFile,
    /// A global, variable or parameter named `prompt`, which hides the run's prompt where it is seen.
    ShadowsBuiltin,
    /// A plain string holding `{name}` where `name` is a variable in scope, which is not filled in.
    NotFString,
    /// A skill's `SKILL.md` that gives no `name`; the folder's is used.
    SkillWithoutName,
    /// `@name` in text naming a skill, which is plain text.
    AtSkill,
    /// A `Literal` compared with a value it can never equal.
    LiteralNeverEqual,
    /// `AskText` or `AskList` tested as a condition, which tests whether the answer is empty.
    AnswerAsCondition,
    /// An `except` whose body only passes.
    ExceptPass,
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
            Code::OrphanBranch => "RL0016",
            Code::LoopLimitOutOfRange => "RL0017",
            Code::NotValue => "RL0019",
            Code::MisplacedRuleOrTask => "RL0020",
            Code::PatternNotTaken => "RL0022",
            Code::ImportNotTopLevel => "RL0025",
            Code::NotModuleName => "RL0026",
            Code::ManifestSyntax => "RL0027",
            Code::HiddenStep => "RL0031",
            Code::RuleAfterStep => "RL0032",
            Code::ParameterForm => "RL0033",
            Code::TextDoesNothing => "RL0034",
            Code::MainGuard => "RL0035",
            Code::AnswerUnused => "RL0036",
            Code::AssignmentForm => "RL0037",
            Code::PossiblyUnset => "RL0038",
            Code::LoopVariableAfterLoop => "RL0039",
            Code::IsNotNone => "RL0040",
            Code::LoopElse => "RL0041",
            Code::MaxRoundsPlace => "RL0042",
            Code::BroadExcept => "RL0043",
            Code::CallsNow => "RL0044",
            Code::ErrorOutsideDefer => "RL0045",
            Code::AsyncSyntax => "RL0046",
            Code::NotSupported => "RL0047",
            Code::NotYetSupported => "RL0048",
            Code::NotBuiltin => "RL0049",
            Code::NotInRuna => "RL0050",
            Code::StepInComprehension => "RL0051",
            Code::TypingName => "RL0052",
            Code::TypeMismatch => "RL0053",
            Code::ReturnInFinally => "RL0054",
            Code::DuplicateTask => "RL0101",
            Code::TaskNameTaken => "RL0102",
            Code::DuplicateStart => "RL0103",
            Code::UnknownStartTask => "RL0104",
            Code::UnknownTask => "RL0105",
            Code::JumpOutsideLoop => "RL0107",
            Code::NotInDefer => "RL0108",
            Code::ReturnValueInDefer => "RL0109",
            Code::UnknownName => "RL0110",
            Code::UnknownField => "RL0111",
            Code::NotIterable => "RL0112",
            Code::NotAJob => "RL0113",
            Code::DuplicateGlobal => "RL0114",
            Code::ReservedName => "RL0115",
            Code::JobAsCondition => "RL0116",
            Code::ReferenceInPattern => "RL0117",
            Code::ArityMismatch => "RL0119",
            Code::DuplicateParameter => "RL0121",
            Code::DuplicateBinding => "RL0122",
            Code::NameTakenByModule => "RL0123",
            Code::StartOutsideEntry => "RL0124",
            Code::ImportAboveRoot => "RL0125",
            Code::UnknownModule => "RL0126",
            Code::UnknownImportName => "RL0127",
            Code::ManifestInvalid => "RL0129",
            Code::MissingEntry => "RL0130",
            Code::SkillNotFound => "RL0131",
            Code::SkillWithoutFile => "RL0132",
            Code::SkillOutsideCookbook => "RL0133",
            Code::ManifestSkills => "RL0134",
            Code::GlobalCycle => "RL0135",
            Code::GlobalNeedsRun => "RL0136",
            Code::GlobalMutated => "RL0137",
            Code::SkillOutsideGlobal => "RL0138",
            Code::NotATimer => "RL0139",
            Code::SecondsNotNumber => "RL0140",
            Code::SecondsOutOfRange => "RL0141",
            Code::Unreachable => "RL0901",
            Code::HandlerReturnValue => "RL0902",
            Code::ManifestUnknownKey => "RL0903",
            Code::ShadowsDependency => "RL0904",
            Code::UnimportableFile => "RL0905",
            Code::ShadowsBuiltin => "RL0906",
            Code::NotFString => "RL0907",
            Code::SkillWithoutName => "RL0908",
            Code::AtSkill => "RL0909",
            Code::LiteralNeverEqual => "RL0910",
            Code::AnswerAsCondition => "RL0911",
            Code::ExceptPass => "RL0912",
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
            | Code::ShadowsBuiltin
            | Code::NotFString
            | Code::SkillWithoutName
            | Code::AtSkill
            | Code::LiteralNeverEqual
            | Code::AnswerAsCondition
            | Code::ExceptPass => Severity::Warning,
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
