//! One test per construct page of the Runa docs: each page's example, copied into
//! tests/fixtures/site, checks clean and builds to a runa-bin that holds together. Whether the
//! fixtures still match the site is checked only when RUNA_CC_SITE_DIR names a rollrook-site
//! checkout, so the result never depends on another repository's state unasked.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use runa_bin::RunaBin;
use runa_cc::compiler::Compiler;
use runa_cc::source::SourceFile;
use std::path::Path;

fn build_example(name: &str) -> RunaBin {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/site")
        .join(format!("{name}.runa"));
    let text = std::fs::read_to_string(&path).unwrap();
    let build = Compiler::build(&SourceFile::new(Some(format!("{name}.runa")), text));
    assert!(
        build.analysis.list_diagnostics.is_empty(),
        "{name}: {:#?}",
        build.analysis.list_diagnostics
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
    async_run => "async",
    break_continue => "break-continue",
    breakpoints => "breakpoints",
    changing => "changing",
    conditions => "conditions",
    defer => "defer",
    do_step => "do",
    for_loop => "for",
    if_elif_else => "if",
    lines => "lines",
    names => "names",
    on => "on",
    overview_if_else => "overview-1",
    overview_while => "overview-2",
    overview_defer => "overview-4",
    rule => "rule",
    run => "run",
    sh => "sh",
    stepping => "stepping",
    return_warn_fail => "return-warn-fail",
    task => "task",
    text => "text",
    values => "values",
    variables => "variables",
    while_loop => "while",
    inspecting => "inspecting",
}

#[test]
fn the_fixtures_match_the_site_when_asked() {
    let Some(site_dir) = std::env::var_os("RUNA_CC_SITE_DIR") else {
        eprintln!(
            "skipped: set RUNA_CC_SITE_DIR to a rollrook-site checkout to compare the fixtures with it"
        );
        return;
    };
    let site = ["web/content/runa", "web/content/rooklang"]
        .iter()
        .map(|directory| Path::new(&site_dir).join(directory))
        .find(|directory| directory.is_dir())
        .unwrap_or_else(|| Path::new(&site_dir).join("web/content/runa"));
    let list_pages = std::fs::read_dir(&site)
        .unwrap_or_else(|error| panic!("RUNA_CC_SITE_DIR has no {}: {error}", site.display()));
    for page in list_pages {
        let path = page.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let fence = if text.contains("```runa\n") {
            "```runa\n"
        } else {
            "```rook\n"
        };
        let list_blocks: Vec<&str> = text
            .split(fence)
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
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/site")
                .join(format!("{name}.runa"));
            let fixture_text = std::fs::read_to_string(&fixture).unwrap_or_else(|error| {
                panic!("{name} has no fixture, {}: {error}", fixture.display())
            });
            assert_eq!(fixture_text, *block, "{name} differs from the site");
        }
    }
}
