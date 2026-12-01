use crate::compiler::{Analysis, Compiler};
use crate::cookbook::Cookbook;
use crate::diagnostic::{Diagnostic, Severity};
use crate::modules::{ModuleId, Reach, Unit};
use crate::outline::{Outline, OutlineBuilder, OutlineFile, OutlineSkillFolder, OutlineStart};
use crate::scope::{BuiltinName, Scopes};
use crate::source::SourceFile;
use crate::symbols::Symbols;
use runa_bin::RunaBin;
use serde::Serialize;
use std::collections::BTreeMap;

/// The JSON a tool reads from `runa-cc check --format json`, `runa_cc_check`,
/// `runa_cc_check_cookbook` and the WebAssembly module: whether the program is accepted, and every
/// diagnostic.
#[derive(Debug, Clone, Serialize)]
pub struct CheckReport<'a> {
    /// Always `runa-cc-diagnostics`.
    pub format: &'static str,
    /// The report's version.
    pub version: u32,
    /// The file the source came from, for a cookbook its entry's; `null` for source from a string.
    pub file: Option<&'a str>,
    /// Whether no diagnostic refuses the program.
    pub ok: bool,
    /// How many diagnostics are errors.
    pub error_count: usize,
    /// How many diagnostics are warnings.
    pub warning_count: usize,
    /// Every diagnostic, file by file, each file's in source order.
    #[serde(rename = "diagnostics")]
    pub list_diagnostics: &'a [Diagnostic],
    /// The compiled program, for a build that nothing refused; left out of a check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runa_bin: Option<&'a RunaBin>,
}

/// The JSON a UI reads from `runa-cc outline` of a lone file, `runa_cc_outline` and the WebAssembly
/// module: the check report's fields, and the program's outline, of what parsed of it even when it
/// is refused.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineReport<'a> {
    /// Always `runa-cc-outline`.
    pub format: &'static str,
    /// The outline's version, [`Outline::OUTLINE_VERSION`].
    pub version: u32,
    /// The file the source came from; `null` for source from a string.
    pub file: Option<&'a str>,
    /// Whether no diagnostic refuses the program.
    pub ok: bool,
    /// How many diagnostics are errors.
    pub error_count: usize,
    /// How many diagnostics are warnings.
    pub warning_count: usize,
    /// Every diagnostic, in source order.
    #[serde(rename = "diagnostics")]
    pub list_diagnostics: &'a [Diagnostic],
    /// The program's outline.
    pub program: Outline,
    /// The names every program reads without declaring them, for an editor to complete and explain.
    #[serde(rename = "builtins")]
    pub list_builtins: &'static [BuiltinName],
}

/// The JSON a UI reads from `runa-cc outline` of a cookbook, `runa_cc_outline_cookbook` and the
/// WebAssembly module: the check report's fields, and the outline of every file checked.
#[derive(Debug, Clone, Serialize)]
pub struct CookbookOutlineReport<'a> {
    /// Always `runa-cc-outline`.
    pub format: &'static str,
    /// The outline's version, [`Outline::OUTLINE_COOKBOOK_VERSION`].
    pub version: u32,
    /// The path of the entry module's file; `null` when the cookbook has none.
    pub entry: Option<&'a str>,
    /// Whether no diagnostic refuses the cookbook.
    pub ok: bool,
    /// How many diagnostics are errors.
    pub error_count: usize,
    /// How many diagnostics are warnings.
    pub warning_count: usize,
    /// Every diagnostic, file by file.
    #[serde(rename = "diagnostics")]
    pub list_diagnostics: &'a [Diagnostic],
    /// The outline of each file checked, by its path.
    #[serde(rename = "files")]
    pub map_files: BTreeMap<String, OutlineFile>,
    /// The entry module's `start`, as its file's outline has it.
    pub start: Option<OutlineStart>,
    /// Every skill folder the cookbook's own modules reference, each once, in the order first
    /// referenced: the skills installing the cookbook installs.
    #[serde(rename = "skills")]
    pub list_skills: Vec<OutlineSkillFolder>,
    /// The names every program reads without declaring them, for an editor to complete and explain.
    #[serde(rename = "builtins")]
    pub list_builtins: &'static [BuiltinName],
}

