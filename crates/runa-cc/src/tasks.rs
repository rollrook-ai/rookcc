use crate::ast::{Item, Program, Task};
use crate::diagnostic::{Code, Diagnostic};
use runa_bin::{FunctionId, Span};
use std::collections::BTreeMap;

/// A task of the program, with where it sits among the others.
#[derive(Debug, Clone)]
pub struct TaskEntry<'p> {
    /// The task's function id.
    pub id: FunctionId,
    /// The task as parsed.
    pub task: &'p Task,
    /// Its names from the top level down.
    pub list_path: Vec<String>,
    /// The task it is written in, if any.
    pub parent: Option<FunctionId>,
    /// The tasks written in it, by name.
    pub map_children: BTreeMap<String, FunctionId>,
}

/// Every task of a program, numbered breadth first in the order written (the top-level tasks, then
/// the tasks inside them, and so on), and the names each can be run by from where.
#[derive(Debug, Clone)]
pub struct TaskTable<'p> {
    list_entries: Vec<TaskEntry<'p>>,
    map_top_level: BTreeMap<String, FunctionId>,
}

impl<'p> TaskTable<'p> {
    /// Number the tasks of a program, reporting two tasks of one name at one level and a task inside
    /// a task named as one already seen there.
    pub fn build(program: &'p Program, list_diagnostics: &mut Vec<Diagnostic>) -> TaskTable<'p> {
        let mut table = TaskTable {
            list_entries: Vec::new(),
            map_top_level: BTreeMap::new(),
        };
        for item in &program.list_items {
            if let Item::Task(task) = item {
                let id = table.add(task, None, Vec::new());
                if let Some(first) = table.map_top_level.get(&task.name.name) {
                    let first_line = table.list_entries[first.0].task.name.span.start.line;
                    list_diagnostics.push(
                        Diagnostic::new(
                            Code::DuplicateTask,
                            task.name.span,
                            format!("task {} is defined twice", task.name.name),
                        )
                        .with_note(format!("it is first defined at line {first_line}")),
                    );
                } else {
                    table.map_top_level.insert(task.name.name.clone(), id);
                }
            }
        }
        let mut index = 0;
        while index < table.list_entries.len() {
            table.add_children(FunctionId(index), list_diagnostics);
            index += 1;
        }
        table
    }

    fn add(
        &mut self,
        task: &'p Task,
        parent: Option<FunctionId>,
        mut list_path: Vec<String>,
    ) -> FunctionId {
        let id = FunctionId(self.list_entries.len());
        list_path.push(task.name.name.clone());
        self.list_entries.push(TaskEntry {
            id,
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
        for inner in &task.list_tasks {
            let id = self.add(inner, Some(parent_id), list_path.clone());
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

    /// The top-level task of a name.
    pub fn top_level(&self, name: &str) -> Option<FunctionId> {
        self.map_top_level.get(name).copied()
    }

    /// The task a `run` names, seen from inside a task or, for `None`, a handler: the task's own
    /// tasks first, then those of each task around it, then the top level.
    pub fn resolve(&self, from: Option<FunctionId>, name: &str) -> Option<FunctionId> {
        let mut current = from;
        while let Some(id) = current {
            let entry = self.entry(id)?;
            if let Some(found) = entry.map_children.get(name) {
                return Some(*found);
            }
            current = entry.parent;
        }
        self.top_level(name)
    }

    /// The task of a name seen from where a task is written, not counting the tasks inside it.
    fn resolve_outside(&self, id: FunctionId, name: &str) -> Option<FunctionId> {
        let parent = self.entry(id)?.parent;
        self.resolve(parent, name)
    }

    /// Every task name, with its path, for suggesting a near one.
    pub fn names_seen_from(&self, from: Option<FunctionId>) -> Vec<String> {
        let mut list_names: Vec<String> = self.map_top_level.keys().cloned().collect();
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

    /// Whether a task of a name is written anywhere in the program.
    pub fn resolve_anywhere(&self, name: &str) -> bool {
        self.list_entries
            .iter()
            .any(|entry| entry.task.name.name == name)
    }

    /// The span of a task's name.
    pub fn name_span(&self, id: FunctionId) -> Option<Span> {
        self.entry(id).map(|entry| entry.task.name.span)
    }
}
