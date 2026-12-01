use crate::ast::{Ident, Import, ImportName, Item, Program};
use crate::compiler::Compiler;
use crate::cookbook::Cookbook;
use crate::diagnostic::{Code, Diagnostic};
use crate::parser::Parser;
use crate::skills::LinkedSkill;
use crate::source::SourceFile;
use runa_bin::{Position, Span};
use std::collections::{BTreeMap, BTreeSet};

/// A module's index among the modules of a [`Unit`]; the entry's is 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleId(pub usize);

/// What a name an import binds stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// A module, read through as `name.task` and `{name.global}`.
    Module(ModuleId),
    /// A top-level task of a module, by its name there.
    Task(ModuleId, String),
    /// A global of a module, by its name there.
    Global(ModuleId, String),
}

/// What an import resolved to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkedImport {
    /// The module imported, or imported from; `None` when the import names a package or nothing.
    pub module: Option<ModuleId>,
    /// For a `from` import, what each of its names binds, in order; `None` for a name that
    /// resolved to nothing.
    pub list_bound: Vec<Option<Bound>>,
}

/// What a module's name finds in a cookbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleLookup {
    /// A module: the index of the cookbook it is in, and its file's path there.
    Module(usize, String),
    /// A package, a directory of modules: the index of the cookbook it is in, and its path there.
    Package(usize, String),
    /// Nothing.
    Missing,
}

/// A module of a program: a `.runa` file of a cookbook, parsed, with what its imports bind.
#[derive(Debug, Clone)]
pub struct Module {
    /// The name imports name it by: its path from its cookbook's root without `.runa`, with `/`
    /// read as `.`, after the dependency's name for a dependency's. Empty for source from a string.
    pub name: String,
    /// Its file's path from its cookbook's root.
    pub path: String,
    /// The index of the cookbook it is in, among those the program was linked from: 0 for the
    /// cookbook compiled, then its dependencies.
    pub cookbook: usize,
    /// Whether it is the entry module, whose `start` the program runs.
    pub is_entry: bool,
    /// The module as parsed.
    pub program: Program,
    /// What each of its imports resolved to, in the order written.
    pub list_imports: Vec<LinkedImport>,
    /// The names its imports bind.
    pub map_bindings: BTreeMap<String, Bound>,
    /// The names its imports would bind but which resolved to nothing, already reported.
    pub set_unresolved: BTreeSet<String>,
    /// The modules it imports, or imports from, in the order written.
    pub list_imported: Vec<ModuleId>,
    /// The skills it references, each linked to its folder with [`SkillFolder::resolve`], in the
    /// order written; the outline and runa-bin record them.
    ///
    /// [`SkillFolder::resolve`]: crate::skills::SkillFolder::resolve
    pub list_skills: Vec<LinkedSkill>,
}

/// Every module read for a program, linked: the modules, their sources and what checking them
/// found. Module `i`'s source is `list_sources[i]`.
#[derive(Debug, Clone)]
pub struct Unit {
    /// The cookbook's manifest, if it has one.
    pub manifest: Option<SourceFile>,
    /// The source of each module, in the order of `list_modules`.
    pub list_sources: Vec<SourceFile>,
    /// The modules read: the entry first.
    pub list_modules: Vec<Module>,
    /// The program: the entry and every module it imports, directly or through others, in the
    /// order first imported.
    pub list_program: Vec<ModuleId>,
    /// The modules checked: the program, then, for a cookbook checked whole, its other modules.
    pub list_checked: Vec<ModuleId>,
    /// Every diagnostic: the manifest's first, then each checked module's, in the order of
    /// `list_checked`, each module's in source order.
    pub list_diagnostics: Vec<Diagnostic>,
}

/// How much of a cookbook is read and checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The entry and what it imports: what a build compiles.
    Program,
    /// Every module of the cookbook, imported or not, and what they import: what a check checks.
    Cookbook,
}

