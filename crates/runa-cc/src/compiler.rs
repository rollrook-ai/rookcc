use crate::ast::Program;
use crate::checker::Checker;
use crate::cookbook::Cookbook;
use crate::diagnostic::{Code, Diagnostic};
use crate::lexer::Lexer;
use crate::lower::Lowerer;
use crate::modules::{Linker, ModuleId, Reach, Unit};
use crate::parser::Parser;
use crate::source::SourceFile;
use crate::symbols::Symbols;
use runa_bin::{Position, RunaBin, Span};

/// What checking a program of one file found: its syntax tree and every diagnostic, in source order.
#[derive(Debug, Clone)]
pub struct Analysis {
    /// The program as parsed, with what did not parse left out.
    pub program: Program,
    /// Every diagnostic, in the order of where they are.
    pub list_diagnostics: Vec<Diagnostic>,
}

/// What building a program of one file gave: what checking it found, and the runa-bin when nothing
/// refused it.
#[derive(Debug, Clone)]
pub struct Build {
    /// What checking the program found.
    pub analysis: Analysis,
    /// The compiled program; `None` when a diagnostic refused it.
    pub runa_bin: Option<RunaBin>,
}

/// What building a cookbook's program gave: its modules with what checking them found, and the
/// runa-bin when nothing refused it.
#[derive(Debug, Clone)]
pub struct CookbookBuild {
    /// The program's modules and their diagnostics.
    pub unit: Unit,
    /// The compiled program; `None` when a diagnostic refused it.
    pub runa_bin: Option<RunaBin>,
}

/// The compiler's passes, from source to diagnostics and runa-bin.
pub struct Compiler;

impl Compiler {
    /// The longest file, in characters.
    pub const COMPILER_SOURCE_MAX_CHARS: usize = 100_000;

    /// Lex and parse one file, refusing one longer than a file may be.
    pub fn parse(source: &SourceFile, list_diagnostics: &mut Vec<Diagnostic>) -> Program {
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
            return Program::default();
        }
        let list_tokens = Lexer::new(source, list_diagnostics).lex();
        Parser::new(source, list_tokens, list_diagnostics).parse()
    }

    /// The names of some modules of a unit with their globals evaluated, for a pass that reads them
    /// after checking: the outline, which reports nothing again.
    pub fn symbols<'u>(unit: &'u Unit, list_modules: &[ModuleId]) -> Symbols<'u> {
        let mut list_unused = vec![Vec::new(); unit.list_modules.len()];
        let mut symbols = Symbols::build(unit, list_modules, &mut list_unused);
        Lowerer::evaluate_globals(&mut symbols, &mut list_unused);
        symbols
    }

    /// Parse and check a program of one file.
    pub fn analyse(source: &SourceFile) -> Analysis {
        let unit = Self::analyse_cookbook(&Cookbook::from_source(source), Reach::Program);
        Self::analysis_of(unit)
    }

    /// Read, link and check a cookbook: its program, or, for [`Reach::Cookbook`], every module of
    /// it, each diagnostic in its file.
    pub fn analyse_cookbook(cookbook: &Cookbook, reach: Reach) -> Unit {
        let (mut unit, mut list_module_diagnostics) = Linker::link(cookbook, reach);
        {
            let mut symbols =
                Symbols::build(&unit, &unit.list_checked, &mut list_module_diagnostics);
            Lowerer::evaluate_globals(&mut symbols, &mut list_module_diagnostics);
            for id in &unit.list_checked {
                if let Some(list_diagnostics) = list_module_diagnostics.get_mut(id.0) {
                    Checker::new(&symbols, *id, list_diagnostics).check();
                }
            }
        }
        let mut list_all: Vec<Diagnostic> = cookbook.manifest_diagnostics().to_vec();
        for id in &unit.list_checked {
            let mut list_diagnostics = std::mem::take(
                list_module_diagnostics
                    .get_mut(id.0)
                    .unwrap_or(&mut Vec::new()),
            );
            list_diagnostics.sort_by_key(|diagnostic| diagnostic.span.start.offset);
            let file = unit.file_name(*id);
            list_all.extend(
                list_diagnostics
                    .into_iter()
                    .map(|diagnostic| diagnostic.in_file(file)),
            );
        }
        unit.list_diagnostics = list_all;
        unit
    }

    fn analysis_of(unit: Unit) -> Analysis {
        Analysis {
            list_diagnostics: unit.list_diagnostics,
            program: unit
                .list_modules
                .into_iter()
                .next()
                .map_or_else(Program::default, |module| module.program),
        }
    }

    /// Parse, check and, when nothing refuses it, compile a program of one file.
    pub fn build(source: &SourceFile) -> Build {
        let build = Self::build_cookbook(&Cookbook::from_source(source));
        Build {
            runa_bin: build.runa_bin,
            analysis: Self::analysis_of(build.unit),
        }
    }

    /// Read, link and check a cookbook's program and, when nothing refuses it, compile it: the
    /// entry and what it imports, not the cookbook's other modules.
    pub fn build_cookbook(cookbook: &Cookbook) -> CookbookBuild {
        let unit = Self::analyse_cookbook(cookbook, Reach::Program);
        if unit.has_errors() || unit.list_program.is_empty() {
            return CookbookBuild {
                unit,
                runa_bin: None,
            };
        }
        let runa_bin = {
            let mut list_unused = vec![Vec::new(); unit.list_modules.len()];
            let mut symbols = Symbols::build(&unit, &unit.list_program, &mut list_unused);
            Lowerer::evaluate_globals(&mut symbols, &mut list_unused);
            Lowerer::new(&symbols).lower()
        };
        CookbookBuild {
            unit,
            runa_bin: Some(runa_bin),
        }
    }
}

impl Analysis {
    /// Whether any diagnostic refuses the program.
    pub fn has_errors(&self) -> bool {
        self.list_diagnostics.iter().any(Diagnostic::is_error)
    }
}
