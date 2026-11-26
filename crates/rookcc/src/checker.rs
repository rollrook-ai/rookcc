use crate::ast::{
    Block, Call, Condition, Handler, Ident, Item, Program, Reference, Statement, StatementKind,
    Text, Value,
};
use crate::diagnostic::{Code, Diagnostic};
use crate::parser::Parser;
use crate::scope::{Resolution, Scopes};
use crate::tasks::TaskTable;
use rookbin::{AgentField, AskForm, Field, FunctionId, Span, ValueKind};
use std::collections::BTreeMap;

/// What the checker knows of a variable: the kind of value it holds, unknown when its `let` did not
/// parse, and where it is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    /// The kind of value.
    pub kind: Option<ValueKind>,
    /// Where it is set.
    pub span: Span,
}

/// Where a statement is: in which task or handler, and inside which loops and defers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    /// The task, or `None` for a handler.
    task: Option<FunctionId>,
    /// How many loops are around the statement.
    loop_depth: usize,
    /// How many loops are around the statement inside the defer it is in, when it is in one.
    defer_loop_depth: Option<usize>,
    /// Whether the statement is in a handler, which reads `subject`.
    is_handler: bool,
}

impl Place {
    /// The place of a handler's body, or of the body of the task with an id.
    const FUNCTION_TOP: Place = Place {
        task: None,
        loop_depth: 0,
        defer_loop_depth: None,
        is_handler: false,
    };
}

/// Checks that a parsed program holds together: every name it reads is set where it reads it,
/// every task it runs is seen from there, values are of the kind their use needs, and statements are
/// where they may be. It reports every fault it finds.
pub struct Checker<'p, 'd> {
    program: &'p Program,
    table: &'d TaskTable<'p>,
    map_globals: BTreeMap<String, usize>,
    map_global_kinds: BTreeMap<String, ValueKind>,
    scopes: Scopes<Binding>,
    place: Place,
    list_diagnostics: &'d mut Vec<Diagnostic>,
}

impl<'p, 'd> Checker<'p, 'd> {
    /// The farthest a name may be from another, in edits, to be suggested in its place.
    const CHECKER_SUGGESTION_DISTANCE: usize = 2;

    /// A checker of a program whose tasks are numbered.
    pub fn new(
        program: &'p Program,
        table: &'d TaskTable<'p>,
        list_diagnostics: &'d mut Vec<Diagnostic>,
    ) -> Checker<'p, 'd> {
        Checker {
            program,
            table,
            map_globals: BTreeMap::new(),
            map_global_kinds: BTreeMap::new(),
            scopes: Scopes::new(),
            place: Place::FUNCTION_TOP,
            list_diagnostics,
        }
    }

    /// The field a value of a kind has under a name, and the kind of the field's value.
    pub fn field_of(kind: ValueKind, name: &str) -> Option<(Field, ValueKind)> {
        match (kind, name) {
            (ValueKind::Command, "ok") => Some((Field::Ok, ValueKind::Answer)),
            (ValueKind::Command, "out") => Some((Field::Out, ValueKind::Text)),
            (ValueKind::Command, "code") => Some((Field::Code, ValueKind::Text)),
            (ValueKind::Job, "result") => Some((Field::Result, ValueKind::Any)),
            (ValueKind::Job, "error") => Some((Field::Error, ValueKind::Text)),
            (ValueKind::Any, "ok") => Some((Field::Ok, ValueKind::Answer)),
            (ValueKind::Any, "out" | "code" | "error") => Self::field_of(ValueKind::Command, name)
                .or_else(|| Self::field_of(ValueKind::Job, name)),
            (ValueKind::Any, "result") => Some((Field::Result, ValueKind::Any)),
            _ => None,
        }
    }

    /// The fact `agent.<name>` reads.
    pub fn agent_field(name: &str) -> Option<AgentField> {
        match name {
            "model" => Some(AgentField::Model),
            "harness" => Some(AgentField::Harness),
            _ => None,
        }
    }

