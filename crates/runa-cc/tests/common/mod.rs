#![allow(dead_code)]

use runa_cc::compiler::{Analysis, Compiler};
use runa_cc::diagnostic::Diagnostic;
use runa_cc::source::SourceFile;

pub fn analyse(source: &str) -> Analysis {
    Compiler::analyse(&SourceFile::new(None, source))
}

pub fn errors(source: &str) -> Vec<Diagnostic> {
    analyse(source)
        .list_diagnostics
        .into_iter()
        .filter(Diagnostic::is_error)
        .collect()
}

/// Assert that a source is refused with an error of a code on a line, whose message holds a fragment.
pub fn assert_refused(source: &str, code: &str, line: usize, fragment: &str) {
    let list_errors = errors(source);
    assert!(
        list_errors
            .iter()
            .any(|diagnostic| diagnostic.code.as_str() == code
                && diagnostic.span.start.line == line
                && diagnostic.message.contains(fragment)),
        "expected {code} at line {line} with {fragment:?} for {source:?}, got {:#?}",
        list_errors
            .iter()
            .map(|diagnostic| (
                diagnostic.code.as_str(),
                diagnostic.span.start.line,
                diagnostic.message.clone()
            ))
            .collect::<Vec<_>>()
    );
}

pub fn assert_accepted(source: &str) {
    let list_errors = errors(source);
    assert!(
        list_errors.is_empty(),
        "expected {source:?} to be accepted, got {list_errors:#?}"
    );
}
