use crate::compiler::{Analysis, Compiler};
use crate::diagnostic::{Diagnostic, Severity};
use crate::source::SourceFile;
use rookbin::Rookbin;
use serde::Serialize;

/// The JSON a tool reads from `rookcc check --format json`, `rookcc_check` and the WebAssembly
/// module: whether the program is accepted, and every diagnostic.
#[derive(Debug, Clone, Serialize)]
pub struct CheckReport<'a> {
    /// Always `rookcc-diagnostics`.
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
    pub rookbin: Option<&'a Rookbin>,
}

/// The compiler as embedders call it: source text in, JSON out.
pub struct Api;

impl Api {
    /// The value of a report's `format`.
    pub const API_REPORT_FORMAT: &'static str = "rookcc-diagnostics";
    /// The version of the report.
    pub const API_REPORT_VERSION: u32 = 1;

    /// Check a program, giving the JSON report of its diagnostics.
    pub fn check_json(source: &SourceFile) -> String {
        let analysis = Compiler::analyse(source);
        Self::report_json(source, &analysis, None)
    }

    /// Build a program, giving the JSON report of its diagnostics with its rookbin under `rookbin`
    /// when nothing refused it.
    pub fn build_json(source: &SourceFile) -> String {
        let build = Compiler::build(source);
        Self::report_json(source, &build.analysis, build.rookbin.as_ref())
    }

    /// The JSON report of an analysis.
    pub fn report_json(
        source: &SourceFile,
        analysis: &Analysis,
        rookbin: Option<&Rookbin>,
    ) -> String {
        let error_count = analysis
            .list_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .count();
        let report = CheckReport {
            format: Self::API_REPORT_FORMAT,
            version: Self::API_REPORT_VERSION,
            file: source.file_name(),
            ok: error_count == 0,
            error_count,
            warning_count: analysis.list_diagnostics.len() - error_count,
            list_diagnostics: &analysis.list_diagnostics,
            rookbin,
        };
        serde_json::to_string_pretty(&report).unwrap_or_else(|error| {
            format!(
                "{{\"format\":\"{}\",\"version\":{},\"ok\":false,\"internal_error\":{:?}}}",
                Self::API_REPORT_FORMAT,
                Self::API_REPORT_VERSION,
                error.to_string()
            )
        })
    }
}