/// A cookbook among those a program is linked from, and the one that depends on it.
#[derive(Debug, Clone, Copy)]
pub struct LinkedCookbook<'c> {
    /// The cookbook.
    pub cookbook: &'c Cookbook,
    /// The index of the cookbook that depends on it; `None` for the cookbook compiled.
    pub parent: Option<usize>,
}

/// Reads the modules of a program from a cookbook, from its entry along its imports, parsing each
/// once, and resolves every import to the module, task or global it names.
pub struct Linker<'c> {
    list_cookbooks: Vec<LinkedCookbook<'c>>,
    unit: Unit,
    map_loaded: BTreeMap<(usize, String), ModuleId>,
    list_module_diagnostics: Vec<Vec<Diagnostic>>,
}

impl Unit {
    /// Whether any diagnostic refuses the program.
    pub fn has_errors(&self) -> bool {
        self.list_diagnostics.iter().any(Diagnostic::is_error)
    }

    /// A module.
    pub fn module(&self, id: ModuleId) -> &Module {
        &self.list_modules[id.0]
    }

    /// The source of a module.
    pub fn source(&self, id: ModuleId) -> &SourceFile {
        &self.list_sources[id.0]
    }

    /// The name a module's source is shown under.
    pub fn file_name(&self, id: ModuleId) -> Option<&str> {
        self.list_sources.get(id.0).and_then(SourceFile::file_name)
    }
}

impl<'c> Linker<'c> {
    /// Read and link a cookbook's program, or, for [`Reach::Cookbook`], every module of it.
    ///
    /// # Returns
    ///
    /// The unit, without diagnostics yet, and the diagnostics of each module found while reading
    /// and linking it, by module.
    pub fn link(cookbook: &'c Cookbook, reach: Reach) -> (Unit, Vec<Vec<Diagnostic>>) {
        let mut linker = Linker {
            list_cookbooks: Vec::new(),
            unit: Unit {
                manifest: cookbook.manifest().cloned(),
                list_sources: Vec::new(),
                list_modules: Vec::new(),
                list_program: Vec::new(),
                list_checked: Vec::new(),
                list_diagnostics: Vec::new(),
            },
            map_loaded: BTreeMap::new(),
            list_module_diagnostics: Vec::new(),
        };
        linker.add_cookbook(cookbook, None);
        let Some(entry) = cookbook.entry() else {
            return (linker.unit, linker.list_module_diagnostics);
        };
        let entry_id = linker.load(0, entry);
        if reach == Reach::Cookbook && !cookbook.is_lone() {
            for path in cookbook.module_files() {
                let id = linker.load(0, &path);
                if id != entry_id && !Self::is_importable(&path) {
                    let start = Position {
                        line: 1,
                        column: 1,
                        offset: 0,
                    };
                    linker.list_module_diagnostics[id.0].push(
                        Diagnostic::new(
                            Code::UnimportableFile,
                            Span { start, end: start },
                            format!("no import can name {path}"),
                        )
                        .with_note("a module's path is names of letters, digits and _, as optimize/diagnose.runa"),
                    );
                }
            }
        }
        let mut index = 0;
        while index < linker.unit.list_modules.len() {
            linker.resolve_imports(ModuleId(index));
            index += 1;
        }
        for index in 0..linker.unit.list_modules.len() {
            linker.bind(ModuleId(index));
        }
        linker.unit.list_program = linker.program_order(entry_id);
        linker.unit.list_checked = linker.unit.list_program.clone();
        if reach == Reach::Cookbook {
            for index in 0..linker.unit.list_modules.len() {
                if !linker.unit.list_checked.contains(&ModuleId(index)) {
                    linker.unit.list_checked.push(ModuleId(index));
                }
            }
        }
        (linker.unit, linker.list_module_diagnostics)
    }

    fn add_cookbook(&mut self, cookbook: &'c Cookbook, parent: Option<usize>) {
        let index = self.list_cookbooks.len();
        self.list_cookbooks
            .push(LinkedCookbook { cookbook, parent });
        for dependency in cookbook.dependencies().values() {
            self.add_cookbook(dependency, Some(index));
        }
    }

