//! A cookbook through the embedders' API, as JSON in and out: the check, build and outline reports,
//! and a cookbook read from a directory, its dependencies found by name, beside it and at home.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_cc::api::Api;
use runa_cc::compiler::Compiler;
use runa_cc::cookbook::{Cookbook, DependencyPaths};
use runa_cc::modules::Reach;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn report(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn sample() -> String {
    json!({
        "files": {
            "cookbook.toml": "[cookbook]\nname = \"demo\"\nversion = \"0.1.0\"\n",
            "main.runa": "from runa import Do, Start\nimport optimize.diagnose as diag\nfrom deliver import ship\nfrom runa_authoring.edit import tidy\n\ndef main():\n    diag.check()\n    ship()\n    tidy()\n    Do(f\"{diag.THRESHOLD}\")\n\nStart(main)\n",
            "optimize/diagnose.runa": "from runa import Do\nTHRESHOLD = 0.8\n\ndef check():\n    Do(\"check\")\n",
            "deliver.runa": "from runa import Do\ndef ship():\n    Do(\"ship\")\n",
            "stray.runa": "from runa import Do\ndef t():\n    Do(f\"{nope}\")\n",
        },
        "dependencies": {
            "runa-authoring": { "files": { "edit.runa": "from runa import Do\ndef tidy():\n    Do(\"tidy\")\n" } },
        },
    })
    .to_string()
}

#[test]
fn check_cookbook_reports_every_file_with_its_diagnostics() {
    let report = report(&Api::check_cookbook_json(&sample()));
    assert_eq!(report["format"], "runa-cc-diagnostics");
    assert_eq!(report["version"], 1);
    assert_eq!(report["file"], "main.runa");
    assert_eq!(report["ok"], false);
    assert_eq!(report["error_count"], 1);
    assert_eq!(report["diagnostics"][0]["code"], "RL0110");
    assert_eq!(report["diagnostics"][0]["file"], "stray.runa");
    assert!(report.get("runa_bin").is_none());
}

#[test]
fn build_cookbook_compiles_the_program_alone() {
    let report = report(&Api::build_cookbook_json(&sample()));
    assert_eq!(report["ok"], true, "{report:#}");
    let runa_bin = &report["runa_bin"];
    assert_eq!(runa_bin["version"], 5);
    let list_names: Vec<&str> = runa_bin["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| source["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        list_names,
        [
            "main.runa",
            "optimize/diagnose.runa",
            "deliver.runa",
            "@runa-authoring/edit.runa"
        ]
    );
    assert_eq!(runa_bin["functions"][1]["name"], "optimize.diagnose.check");
    assert_eq!(runa_bin["functions"][1]["module"], "optimize.diagnose");
    assert_eq!(runa_bin["functions"][1]["file"], 1);
}

#[test]
fn outline_cookbook_gives_each_file_with_its_module_and_imports() {
    let report = report(&Api::outline_cookbook_json(&sample()));
    assert_eq!(report["format"], "runa-cc-outline");
    assert_eq!(report["version"], 4);
    assert_eq!(report["entry"], "main.runa");
    assert_eq!(report["start"]["task"], "main");
    let main = &report["files"]["main.runa"];
    assert_eq!(main["module"], "main");
    assert_eq!(main["imports"][0]["module"], "runa");
    assert_eq!(main["imports"][1]["module"], "optimize.diagnose");
    assert_eq!(main["imports"][1]["as"], "diag");
    assert_eq!(main["imports"][1]["names"], Value::Null);
    assert_eq!(main["imports"][1]["relative"], 0);
    assert_eq!(main["imports"][1]["resolved"], "optimize/diagnose.runa");
    assert_eq!(main["imports"][2]["names"][0]["name"], "ship");
    assert_eq!(main["imports"][2]["names"][0]["resolved"], "deliver.runa");
    assert_eq!(main["imports"][3]["resolved"], "@runa-authoring/edit.runa");
    let call = &main["tasks"][0]["body"][0]["call"];
    assert_eq!(call["task"], "diag.check");
    assert_eq!(call["target"], json!(["check"]));
    assert_eq!(call["target_file"], "optimize/diagnose.runa");
    assert_eq!(
        main["tasks"][0]["body"][3]["text"]["refs"][0]["name"],
        "diag"
    );
    assert_eq!(
        main["tasks"][0]["body"][3]["text"]["refs"][0]["field"],
        "THRESHOLD"
    );
    assert_eq!(report["files"]["stray.runa"]["module"], "stray");
    assert!(report["files"].get("@runa-authoring/edit.runa").is_some());
    assert_eq!(report["diagnostics"][0]["file"], "stray.runa");
}

#[test]
fn a_relative_import_and_an_unresolved_one_outline_as_such() {
    let report = report(&Api::outline_cookbook_json(
        &json!({ "files": {
            "main.runa": "from . import a\nimport nowhere\n\ndef main():\n    a.t()\n    nowhere.t()\n",
            "a.runa": "from runa import Do\ndef t():\n    Do(\"t\")\n",
        }})
        .to_string(),
    ));
    let imports = &report["files"]["main.runa"]["imports"];
    assert_eq!(imports[0]["relative"], 1);
    assert_eq!(imports[0]["module"], "");
    assert_eq!(imports[0]["resolved"], Value::Null);
    assert_eq!(imports[0]["names"][0]["resolved"], "a.runa");
    assert_eq!(imports[1]["resolved"], Value::Null);
    let body = &report["files"]["main.runa"]["tasks"][0]["body"];
    assert_eq!(body[0]["call"]["target_file"], "a.runa");
    assert_eq!(body[1]["call"]["target_file"], Value::Null);
}

#[test]
fn a_cookbook_that_is_not_json_of_files_is_an_internal_error() {
    for text in ["not json", "{\"files\": 3}"] {
        let report = report(&Api::check_cookbook_json(text));
        assert_eq!(report["ok"], false);
        assert!(
            report["internal_error"]
                .as_str()
                .unwrap()
                .contains("cookbook")
        );
    }
    assert_eq!(
        report(&Api::outline_cookbook_json("[]"))["format"],
        "runa-cc-outline"
    );
}

#[test]
fn the_single_source_outline_is_version_3_without_files() {
    let source =
        runa_cc::source::SourceFile::new(None, "def t():\n    u()\n\ndef u():\n    pass\n");
    let report = report(&Api::outline_json(&source));
    assert_eq!(report["version"], 3);
    assert!(report.get("files").is_none());
    assert_eq!(
        report["program"]["tasks"][0]["body"][0]["call"]["task"],
        "u"
    );
    assert!(
        report["program"]["tasks"][0]["body"][0]["call"]
            .get("target_file")
            .is_none()
    );
}

/// A directory of files for a test, removed when it is dropped.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(name: &str, map_files: &[(&str, &str)]) -> Scratch {
        let root = std::env::temp_dir().join(format!("runa-cc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in map_files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Scratch { root }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn paths(map_given: &[(&str, &Path)], home: Option<&Path>) -> DependencyPaths {
    DependencyPaths {
        map_given: map_given
            .iter()
            .map(|(name, directory)| (name.to_string(), directory.to_path_buf()))
            .collect::<BTreeMap<_, _>>(),
        home: home.map(Path::to_path_buf),
    }
}

#[test]
fn a_directory_finds_its_dependencies_given_then_beside_then_at_home() {
    let scratch = Scratch::new(
        "lookup",
        &[
            (
                "cb/cookbook.toml",
                "[cookbook]\nname = \"cb\"\n[dependencies]\ngiven = { path = \"x\" }\nbeside = { path = \"x\" }\nat-home = { path = \"x\" }\n",
            ),
            (
                "cb/main.runa",
                "import given.g\nimport beside.b\nimport at_home.h\n\ndef main():\n    given.g.t()\n    beside.b.t()\n    at_home.h.t()\n",
            ),
            (
                "cb/.cookbooks/beside/b.runa",
                "from runa import Do\ndef t():\n    Do(\"beside\")\n",
            ),
            (
                "cb/.cookbooks/given/g.runa",
                "from runa import Do\ndef t():\n    Do(\"not this one\")\n    x()\n",
            ),
            (
                "elsewhere/given/g.runa",
                "from runa import Do\ndef t():\n    Do(\"given\")\n",
            ),
            (
                "home/at-home/h.runa",
                "from runa import Do\ndef t():\n    Do(\"home\")\n",
            ),
        ],
    );
    let cookbook = Cookbook::from_directory(
        &scratch.path("cb"),
        &paths(
            &[("given", &scratch.path("elsewhere/given"))],
            Some(&scratch.path("home")),
        ),
    )
    .unwrap();
    let build = Compiler::build_cookbook(&cookbook);
    assert!(
        !build.unit.has_errors(),
        "{:#?}",
        build.unit.list_diagnostics
    );
    let runa_bin = build.runa_bin.unwrap();
    let list_names: Vec<&str> = runa_bin
        .list_sources
        .iter()
        .map(|source| source.name.as_deref().unwrap())
        .collect();
    assert_eq!(
        list_names,
        [
            "main.runa",
            "@given/g.runa",
            "@beside/b.runa",
            "@at-home/h.runa"
        ]
    );
    assert!(runa_bin.list_sources[1].text.contains("given"));
    let unit = Compiler::analyse_cookbook(&cookbook, Reach::Cookbook);
    assert!(
        unit.list_diagnostics.is_empty(),
        "the cookbook's .cookbooks is not its own: {:#?}",
        unit.list_diagnostics
    );
}

#[test]
fn a_lone_file_finds_its_imports_in_its_own_directory() {
    let scratch = Scratch::new(
        "lone",
        &[
            (
                "flow/release-notes.runa",
                "import helpers\nfrom tools.fmt import tidy\n\ndef main():\n    helpers.say()\n    tidy()\n",
            ),
            (
                "flow/helpers.runa",
                "from runa import Do\ndef say():\n    Do(\"hi\")\n",
            ),
            ("flow/unrelated.runa", "def broken():\n    nothing()\n"),
            (
                "flow/.cookbooks/tools/fmt.runa",
                "from runa import Do\ndef tidy():\n    Do(\"tidy\")\n",
            ),
        ],
    );
    let cookbook = Cookbook::from_lone_file(
        &scratch.path("flow/release-notes.runa"),
        &DependencyPaths::default(),
    )
    .unwrap();
    let unit = Compiler::analyse_cookbook(&cookbook, Reach::Cookbook);
    assert!(
        unit.list_diagnostics.is_empty(),
        "{:#?}",
        unit.list_diagnostics
    );
    let runa_bin = Compiler::build_cookbook(&cookbook).runa_bin.unwrap();
    assert_eq!(
        runa_bin.list_sources[0].name.as_deref(),
        Some("release-notes.runa")
    );
    assert_eq!(
        runa_bin.list_sources[1].name.as_deref(),
        Some("helpers.runa")
    );
    assert_eq!(
        runa_bin.list_sources[2].name.as_deref(),
        Some("@tools/fmt.runa")
    );
}

#[test]
fn a_directory_that_cannot_be_read_is_an_error_not_a_report() {
    let missing = std::env::temp_dir().join(format!("runa-cc-{}-missing", std::process::id()));
    assert!(Cookbook::from_directory(&missing, &DependencyPaths::default()).is_err());
    assert!(
        Cookbook::from_lone_file(&missing.join("x.runa"), &DependencyPaths::default()).is_err()
    );
}