    /// The kind of value an `ask` of a form gives.
    pub fn kind_of_ask(form: AskForm) -> ValueKind {
        match form {
            AskForm::Yes => ValueKind::Answer,
            AskForm::List => ValueKind::List,
            AskForm::Text => ValueKind::Text,
        }
    }

    /// Check the program.
    pub fn check(mut self) {
        let mut start: Option<Span> = None;
        for item in &self.program.list_items {
            match item {
                Item::Global(global) => self.global(global),
                Item::Start(start_item) => {
                    if let Some(first) = start {
                        self.report(
                            Diagnostic::new(
                                Code::DuplicateStart,
                                start_item.span,
                                "a program starts at most one task",
                            )
                            .with_note(format!("the first start is at line {}", first.start.line)),
                        );
                    } else {
                        start = Some(start_item.span);
                    }
                    if let Some(entry) = self
                        .table
                        .top_level(&start_item.task.name)
                        .and_then(|id| self.table.entry(id))
                        .filter(|entry| !entry.task.list_params.is_empty())
                    {
                        self.report(
                            Diagnostic::new(
                                Code::StartTakesParameters,
                                start_item.task.span,
                                format!(
                                    "start runs a task with no arguments, and {} takes {}",
                                    start_item.task.name,
                                    Self::count_of(entry.task.list_params.len(), "parameter")
                                ),
                            )
                            .with_note("start a task that takes none, and have it run this one with its arguments"),
                        );
                    }
                    if self.table.top_level(&start_item.task.name).is_none() {
                        let mut diagnostic = Diagnostic::new(
                            Code::UnknownStartTask,
                            start_item.task.span,
                            format!("no such task at the top level: {}", start_item.task.name),
                        );
                        if self.table.resolve_anywhere(&start_item.task.name) {
                            diagnostic = diagnostic.with_note(
                                "start names a task at the top level, not one inside a task",
                            );
                        }
                        self.report(diagnostic);
                    }
                }
                Item::Rule(rule) => self.fixed_text(&rule.text),
                Item::Handler(_) | Item::Task(_) => {}
            }
        }
        for item in &self.program.list_items {
            if let Item::Handler(handler) = item {
                self.handler(handler);
            }
        }
        for entry in self.table.entries() {
            let task = entry.task;
            self.task_name(&task.name);
            for rule in &task.list_rules {
                self.fixed_text(&rule.text);
            }
            self.place = Place {
                task: Some(entry.id),
                ..Place::FUNCTION_TOP
            };
            self.scopes = Scopes::new();
            self.params(task);
            self.block(&task.body);
        }
    }

    /// Set a task's parameters as its first variables, of kinds known only as it runs.
    fn params(&mut self, task: &crate::ast::Task) {
        let mut map_seen: BTreeMap<&str, Span> = BTreeMap::new();
        for param in &task.list_params {
            self.reserved(param, "parameter");
            if let Some(first) = map_seen.get(param.name.as_str()) {
                self.report(
                    Diagnostic::new(
                        Code::DuplicateParameter,
                        param.span,
                        format!(
                            "task {} has two parameters named {}",
                            task.name.name, param.name
                        ),
                    )
                    .with_note(format!("the first is at column {}", first.start.column)),
                );
                continue;
            }
            map_seen.insert(&param.name, param.span);
            self.scopes.declare(
                &param.name,
                Binding {
                    kind: Some(ValueKind::Any),
                    span: param.span,
                },
            );
        }
    }

    fn count_of(count: usize, word: &str) -> String {
        if count == 1 {
            format!("1 {word}")
        } else {
            format!("{count} {word}s")
        }
    }