    /// Whether every name of a path can name a module, so an import can name the file.
    pub fn is_importable(path: &str) -> bool {
        Cookbook::module_stem(path)
            .split('/')
            .all(Parser::is_module_name)
    }

    /// The module of a file of a cookbook, read and parsed the first time it is asked for.
    fn load(&mut self, cookbook_index: usize, path: &str) -> ModuleId {
        let key = (cookbook_index, path.to_string());
        if let Some(id) = self.map_loaded.get(&key) {
            return *id;
        }
        let cookbook = self.list_cookbooks[cookbook_index].cookbook;
        let id = ModuleId(self.unit.list_modules.len());
        let is_entry = cookbook_index == 0 && cookbook.entry() == Some(path);
        let text = cookbook.read(path).unwrap_or_default();
        let source_name =
            (cookbook.is_entry_named() || !is_entry).then(|| cookbook.source_name(path));
        let source = SourceFile::new(source_name, text);
        let name = if source.file_name().is_none() {
            String::new()
        } else {
            let list_names: Vec<&str> = Cookbook::module_stem(path).split('/').collect();
            cookbook.module_name(&list_names)
        };
        let mut list_diagnostics = Vec::new();
        let program = Compiler::parse(&source, &mut list_diagnostics);
        self.map_loaded.insert(key, id);
        self.unit.list_sources.push(source);
        self.unit.list_modules.push(Module {
            name,
            path: path.to_string(),
            cookbook: cookbook_index,
            is_entry,
            program,
            list_imports: Vec::new(),
            map_bindings: BTreeMap::new(),
            set_unresolved: BTreeSet::new(),
            list_imported: Vec::new(),
            list_skills: Vec::new(),
        });
        self.list_module_diagnostics.push(list_diagnostics);
        id
    }

    /// The names of the package a module is in, from its cookbook's root.
    fn package_of(&self, id: ModuleId) -> Vec<String> {
        let path = &self.unit.list_modules[id.0].path;
        let mut list_names: Vec<String> = path.split('/').map(str::to_string).collect();
        list_names.pop();
        list_names
    }

    /// Find a module or package by its names within one cookbook.
    fn find_in(&self, cookbook_index: usize, list_names: &[String]) -> ModuleLookup {
        let cookbook = self.list_cookbooks[cookbook_index].cookbook;
        let directory = list_names.join("/");
        let file = format!("{directory}{}", Cookbook::COOKBOOK_MODULE_SUFFIX);
        if !list_names.is_empty() && cookbook.is_file(&file) {
            ModuleLookup::Module(cookbook_index, file)
        } else if cookbook.is_directory(&directory) {
            ModuleLookup::Package(cookbook_index, directory)
        } else {
            ModuleLookup::Missing
        }
    }

    /// The dependency of a name seen from a cookbook: its own, else that of the cookbook depending
    /// on it, and so on up to the cookbook compiled.
    fn dependency_seen(&self, cookbook_index: usize, name: &str) -> Option<usize> {
        let mut current = Some(cookbook_index);
        while let Some(index) = current {
            let cookbook = self.list_cookbooks[index].cookbook;
            if let Some(dependency) = cookbook.dependency(name) {
                return self
                    .list_cookbooks
                    .iter()
                    .position(|linked| std::ptr::eq(linked.cookbook, dependency));
            }
            current = self.list_cookbooks[index].parent;
        }
        None
    }

