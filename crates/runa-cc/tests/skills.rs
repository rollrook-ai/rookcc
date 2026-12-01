//! Skills a module references by folder: where a path may lead and every refusal, the manifest's
//! old `[skills]`, and what the outline and runa-bin record of a module's linked skills.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use runa_bin::{Position, RunaBin, SkillLink, Span};
use runa_cc::compiler::Compiler;
use runa_cc::cookbook::Cookbook;
use runa_cc::diagnostic::Diagnostic;
use runa_cc::lower::Lowerer;
use runa_cc::modules::{Reach, Unit};
use runa_cc::outline::OutlineBuilder;
use runa_cc::skills::{LinkedSkill, SkillFolder, SkillPathFault, SkillReference};
use runa_cc::symbols::Symbols;
use serde_json::json;

const MANIFEST: &str = "[cookbook]\nname = \"demo\"\nversion = \"0.1.0\"\n";
const DESIGN: &str =
    "---\nname: frontend-design\ndescription: Make pages look made.\n---\n\nBody.\n";

fn cookbook() -> Cookbook {
    Cookbook::from_json(
        &json!({ "files": {
            "cookbook.toml": MANIFEST,
            "main.runa": "from site.build import build\ntask main\n  run build\nstart main\n",
            "site/build.runa": "task build\n  do \"Write the page.\"\n",
            "skills/anthropic/skills/frontend-design/SKILL.md": DESIGN,
            "skills/anthropic/skills/webapp-testing/SKILL.md": "no front matter\n",
            "skills/empty/README.md": "not a skill\n",
        }})
        .to_string(),
    )
    .unwrap()
}

fn reference(alias: &str, path: &str) -> SkillReference {
    let start = Position {
        line: 1,
        column: 1,
        offset: 0,
    };
    SkillReference {
        alias: alias.to_string(),
        path: path.to_string(),
        span: Span { start, end: start },
    }
}

fn resolve(module_path: &str, path: &str) -> Result<SkillFolder, Diagnostic> {
    SkillFolder::resolve(&cookbook(), module_path, &reference("skill", path))
}

fn code(result: Result<SkillFolder, Diagnostic>) -> String {
    result.unwrap_err().code.as_str().to_string()
}

fn link(cookbook: &Cookbook, unit: &mut Unit, module_path: &str, alias: &str, path: &str) {
    let module = unit
        .list_modules
        .iter_mut()
        .find(|module| module.path == module_path)
        .unwrap();
    let reference = reference(alias, path);
    let folder = SkillFolder::resolve(cookbook, module_path, &reference).ok();
    module.list_skills.push(LinkedSkill { reference, folder });
}

#[test]
fn a_skill_folder_resolves_from_the_modules_own_directory() {
    let design = resolve("main.runa", "./skills/anthropic/skills/frontend-design").unwrap();
    assert_eq!(design.folder, "skills/anthropic/skills/frontend-design");
    assert_eq!(design.shown_folder, design.folder);
    assert_eq!(design.name, "frontend-design");
    let testing = resolve(
        "site/build.runa",
        "../skills/anthropic/skills/webapp-testing/",
    )
    .unwrap();
    assert_eq!(testing.folder, "skills/anthropic/skills/webapp-testing");
    assert_eq!(testing.name, "webapp-testing");
}

#[test]
fn a_skill_path_must_name_a_folder_of_the_cookbook_holding_a_skill_file() {
    assert_eq!(code(resolve("main.runa", "./skills/nowhere")), "RL0131");
    assert_eq!(code(resolve("main.runa", "")), "RL0131");
    assert_eq!(code(resolve("main.runa", "skills/empty")), "RL0132");
    assert_eq!(code(resolve("main.runa", ".")), "RL0132");
    assert_eq!(code(resolve("main.runa", "../elsewhere/skill")), "RL0133");
    assert_eq!(code(resolve("site/build.runa", "../../x")), "RL0133");
    assert_eq!(code(resolve("main.runa", "/etc/skill")), "RL0133");
    assert!(resolve("main.runa", "skills/empty").unwrap_err().is_error());
}