    /// Check a call: its task is seen from here, it is given one argument per parameter, and each
    /// argument holds together.
    fn call(&mut self, call: &Call) {
        for arg in &call.list_args {
            self.value(arg);
        }
        let Some(id) = self.run_target(&call.task) else {
            return;
        };
        let Some(entry) = self.table.entry(id) else {
            return;
        };
        let param_count = entry.task.list_params.len();
        if call.list_args.len() != param_count {
            let list_names: Vec<&str> = entry
                .task
                .list_params
                .iter()
                .map(|param| param.name.as_str())
                .collect();
            let note = if list_names.is_empty() {
                format!("task {} takes no arguments", entry.list_path.join("."))
            } else {
                format!(
                    "task {}({})",
                    entry.list_path.join("."),
                    list_names.join(", ")
                )
            };
            self.report(
                Diagnostic::new(
                    Code::ArityMismatch,
                    call.span,
                    format!(
                        "task {} takes {}, and this gives it {}",
                        call.task.name,
                        Self::count_of(param_count, "argument"),
                        call.list_args.len()
                    ),
                )
                .with_note(note),
            );
        }
    }

    fn global(&mut self, global: &crate::ast::Global) {
        let name = &global.name;
        self.reserved(name, "global");
        let (kind, list_texts): (ValueKind, Vec<&Text>) = match &global.value {
            Value::List { list_items, .. } => (ValueKind::List, list_items.iter().collect()),
            Value::Text(text) => (ValueKind::Text, vec![text]),
            _ => (ValueKind::Text, Vec::new()),
        };
        for text in list_texts {
            for reference in text.references() {
                self.report(
                    Diagnostic::new(
                        Code::ReferenceInGlobal,
                        reference.span,
                        "a global's text is fixed: it cannot name a variable or a global",
                    )
                    .with_note("write \\{ or \\} for a brace itself"),
                );
            }
        }
        if let Some(first) = self.map_globals.get(&name.name) {
            let first_line = self.global_span(*first).map_or(0, |span| span.start.line);
            self.report(
                Diagnostic::new(
                    Code::DuplicateGlobal,
                    name.span,
                    format!("global {} is set twice", name.name),
                )
                .with_note(format!("it is first set at line {first_line}")),
            );
            return;
        }
        let index = self.map_globals.len();
        self.map_globals.insert(name.name.clone(), index);
        self.map_global_kinds.insert(name.name.clone(), kind);
    }

    fn global_span(&self, index: usize) -> Option<Span> {
        self.program
            .list_items
            .iter()
            .filter_map(|item| match item {
                Item::Global(global) => Some(global.span),
                _ => None,
            })
            .nth(index)
    }

    fn handler(&mut self, handler: &Handler) {
        if let Some(pattern) = &handler.pattern {
            for reference in pattern.references() {
                self.report(
                    Diagnostic::new(
                        Code::ReferenceInPattern,
                        reference.span,
                        "a handler's pattern is fixed: it cannot name a variable",
                    )
                    .with_note("write \\{ or \\} for a brace itself"),
                );
            }
        }
        self.place = Place {
            is_handler: true,
            ..Place::FUNCTION_TOP
        };
        self.scopes = Scopes::new();
        if let Some(condition) = &handler.condition {
            self.condition(condition);
        }
        self.block(&handler.body);
    }

    /// A text read with no variable in scope: a rule's, which names only globals and the agent.
    fn fixed_text(&mut self, text: &Text) {
        let saved = std::mem::take(&mut self.scopes);
        let saved_place = std::mem::replace(&mut self.place, Place::FUNCTION_TOP);
        self.text(text);
        self.place = saved_place;
        self.scopes = saved;
    }

    /// Check a block in another place, then come back to this one.
    fn block_at(&mut self, block: &Block, place: Place) {
        let saved = self.place;
        self.place = place;
        self.block(block);
        self.place = saved;
    }

