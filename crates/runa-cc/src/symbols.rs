use crate::ast::{Expr, ExprKind, Global, Handler, Item};
use crate::diagnostic::{Code, Diagnostic};
use crate::modules::{Bound, Module, ModuleId, RunaBinding, Unit};
use crate::names::{ImplicitName, RunaName, TypingName};
use crate::tasks::TaskTable;
use crate::types::Ty;
use runa_bin::{Builtin, Constant, FunctionId};
use std::collections::BTreeMap;

/// A global of the program, and the module it is of.
#[derive(Debug, Clone, Copy)]
pub struct ProgramGlobal<'u> {
    /// The module it is written in.
    pub module: ModuleId,
    /// The global as parsed.
    pub global: &'u Global,
}

/// A handler of the program: its function, and the module it is of.
#[derive(Debug, Clone, Copy)]
pub struct ProgramHandler<'u> {
    /// Its function's id, after every task's.
    pub id: FunctionId,
    /// The module it is written in.
    pub module: ModuleId,
    /// The handler as parsed.
    pub handler: &'u Handler,
}

/// What a name, or a dotted name, stands for at the top level of a module: everything but a
/// task's own locals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meaning {
    /// A global, by its index in the program.
    Global(usize),
    /// A task.
    Task(FunctionId),
    /// A handler, which nothing calls.
    Handler,
    /// A module bound by an import.
    Module(ModuleId),
    /// A name of `runa` or `rollrook`.
    Runa(RunaName),
    /// The module `runa` or `rollrook`.
    RunaModule,
    /// A name of `typing`.
    Typing(TypingName),
    /// The module `typing`.
    TypingModule,
    /// A Python built-in function, or a failure kind.
    Builtin(Builtin),
    /// `print`.
    Print,
    /// `isinstance`.
    Isinstance,
    /// `prompt`, `error`, `agent` or `subject`.
    Implicit(ImplicitName),
    /// A name an import would bind but which resolved to nothing, already reported.
    Unresolved,
    /// Nothing of the name.
    Unknown,
}

/// The names of a program across its modules: every task and handler, numbered, every global,
/// indexed and evaluated, and what each module's names stand for.
pub struct Symbols<'u> {
    unit: &'u Unit,
    table: TaskTable<'u>,
    list_globals: Vec<ProgramGlobal<'u>>,
    map_globals: BTreeMap<ModuleId, BTreeMap<String, usize>>,
    list_handlers: Vec<ProgramHandler<'u>>,
    /// The value of each global, as the compiler evaluated it; `None` for one refused.
    pub list_constants: Vec<Option<Constant>>,
    /// The type of each global.
    pub list_global_types: Vec<Ty>,
}

impl<'u> Symbols<'u> {
    /// Python's built-in names Runa does not have, for a note naming what to write instead.
    pub const SYMBOLS_REFUSED_BUILTINS: [(&'static str, &'static str); 22] = [
        ("open", "read files with Sh(\"cat …\"), or ask the agent"),
        ("input", "ask the agent: AskText(\"…\")"),
        ("map", "use a comprehension"),
        ("filter", "use a comprehension with an if"),
        ("getattr", "Runa has no attributes to look up by name"),
        ("setattr", "Runa has no attributes to set"),
        ("hasattr", "Runa has no attributes to look up by name"),
        ("type", "use isinstance(x, T)"),
        ("id", "Runa has no identities; compare with =="),
        ("hash", "use the value itself as a dict key"),
        ("iter", "walk the value with for"),
        ("next", "walk the value with for, or index it"),
        ("hex", "use an f-string: f\"{n:x}\""),
        ("oct", "use an f-string: f\"{n:o}\""),
        ("bin", "use an f-string: f\"{n:b}\""),
        ("chr", "Runa has no character codes"),
        ("ord", "Runa has no character codes"),
        ("set", "use a dict's keys or a list"),
        ("frozenset", "use a dict's keys or a list"),
        ("exec", "Runa does not run Python"),
        ("eval", "Runa does not run Python"),
        ("format", "use an f-string"),
    ];

