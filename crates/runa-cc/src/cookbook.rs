use crate::diagnostic::{Code, Diagnostic};
use crate::source::SourceFile;
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// Where a cookbook's files are read from.
#[derive(Debug, Clone)]
pub enum CookbookFiles {
    /// Files held in memory, each by its path from the root, with `/` between its names.
    Memory(BTreeMap<String, String>),
    /// A directory on disk, whose files are read as they are needed.
    Directory(PathBuf),
}

/// A cookbook as a host hands it over in JSON, without a directory: its files by path, and the
/// cookbooks it depends on, by name, in the same form.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CookbookJson {
    /// The files, by path from the cookbook root: `cookbook.toml`, and the `.runa` modules.
    pub files: BTreeMap<String, String>,
    /// The dependencies, already fetched, by name; `-` in a name is read as `_`.
    #[serde(default)]
    pub dependencies: BTreeMap<String, CookbookJson>,
}

/// Where the command line finds a cookbook's dependencies: those handed over by name with
/// `--dep`, then `.cookbooks/<name>` under the cookbook, then `<name>` under a home directory of
/// cookbooks, `~/.cookbooks`.
#[derive(Debug, Clone, Default)]
pub struct DependencyPaths {
    /// The directories handed over, by the name a module imports them by.
    pub map_given: BTreeMap<String, PathBuf>,
    /// The directory of cookbooks shared by every cookbook, if there is one.
    pub home: Option<PathBuf>,
}

/// What `cookbook.toml` says that runa-cc reads: the `[cookbook]` table and the names under
/// `[dependencies]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    /// `cookbook.name`.
    pub name: Option<String>,
    /// `cookbook.version`.
    pub version: Option<String>,
    /// `cookbook.description`.
    pub description: Option<String>,
    /// `cookbook.entry`, the entry module's path; `main.runa` when it is left out.
    pub entry: Option<String>,
    /// The names under `[dependencies]`, as written.
    pub list_dependencies: Vec<String>,
}

/// Why a cookbook could not be read at all, as opposed to one whose faults are reported.
#[derive(Debug, thiserror::Error)]
pub enum CookbookError {
    /// A file or a directory could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// What could not be read.
        path: String,
        /// Why.
        source: std::io::Error,
    },
    /// The JSON a host handed over is not a cookbook's.
    #[error("not a cookbook's JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// A cookbook: its files, what its manifest says, its entry module, and the cookbooks it depends
/// on. A lone file, or source from a string, is a cookbook of one entry with nothing else checked.
#[derive(Debug, Clone)]
pub struct Cookbook {
    files: CookbookFiles,
    manifest: Option<SourceFile>,
    manifest_fields: Manifest,
    list_manifest_diagnostics: Vec<Diagnostic>,
    entry: Option<String>,
    is_entry_named: bool,
    is_lone: bool,
    source_prefix: String,
    module_prefix: String,
    map_dependencies: BTreeMap<String, Cookbook>,
    map_missing: BTreeMap<String, String>,
}

