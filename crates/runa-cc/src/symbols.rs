use crate::ast::{Call, Global, Ident, Item, Reference, Value};
use crate::diagnostic::{Code, Diagnostic};
use crate::modules::{Bound, Module, ModuleId, Unit};
use crate::tasks::TaskTable;
use runa_bin::{FunctionId, ValueKind};
use std::collections::BTreeMap;

/// A global of the program, and the module it is of.
#[derive(Debug, Clone, Copy)]
pub struct ProgramGlobal<'u> {
    /// The module it is written in.
    pub module: ModuleId,
    /// The global as parsed.
    pub global: &'u Global,
}

/// What a reference reads, seen from the module it is written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceTarget<'r> {
    /// A variable, a global of the module or one it imports by name, or a built-in name, and its
    /// field when it names one.
    Local,
    /// A global of a module bound by an import: `{diag.threshold}`, `{a.b.g}`.
    Global {
        /// The module.
        module: ModuleId,
        /// The global's name, as written.
        name: &'r Ident,
    },
    /// A global read through names no import binds as a module here.
    Unbound {
        /// The names, as written.
        qualifier: String,
    },
    /// A global read through an import that resolved to nothing, which is already reported.
    Unresolved,
}

/// What a call runs, seen from where it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallTarget {
    /// A task.
    Task(FunctionId),
    /// No task of the name is seen here.
    NoTask,
    /// The module named has no top-level task of the name.
    NoTaskInModule(ModuleId),
    /// The names before the task's bind no module here.
    Unbound,
    /// The names before the task's are an import that resolved to nothing, already reported.
    Unresolved,
}

/// The names of a program across its modules: every task, numbered, every global, indexed, and
/// what each module's imports bind them by.
pub struct Symbols<'u> {
    unit: &'u Unit,
    table: TaskTable<'u>,
    list_globals: Vec<ProgramGlobal<'u>>,
    map_globals: BTreeMap<ModuleId, BTreeMap<String, usize>>,
}