    /// The declared name of a dependency seen from a cookbook that is declared but was not found.
    fn missing_seen(&self, cookbook_index: usize, name: &str) -> Option<&'c str> {
        let mut current = Some(cookbook_index);
        while let Some(index) = current {
            let linked = self.list_cookbooks[index];
            if let Some(declared) = linked.cookbook.missing_dependency(name) {
                return Some(declared);
            }
            current = linked.parent;
        }
        None
    }

    /// The module or package an import names, reporting what it cannot find.
    fn lookup(&mut self, id: ModuleId, import: &Import) -> ModuleLookup {
        let cookbook_index = self.unit.list_modules[id.0].cookbook;
        let list_path: Vec<String> = import
            .list_path
            .iter()
            .map(|name| name.name.clone())
            .collect();
        if import.level > 0 {
            let mut list_package = self.package_of(id);
            let up = import.level - 1;
            if up > list_package.len() {
                self.report(
                    id,
                    Diagnostic::new(
                        Code::ImportAboveRoot,
                        import.module_span,
                        format!("{} goes above the cookbook's root", import.module_text()),
                    )
                    .with_note(format!(
                        "this module is {} packages down from the root; each . after the first goes up one",
                        list_package.len()
                    )),
                );
                return ModuleLookup::Missing;
            }
            list_package.truncate(list_package.len() - up);
            list_package.extend(list_path);
            let found = self.find_in(cookbook_index, &list_package);
            if found == ModuleLookup::Missing {
                self.unknown_module(id, import, None);
            }
            return found;
        }
        let first = list_path.first().cloned().unwrap_or_default();
        let found = self.find_in(cookbook_index, &list_path);
        let dependency = self.dependency_seen(cookbook_index, &first);
        if found != ModuleLookup::Missing {
            if dependency.is_some() {
                self.report(
                    id,
                    Diagnostic::new(
                        Code::ShadowsDependency,
                        import.module_span,
                        format!("{first} of this cookbook hides the dependency {first}"),
                    )
                    .with_note(format!(
                        "an import finds the cookbook's own {first} first; rename it to import the dependency"
                    )),
                );
            }
            return found;
        }
        if let Some(dependency) = dependency {
            let found = self.find_in(dependency, &list_path[1..]);
            if found == ModuleLookup::Missing {
                self.unknown_module(id, import, None);
            }
            return found;
        }
        let note = self.missing_seen(cookbook_index, &first).map(|declared| {
            format!(
                "the dependency {declared} is declared in cookbook.toml but not fetched: hand it over with --dep {declared}=<dir>, or fetch it into .cookbooks/{declared} with npx cookbooks"
            )
        });
        self.unknown_module(id, import, note);
        ModuleLookup::Missing
    }

    fn unknown_module(&mut self, id: ModuleId, import: &Import, note: Option<String>) {
        let note = note.unwrap_or_else(|| {
            "a module is a .runa file of the cookbook, named by its path from the root, or of a dependency, after the dependency's name".to_string()
        });
        self.report(
            id,
            Diagnostic::new(
                Code::UnknownModule,
                import.module_span,
                format!("no such module: {}", import.module_text()),
            )
            .with_note(note),
        );
    }

    /// Resolve each import of a module, reading the modules they name.
    fn resolve_imports(&mut self, id: ModuleId) {
        let list_imports: Vec<Import> = self.unit.list_modules[id.0]
            .program
            .list_items
            .iter()
            .filter_map(|item| match item {
                Item::Import(import) => Some(import.clone()),
                _ => None,
            })
            .collect();
        let mut list_linked = Vec::new();
        for import in &list_imports {
            let found = self.lookup(id, import);
            let linked = match &import.list_names {
                None => self.resolve_import(id, import, found),
                Some(list_names) => self.resolve_from(id, import, found, list_names),
            };
            list_linked.push(linked);
        }
        self.unit.list_modules[id.0].list_imports = list_linked;
    }

    fn resolve_import(
        &mut self,
        id: ModuleId,
        import: &Import,
        found: ModuleLookup,
    ) -> LinkedImport {
        match found {
            ModuleLookup::Module(cookbook_index, path) => LinkedImport {
                module: Some(self.load(cookbook_index, &path)),
                list_bound: Vec::new(),
            },
            ModuleLookup::Package(..) => {
                self.report(
                    id,
                    Diagnostic::new(
                        Code::UnknownModule,
                        import.module_span,
                        format!("{} is a package, not a module", import.module_text()),
                    )
                    .with_note(format!(
                        "import one of its modules, or from {} import <module>",
                        import.module_text()
                    )),
                );
                LinkedImport::default()
            }
            ModuleLookup::Missing => LinkedImport::default(),
        }
    }

    fn resolve_from(
        &mut self,
        id: ModuleId,
        import: &Import,
        found: ModuleLookup,
        list_names: &[ImportName],
    ) -> LinkedImport {
        let (cookbook_index, directory, module) = match found {
            ModuleLookup::Module(cookbook_index, path) => {
                let module = self.load(cookbook_index, &path);
                let directory = Cookbook::module_stem(&path).to_string();
                (cookbook_index, directory, Some(module))
            }
            ModuleLookup::Package(cookbook_index, directory) => (cookbook_index, directory, None),
            ModuleLookup::Missing => {
                return LinkedImport {
                    module: None,
                    list_bound: vec![None; list_names.len()],
                };
            }
        };
        let mut list_bound = Vec::new();
        for import_name in list_names {
            let name = &import_name.name.name;
            if let Some(module) = module.filter(|module| self.defines(*module, name).is_some()) {
                list_bound.push(self.defines(module, name));
                continue;
            }
            let mut list_sub: Vec<String> = directory
                .split('/')
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect();
            list_sub.push(name.clone());
            if let ModuleLookup::Module(sub_cookbook, path) =
                self.find_in(cookbook_index, &list_sub)
            {
                list_bound.push(Some(Bound::Module(self.load(sub_cookbook, &path))));
                continue;
            }
            let what = if module.is_some() {
                "no task, global or module"
            } else {
                "no module"
            };
            let module_text = if import.module_text().chars().all(|c| c == '.') {
                "this package".to_string()
            } else {
                import.module_text()
            };
            self.report(
                id,
                Diagnostic::new(
                    Code::UnknownImportName,
                    import_name.name.span,
                    format!("{module_text} has {what} named {name}"),
                )
                .with_note(
                    "a module brings its top-level tasks and globals, and a package its modules",
                ),
            );
            list_bound.push(None);
        }
        LinkedImport { module, list_bound }
    }

    /// What a module's own top-level task or global of a name is, if it has one.
    fn defines(&self, module: ModuleId, name: &str) -> Option<Bound> {
        self.unit.list_modules[module.0]
            .program
            .list_items
            .iter()
            .find_map(|item| match item {
                Item::Task(task) if task.name.name == name => {
                    Some(Bound::Task(module, name.to_string()))
                }
                Item::Global(global) if global.name.name == name => {
                    Some(Bound::Global(module, name.to_string()))
                }
                _ => None,
            })
    }

    /// Bind each name a module's imports bind, reporting a name bound twice.
    fn bind(&mut self, id: ModuleId) {
        let module = &self.unit.list_modules[id.0];
        let mut map_own: BTreeMap<String, Span> = BTreeMap::new();
        let mut list_imports: Vec<&Import> = Vec::new();
        for item in &module.program.list_items {
            match item {
                Item::Task(task) => {
                    map_own
                        .entry(task.name.name.clone())
                        .or_insert(task.name.span);
                }
                Item::Global(global) => {
                    map_own
                        .entry(global.name.name.clone())
                        .or_insert(global.name.span);
                }
                Item::Import(import) => list_imports.push(import),
                _ => {}
            }
        }
        let mut list_diagnostics = Vec::new();
        let mut map_bindings: BTreeMap<String, Bound> = BTreeMap::new();
        let mut map_bound_spans: BTreeMap<String, Span> = BTreeMap::new();
        let mut set_unresolved = BTreeSet::new();
        let mut list_imported = Vec::new();
        let mut bind_name = |name: &Ident, bound: Option<&Bound>| {
            if Parser::is_keyword(&name.name) {
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::ReservedName,
                        name.span,
                        format!("an import cannot bind {}", name.name),
                    )
                    .with_note(format!("{} is a keyword", name.name)),
                );
            }
            let first = name.name.split('.').next().unwrap_or_default();
            if let Some((bound_name, span)) = map_bound_spans
                .iter()
                .find(|(bound_name, _)| Self::is_clash(bound_name, &name.name))
            {
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::DuplicateBinding,
                        name.span,
                        format!("{} is already bound by an import here", name.name),
                    )
                    .with_note(format!(
                        "the import at line {} binds {bound_name}; bind one of them with as <name>",
                        span.start.line
                    )),
                );
                return;
            }
            if let Some(span) = map_own.get(first) {
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::DuplicateBinding,
                        name.span,
                        format!("{first} is already a task or a global of this module"),
                    )
                    .with_note(format!(
                        "it is defined at line {}; bind the import with as <name>",
                        span.start.line
                    )),
                );
                return;
            }
            map_bound_spans.insert(name.name.clone(), name.span);
            match bound {
                Some(bound) => {
                    map_bindings.insert(name.name.clone(), bound.clone());
                }
                None => {
                    set_unresolved.insert(name.name.clone());
                }
            }
        };
        for (import, linked) in list_imports.iter().zip(&module.list_imports) {
            list_imported.extend(linked.module);
            let Some(list_names) = &import.list_names else {
                let name = import.alias.clone().unwrap_or_else(|| Ident {
                    name: import.module_text(),
                    span: import.module_span,
                });
                bind_name(&name, linked.module.map(Bound::Module).as_ref());
                continue;
            };
            for (import_name, bound) in list_names.iter().zip(&linked.list_bound) {
                if let Some(Bound::Module(sub)) = bound {
                    list_imported.push(*sub);
                }
                bind_name(import_name.bound(), bound.as_ref());
            }
        }
        let module = &mut self.unit.list_modules[id.0];
        module.map_bindings = map_bindings;
        module.set_unresolved = set_unresolved;
        module.list_imported = list_imported;
        self.list_module_diagnostics[id.0].extend(list_diagnostics);
    }

    /// Whether two names an import binds cannot both be bound: they are one name, or one is the
    /// first name of the other, `a` and `a.b`, which `{a.b}` could read either way. `a.b` and
    /// `a.c` are two modules.
    fn is_clash(bound_name: &str, name: &str) -> bool {
        let first_of = |text: &'_ str| text.split('.').next().unwrap_or_default().to_string();
        match (bound_name.contains('.'), name.contains('.')) {
            _ if bound_name == name => true,
            (true, false) => first_of(bound_name) == name,
            (false, true) => bound_name == first_of(name),
            _ => false,
        }
    }

    /// The program: the entry, then each module the first time an import reaches it, imports
    /// followed in the order written, depth first, as loading them one by one would.
    fn program_order(&self, entry: ModuleId) -> Vec<ModuleId> {
        let mut list_order = Vec::new();
        let mut list_stack = vec![entry];
        while let Some(id) = list_stack.pop() {
            if list_order.contains(&id) {
                continue;
            }
            list_order.push(id);
            for imported in self.unit.list_modules[id.0].list_imported.iter().rev() {
                if !list_order.contains(imported) {
                    list_stack.push(*imported);
                }
            }
        }
        list_order
    }

    fn report(&mut self, id: ModuleId, diagnostic: Diagnostic) {
        self.list_module_diagnostics[id.0].push(diagnostic);
    }
}

impl Module {
    /// The first name of every module binding, which no variable or parameter may be named, so
    /// `{name.field}` is never in doubt.
    pub fn module_names(&self) -> BTreeSet<String> {
        self.map_bindings
            .iter()
            .filter(|(_, bound)| matches!(bound, Bound::Module(_)))
            .filter_map(|(name, _)| name.split('.').next().map(str::to_string))
            .collect()
    }

    /// The module a name binds, if it binds one.
    pub fn bound_module(&self, name: &str) -> Option<ModuleId> {
        match self.map_bindings.get(name) {
            Some(Bound::Module(id)) => Some(*id),
            _ => None,
        }
    }
}