impl Cookbook {
    /// The manifest's path from the root.
    pub const COOKBOOK_MANIFEST: &'static str = "cookbook.toml";
    /// The entry module when the manifest names none.
    pub const COOKBOOK_DEFAULT_ENTRY: &'static str = "main.runa";
    /// How a module's file name ends.
    pub const COOKBOOK_MODULE_SUFFIX: &'static str = ".runa";
    /// The directory under a cookbook its dependencies are fetched into.
    pub const COOKBOOK_DEPENDENCY_DIRECTORY: &'static str = ".cookbooks";
    /// The longest a cookbook's name is.
    pub const COOKBOOK_NAME_MAX_LENGTH: usize = 64;
    /// How deep dependencies of dependencies are followed, which a cycle of paths would make endless.
    pub const COOKBOOK_DEPENDENCY_MAX_DEPTH: usize = 16;
    const COOKBOOK_KEYS: [&'static str; 2] = ["cookbook", "dependencies"];
    /// The table that named a cookbook's skills before its modules referenced them by folder.
    const COOKBOOK_SKILLS_TABLE: &'static str = "skills";
    const COOKBOOK_FIELDS: [&'static str; 4] = ["name", "version", "description", "entry"];

    /// A program of one source, as `runa_cc_check` takes it: its imports find nothing.
    pub fn from_source(source: &SourceFile) -> Cookbook {
        let path = source.name().to_string();
        let mut map_files = BTreeMap::new();
        map_files.insert(path.clone(), source.text().to_string());
        Cookbook {
            entry: Some(path),
            is_entry_named: source.file_name().is_some(),
            is_lone: true,
            ..Self::empty(CookbookFiles::Memory(map_files))
        }
    }

    /// A cookbook from the JSON a host hands over: `{"files": {...}, "dependencies": {...}}`.
    ///
    /// # Errors
    ///
    /// [`CookbookError::Json`] when the text is not of that form.
    pub fn from_json(text: &str) -> Result<Cookbook, CookbookError> {
        let json: CookbookJson = serde_json::from_str(text)?;
        Ok(Self::from_json_at(json, 0))
    }

    /// A cookbook from its files in memory and its dependencies, `depth` dependencies down.
    fn from_json_at(json: CookbookJson, depth: usize) -> Cookbook {
        let map_files: BTreeMap<String, String> = json
            .files
            .into_iter()
            .map(|(path, text)| (Self::normal_path(&path), text))
            .collect();
        let mut cookbook = Self::empty(CookbookFiles::Memory(map_files));
        cookbook.read_manifest();
        cookbook.find_entry();
        if depth < Self::COOKBOOK_DEPENDENCY_MAX_DEPTH {
            for (name, dependency) in json.dependencies {
                let dependency = Self::from_json_at(dependency, depth + 1);
                cookbook.add_dependency(&name, dependency);
            }
        }
        for name in &cookbook.manifest_fields.list_dependencies {
            let import_name = Self::import_name(name);
            if !cookbook.map_dependencies.contains_key(&import_name) {
                cookbook.map_missing.insert(import_name, name.clone());
            }
        }
        cookbook
    }

    /// A cookbook from a directory with a `cookbook.toml` at its root, its declared dependencies
    /// found where [`DependencyPaths`] says, and any handed over by name.
    ///
    /// # Errors
    ///
    /// [`CookbookError::Read`] when the directory cannot be read.
    pub fn from_directory(root: &Path, paths: &DependencyPaths) -> Result<Cookbook, CookbookError> {
        std::fs::read_dir(root).map_err(|source| CookbookError::Read {
            path: root.display().to_string(),
            source,
        })?;
        let mut cookbook = Self::from_directory_at(root, paths, 0);
        for (name, directory) in &paths.map_given {
            if !cookbook
                .map_dependencies
                .contains_key(&Self::import_name(name))
            {
                let dependency = Self::from_directory_at(directory, paths, 1);
                cookbook.add_dependency(name, dependency);
            }
        }
        Ok(cookbook)
    }

    /// A lone module read from disk: the file is the entry, its own directory is searched for
    /// what it imports, and only it and what it imports are checked. Its dependencies are those
    /// handed over by name, then every cookbook under `.cookbooks` beside it and under the home
    /// directory of cookbooks.
    ///
    /// # Errors
    ///
    /// [`CookbookError::Read`] when the file cannot be read.
    pub fn from_lone_file(file: &Path, paths: &DependencyPaths) -> Result<Cookbook, CookbookError> {
        std::fs::metadata(file).map_err(|source| CookbookError::Read {
            path: file.display().to_string(),
            source,
        })?;
        let root = file
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut cookbook = Cookbook {
            entry: Some(name),
            is_entry_named: true,
            is_lone: true,
            ..Self::empty(CookbookFiles::Directory(root.to_path_buf()))
        };
        let mut list_found: Vec<(String, PathBuf)> = paths
            .map_given
            .iter()
            .map(|(name, directory)| (name.clone(), directory.clone()))
            .collect();
        for directory in [
            Some(root.join(Self::COOKBOOK_DEPENDENCY_DIRECTORY)),
            paths.home.clone(),
        ]
        .into_iter()
        .flatten()
        {
            list_found.extend(Self::cookbooks_under(&directory));
        }
        for (name, directory) in list_found {
            if !cookbook
                .map_dependencies
                .contains_key(&Self::import_name(&name))
            {
                let dependency = Self::from_directory_at(&directory, paths, 1);
                cookbook.add_dependency(&name, dependency);
            }
        }
        Ok(cookbook)
    }

    fn from_directory_at(root: &Path, paths: &DependencyPaths, depth: usize) -> Cookbook {
        let mut cookbook = Self::empty(CookbookFiles::Directory(root.to_path_buf()));
        cookbook.read_manifest();
        cookbook.find_entry();
        if depth >= Self::COOKBOOK_DEPENDENCY_MAX_DEPTH {
            return cookbook;
        }
        for name in cookbook.manifest_fields.list_dependencies.clone() {
            let import_name = Self::import_name(&name);
            let directory = paths
                .map_given
                .get(&import_name)
                .or_else(|| paths.map_given.get(&name))
                .cloned()
                .or_else(|| {
                    Some(root.join(Self::COOKBOOK_DEPENDENCY_DIRECTORY).join(&name))
                        .filter(|directory| directory.is_dir())
                })
                .or_else(|| {
                    paths
                        .home
                        .as_ref()
                        .map(|home| home.join(&name))
                        .filter(|directory| directory.is_dir())
                });
            match directory {
                Some(directory) => {
                    let dependency = Self::from_directory_at(&directory, paths, depth + 1);
                    cookbook.add_dependency(&name, dependency);
                }
                None => {
                    cookbook.map_missing.insert(import_name, name);
                }
            }
        }
        cookbook
    }

    /// The directories of cookbooks under a directory, each by its name.
    fn cookbooks_under(directory: &Path) -> Vec<(String, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return Vec::new();
        };
        let mut list_found: Vec<(String, PathBuf)> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .filter_map(|path| {
                let name = path.file_name()?.to_string_lossy().to_string();
                Some((name, path))
            })
            .collect();
        list_found.sort();
        list_found
    }

    fn empty(files: CookbookFiles) -> Cookbook {
        Cookbook {
            files,
            manifest: None,
            manifest_fields: Manifest::default(),
            list_manifest_diagnostics: Vec::new(),
            entry: None,
            is_entry_named: true,
            is_lone: false,
            source_prefix: String::new(),
            module_prefix: String::new(),
            map_dependencies: BTreeMap::new(),
            map_missing: BTreeMap::new(),
        }
    }

    fn add_dependency(&mut self, name: &str, mut dependency: Cookbook) {
        let import_name = Self::import_name(name);
        dependency.relabel(&format!("@{name}/"), &import_name);
        self.map_missing.remove(&import_name);
        self.map_dependencies.insert(import_name, dependency);
    }

    /// Name a dependency's files and modules after the name it is imported by, and those of its
    /// own dependencies after theirs.
    fn relabel(&mut self, source_prefix: &str, module_prefix: &str) {
        self.source_prefix = source_prefix.to_string();
        self.module_prefix = module_prefix.to_string();
        if let Some(manifest) = &self.manifest {
            self.manifest = Some(SourceFile::new(
                Some(format!("{source_prefix}{}", Self::COOKBOOK_MANIFEST)),
                manifest.text(),
            ));
        }
    }

    /// The name a module imports a cookbook by: its name with `-` read as `_`.
    pub fn import_name(name: &str) -> String {
        name.replace('-', "_")
    }

    fn normal_path(path: &str) -> String {
        path.trim_start_matches("./").replace('\\', "/")
    }

    /// The entry module's path, or `None` when the cookbook has none ([`Code::MissingEntry`]).
    pub fn entry(&self) -> Option<&str> {
        self.entry.as_deref()
    }

    /// Whether the entry is named: `false` only for source from a string with no file name.
    pub fn is_entry_named(&self) -> bool {
        self.is_entry_named
    }

    /// Whether only the entry and what it imports are checked, as for a lone file, rather than every
    /// module of the cookbook.
    pub fn is_lone(&self) -> bool {
        self.is_lone
    }

    /// The manifest's source, if the cookbook has one.
    pub fn manifest(&self) -> Option<&SourceFile> {
        self.manifest.as_ref()
    }

    /// What the manifest says.
    pub fn manifest_fields(&self) -> &Manifest {
        &self.manifest_fields
    }

    /// The faults of the manifest and of the cookbook's layout, each in its file.
    pub fn manifest_diagnostics(&self) -> &[Diagnostic] {
        &self.list_manifest_diagnostics
    }

    /// The dependency a module imports by a name, its own or none.
    pub fn dependency(&self, import_name: &str) -> Option<&Cookbook> {
        self.map_dependencies.get(import_name)
    }

    /// The dependencies, by the name a module imports each by.
    pub fn dependencies(&self) -> &BTreeMap<String, Cookbook> {
        &self.map_dependencies
    }

    /// The name, as the manifest declares it, of a dependency a module imports by a name, when it
    /// is declared but was not found.
    pub fn missing_dependency(&self, import_name: &str) -> Option<&str> {
        self.map_missing.get(import_name).map(String::as_str)
    }

    /// The name a file of the cookbook is shown under: its path from the root, after `@<name>/` for
    /// a dependency's.
    pub fn source_name(&self, path: &str) -> String {
        format!("{}{path}", self.source_prefix)
    }

    /// The name a module of the cookbook is imported by, from its names within the cookbook: after
    /// the dependency's name and a `.` for a dependency's.
    pub fn module_name(&self, list_names: &[&str]) -> String {
        let name = list_names.join(".");
        match (self.module_prefix.is_empty(), name.is_empty()) {
            (true, _) => name,
            (false, true) => self.module_prefix.clone(),
            (false, false) => format!("{}.{name}", self.module_prefix),
        }
    }

    /// The text of a file, by its path from the root; `None` when there is none.
    pub fn read(&self, path: &str) -> Option<String> {
        match &self.files {
            CookbookFiles::Memory(map_files) => map_files.get(path).cloned(),
            CookbookFiles::Directory(root) => std::fs::read_to_string(root.join(path)).ok(),
        }
    }

    /// Whether a file is there, by its path from the root.
    pub fn is_file(&self, path: &str) -> bool {
        match &self.files {
            CookbookFiles::Memory(map_files) => map_files.contains_key(path),
            CookbookFiles::Directory(root) => root.join(path).is_file(),
        }
    }

    /// Whether a directory is there, by its path from the root; the root, `""`, always is.
    pub fn is_directory(&self, path: &str) -> bool {
        if path.is_empty() {
            return true;
        }
        match &self.files {
            CookbookFiles::Memory(map_files) => {
                let prefix = format!("{path}/");
                map_files.keys().any(|file| file.starts_with(&prefix))
            }
            CookbookFiles::Directory(root) => root.join(path).is_dir(),
        }
    }

    /// Every module file of the cookbook, by path, in order, leaving out directories whose name
    /// begins with `.`, where dependencies are fetched.
    pub fn module_files(&self) -> Vec<String> {
        let mut list_paths = match &self.files {
            CookbookFiles::Memory(map_files) => map_files
                .keys()
                .filter(|path| {
                    path.split('/')
                        .rev()
                        .skip(1)
                        .all(|directory| !directory.starts_with('.'))
                })
                .cloned()
                .collect(),
            CookbookFiles::Directory(root) => {
                let mut list_paths = Vec::new();
                Self::walk(root, "", &mut list_paths);
                list_paths
            }
        };
        list_paths.retain(|path| Self::is_module_file(path));
        list_paths.sort();
        list_paths
    }

    fn walk(root: &Path, relative: &str, list_paths: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(root.join(relative)) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().to_string();
            let path = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            match entry.file_type() {
                Ok(file_type) if file_type.is_dir() => {
                    if !name.starts_with('.') {
                        Self::walk(root, &path, list_paths);
                    }
                }
                Ok(_) => list_paths.push(path),
                Err(_) => {}
            }
        }
    }