/// The compiler as embedders call it: source text or a cookbook in, JSON out.
pub struct Api;

impl Api {
    /// The value of a report's `format`.
    pub const API_REPORT_FORMAT: &'static str = "runa-cc-diagnostics";
    /// The version of the report.
    pub const API_REPORT_VERSION: u32 = 1;

    /// Check a program, giving the JSON report of its diagnostics.
    pub fn check_json(source: &SourceFile) -> String {
        let analysis = Compiler::analyse(source);
        Self::report_json(source, &analysis, None)
    }

    /// Build a program, giving the JSON report of its diagnostics with its runa-bin under `runa_bin`
    /// when nothing refused it.
    pub fn build_json(source: &SourceFile) -> String {
        let build = Compiler::build(source);
        Self::report_json(source, &build.analysis, build.runa_bin.as_ref())
    }

    /// Check a program, giving its outline with the diagnostics, as `docs/outline.md` describes.
    pub fn outline_json(source: &SourceFile) -> String {
        let unit = Compiler::analyse_cookbook(&Cookbook::from_source(source), Reach::Program);
        let mut list_unused = vec![Vec::new(); unit.list_modules.len()];
        let symbols = Symbols::build(&unit, &unit.list_checked, &mut list_unused);
        let program = if unit.list_modules.is_empty() {
            Outline::empty()
        } else {
            OutlineBuilder::new(&symbols, ModuleId(0), false).build()
        };
        let error_count = Self::error_count(&unit.list_diagnostics);
        let report = OutlineReport {
            format: Outline::OUTLINE_FORMAT,
            version: Outline::OUTLINE_VERSION,
            file: source.file_name(),
            ok: error_count == 0,
            error_count,
            warning_count: unit.list_diagnostics.len() - error_count,
            list_diagnostics: &unit.list_diagnostics,
            program,
            list_builtins: &Scopes::<()>::SCOPE_BUILTINS,
        };
        Self::to_json(&report, Outline::OUTLINE_FORMAT, Outline::OUTLINE_VERSION)
    }

    /// Check every module of a cookbook, giving the JSON report of their diagnostics.
    pub fn check_cookbook(cookbook: &Cookbook) -> String {
        let unit = Compiler::analyse_cookbook(cookbook, Reach::Cookbook);
        Self::unit_report_json(&unit, None)
    }

    /// Build a cookbook's program, giving the JSON report of its diagnostics with its runa-bin
    /// under `runa_bin` when nothing refused it.
    pub fn build_cookbook(cookbook: &Cookbook) -> String {
        let build = Compiler::build_cookbook(cookbook);
        Self::unit_report_json(&build.unit, build.runa_bin.as_ref())
    }

    /// Check every module of a cookbook, giving the outline of each file with the diagnostics, as
    /// `docs/outline.md` describes.
    pub fn outline_cookbook(cookbook: &Cookbook) -> String {
        let unit = Compiler::analyse_cookbook(cookbook, Reach::Cookbook);
        let mut list_unused = vec![Vec::new(); unit.list_modules.len()];
        let symbols = Symbols::build(&unit, &unit.list_checked, &mut list_unused);
        let mut map_files = BTreeMap::new();
        let mut start = None;
        for id in &unit.list_checked {
            let file = OutlineBuilder::new(&symbols, *id, true).build_file();
            if unit.module(*id).is_entry {
                start = file.program.start.clone();
            }
            map_files.insert(unit.source(*id).name().to_string(), file);
        }
        let mut list_skills: Vec<OutlineSkillFolder> = Vec::new();
        for id in &unit.list_checked {
            let module = unit.module(*id);
            if module.cookbook != 0 {
                continue;
            }
            for folder in module
                .list_skills
                .iter()
                .filter_map(|skill| skill.folder.as_ref())
            {
                if list_skills.iter().all(|known| known.path != folder.folder) {
                    list_skills.push(OutlineSkillFolder {
                        path: folder.folder.clone(),
                        name: folder.name.clone(),
                    });
                }
            }
        }
        let error_count = Self::error_count(&unit.list_diagnostics);
        let report = CookbookOutlineReport {
            format: Outline::OUTLINE_FORMAT,
            version: Outline::OUTLINE_COOKBOOK_VERSION,
            entry: Self::entry_of(&unit),
            ok: error_count == 0,
            error_count,
            warning_count: unit.list_diagnostics.len() - error_count,
            list_diagnostics: &unit.list_diagnostics,
            map_files,
            start,
            list_skills,
            list_builtins: &Scopes::<()>::SCOPE_BUILTINS,
        };
        Self::to_json(
            &report,
            Outline::OUTLINE_FORMAT,
            Outline::OUTLINE_COOKBOOK_VERSION,
        )
    }

