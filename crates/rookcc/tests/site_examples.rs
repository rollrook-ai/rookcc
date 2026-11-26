//! One test per construct page of the RookLang docs: each page's example, copied into
//! tests/fixtures/site, checks clean and builds to a rookbin that holds together.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use rookbin::Rookbin;
use rookcc::compiler::Compiler;
use rookcc::source::SourceFile;
use std::path::Path;

fn build_example(name: &str) -> Rookbin {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/site")
        .join(format!("{name}.rook"));
    let text = std::fs::read_to_string(&path).unwrap();
    let build = Compiler::build(&SourceFile::new(Some(format!("{name}.rook")), text));
    assert!(
        build.analysis.list_diagnostics.is_empty(),
        "{name}: {:#?}",
        build.analysis.list_diagnostics
    );
    let rookbin = build.rookbin.unwrap();
    let reread = Rookbin::from_json(&rookbin.to_json().unwrap()).unwrap();
    assert_eq!(reread, rookbin);
    rookbin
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
    rule => "rule",
    run => "run",
    sh => "sh",
    stepping => "stepping",
    stop_and_fail => "stop-and-fail",
    task => "task",
    text => "text",
    values => "values",
    variables => "variables",
    while_loop => "while",
    inspecting => "inspecting",
}

/// The fixtures written ahead of the site, in the language as decided since: the site's page still
/// shows the older form, and should be brought up to them.
const SITE_AHEAD: [&str; 1] = ["inspecting"];

#[test]
fn the_fixtures_match_the_site_when_it_is_here() {
    let site =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../rollrook-site/web/content/rooklang");
    let Ok(list_pages) = std::fs::read_dir(&site) else {
        eprintln!("skipped: {} is not here", site.display());
        return;
    };
    for page in list_pages {
        let path = page.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let list_blocks: Vec<&str> = text
            .split("```rook\n")
            .skip(1)
            .filter_map(|rest| rest.split("```").next())
            .collect();
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        if SITE_AHEAD.contains(&stem.as_str()) {
            continue;
        }
        for (index, block) in list_blocks.iter().enumerate() {
            let name = if list_blocks.len() == 1 {
                stem.clone()
            } else {
                format!("{stem}-{}", index + 1)
            };
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/site")
                .join(format!("{name}.rook"));
            assert_eq!(
                std::fs::read_to_string(&fixture).unwrap_or_default(),
                *block,
                "{name} differs from the site"
            );
        }
    }
}
