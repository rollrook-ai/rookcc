//! The command line on a cookbook: a directory or a lone module, dependencies handed over with
//! `--dep`, files shown under the directory given, and where `build` writes the runa-bin.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A directory of files for a test, removed when it is dropped.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(name: &str, list_files: &[(&str, &str)]) -> Scratch {
        let root = std::env::temp_dir().join(format!("runa-cc-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in list_files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Scratch { root }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn runa_cc(directory: &Path, list_args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_runa-cc"))
        .args(list_args)
        .current_dir(directory)
        .env("HOME", directory)
        .output()
        .unwrap()
}

const COOKBOOK: [(&str, &str); 4] = [
    (
        "cb/cookbook.toml",
        "[cookbook]\nname = \"cb\"\n[dependencies]\nhelp-er = { path = \"../dep\" }\n",
    ),
    (
        "cb/main.runa",
        "from runa import Start\nimport optimize.diagnose as diag\nfrom help_er.tools import tidy\n\ndef main():\n    diag.check()\n    tidy()\n\nStart(main)\n",
    ),
    (
        "cb/optimize/diagnose.runa",
        "from runa import Do\ndef check():\n    Do(f\"{nope}\")\n",
    ),
    (
        "dep/tools.runa",
        "from runa import Do\ndef tidy():\n    Do(\"t\")\n",
    ),
];

#[test]
fn check_shows_each_fault_in_its_file_under_the_directory_given() {
    let scratch = Scratch::new("check", &COOKBOOK);
    let output = runa_cc(
        &scratch.root,
        &["check", "cb", "--dep", "help-er=dep", "--color", "never"],
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("error[RL0110]"), "{stderr}");
    assert!(
        stderr.contains("--> cb/optimize/diagnose.runa:3:11"),
        "{stderr}"
    );
    assert!(
        stderr.contains("error: cb/main.runa refused: 1 error"),
        "{stderr}"
    );
    let output = runa_cc(&scratch.root, &["check", "cb", "--format", "json"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "RL0126");
    assert!(
        report["diagnostics"][0]["notes"][0]
            .as_str()
            .unwrap()
            .contains("--dep help-er=<dir>")
    );
}

#[test]
fn build_writes_the_runa_bin_beside_the_entry() {
    let mut list_files = COOKBOOK.to_vec();
    list_files[2] = (
        "cb/optimize/diagnose.runa",
        "from runa import Do\ndef check():\n    Do(\"ok\")\n",
    );
    let scratch = Scratch::new("build", &list_files);
    let output = runa_cc(&scratch.root, &["build", "cb", "--dep", "help-er=dep"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let runa_bin = std::fs::read_to_string(scratch.root.join("cb/main.runabin")).unwrap();
    let runa_bin = runa_bin::RunaBin::from_json(&runa_bin).unwrap();
    assert_eq!(runa_bin.list_sources.len(), 3);
    assert_eq!(
        runa_bin.list_sources[2].name.as_deref(),
        Some("@help-er/tools.runa")
    );
    let output = runa_cc(
        &scratch.root,
        &["build", "cb/main.runa", "-o", "-", "--dep", "help-er=dep"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let runa_bin =
        runa_bin::RunaBin::from_json(&String::from_utf8(output.stdout).unwrap()).unwrap();
    assert_eq!(runa_bin.list_sources[0].name.as_deref(), Some("main.runa"));
}

#[test]
fn a_dependency_is_found_under_the_home_directory_of_cookbooks() {
    let mut list_files = COOKBOOK.to_vec();
    list_files[2] = (
        "cb/optimize/diagnose.runa",
        "from runa import Do\ndef check():\n    Do(\"ok\")\n",
    );
    list_files[3] = (
        ".cookbooks/help-er/tools.runa",
        "from runa import Do\ndef tidy():\n    Do(\"t\")\n",
    );
    let scratch = Scratch::new("home", &list_files);
    let output = runa_cc(&scratch.root, &["check", "cb"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn outline_of_a_cookbook_is_version_4_and_of_stdin_version_3() {
    let scratch = Scratch::new("outline", &COOKBOOK);
    let output = runa_cc(&scratch.root, &["outline", "cb", "--dep", "help-er=dep"]);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["version"], 4);
    assert_eq!(report["files"]["main.runa"]["imports"][1]["as"], "diag");
    let mut child = Command::new(env!("CARGO_BIN_EXE_runa-cc"))
        .args(["outline", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"from runa import Do\ndef t():\n    Do(\"x\")\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["version"], 3);
    assert_eq!(report["ok"], true);
}

#[test]
fn a_dependency_not_of_the_form_name_equals_dir_is_refused() {
    let scratch = Scratch::new("dep-form", &COOKBOOK);
    let output = runa_cc(&scratch.root, &["check", "cb", "--dep", "nothing"]);
    assert_eq!(output.status.code(), Some(2));
}