#[test]
fn a_skill_folder_and_name_are_read_as_the_compiler_reads_them() {
    assert_eq!(
        SkillFolder::folder_of("a/b.runa", "./x/../y//z/"),
        Ok("a/y/z".to_string())
    );
    assert_eq!(SkillFolder::folder_of("main.runa", "."), Ok(String::new()));
    assert_eq!(
        SkillFolder::folder_of("a/b.runa", "../../x"),
        Err(SkillPathFault::OutsideCookbook)
    );
    assert_eq!(
        SkillFolder::folder_of("a.runa", " "),
        Err(SkillPathFault::Empty)
    );
    assert_eq!(
        SkillFolder::name_of("---\nname: \"x-y\"\n---\n", "s/z", "a"),
        "x-y"
    );
    assert_eq!(SkillFolder::name_of("# x\nname: no\n", "s/z", "a"), "z");
    assert_eq!(SkillFolder::name_of("", "", "a"), "a");
}

#[test]
fn a_skills_table_in_the_manifest_is_refused() {
    let unit = Compiler::analyse_cookbook(
        &Cookbook::from_json(
            &json!({ "files": {
                "cookbook.toml": format!("{MANIFEST}\n[skills]\nxplain = {{ path = \"skills/xplain\" }}\n"),
                "main.runa": "task main\n  do \"x\"\nstart main\n",
            }})
            .to_string(),
        )
        .unwrap(),
        Reach::Cookbook,
    );
    assert_eq!(unit.list_diagnostics.len(), 1);
    let diagnostic = &unit.list_diagnostics[0];
    assert_eq!(diagnostic.code.as_str(), "RL0134");
    assert_eq!(diagnostic.file.as_deref(), Some("cookbook.toml"));
    assert_eq!(
        (diagnostic.span.start.line, diagnostic.span.start.column),
        (5, 2)
    );
    assert!(diagnostic.is_error());
}

#[test]
fn a_modules_linked_skills_reach_its_outline_and_its_runa_bin() {
    let cookbook = cookbook();
    let mut unit = Compiler::analyse_cookbook(&cookbook, Reach::Program);
    assert!(!unit.has_errors(), "{:#?}", unit.list_diagnostics);
    link(
        &cookbook,
        &mut unit,
        "main.runa",
        "design",
        "./skills/anthropic/skills/frontend-design",
    );
    link(&cookbook, &mut unit, "main.runa", "gone", "skills/gone");
    link(
        &cookbook,
        &mut unit,
        "site/build.runa",
        "design",
        "../skills/anthropic/skills/webapp-testing",
    );
    let mut list_unused = vec![Vec::new(); unit.list_modules.len()];
    let symbols = Symbols::build(&unit, &unit.list_program, &mut list_unused);
    let main = OutlineBuilder::new(&symbols, unit.list_program[0], true).build_file();
    let outline = serde_json::to_value(&main.list_skills[0]).unwrap();
    assert_eq!(outline["alias"], "design");
    assert_eq!(
        outline["resolved"],
        "skills/anthropic/skills/frontend-design"
    );
    assert_eq!(outline["name"], "frontend-design");
    assert_eq!(
        serde_json::to_value(&main.list_skills[1]).unwrap()["resolved"],
        json!(null)
    );
    let runa_bin = Lowerer::new(&symbols).lower();
    assert_eq!(runa_bin.version, RunaBin::RUNA_BIN_VERSION);
    assert_eq!(
        runa_bin.skill_of(0, "design"),
        Some(&SkillLink {
            alias: "design".to_string(),
            path: "skills/anthropic/skills/frontend-design".to_string(),
            name: "frontend-design".to_string(),
        })
    );
    assert!(runa_bin.skill_of(0, "gone").is_none());
    assert_eq!(
        runa_bin.skill_of(1, "design").unwrap().name,
        "webapp-testing"
    );
    let reread = RunaBin::from_json(&runa_bin.to_json().unwrap()).unwrap();
    assert_eq!(reread, runa_bin);
}

#[test]
fn a_program_without_skills_keeps_its_older_version() {
    let runa_bin = Compiler::build_cookbook(&cookbook()).runa_bin.unwrap();
    assert_eq!(runa_bin.version, RunaBin::RUNA_BIN_VERSION_2);
    assert!(!runa_bin.to_json().unwrap().contains("\"skills\""));
    let mut older = runa_bin.clone();
    older.list_sources[0].list_skills.push(SkillLink {
        alias: "design".into(),
        path: "skills/design".into(),
        name: "design".into(),
    });
    assert!(older.validate().is_err());
}
