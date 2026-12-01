//! One test per example of the Runa docs: each, copied into tests/fixtures/site, checks clean
//! as a lone module read from its file, as `runa-cc build <file>` reads it, and builds to a runa-bin
//! that holds together. Whether the fixtures still match the site is checked only when
//! RUNA_CC_SITE_DIR names a rollrook-site checkout, so the result never depends on another
//! repository's state unasked.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::RunaBin;
use runa_cc::compiler::Compiler;
use runa_cc::cookbook::{Cookbook, DependencyPaths};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/site")
        .join(format!("{name}.runa"))
}

fn build_example(name: &str) -> RunaBin {
    let cookbook = Cookbook::from_lone_file(&fixture(name), &DependencyPaths::default()).unwrap();
    let build = Compiler::build_cookbook(&cookbook);
    assert!(
        build.unit.list_diagnostics.is_empty(),
        "{name}: {:#?}",
        build.unit.list_diagnostics
    );
    let runa_bin = build.runa_bin.unwrap();
    let reread = RunaBin::from_json(&runa_bin.to_json().unwrap()).unwrap();
    assert_eq!(reread, runa_bin);
    runa_bin
}

macro_rules! site_examples {
    ($($test:ident => $name:literal,)*) => {
        $(
            #[test]
            fn $test() {
                build_example($name);
            }
        )*
    };
}

site_examples! {
    ask => "ask",
    asking => "asking",
    async_job => "async",
    break_continue => "break-continue",
    breakpoints => "breakpoints",
    builtins => "builtins",
    changing => "changing",
    comparing_runs => "comparing-runs",
    conditions => "conditions",
    control_and_data_flow => "control-and-data-flow",
    defer_1 => "defer-1",
    defer_2 => "defer-2",
    do_step => "do",
    for_loop => "for",
    if_elif_else => "if",
    inspecting => "inspecting",
    lines => "lines",
    names => "names",
    on_1 => "on-1",
    on_2 => "on-2",
    overview_1 => "overview-1",
    overview_2 => "overview-2",
    overview_3 => "overview-3",
    overview_4 => "overview-4",
    return_warn_fail => "return-warn-fail",
    rule => "rule",
    task_call => "run",
    sh => "sh",
    skills => "skills",
    stepping => "stepping",
    task_1 => "task-1",
    task_2 => "task-2",
    task_3 => "task-3",
    text => "text",
    try_except => "try",
    typing => "typing",
    values => "values",
    variables => "variables",
    while_loop => "while",
    windows => "windows",
}

#[test]
fn the_fixtures_match_the_site_when_asked() {
    let Some(site_dir) = std::env::var_os("RUNA_CC_SITE_DIR") else {
        eprintln!(
            "skipped: set RUNA_CC_SITE_DIR to a rollrook-site checkout to compare the fixtures with it"
        );
        return;
    };
    let site = Path::new(&site_dir).join("web/content/runa");
    let list_pages = std::fs::read_dir(&site)
        .unwrap_or_else(|error| panic!("RUNA_CC_SITE_DIR has no {}: {error}", site.display()));
    let mut list_names = Vec::new();
    for page in list_pages {
        let path = page.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let list_blocks: Vec<&str> = text
            .split("```runa\n")
            .skip(1)
            .filter_map(|rest| rest.split("```").next())
            .collect();
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        for (index, block) in list_blocks.iter().enumerate() {
            let name = if list_blocks.len() == 1 {
                stem.clone()
            } else {
                format!("{stem}-{}", index + 1)
            };
            let fixture_text = std::fs::read_to_string(fixture(&name)).unwrap_or_else(|error| {
                panic!(
                    "{name} has no fixture, {}: {error}",
                    fixture(&name).display()
                )
            });
            assert_eq!(fixture_text, *block, "{name} differs from the site");
            list_names.push(name);
        }
    }
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site");
    for entry in std::fs::read_dir(&fixtures).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|extension| extension == "runa")
        {
            let name = path.file_stem().unwrap().to_string_lossy().to_string();
            assert!(
                list_names.contains(&name),
                "{name} is on no page of the site"
            );
        }
    }
}
