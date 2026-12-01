//! Golden files: the human and JSON diagnostics of tests/golden/diagnostics/*.runa, and the runa-bin
//! of tests/golden/runa-bin/*.runa, and the outlines of tests/golden/outline/*.runa, and the
//! runa-bin and outline of each cookbook under tests/golden/cookbooks. Run with RUNA_CC_BLESS=1 to
//! write them anew.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_cc::api::Api;
use runa_cc::compiler::Compiler;
use runa_cc::cookbook::{Cookbook, DependencyPaths};
use runa_cc::diagnostic::{Colour, HumanRenderer};
use runa_cc::source::SourceFile;
use std::path::{Path, PathBuf};

fn sources(directory: &str) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(directory);
    let mut list_paths: Vec<PathBuf> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "runa")
        })
        .collect();
    list_paths.sort();
    list_paths
}

fn source_of(path: &Path) -> SourceFile {
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    SourceFile::new(Some(name), std::fs::read_to_string(path).unwrap())
}

fn compare(path: &Path, actual: &str) {
    if std::env::var_os("RUNA_CC_BLESS").is_some() {
        std::fs::write(path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(path).unwrap_or_default();
    assert_eq!(
        expected,
        actual,
        "{} differs; run with RUNA_CC_BLESS=1 if the change is meant",
        path.display()
    );
}

#[test]
fn diagnostics_match_their_golden_files() {
    let list_paths = sources("diagnostics");
    assert!(!list_paths.is_empty());
    for path in list_paths {
        let source = source_of(&path);
        let analysis = Compiler::analyse(&source);
        assert!(
            analysis.has_errors(),
            "{} should be refused",
            path.display()
        );
        let human =
            HumanRenderer::new(&source, Colour::Never).render_all(&analysis.list_diagnostics);
        compare(&path.with_extension("human"), &human);
        compare(
            &path.with_extension("json"),
            &(Api::report_json(&source, &analysis, None) + "\n"),
        );
    }
}

#[test]
fn runa_bin_matches_its_golden_files() {
    let list_paths = sources("runa-bin");
    assert!(!list_paths.is_empty());
    for path in list_paths {
        let source = source_of(&path);
        let build = Compiler::build(&source);
        let runa_bin = build
            .runa_bin
            .unwrap_or_else(|| panic!("{} is refused", path.display()));
        let json = runa_bin.to_json().unwrap();
        assert_eq!(runa_bin::RunaBin::from_json(&json).unwrap(), runa_bin);
        compare(&path.with_extension("runabin"), &(json + "\n"));
    }
}

#[test]
fn outlines_match_their_golden_files() {
    let list_paths = sources("outline");
    assert!(!list_paths.is_empty());
    for path in list_paths {
        let source = source_of(&path);
        compare(
            &path.with_extension("json"),
            &(Api::outline_json(&source) + "\n"),
        );
    }
}

#[test]
fn cookbooks_match_their_golden_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/cookbooks");
    let mut list_paths: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    list_paths.sort();
    assert!(!list_paths.is_empty());
    for path in list_paths {
        let cookbook = Cookbook::from_directory(&path, &DependencyPaths::default()).unwrap();
        let build = Compiler::build_cookbook(&cookbook);
        let runa_bin = build.runa_bin.unwrap_or_else(|| {
            panic!(
                "{} is refused: {:#?}",
                path.display(),
                build.unit.list_diagnostics
            )
        });
        compare(
            &path.with_extension("runabin"),
            &(runa_bin.to_json().unwrap() + "\n"),
        );
        compare(
            &path.with_extension("outline.json"),
            &(Api::outline_cookbook(&cookbook) + "\n"),
        );
    }
}
