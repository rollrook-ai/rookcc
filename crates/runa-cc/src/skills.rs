use crate::cookbook::Cookbook;
use crate::diagnostic::{Code, Diagnostic};
use runa_bin::Span;

/// A skill a module references, as written: the name its text knows the skill by, and the skill's
/// folder, a path relative to the module's own file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillReference {
    /// The name the module's text knows the skill by.
    pub alias: String,
    /// The folder as written, relative to the module's file.
    pub path: String,
    /// Where the path is written, in the module's file.
    pub span: Span,
}

/// A skill's folder in a cookbook, found and holding a `SKILL.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillFolder {
    /// The folder, a path from its cookbook's root; empty for the root itself.
    pub folder: String,
    /// The folder as the program's sources name files: after `@<dependency>/` for a dependency's.
    pub shown_folder: String,
    /// The skill's name: its `SKILL.md`'s `name`, else its folder's, else the alias.
    pub name: String,
    /// Whether its `SKILL.md`'s front matter gives the name.
    pub is_named: bool,
}

/// A skill a module references, and the folder it resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedSkill {
    /// The reference as written.
    pub reference: SkillReference,
    /// The folder; `None` when the reference names no folder of the cookbook holding a `SKILL.md`.
    pub folder: Option<SkillFolder>,
}

/// Why a path names no folder of the cookbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillPathFault {
    /// It is absolute, or goes above the cookbook's root.
    OutsideCookbook,
    /// It is empty.
    Empty,
}

impl SkillFolder {
    /// The file a skill's folder holds, which makes it a skill.
    pub const SKILL_FILE: &'static str = "SKILL.md";
    const SKILL_FRONT_MATTER_FENCE: &'static str = "---";
    const SKILL_NAME_KEY: &'static str = "name";
    const SKILL_PATH_NOTE: &'static str = "a skill's path is its folder's, relative to this file, inside the cookbook, as ./skills/frontend-design";

    /// Resolve a module's reference to a skill: the folder it names, from the directory of the
    /// module's file, must stay inside the cookbook, be there and hold a `SKILL.md`.
    ///
    /// # Arguments
    ///
    /// * `module_path` - the module's file, a path from its cookbook's root
    ///
    /// # Errors
    ///
    /// The diagnostic that refuses the reference, at its path: [`Code::SkillOutsideCookbook`] for a
    /// path that is absolute or above the root, [`Code::SkillNotFound`] for no folder there, and
    /// [`Code::SkillWithoutFile`] for a folder holding no `SKILL.md`.
    pub fn resolve(
        cookbook: &Cookbook,
        module_path: &str,
        reference: &SkillReference,
    ) -> Result<SkillFolder, Diagnostic> {
        let folder = match Self::folder_of(module_path, &reference.path) {
            Ok(folder) => folder,
            Err(SkillPathFault::OutsideCookbook) => {
                return Err(Diagnostic::new(
                    Code::SkillOutsideCookbook,
                    reference.span,
                    format!("{} leaves the cookbook", reference.path),
                )
                .with_note(
                    "a cookbook brings its skills inside it, usually as git submodules under skills/",
                ));
            }
            Err(SkillPathFault::Empty) => {
                return Err(Diagnostic::new(
                    Code::SkillNotFound,
                    reference.span,
                    "a skill is named by its folder",
                )
                .with_note(Self::SKILL_PATH_NOTE));
            }
        };
        let skill_file = Self::file_in(&folder, Self::SKILL_FILE);
        if let Some(text) = cookbook.read(&skill_file) {
            return Ok(SkillFolder {
                shown_folder: cookbook.source_name(&folder),
                name: Self::name_of(&text, &folder, &reference.alias),
                is_named: Self::front_matter_name(&text).is_some(),
                folder,
            });
        }
        if folder.is_empty() || cookbook.is_directory(&folder) {
            return Err(Diagnostic::new(
                Code::SkillWithoutFile,
                reference.span,
                format!("{} holds no SKILL.md", reference.path),
            )
            .with_note("a skill is a folder holding a SKILL.md; a git submodule not checked out is empty: git submodule update --init"));
        }
        Err(Diagnostic::new(
            Code::SkillNotFound,
            reference.span,
            format!("no such folder: {}", reference.path),
        )
        .with_note(Self::SKILL_PATH_NOTE))
    }

    /// The folder a path names, from the cookbook root, read from the directory of a module's
    /// file: `.` and `..` followed, `/` doubled or trailing dropped.
    ///
    /// # Errors
    ///
    /// [`SkillPathFault::OutsideCookbook`] for an absolute path or one above the root, and
    /// [`SkillPathFault::Empty`] for no path.
    pub fn folder_of(module_path: &str, written: &str) -> Result<String, SkillPathFault> {
        if written.trim().is_empty() {
            return Err(SkillPathFault::Empty);
        }
        if written.starts_with('/') || written.starts_with('\\') {
            return Err(SkillPathFault::OutsideCookbook);
        }
        let mut list_names: Vec<&str> = module_path.split('/').collect();
        list_names.pop();
        for name in written.split(['/', '\\']) {
            match name {
                "" | "." => {}
                ".." => {
                    if list_names.pop().is_none() {
                        return Err(SkillPathFault::OutsideCookbook);
                    }
                }
                name => list_names.push(name),
            }
        }
        Ok(list_names.join("/"))
    }

    /// The path of a file in a folder from the cookbook root, the root being `""`.
    pub fn file_in(folder: &str, file: &str) -> String {
        if folder.is_empty() {
            file.to_string()
        } else {
            format!("{folder}/{file}")
        }
    }

    /// A skill's name: the `name` of its `SKILL.md`'s front matter, else its folder's last name,
    /// else a fallback, for the cookbook's root.
    pub fn name_of(skill_file: &str, folder: &str, fallback: &str) -> String {
        if let Some(name) = Self::front_matter_name(skill_file) {
            return name;
        }
        folder
            .rsplit('/')
            .find(|name| !name.is_empty())
            .unwrap_or(fallback)
            .to_string()
    }

    /// The `name` a `SKILL.md`'s front matter gives, if it gives one.
    pub fn front_matter_name(skill_file: &str) -> Option<String> {
        let mut list_lines = skill_file.lines();
        if list_lines.next().map(str::trim_end) == Some(Self::SKILL_FRONT_MATTER_FENCE) {
            for line in list_lines {
                if line.trim_end() == Self::SKILL_FRONT_MATTER_FENCE {
                    break;
                }
                let Some((key, value)) = line.split_once(':') else {
                    continue;
                };
                if key.trim() != Self::SKILL_NAME_KEY {
                    continue;
                }
                let name = value.trim().trim_matches(['"', '\'']).trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
        None
    }
}

impl LinkedSkill {
    /// The skill's name: its folder's when it resolved, else the alias.
    pub fn name(&self) -> &str {
        self.folder
            .as_ref()
            .map_or(self.reference.alias.as_str(), |folder| folder.name.as_str())
    }
}