impl<'u> Symbols<'u> {
    /// The names of some modules of a unit, in order: their tasks numbered, module by module, and
    /// their globals indexed. Reports two tasks of one name at one level and two globals of one name
    /// in one module, each into its module's diagnostics.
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
        };
        for id in list_modules {
            let mut list_unused = Vec::new();
            let list_diagnostics = list_module_diagnostics
                .get_mut(id.0)
                .unwrap_or(&mut list_unused);
            let program = &unit.module(*id).program;
            symbols.table.add_module(*id, program, list_diagnostics);
            let map_module_globals = symbols.map_globals.entry(*id).or_default();
            for item in &program.list_items {
                let Item::Global(global) = item else {
                    continue;
                };
                let index = symbols.list_globals.len();
                symbols.list_globals.push(ProgramGlobal {
                    module: *id,
                    global,
                });
                if let Some(first) = map_module_globals.get(&global.name.name) {
                    let first_line = symbols.list_globals[*first].global.span.start.line;
                    list_diagnostics.push(
                        Diagnostic::new(
                            Code::DuplicateGlobal,
                            global.name.span,
                            format!("global {} is set twice", global.name.name),
                        )
                        .with_note(format!("it is first set at line {first_line}")),
                    );
                    continue;
                }
                map_module_globals.insert(global.name.name.clone(), index);
            }
        }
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

    /// The index of a module's own global of a name.
    pub fn module_global(&self, module: ModuleId, name: &str) -> Option<usize> {
        self.map_globals.get(&module)?.get(name).copied()
    }

    /// The globals a module reads by name: its own, and those its imports bind, with their indexes.
    pub fn globals_seen(&self, module: ModuleId) -> BTreeMap<String, usize> {
        let mut map_seen = self.map_globals.get(&module).cloned().unwrap_or_default();
        for (name, bound) in &self.unit.module(module).map_bindings {
            if let Bound::Global(target, global) = bound {
                if let Some(index) = self.module_global(*target, global) {
                    map_seen.insert(name.clone(), index);
                }
            }
        }
        map_seen
    }

    /// The kind of value a global holds: a list or text.
    pub fn global_kind(&self, index: usize) -> ValueKind {
        match self
            .list_globals
            .get(index)
            .map(|entry| &entry.global.value)
        {
            Some(Value::List { .. }) => ValueKind::List,
            _ => ValueKind::Text,
        }
    }

    /// What a reference written in a module reads: with names before its last, a global of the
    /// module they bind; `{name.field}` whose name binds a module, that module's global `field`;
    /// anything else, what the module's own names say.
    pub fn reference_target<'r>(
        &self,
        module: ModuleId,
        reference: &'r Reference,
    ) -> ReferenceTarget<'r> {
        let owner = self.unit.module(module);
        if !reference.list_qualifier.is_empty() {
            let qualifier = reference
                .list_qualifier
                .iter()
                .map(|name| name.name.as_str())
                .collect::<Vec<_>>()
                .join(".");
            return match owner.bound_module(&qualifier) {
                Some(target) => ReferenceTarget::Global {
                    module: target,
                    name: &reference.name,
                },
                None if owner.set_unresolved.contains(&qualifier) => ReferenceTarget::Unresolved,
                None => ReferenceTarget::Unbound { qualifier },
            };
        }
        let Some(field) = &reference.field else {
            return ReferenceTarget::Local;
        };
        match owner.bound_module(&reference.name.name) {
            Some(target) => ReferenceTarget::Global {
                module: target,
                name: field,
            },
            None if owner.set_unresolved.contains(&reference.name.name) => {
                ReferenceTarget::Unresolved
            }
            None => ReferenceTarget::Local,
        }
    }

    /// What a call written in a module runs, seen from inside a task or, for `None`, a handler: a
    /// task of the module named before its name; else the module's own, as [`TaskTable::resolve`]
    /// finds it, then one the module imports by name.
    pub fn call_target(
        &self,
        module: ModuleId,
        from: Option<FunctionId>,
        call: &Call,
    ) -> CallTarget {
        let owner = self.unit.module(module);
        if !call.list_qualifier.is_empty() {
            let qualifier = call
                .list_qualifier
                .iter()
                .map(|name| name.name.as_str())
                .collect::<Vec<_>>()
                .join(".");
            return match owner.bound_module(&qualifier) {
                Some(target) => self
                    .table
                    .top_level(target, &call.task.name)
                    .map_or(CallTarget::NoTaskInModule(target), CallTarget::Task),
                None if owner.set_unresolved.contains(&qualifier) => CallTarget::Unresolved,
                None => CallTarget::Unbound,
            };
        }
        if let Some(id) = self.table.resolve(module, from, &call.task.name) {
            return CallTarget::Task(id);
        }
        match owner.map_bindings.get(&call.task.name) {
            Some(Bound::Task(target, name)) => self
                .table
                .top_level(*target, name)
                .map_or(CallTarget::NoTask, CallTarget::Task),
            _ if owner.set_unresolved.contains(&call.task.name) => CallTarget::Unresolved,
            _ => CallTarget::NoTask,
        }
    }

    /// The task a call runs, when it runs one.
    pub fn task_of(
        &self,
        module: ModuleId,
        from: Option<FunctionId>,
        call: &Call,
    ) -> Option<FunctionId> {
        match self.call_target(module, from, call) {
            CallTarget::Task(id) => Some(id),
            _ => None,
        }
    }

    /// The tasks a module imports by name, by the name it binds each by.
    pub fn imported_task_names(&self, module: ModuleId) -> Vec<String> {
        self.unit
            .module(module)
            .map_bindings
            .iter()
            .filter(|(_, bound)| matches!(bound, Bound::Task(..)))
            .map(|(name, _)| name.clone())
            .collect()
    }
}
