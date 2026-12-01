use crate::ast::{Def, Item, Program, StmtKind};
use crate::diagnostic::{Code, Diagnostic};
use crate::modules::ModuleId;
use runa_bin::{FunctionId, Span};
use std::collections::BTreeMap;

/// A task of the program, with where it sits among the others.
#[derive(Debug, Clone)]
pub struct TaskEntry<'p> {
    /// The task's function id.
    pub id: FunctionId,
    /// The module it is written in.
    pub module: ModuleId,
    /// The task as parsed.
    pub task: &'p Def,
    /// Its names from the top level down.
    pub list_path: Vec<String>,
    /// The task it is written in, if any.
    pub parent: Option<FunctionId>,
    /// The tasks written in it, by name.
    pub map_children: BTreeMap<String, FunctionId>,
}

/// Every task of a program's modules, module by module, each module's numbered breadth first in the
/// order written (its top-level tasks, then the tasks inside them, and so on), and the names each can
/// be run by from where within its module.
#[derive(Debug, Clone, Default)]
pub struct TaskTable<'p> {
    list_entries: Vec<TaskEntry<'p>>,
    map_top_level: BTreeMap<ModuleId, BTreeMap<String, FunctionId>>,
}

impl<'p> TaskTable<'p> {
    /// Number the tasks of a program of one module.
    pub fn build(program: &'p Program, list_diagnostics: &mut Vec<Diagnostic>) -> TaskTable<'p> {
        let mut table = TaskTable::default();
        table.add_module(ModuleId(0), program, list_diagnostics);
        table
    }

    /// Number the tasks of a module after those of the modules added before it, reporting two tasks
    /// of one name at one level and a task inside a task named as one already seen there.
    pub fn add_module(
        &mut self,
        module: ModuleId,
        program: &'p Program,
        list_diagnostics: &mut Vec<Diagnostic>,
    ) {
        let first_index = self.list_entries.len();
        self.map_top_level.entry(module).or_default();
        for item in &program.list_items {
            if let Item::Task(task) = item {
                let id = self.add(module, task, None, Vec::new());
                let map_top_level = self.map_top_level.entry(module).or_default();
                if let Some(first) = map_top_level.get(&task.name.name) {
                    let first_line = self.list_entries[first.0].task.name.span.start.line;
                    list_diagnostics.push(
                        Diagnostic::new(
                            Code::DuplicateTask,
                            task.name.span,
                            format!("task {} is defined twice", task.name.name),
                        )
                        .with_note(format!("it is first defined at line {first_line}")),
                    );
                } else {
                    map_top_level.insert(task.name.name.clone(), id);
                }
            }
        }
        let mut index = first_index;
        while index < self.list_entries.len() {
            self.add_children(FunctionId(index), list_diagnostics);
            index += 1;
        }
    }

    fn add(
        &mut self,
        module: ModuleId,
        task: &'p Def,
        parent: Option<FunctionId>,
        mut list_path: Vec<String>,
    ) -> FunctionId {
        let id = FunctionId(self.list_entries.len());
        list_path.push(task.name.name.clone());
        self.list_entries.push(TaskEntry {
            id,
            module,
            task,
            list_path,
            parent,
            map_children: BTreeMap::new(),
        });
        id
    }

    fn add_children(&mut self, parent_id: FunctionId, list_diagnostics: &mut Vec<Diagnostic>) {
        let task = self.list_entries[parent_id.0].task;
        let list_path = self.list_entries[parent_id.0].list_path.clone();
        let module = self.list_entries[parent_id.0].module;
        for inner in Self::inner_tasks(task) {
            let id = self.add(module, inner, Some(parent_id), list_path.clone());
            let name = &inner.name.name;
            if let Some(first) = self.list_entries[parent_id.0].map_children.get(name) {
                let first_line = self.list_entries[first.0].task.name.span.start.line;
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::DuplicateTask,
                        inner.name.span,
                        format!("task {name} is defined twice in task {}", task.name.name),
                    )
                    .with_note(format!("it is first defined at line {first_line}")),
                );
                continue;
            }
            if let Some(seen) = self.resolve_outside(parent_id, name) {
                let seen_line = self.list_entries[seen.0].task.name.span.start.line;
                list_diagnostics.push(
                    Diagnostic::new(
                        Code::TaskNameTaken,
                        inner.name.span,
                        format!("task {name} is already a task seen here"),
                    )
                    .with_note(format!(
                        "the task {} at line {seen_line} would be hidden; give this one another name",
                        self.list_entries[seen.0].list_path.join(".")
                    )),
                );
            }
            self.list_entries[parent_id.0]
                .map_children
                .insert(name.clone(), id);
        }
    }

    /// The inner tasks of a task: the undecorated `def`s at the first level of its body.
    pub fn inner_tasks(task: &'p Def) -> impl Iterator<Item = &'p Def> {
        task.list_body
            .iter()
            .filter_map(|statement| match &statement.kind {
                StmtKind::Def(def) if def.list_decorators.is_empty() => Some(def.as_ref()),
                _ => None,
            })
    }

    /// Every task, in id order.
    pub fn entries(&self) -> &[TaskEntry<'p>] {
        &self.list_entries
    }

    /// The task with an id.
    pub fn entry(&self, id: FunctionId) -> Option<&TaskEntry<'p>> {
        self.list_entries.get(id.0)
    }

    /// How many tasks the program has.
    pub fn len(&self) -> usize {
        self.list_entries.len()
    }

    /// Whether the program has no task.
    pub fn is_empty(&self) -> bool {
        self.list_entries.is_empty()
    }

    /// The top-level task of a name in a module.
    pub fn top_level(&self, module: ModuleId, name: &str) -> Option<FunctionId> {
        self.map_top_level
            .get(&module)
            .and_then(|map_top_level| map_top_level.get(name))
            .copied()
    }

    /// The top-level tasks of a module, by name.
    pub fn top_level_names(&self, module: ModuleId) -> Vec<String> {
        self.map_top_level
            .get(&module)
            .map(|map_top_level| map_top_level.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// The task a `run` names within a module, seen from inside a task or, for `None`, a handler:
    /// the task's own tasks first, then those of each task around it, then the module's top level.
    pub fn resolve(
        &self,
        module: ModuleId,
        from: Option<FunctionId>,
        name: &str,
    ) -> Option<FunctionId> {
        let mut current = from;
        while let Some(id) = current {
            let entry = self.entry(id)?;
            if let Some(found) = entry.map_children.get(name) {
                return Some(*found);
            }
            current = entry.parent;
        }
        self.top_level(module, name)
    }

    /// The task of a name seen from where a task is written, not counting the tasks inside it.
    fn resolve_outside(&self, id: FunctionId, name: &str) -> Option<FunctionId> {
        let entry = self.entry(id)?;
        self.resolve(entry.module, entry.parent, name)
    }

    /// Every task name seen from a place in a module, for suggesting a near one.
    pub fn names_seen_from(&self, module: ModuleId, from: Option<FunctionId>) -> Vec<String> {
        let mut list_names = self.top_level_names(module);
        let mut current = from;
        while let Some(id) = current {
            let Some(entry) = self.entry(id) else {
                break;
            };
            list_names.extend(entry.map_children.keys().cloned());
            current = entry.parent;
        }
        list_names
    }

    /// Whether a task of a name is written anywhere in a module.
    pub fn resolve_anywhere(&self, module: ModuleId, name: &str) -> bool {
        self.list_entries
            .iter()
            .any(|entry| entry.module == module && entry.task.name.name == name)
    }

    /// The tasks of a module, in id order.
    pub fn entries_of(&self, module: ModuleId) -> impl Iterator<Item = &TaskEntry<'p>> {
        self.list_entries
            .iter()
            .filter(move |entry| entry.module == module)
    }

    /// The span of a task's name.
    pub fn name_span(&self, id: FunctionId) -> Option<Span> {
        self.entry(id).map(|entry| entry.task.name.span)
    }
}
