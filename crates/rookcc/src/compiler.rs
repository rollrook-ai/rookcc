use crate::ast::Program;
use crate::checker::Checker;
use crate::diagnostic::{Code, Diagnostic};
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::source::SourceFile;
use crate::tasks::TaskTable;
use rookbin::{Position, Span};

/// What checking a program found: its syntax tree and every diagnostic, in source order.
#[derive(Debug, Clone)]
pub struct Analysis {
    /// The program as parsed, with what did not parse left out.
    pub program: Program,
    /// Every diagnostic, in the order of where they are.
    pub list_diagnostics: Vec<Diagnostic>,
}

/// The compiler's passes, from source to diagnostics and rookbin.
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

impl Analysis {
    /// Whether any diagnostic refuses the program.
    pub fn has_errors(&self) -> bool {
        self.list_diagnostics.iter().any(Diagnostic::is_error)
    }
}