    fn block(&mut self, block: &Block) {
        self.scopes.push();
        let mut ended_by: Option<&Statement> = None;
        let last_index = block.list_statements.len().saturating_sub(1);
        for (index, statement) in block.list_statements.iter().enumerate() {
            if let Some(ender) = ended_by.take() {
                self.report(
                    Diagnostic::new(
                        Code::Unreachable,
                        statement.span,
                        "this statement never runs",
                    )
                    .with_note(format!(
                        "it follows the {} at line {}, which leaves the block",
                        Self::keyword_of(&ender.kind),
                        ender.span.start.line
                    )),
                );
            }
            self.statement(statement);
            if matches!(
                statement.kind,
                StatementKind::Fail { .. }
                    | StatementKind::Return { .. }
                    | StatementKind::Break
                    | StatementKind::Continue
            ) && index < last_index
            {
                ended_by = Some(statement);
            }
        }
        self.scopes.pop();
    }

    fn keyword_of(kind: &StatementKind) -> &'static str {
        match kind {
            StatementKind::Fail { .. } => "fail",
            StatementKind::Return { .. } => "return",
            StatementKind::Break => "break",
            StatementKind::Continue => "continue",
            _ => "statement",
        }
    }

    fn statement(&mut self, statement: &Statement) {
        let place = self.place;
        let span = statement.span;
        match &statement.kind {
            StatementKind::Do { text } => self.text(text),
            StatementKind::Let { name, value } => {
                let kind = value.as_ref().and_then(|value| self.value(value));
                self.reserved(name, "variable");
                self.scopes.declare(
                    &name.name,
                    Binding {
                        kind,
                        span: name.span,
                    },
                );
            }
            StatementKind::If {
                list_branches,
                otherwise,
            } => {
                for branch in list_branches {
                    self.condition(&branch.condition);
                    self.block(&branch.body);
                }
                if let Some(otherwise) = otherwise {
                    self.block(&otherwise.body);
                }
            }
            StatementKind::For {
                name,
                iterable,
                body,
            } => {
                let kind = self.value(iterable);
                if let Some(kind) =
                    kind.filter(|kind| !matches!(kind, ValueKind::List | ValueKind::Any))
                {
                    self.report(
                        Diagnostic::new(
                            Code::NotAList,
                            iterable.span(),
                            format!("for walks a list, and this is {}", Self::kind_name(kind)),
                        )
                        .with_note(
                            "walk a list literal, a list global, or the answer to an ask list",
                        ),
                    );
                }
                self.reserved(name, "variable");
                let inner = Place {
                    loop_depth: place.loop_depth + 1,
                    defer_loop_depth: place.defer_loop_depth.map(|depth| depth + 1),
                    ..place
                };
                self.scopes.push();
                self.scopes.declare(
                    &name.name,
                    Binding {
                        kind: Some(ValueKind::Text),
                        span: name.span,
                    },
                );
                self.block_at(body, inner);
                self.scopes.pop();
            }
            StatementKind::While {
                condition, body, ..
            } => {
                self.condition(condition);
                let inner = Place {
                    loop_depth: place.loop_depth + 1,
                    defer_loop_depth: place.defer_loop_depth.map(|depth| depth + 1),
                    ..place
                };
                self.block_at(body, inner);
            }
            StatementKind::Run(call) | StatementKind::Async(call) => self.call(call),
            StatementKind::Wait { list_names } => {
                for name in list_names {
                    self.wait_name(name);
                }
            }
            StatementKind::Break | StatementKind::Continue => {
                let keyword = Self::keyword_of(&statement.kind);
                if place.loop_depth == 0 {
                    self.report(Diagnostic::new(
                        Code::JumpOutsideLoop,
                        span,
                        format!("{keyword} belongs inside a for or a while"),
                    ));
                } else if place.defer_loop_depth == Some(0) {
                    self.report(
                        Diagnostic::new(
                            Code::NotInDefer,
                            span,
                            format!("{keyword} cannot leave the defer it is in"),
                        )
                        .with_note("a defer may break or continue only a loop inside it"),
                    );
                }
            }
            StatementKind::Warn { text } => self.text(text),
            StatementKind::Fail { reason } => {
                self.not_in_defer(span, "fail");
                self.text(reason);
            }
            StatementKind::Return { value } => {
                if let Some(value) = value {
                    self.value(value);
                    if place.defer_loop_depth.is_some() {
                        self.report(
                            Diagnostic::new(
                                Code::ReturnValueInDefer,
                                value.span(),
                                "a defer cannot change what its task returns",
                            )
                            .with_note("return with no value ends the defer"),
                        );
                    } else if place.task.is_none() {
                        self.report(
                            Diagnostic::new(
                                Code::HandlerReturnValue,
                                value.span(),
                                "nothing reads what a handler returns",
                            )
                            .with_note("return with no value ends the handler"),
                        );
                    }
                }
            }
            StatementKind::Defer { body, .. } => {
                if place.defer_loop_depth.is_some() {
                    self.report(Diagnostic::new(
                        Code::NotInDefer,
                        span,
                        "a defer cannot hold a defer",
                    ));
                }
                let inner = Place {
                    defer_loop_depth: Some(0),
                    ..place
                };
                self.block_at(body, inner);
            }
        }
    }

    fn not_in_defer(&mut self, span: Span, keyword: &str) {
        if self.place.defer_loop_depth.is_some() {
            self.report(
                Diagnostic::new(
                    Code::NotInDefer,
                    span,
                    format!("{keyword} has no place in what a defer runs"),
                )
                .with_note(
                    "a defer runs as its task ends, however it ends; it cannot end it again",
                ),
            );
        }
    }

    fn run_target(&mut self, task: &Ident) -> Option<FunctionId> {
        let place = self.place;
        if let Some(id) = self.table.resolve(place.task, &task.name) {
            return Some(id);
        }
        let mut diagnostic = Diagnostic::new(
            Code::UnknownTask,
            task.span,
            format!("no such task seen here: {}", task.name),
        );
        let list_names = self.table.names_seen_from(place.task);
        if let Some(near) = Self::closest(&task.name, &list_names) {
            diagnostic = diagnostic.with_note(format!("did you mean {near}?"));
        } else if self.table.resolve_anywhere(&task.name) {
            diagnostic =
                diagnostic.with_note("a task inside a task is seen only inside the task around it");
        }
        self.report(diagnostic);
        None
    }

    fn wait_name(&mut self, name: &Ident) {
        let reference = Reference {
            name: name.clone(),
            field: None,
            span: name.span,
        };
        let Some(kind) = self.reference(&reference) else {
            return;
        };
        if !matches!(kind, ValueKind::Job | ValueKind::Any) {
            self.report(
                Diagnostic::new(
                    Code::NotAJob,
                    name.span,
                    format!(
                        "wait waits for a job, and {} is {}",
                        name.name,
                        Self::kind_name(kind)
                    ),
                )
                .with_note("set the name with let name = async run <task>"),
            );
        }
    }

    /// Check a value, returning its kind when it is known.
    fn value(&mut self, value: &Value) -> Option<ValueKind> {
        match value {
            Value::Text(text) => {
                self.text(text);
                Some(ValueKind::Text)
            }
            Value::List { list_items, .. } => {
                for item in list_items {
                    self.text(item);
                }
                Some(ValueKind::List)
            }
            Value::Ref(reference) => self.reference(reference),
            Value::Ask { form, question, .. } => {
                self.text(question);
                Some(Self::kind_of_ask(*form))
            }
            Value::Sh { command, .. } => {
                self.text(command);
                Some(ValueKind::Command)
            }
            Value::Run(call) => {
                self.call(call);
                Some(ValueKind::Any)
            }
            Value::Async(call) => {
                self.call(call);
                Some(ValueKind::Job)
            }
        }
    }

    fn condition(&mut self, condition: &Condition) {
        match condition {
            Condition::Or { list_operands, .. } | Condition::And { list_operands, .. } => {
                for operand in list_operands {
                    self.condition(operand);
                }
            }
            Condition::Not { operand, .. } => self.condition(operand),
            Condition::Literal { .. } => {}
            Condition::Value { value } => {
                self.value(value);
            }
            Condition::Empty { value, .. } => {
                let kind = self.value(value);
                if let Some(kind) = kind.filter(|kind| {
                    !matches!(kind, ValueKind::Text | ValueKind::List | ValueKind::Any)
                }) {
                    let mut diagnostic = Diagnostic::new(
                        Code::EmptyTestNotText,
                        value.span(),
                        format!(
                            "is empty tests text or a list, and this is {}",
                            Self::kind_name(kind)
                        ),
                    );
                    diagnostic = match kind {
                        ValueKind::Command => {
                            diagnostic.with_note("test what it printed: <name>.out is empty")
                        }
                        ValueKind::Job => {
                            diagnostic.with_note("test what it returned: <name>.result is empty")
                        }
                        _ => diagnostic.with_note("test the answer itself: not <name>"),
                    };
                    self.report(diagnostic);
                }
            }
            Condition::Compare { value, text, .. } => {
                self.value(value);
                self.text(text);
            }
        }
    }

    fn text(&mut self, text: &Text) {
        for reference in text.references() {
            self.reference(reference);
        }
    }

    /// Check a reference, returning the kind of the value it reads when it is known.
    fn reference(&mut self, reference: &Reference) -> Option<ValueKind> {
        let name = &reference.name;
        let Some(resolution) = self.scopes.resolve(&name.name, &self.map_globals) else {
            self.unknown_name(reference);
            return None;
        };
        let kind = match resolution {
            Resolution::Variable(binding) => binding.kind?,
            Resolution::Global(_) => *self.map_global_kinds.get(&name.name)?,
            Resolution::Error => ValueKind::Text,
            Resolution::Subject if !self.place.is_handler => {
                self.report(
                    Diagnostic::new(
                        Code::UnknownName,
                        reference.span,
                        "subject is read only in a handler",
                    )
                    .with_note("subject is what set the handler off: the path edited, the command run, or the prompt; pass a task what it needs as an argument"),
                );
                return None;
            }
            Resolution::Subject => ValueKind::Text,
            Resolution::Agent => {
                let Some(field) = &reference.field else {
                    self.report(Diagnostic::new(
                        Code::UnknownField,
                        reference.span,
                        "agent is read by its fields: agent.model or agent.harness",
                    ));
                    return None;
                };
                if Self::agent_field(&field.name).is_none() {
                    self.report(Diagnostic::new(
                        Code::UnknownField,
                        field.span,
                        format!(
                            "agent has no field {}: its fields are model and harness",
                            field.name
                        ),
                    ));
                    return None;
                }
                return Some(ValueKind::Text);
            }
        };
        let Some(field) = &reference.field else {
            return Some(kind);
        };
        if let Some((_, field_kind)) = Self::field_of(kind, &field.name) {
            return Some(field_kind);
        }
        let fields = match kind {
            ValueKind::Any => {
                "a command result has the fields ok, out and code; a job result and error"
                    .to_string()
            }
            ValueKind::Command => "a command result has the fields ok, out and code".to_string(),
            ValueKind::Job => "a job has the fields result and error".to_string(),
            _ => format!("{} has no fields", Self::kind_name(kind)),
        };
        self.report(
            Diagnostic::new(
                Code::UnknownField,
                field.span,
                format!("{} has no field {}", name.name, field.name),
            )
            .with_note(fields),
        );
        None
    }

    fn unknown_name(&mut self, reference: &Reference) {
        let name = &reference.name.name;
        let mut diagnostic = Diagnostic::new(
            Code::UnknownName,
            reference.span,
            format!("no variable or global named {name} here"),
        )
        .with_label("not set here");
        let mut list_candidates = self.scopes.names();
        list_candidates.extend(self.map_globals.keys().cloned());
        list_candidates.push(Scopes::<Binding>::SCOPE_ERROR_NAME.to_string());
        let list_owners = self.tasks_setting(name);
        if let Some(near) = Self::closest(name, &list_candidates) {
            diagnostic = diagnostic.with_note(format!("did you mean {near}?"));
        } else if !list_owners.is_empty() {
            diagnostic = diagnostic.with_note(format!(
                "{name} is set in task {}, and a task reads only its own variables and the program's globals",
                list_owners.join(", ")
            ));
        } else {
            diagnostic = diagnostic.with_note(
                "a variable is read from its let to the end of its block; a task reads only its own variables and the program's globals",
            );
        }
        self.report(diagnostic);
    }

    /// The tasks, other than the one being checked, that set a variable of a name.
    fn tasks_setting(&self, name: &str) -> Vec<String> {
        self.table
            .entries()
            .iter()
            .filter(|entry| Some(entry.id) != self.place.task)
            .filter(|entry| Self::block_sets(&entry.task.body, name))
            .map(|entry| entry.list_path.join("."))
            .collect()
    }

    fn block_sets(block: &Block, name: &str) -> bool {
        block
            .list_statements
            .iter()
            .any(|statement| match &statement.kind {
                StatementKind::Let { name: set, .. } => set.name == name,
                StatementKind::For {
                    name: set, body, ..
                } => set.name == name || Self::block_sets(body, name),
                StatementKind::If {
                    list_branches,
                    otherwise,
                } => {
                    list_branches
                        .iter()
                        .any(|branch| Self::block_sets(&branch.body, name))
                        || otherwise
                            .as_ref()
                            .is_some_and(|branch| Self::block_sets(&branch.body, name))
                }
                StatementKind::While { body, .. } | StatementKind::Defer { body, .. } => {
                    Self::block_sets(body, name)
                }
                _ => false,
            })
    }

    fn task_name(&mut self, name: &Ident) {
        self.reserved(name, "task");
    }

    fn reserved(&mut self, name: &Ident, what: &str) {
        let is_builtin = name.name == Scopes::<Binding>::SCOPE_ERROR_NAME
            || name.name == Scopes::<Binding>::SCOPE_AGENT_NAME
            || name.name == Scopes::<Binding>::SCOPE_SUBJECT_NAME;
        if Parser::is_keyword(&name.name) || (is_builtin && what != "task") {
            let reason = if is_builtin {
                format!("{} is a built-in name", name.name)
            } else {
                format!("{} is a keyword", name.name)
            };
            self.report(
                Diagnostic::new(
                    Code::ReservedName,
                    name.span,
                    format!("a {what} cannot be named {}", name.name),
                )
                .with_note(reason),
            );
        }
    }

    /// A kind of value as a message names it.
    pub fn kind_name(kind: ValueKind) -> &'static str {
        match kind {
            ValueKind::Text => "text",
            ValueKind::List => "a list",
            ValueKind::Answer => "a yes or no answer",
            ValueKind::Command => "a command result",
            ValueKind::Job => "a job",
            ValueKind::Any => "a value of any kind",
        }
    }

    /// The candidate nearest a name, if one is near enough to be a slip.
    fn closest(name: &str, list_candidates: &[String]) -> Option<String> {
        list_candidates
            .iter()
            .filter(|candidate| candidate.as_str() != name)
            .map(|candidate| (Self::edit_distance(name, candidate), candidate))
            .filter(|(distance, _)| {
                *distance <= Self::CHECKER_SUGGESTION_DISTANCE.min(name.len() / 2)
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, candidate)| candidate.clone())
    }

    fn edit_distance(first: &str, second: &str) -> usize {
        let list_second: Vec<char> = second.chars().collect();
        let mut list_previous: Vec<usize> = (0..=list_second.len()).collect();
        for (row, first_char) in first.chars().enumerate() {
            let mut list_current = vec![row + 1];
            for (column, second_char) in list_second.iter().enumerate() {
                let substitution = list_previous[column] + usize::from(first_char != *second_char);
                let deletion = list_previous[column + 1] + 1;
                let insertion = list_current[column] + 1;
                list_current.push(substitution.min(deletion).min(insertion));
            }
            list_previous = list_current;
        }
        list_previous[list_second.len()]
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        self.list_diagnostics.push(diagnostic);
    }
}