    /// The names of some modules of a unit, in order: their tasks numbered module by module, then
    /// their handlers, and their globals indexed. Reports two tasks, handlers or globals of one
    /// name in one module, each into its module's diagnostics. Globals are not yet evaluated.
    ///
    /// # Arguments
    ///
    /// * `list_modules` - the modules, the entry first when it is among them
    /// * `list_module_diagnostics` - the diagnostics of every module of the unit, by module
    pub fn build(
        unit: &'u Unit,
        list_modules: &[ModuleId],
        list_module_diagnostics: &mut [Vec<Diagnostic>],
    ) -> Symbols<'u> {
        let mut symbols = Symbols {
            unit,
            table: TaskTable::default(),
            list_globals: Vec::new(),
            map_globals: BTreeMap::new(),
            list_handlers: Vec::new(),
            list_constants: Vec::new(),
            list_global_types: Vec::new(),
        };
        let mut list_unused = Vec::new();
        for id in list_modules {
            let list_diagnostics = list_module_diagnostics
                .get_mut(id.0)
                .unwrap_or(&mut list_unused);
            let program = &unit.module(*id).program;
            symbols.table.add_module(*id, program, list_diagnostics);
            let owner = unit.module(*id);
            for entry in symbols.table.entries_of(*id) {
                if entry.parent.is_none() {
                    continue;
                }
                let name = &entry.task.name;
                if let Some(Bound::Task(..)) = owner.map_bindings.get(&name.name) {
                    list_diagnostics.push(
                        Diagnostic::new(
                            Code::TaskNameTaken,
                            name.span,
                            format!("task {} is already a task seen here", name.name),
                        )
                        .with_note("this module imports a task of that name, which it would hide; give this one another name"),
                    );
                }
            }
            let map_module_globals = symbols.map_globals.entry(*id).or_default();
            let mut map_names: BTreeMap<String, (usize, bool)> = BTreeMap::new();
            for item in &program.list_items {
                let (name, is_task) = match item {
                    Item::Task(task) => (&task.name, true),
                    Item::Handler(handler) => (&handler.def.name, false),
                    Item::Global(global) => (&global.name, false),
                    _ => continue,
                };
                if let Item::Global(global) = item {
                    let index = symbols.list_globals.len();
                    symbols.list_globals.push(ProgramGlobal {
                        module: *id,
                        global,
                    });
                    if !map_names.contains_key(&global.name.name) {
                        map_module_globals.insert(global.name.name.clone(), index);
                    }
                }
                if let Some((first_line, is_first_task)) = map_names.get(&name.name) {
                    if !(is_task && *is_first_task) {
                        let code = if matches!(item, Item::Global(_)) {
                            Code::DuplicateGlobal
                        } else {
                            Code::DuplicateTask
                        };
                        list_diagnostics.push(
                            Diagnostic::new(
                                code,
                                name.span,
                                format!("{} is defined twice in this module", name.name),
                            )
                            .with_note(format!(
                                "it is first defined at line {first_line}; a global is assigned once, and a task or a handler defined once"
                            )),
                        );
                    }
                    continue;
                }
                map_names.insert(name.name.clone(), (name.span.start.line, is_task));
            }
        }
        let mut next_id = symbols.table.len();
        for id in list_modules {
            for item in &unit.module(*id).program.list_items {
                if let Item::Handler(handler) = item {
                    symbols.list_handlers.push(ProgramHandler {
                        id: FunctionId(next_id),
                        module: *id,
                        handler,
                    });
                    next_id += 1;
                }
            }
        }
        symbols.list_constants = vec![None; symbols.list_globals.len()];
        symbols.list_global_types = vec![Ty::Any; symbols.list_globals.len()];
        symbols
    }

    /// The unit the names are of.
    pub fn unit(&self) -> &'u Unit {
        self.unit
    }

    /// A module of the unit.
    pub fn module(&self, id: ModuleId) -> &'u Module {
        self.unit.module(id)
    }

    /// Every task, numbered.
    pub fn table(&self) -> &TaskTable<'u> {
        &self.table
    }

    /// Every global, in index order.
    pub fn globals(&self) -> &[ProgramGlobal<'u>] {
        &self.list_globals
    }

    /// Every handler, in function order.
    pub fn handlers(&self) -> &[ProgramHandler<'u>] {
        &self.list_handlers
    }

    /// The index of a module's own global of a name.
    pub fn module_global(&self, module: ModuleId, name: &str) -> Option<usize> {
        self.map_globals.get(&module)?.get(name).copied()
    }

    /// What a name stands for at the top level of a module, or seen from inside a task of it, but
    /// for the task's own locals: an inner task seen from it, the module's own tasks, handlers and
    /// globals, what its imports bind, then the built-ins.
    pub fn meaning(&self, module: ModuleId, from: Option<FunctionId>, name: &str) -> Meaning {
        if let Some(id) = self.table.resolve(module, from, name) {
            return Meaning::Task(id);
        }
        if let Some(index) = self.module_global(module, name) {
            return Meaning::Global(index);
        }
        if self
            .list_handlers
            .iter()
            .any(|handler| handler.module == module && handler.handler.def.name.name == name)
        {
            return Meaning::Handler;
        }
        let owner = self.unit.module(module);
        if let Some(bound) = owner.map_bindings.get(name) {
            return self.bound_meaning(bound);
        }
        if let Some(binding) = owner.map_runa.get(name) {
            return match binding {
                RunaBinding::Name(runa_name) => Meaning::Runa(*runa_name),
                RunaBinding::RunaModule => Meaning::RunaModule,
                RunaBinding::Typing(typing_name) => Meaning::Typing(*typing_name),
                RunaBinding::TypingModule => Meaning::TypingModule,
                RunaBinding::RollRookModule => Meaning::RunaModule,
            };
        }
        if owner.set_unresolved.contains(name) {
            return Meaning::Unresolved;
        }
        Self::builtin_meaning(name)
    }

    /// What a Python built-in or implicit name stands for, with no module's names in the way.
    pub fn builtin_meaning(name: &str) -> Meaning {
        if let Some(builtin) = Builtin::from_name(name) {
            return Meaning::Builtin(builtin);
        }
        match name {
            "print" => Meaning::Print,
            "isinstance" => Meaning::Isinstance,
            _ => ImplicitName::from_name(name).map_or(Meaning::Unknown, Meaning::Implicit),
        }
    }

    fn bound_meaning(&self, bound: &Bound) -> Meaning {
        match bound {
            Bound::Module(id) => Meaning::Module(*id),
            Bound::Task(target, name) => self
                .table
                .top_level(*target, name)
                .map_or(Meaning::Unknown, Meaning::Task),
            Bound::Global(target, name) => self
                .module_global(*target, name)
                .map_or(Meaning::Unknown, Meaning::Global),
        }
    }

    /// The dotted name an attribute chain spells, `a.b.c`, when it is names all the way down.
    pub fn dotted(expr: &Expr) -> Option<String> {
        match &expr.kind {
            ExprKind::Name { name } => Some(name.clone()),
            ExprKind::Attribute { value, attribute } => {
                Self::dotted(value).map(|prefix| format!("{prefix}.{}", attribute.name))
            }
            _ => None,
        }
    }

    /// What `module_name.name` stands for when the names before the last are a module binding of
    /// a module, `runa`, `rollrook` or `typing`: a task or global of that module, or a name of
    /// `runa`, `rollrook` or
    /// `typing`. `None` when the prefix binds no module here.
    ///
    /// # Returns
    ///
    /// The meaning, or [`Meaning::Unknown`] when the module has no such name.
    pub fn qualified(&self, module: ModuleId, prefix: &str, name: &str) -> Option<Meaning> {
        let owner = self.unit.module(module);
        match owner.map_runa.get(prefix) {
            Some(RunaBinding::RunaModule) => {
                return Some(RunaName::from_name(name).map_or(Meaning::Unknown, Meaning::Runa));
            }
            Some(RunaBinding::TypingModule) => {
                return Some(TypingName::from_name(name).map_or(Meaning::Unknown, Meaning::Typing));
            }
            Some(RunaBinding::RollRookModule) => {
                return Some(
                    RunaName::from_rollrook_name(name).map_or(Meaning::Unknown, Meaning::Runa),
                );
            }
            _ => {}
        }
        if owner.set_unresolved.contains(prefix) {
            return Some(Meaning::Unresolved);
        }
        let target = owner.bound_module(prefix)?;
        if let Some(id) = self.table.top_level(target, name) {
            return Some(Meaning::Task(id));
        }
        if let Some(index) = self.module_global(target, name) {
            return Some(Meaning::Global(index));
        }
        Some(Meaning::Unknown)
    }

    /// What an expression that names something stands for: a bare name not a local, or a dotted
    /// name through a module binding. `None` for an expression that is a value instead.
    pub fn named(
        &self,
        module: ModuleId,
        from: Option<FunctionId>,
        expr: &Expr,
    ) -> Option<Meaning> {
        match &expr.kind {
            ExprKind::Name { name } => Some(self.meaning(module, from, name)),
            ExprKind::Attribute { value, attribute } => {
                let prefix = Self::dotted(value)?;
                self.qualified(module, &prefix, &attribute.name)
            }
            _ => None,
        }
    }

    /// The note for a Python built-in Runa does not have, if the name is one.
    pub fn refused_builtin(name: &str) -> Option<&'static str> {
        Self::SYMBOLS_REFUSED_BUILTINS
            .iter()
            .find(|(refused, _)| *refused == name)
            .map(|(_, note)| *note)
    }

    /// The constant a global was evaluated to.
    pub fn constant(&self, index: usize) -> Option<&Constant> {
        self.list_constants.get(index).and_then(Option::as_ref)
    }

    /// The type of a global.
    pub fn global_type(&self, index: usize) -> Ty {
        self.list_global_types
            .get(index)
            .cloned()
            .unwrap_or(Ty::Any)
    }

    /// The handler of a function id, if it is one.
    pub fn handler_of(&self, id: FunctionId) -> Option<&ProgramHandler<'u>> {
        self.list_handlers.iter().find(|handler| handler.id == id)
    }
}