    /// [`Api::check_cookbook`] of a cookbook handed over as JSON, `{"files", "dependencies"}`.
    pub fn check_cookbook_json(json: &str) -> String {
        Self::with_cookbook(json, Self::API_REPORT_FORMAT, Self::check_cookbook)
    }

    /// [`Api::build_cookbook`] of a cookbook handed over as JSON.
    pub fn build_cookbook_json(json: &str) -> String {
        Self::with_cookbook(json, Self::API_REPORT_FORMAT, Self::build_cookbook)
    }

    /// [`Api::outline_cookbook`] of a cookbook handed over as JSON.
    pub fn outline_cookbook_json(json: &str) -> String {
        Self::with_cookbook(json, Outline::OUTLINE_FORMAT, Self::outline_cookbook)
    }

    fn with_cookbook(json: &str, format: &str, report: fn(&Cookbook) -> String) -> String {
        match Cookbook::from_json(json) {
            Ok(cookbook) => report(&cookbook),
            Err(error) => {
                Self::internal_error(format, Self::API_REPORT_VERSION, &error.to_string())
            }
        }
    }

    /// The report of what could not be read at all.
    pub fn internal_error(format: &str, version: u32, message: &str) -> String {
        serde_json::json!({
            "format": format,
            "version": version,
            "ok": false,
            "internal_error": message,
        })
        .to_string()
    }

    fn entry_of(unit: &Unit) -> Option<&str> {
        unit.list_program.first().map(|id| unit.source(*id).name())
    }

    fn error_count(list_diagnostics: &[Diagnostic]) -> usize {
        list_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .count()
    }

    fn to_json<T: Serialize>(report: &T, format: &str, version: u32) -> String {
        serde_json::to_string_pretty(report)
            .unwrap_or_else(|error| Self::internal_error(format, version, &error.to_string()))
    }

    /// The JSON report of an analysis of one file.
    pub fn report_json(
        source: &SourceFile,
        analysis: &Analysis,
        runa_bin: Option<&RunaBin>,
    ) -> String {
        Self::report(source.file_name(), &analysis.list_diagnostics, runa_bin)
    }

    /// The JSON report of a cookbook's analysis, its `file` the entry's.
    pub fn unit_report_json(unit: &Unit, runa_bin: Option<&RunaBin>) -> String {
        let file = unit.list_program.first().and_then(|id| unit.file_name(*id));
        Self::report(file, &unit.list_diagnostics, runa_bin)
    }

    fn report(
        file: Option<&str>,
        list_diagnostics: &[Diagnostic],
        runa_bin: Option<&RunaBin>,
    ) -> String {
        let error_count = Self::error_count(list_diagnostics);
        let report = CheckReport {
            format: Self::API_REPORT_FORMAT,
            version: Self::API_REPORT_VERSION,
            file,
            ok: error_count == 0,
            error_count,
            warning_count: list_diagnostics.len() - error_count,
            list_diagnostics,
            runa_bin,
        };
        Self::to_json(&report, Self::API_REPORT_FORMAT, Self::API_REPORT_VERSION)
    }
}