    /// A module file's path without its `.runa`: the module's names joined by `/`.
    pub fn module_stem(path: &str) -> &str {
        path.strip_suffix(Self::COOKBOOK_MODULE_SUFFIX)
            .unwrap_or(path)
    }

    /// Whether a path is of a module's file: it ends in `.runa`.
    pub fn is_module_file(path: &str) -> bool {
        path.ends_with(Self::COOKBOOK_MODULE_SUFFIX)
    }

    /// The entry: the manifest's, else `main.runa`, else, with no manifest, the only module file.
    fn find_entry(&mut self) {
        let named = self.manifest_fields.entry.clone();
        let entry = match &named {
            Some(entry) => Some(Self::normal_path(entry)),
            None if self.is_file(Self::COOKBOOK_DEFAULT_ENTRY) || self.manifest.is_some() => {
                Some(Self::COOKBOOK_DEFAULT_ENTRY.to_string())
            }
            None => {
                let list_files = self.module_files();
                match list_files.as_slice() {
                    [only] => Some(only.clone()),
                    _ => None,
                }
            }
        };
        match entry {
            Some(entry) if self.is_file(&entry) => self.entry = Some(entry),
            Some(entry) => {
                let (file, span) = match &self.manifest {
                    Some(manifest) => (
                        Some(manifest.name().to_string()),
                        self.manifest_span("entry").unwrap_or(manifest.span(0..0)),
                    ),
                    None => (None, SourceFile::new(None, "").span(0..0)),
                };
                self.list_manifest_diagnostics.push(
                    Diagnostic::new(
                        Code::MissingEntry,
                        span,
                        format!("the cookbook's entry {entry} is not one of its files"),
                    )
                    .in_file(file.as_deref())
                    .with_note("set cookbook.entry in cookbook.toml to the module whose start the cookbook runs"),
                );
            }
            None => self.list_manifest_diagnostics.push(
                Diagnostic::new(
                    Code::MissingEntry,
                    SourceFile::new(None, "").span(0..0),
                    "the cookbook has no main.runa and no cookbook.toml naming its entry",
                )
                .with_note(
                    "a cookbook without a cookbook.toml runs main.runa, or its only .runa file",
                ),
            ),
        }
    }

