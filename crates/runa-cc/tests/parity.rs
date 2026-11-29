//! Parity with today's parser: every fixture of tests/fixtures/site and tests/fixtures/parity is
//! accepted or refused by runa-cc and roost's cawlang.py alike, except the fixtures
//! fixtures/parity/differences.txt lists; a refusal is on a line runa-cc also reports. It runs only
//! when RUNA_CC_CAWLANG_DIR names the directory holding roost/ (MuxShots' server/), so the result
//! never depends on another repository's state unasked.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const PARITY_SCRIPT: &str = r#"
import json, sys
sys.path.insert(0, sys.argv[1])
from roost.cawlang import CawProgram, CawSyntaxError
result = {}
for path in sys.argv[2:]:
    try:
        CawProgram.parse(open(path, encoding="utf-8").read())
        result[path] = None
    except CawSyntaxError as error:
        result[path] = error.line
print(json.dumps(result))
"#;

fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut list_paths = Vec::new();
    for directory in ["site", "parity"] {
        for entry in std::fs::read_dir(root.join(directory)).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|extension| extension == "runa")
            {
                list_paths.push(path);
            }
        }
    }
    list_paths.sort();
    list_paths
}

fn differences() -> BTreeMap<String, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/parity/differences.txt");
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| line.split_once(": "))
        .map(|(name, reason)| (name.to_string(), reason.to_string()))
        .collect()
}

#[test]
fn runa_cc_decides_as_cawlang_py_does_but_where_it_means_not_to() {
    let Some(cawlang_dir) = std::env::var_os("RUNA_CC_CAWLANG_DIR").map(PathBuf::from) else {
        eprintln!(
            "skipped: set RUNA_CC_CAWLANG_DIR to the directory holding roost/cawlang.py to compare with it"
        );
        return;
    };
    assert!(
        cawlang_dir.join("roost/cawlang.py").exists(),
        "RUNA_CC_CAWLANG_DIR has no roost/cawlang.py: {}",
        cawlang_dir.display()
    );
    let list_paths = fixtures();
    let output = Command::new("python3")
        .arg("-c")
        .arg(PARITY_SCRIPT)
        .arg(&cawlang_dir)
        .args(&list_paths)
        .output()
        .unwrap_or_else(|error| panic!("python3 could not run: {error}"));
    assert!(
        output.status.success(),
        "cawlang.py could not check the fixtures: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let map_python: BTreeMap<String, Option<usize>> =
        serde_json::from_slice(&output.stdout).unwrap();
    let map_differences = differences();
    let mut list_unexpected = Vec::new();
    let mut list_seen_differences = Vec::new();
    for path in &list_paths {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let python_line = map_python[&path.display().to_string()];
        let analysis = Compiler::analyse(&SourceFile::new(
            None,
            std::fs::read_to_string(path).unwrap(),
        ));
        let list_lines: Vec<usize> = analysis
            .list_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.is_error())
            .map(|diagnostic| diagnostic.span.start.line)
            .collect();
        let is_same = match python_line {
            None => list_lines.is_empty(),
            Some(line) => list_lines.contains(&line),
        };
        match (is_same, map_differences.contains_key(&name)) {
            (true, true) => {
                list_unexpected.push(format!("{name}: listed as a difference, but both agree"))
            }
            (false, false) => list_unexpected.push(format!(
                "{name}: cawlang.py says {python_line:?}, runa-cc reports lines {list_lines:?}"
            )),
            (false, true) => list_seen_differences.push(name),
            (true, false) => {}
        }
    }
    assert!(list_unexpected.is_empty(), "{list_unexpected:#?}");
    assert_eq!(
        list_seen_differences.len(),
        map_differences.len(),
        "a listed difference has no fixture"
    );
}
