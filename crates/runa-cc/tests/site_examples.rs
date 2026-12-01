//! One test per construct page of the Runa docs: each page's example, in Runa's Python syntax, in
//! tests/fixtures/site, checks clean and builds to a runa-bin that holds together.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