    /// The span of a field of `[cookbook]` in the manifest, re-read for a diagnostic about it.
    fn manifest_span(&self, field: &str) -> Option<runa_bin::Span> {
        let manifest = self.manifest.as_ref()?;
        let table = DeTable::parse(manifest.text()).ok()?;
        let (_, cookbook) = table
            .get_ref()
            .iter()
            .find(|(key, _)| key.get_ref() == "cookbook")?;
        let DeValue::Table(fields) = cookbook.get_ref() else {
            return None;
        };
        let (_, value) = fields.iter().find(|(key, _)| key.get_ref() == field)?;
        Some(manifest.span(value.span()))
    }

    /// Read `cookbook.toml`, if there is one, reporting what does not parse, values of the wrong
    /// kind or form, and keys runa-cc and `npx @rollrook-ai/cookbooks` do not know.
    fn read_manifest(&mut self) {
        let Some(text) = self.read(Self::COOKBOOK_MANIFEST) else {
            return;
        };
        let manifest = SourceFile::new(Some(self.source_name(Self::COOKBOOK_MANIFEST)), text);
        let mut list_diagnostics = Vec::new();
        let fields = match DeTable::parse(manifest.text()) {
            Ok(table) => {
                Self::manifest_fields_of(&manifest, table.get_ref(), &mut list_diagnostics)
            }
            Err(error) => {
                let span = manifest.span(error.span().unwrap_or(0..0));
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::ManifestSyntax,
                        span,
                        format!("cookbook.toml does not parse: {}", error.message().trim()),
                    )
                    .in_file(manifest.file_name()),
                );
                Manifest::default()
            }
        };
        self.manifest_fields = fields;
        self.list_manifest_diagnostics.extend(list_diagnostics);
        self.manifest = Some(manifest);
    }

    fn manifest_fields_of(
        manifest: &SourceFile,
        table: &DeTable,
        list_diagnostics: &mut Vec<Diagnostic>,
    ) -> Manifest {
        let mut fields = Manifest::default();
        let fault = |code: Code, span: std::ops::Range<usize>, message: String| {
            Diagnostic::new(code, manifest.span(span), message).in_file(manifest.file_name())
        };
        let mut cookbook_span = None;
        for (key, value) in table.iter() {
            match key.get_ref().as_ref() {
                "cookbook" => {
                    cookbook_span = Some(key.span());
                    let DeValue::Table(map_fields) = value.get_ref() else {
                        list_diagnostics.push(fault(
                            Code::ManifestInvalid,
                            value.span(),
                            "cookbook is a table: [cookbook]".to_string(),
                        ));
                        continue;
                    };
                    Self::cookbook_table(manifest, map_fields, &mut fields, list_diagnostics);
                }
                "dependencies" => {
                    let DeValue::Table(map_dependencies) = value.get_ref() else {
                        list_diagnostics.push(fault(
                            Code::ManifestInvalid,
                            value.span(),
                            "dependencies is a table: [dependencies]".to_string(),
                        ));
                        continue;
                    };
                    for (name, _) in map_dependencies.iter() {
                        if !Self::is_cookbook_name(name.get_ref()) {
                            list_diagnostics.push(
                                fault(
                                    Code::ManifestInvalid,
                                    name.span(),
                                    format!("{} cannot name a cookbook", name.get_ref()),
                                )
                                .with_note(Self::name_note()),
                            );
                        }
                        fields.list_dependencies.push(name.get_ref().to_string());
                    }
                }
                Self::COOKBOOK_SKILLS_TABLE => list_diagnostics.push(
                    fault(
                        Code::ManifestSkills,
                        key.span(),
                        "cookbook.toml no longer lists skills: each module names the skills it uses by their folders".to_string(),
                    )
                    .with_note("delete [skills]; a skill's version is the commit of the git submodule that holds it"),
                ),
                other if Self::COOKBOOK_KEYS.contains(&other) => {}
                other => list_diagnostics.push(
                    fault(
                        Code::ManifestUnknownKey,
                        key.span(),
                        format!("cookbook.toml has no key {other}"),
                    )
                    .with_note("its tables are [cookbook] and [dependencies]"),
                ),
            }
        }
        if fields.name.is_none() {
            let span = cookbook_span.unwrap_or(0..0);
            list_diagnostics.push(
                fault(
                    Code::ManifestInvalid,
                    span,
                    "cookbook.toml names no cookbook: set name under [cookbook]".to_string(),
                )
                .with_note(Self::name_note()),
            );
        }
        fields
    }

    fn cookbook_table(
        manifest: &SourceFile,
        map_fields: &DeTable,
        fields: &mut Manifest,
        list_diagnostics: &mut Vec<Diagnostic>,
    ) {
        for (key, value) in map_fields.iter() {
            let field = key.get_ref().as_ref();
            if !Self::COOKBOOK_FIELDS.contains(&field) {
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::ManifestUnknownKey,
                        manifest.span(key.span()),
                        format!("[cookbook] has no key {field}"),
                    )
                    .in_file(manifest.file_name())
                    .with_note("its keys are name, version, description and entry"),
                );
                continue;
            }
            let Some(text) = Self::text_of(value) else {
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::ManifestInvalid,
                        manifest.span(value.span()),
                        format!("cookbook.{field} is a quoted text"),
                    )
                    .in_file(manifest.file_name()),
                );
                continue;
            };
            let fault = match field {
                "name" if !Self::is_cookbook_name(text) => {
                    Some((format!("{text} cannot name a cookbook"), Self::name_note()))
                }
                "version" if !Self::is_semver(text) => Some((
                    format!("{text} is not a version"),
                    "a version is semver: major.minor.patch, as 0.1.0".to_string(),
                )),
                "description" if text.contains('\n') => Some((
                    "cookbook.description is one line".to_string(),
                    "say what the cookbook does in one sentence".to_string(),
                )),
                "entry" if !Self::is_entry_path(text) => Some((
                    format!("{text} cannot be the entry"),
                    "the entry is the path of a .runa file from the cookbook root, as main.runa"
                        .to_string(),
                )),
                _ => None,
            };
            if let Some((message, note)) = fault {
                list_diagnostics.push(
                    Diagnostic::new(Code::ManifestInvalid, manifest.span(value.span()), message)
                        .in_file(manifest.file_name())
                        .with_note(note),
                );
                continue;
            }
            let text = Some(text.to_string());
            match field {
                "name" => fields.name = text,
                "version" => fields.version = text,
                "description" => fields.description = text,
                _ => fields.entry = text,
            }
        }
    }

    fn text_of<'v>(value: &'v Spanned<DeValue<'_>>) -> Option<&'v str> {
        match value.get_ref() {
            DeValue::String(text) => Some(Cow::as_ref(text)),
            _ => None,
        }
    }

    fn name_note() -> String {
        format!(
            "a cookbook's name is lowercase letters, digits and -, 1 to {}, starting with a letter",
            Self::COOKBOOK_NAME_MAX_LENGTH
        )
    }

    /// Whether a name can name a cookbook: lowercase letters, digits and `-`, 1 to 64, starting with
    /// a letter.
    pub fn is_cookbook_name(name: &str) -> bool {
        name.len() <= Self::COOKBOOK_NAME_MAX_LENGTH
            && name
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_lowercase())
            && name.chars().all(|character| {
                character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
            })
    }

    /// Whether a text is a semver version: `major.minor.patch`, then optionally `-` and a
    /// pre-release, and `+` and build metadata.
    pub fn is_semver(text: &str) -> bool {
        let (core_and_pre, build) = match text.split_once('+') {
            Some((head, build)) => (head, Some(build)),
            None => (text, None),
        };
        let (core, pre) = match core_and_pre.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (core_and_pre, None),
        };
        let is_number = |part: &str| {
            !part.is_empty()
                && part.chars().all(|character| character.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'))
        };
        let is_identifiers = |part: &str| {
            part.split('.').all(|identifier| {
                !identifier.is_empty()
                    && identifier
                        .chars()
                        .all(|character| character.is_ascii_alphanumeric() || character == '-')
            })
        };
        let list_core: Vec<&str> = core.split('.').collect();
        list_core.len() == 3
            && list_core.iter().all(|part| is_number(part))
            && pre.is_none_or(is_identifiers)
            && build.is_none_or(is_identifiers)
    }

    fn is_entry_path(text: &str) -> bool {
        Self::is_module_file(text)
            && !text.starts_with('/')
            && text
                .split('/')
                .all(|name| !name.is_empty() && name != "." && name != "..")
    }
}
