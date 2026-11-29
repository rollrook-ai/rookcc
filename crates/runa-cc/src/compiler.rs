use crate::ast::Program;
use crate::checker::Checker;
use crate::diagnostic::{Code, Diagnostic};
use crate::lexer::Lexer;
use crate::lower::Lowerer;
use crate::parser::Parser;
use crate::source::SourceFile;
use crate::tasks::TaskTable;
use runa_bin::{Position, RunaBin, Span};

/// What checking a program found: its syntax tree and every diagnostic, in source order.
#[derive(Debug, Clone)]
pub struct Analysis {
    /// The program as parsed, with what did not parse left out.
    pub program: Program,
    /// Every diagnostic, in the order of where they are.
    pub list_diagnostics: Vec<Diagnostic>,
}

/// What building a program gave: what checking it found, and the runa-bin when nothing refused it.
#[derive(Debug, Clone)]
pub struct Build {
    /// What checking the program found.
    pub analysis: Analysis,
    /// The compiled program; `None` when a diagnostic refused it.
    pub runa_bin: Option<RunaBin>,
}

/// The compiler's passes, from source to diagnostics and runa-bin.
pub struct Compiler;

impl Compiler {
    /// The longest program, in characters.
    pub const COMPILER_SOURCE_MAX_CHARS: usize = 100_000;

    /// Parse and check a program.
    pub fn analyse(source: &SourceFile) -> Analysis {
        let mut list_diagnostics = Vec::new();
        let char_count = source.text().chars().count();
        if char_count > Self::COMPILER_SOURCE_MAX_CHARS {
            let start = Position {
                line: 1,
                column: 1,
                offset: 0,
            };
            list_diagnostics.push(Diagnostic::new(
                Code::SourceTooLong,
                Span { start, end: start },
                format!(
                    "a program is at most {} characters, and this one is {char_count}",
                    Self::COMPILER_SOURCE_MAX_CHARS
                ),
            ));
            return Analysis {
                program: Program {
                    list_items: Vec::new(),
                },
                list_diagnostics,
            };
        }
        let list_lines = Lexer::new(source, &mut list_diagnostics).lex();
        let program = Parser::new(list_lines, &mut list_diagnostics).parse();
        let table = TaskTable::build(&program, &mut list_diagnostics);
        Checker::new(&program, &table, &mut list_diagnostics).check();
        list_diagnostics.sort_by_key(|diagnostic| diagnostic.span.start.offset);
        Analysis {
            program,
            list_diagnostics,
        }
    }
}

impl Compiler {
    /// Parse, check and, when nothing refuses it, compile a program.
    pub fn build(source: &SourceFile) -> Build {
        let analysis = Compiler::analyse(source);
        if analysis.has_errors() {
            return Build {
                analysis,
                runa_bin: None,
            };
        }
        let mut list_unused = Vec::new();
        let table = TaskTable::build(&analysis.program, &mut list_unused);
        let runa_bin = Lowerer::new(&analysis.program, &table).lower(source);
        Build {
            runa_bin: Some(runa_bin),
            analysis,
        }
    }
}

impl Analysis {
    /// Whether any diagnostic refuses the program.
    pub fn has_errors(&self) -> bool {
        self.list_diagnostics.iter().any(Diagnostic::is_error)
    }
}
