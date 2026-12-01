//! runa-bin versions: version 1, of one source, read as version 2, version 3 for a program that
//! reads the run's prompt, and what a reader refuses.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{RunaBin, RunaBinError};
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;
use std::path::Path;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/runa-bin-v1")
            .join(name),
    )
    .unwrap()
}

#[test]
fn a_version_1_runa_bin_reads_as_the_version_2_of_its_source() {
    for name in ["async", "handlers", "defer"] {
        let read = RunaBin::from_json(&fixture(&format!("{name}.runabin"))).unwrap();
        let source = SourceFile::new(
            Some(format!("{name}.runa")),
            fixture(&format!("{name}.runa")),
        );
        let mut compiled = Compiler::build(&source).runa_bin.unwrap();
        compiled.compiler.clone_from(&read.compiler);
        assert_eq!(read.version, RunaBin::RUNA_BIN_VERSION_2);
        assert_eq!(read, compiled, "{name}");
    }
}

#[test]
fn a_version_1_runa_bin_has_one_source_and_every_function_in_the_entry() {
    let read = RunaBin::from_json(&fixture("handlers.runabin")).unwrap();
    assert_eq!(read.list_sources.len(), 1);
    assert_eq!(read.list_sources[0].name.as_deref(), Some("handlers.runa"));
    assert!(
        read.list_functions
            .iter()
            .all(|function| function.file == 0)
    );
    assert!(
        read.list_functions
            .iter()
            .all(|function| function.module.is_empty())
    );
    assert!(read.list_handlers.iter().all(|handler| handler.file == 0));
}

#[test]
fn a_version_2_runa_bin_naming_a_file_it_lacks_is_refused() {
    let source = SourceFile::new(None, "let g = \"x\"\ntask t\n  do \"{g}\"\n");
    let mut runa_bin = Compiler::build(&source).runa_bin.unwrap();
    runa_bin.list_globals[0].file = 1;
    assert!(matches!(
        RunaBin::from_json(&runa_bin.to_json().unwrap()),
        Err(RunaBinError::Invalid(_))
    ));
}

#[test]
fn a_runa_bin_of_an_unknown_version_is_refused() {
    let json = fixture("async.runabin").replacen("\"version\": 1", "\"version\": 0", 1);
    assert!(matches!(
        RunaBin::from_json(&json),
        Err(RunaBinError::Version { found: 0, .. })
    ));
}
