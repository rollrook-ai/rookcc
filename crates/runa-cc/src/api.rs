use crate::compiler::{Analysis, Compiler};
use crate::diagnostic::{Diagnostic, Severity};
use crate::outline::{Outline, OutlineBuilder};
use crate::source::SourceFile;
use crate::tasks::TaskTable;
use runa_bin::RunaBin;
use serde::Serialize;

/// The JSON a tool reads from `runa-cc check --format json`, `runa_cc_check` and the WebAssembly
/// module: whether the program is accepted, and every diagnostic.
#[derive(Debug, Clone, Serialize)]
pub struct CheckReport<'a> {
    /// Always `runa-cc-diagnostics`.
    pub format: &'static str,
    /// The report's version.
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
    /// The compiled program, for a build that nothing refused; left out of a check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runa_bin: Option<&'a RunaBin>,
}

/// The JSON a UI reads from `runa-cc outline`, `runa_cc_outline` and the WebAssembly module: the
/// check report's fields, and the program's outline, of what parsed of it even when it is refused.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineReport<'a> {
    /// Always `runa-cc-outline`.
    pub format: &'static str,
    /// The outline's version.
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
}

/// The compiler as embedders call it: source text in, JSON out.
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
        let analysis = Compiler::analyse(source);
        let mut list_unused = Vec::new();
        let table = TaskTable::build(&analysis.program, &mut list_unused);
        let error_count = Self::error_count(&analysis);
        let report = OutlineReport {
            format: Outline::OUTLINE_FORMAT,
            version: Outline::OUTLINE_VERSION,
            file: source.file_name(),
            ok: error_count == 0,
            error_count,
            warning_count: analysis.list_diagnostics.len() - error_count,
            list_diagnostics: &analysis.list_diagnostics,
            program: OutlineBuilder::new(&analysis.program, &table).build(),
        };
        Self::to_json(&report, Outline::OUTLINE_FORMAT, Outline::OUTLINE_VERSION)
    }

    fn error_count(analysis: &Analysis) -> usize {
        analysis
            .list_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .count()
    }

    fn to_json<T: Serialize>(report: &T, format: &str, version: u32) -> String {
        serde_json::to_string_pretty(report).unwrap_or_else(|error| {
            format!(
                "{{\"format\":\"{format}\",\"version\":{version},\"ok\":false,\"internal_error\":{:?}}}",
                error.to_string()
            )
        })
    }

    /// The JSON report of an analysis.
    pub fn report_json(
        source: &SourceFile,
        analysis: &Analysis,
        runa_bin: Option<&RunaBin>,
    ) -> String {
        let error_count = Self::error_count(analysis);
        let report = CheckReport {
            format: Self::API_REPORT_FORMAT,
            version: Self::API_REPORT_VERSION,
            file: source.file_name(),
            ok: error_count == 0,
            error_count,
            warning_count: analysis.list_diagnostics.len() - error_count,
            list_diagnostics: &analysis.list_diagnostics,
            runa_bin,
        };
        Self::to_json(&report, Self::API_REPORT_FORMAT, Self::API_REPORT_VERSION)
    }
}
