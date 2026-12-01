use crate::ast::{
    Block, Call, CompareOp, Condition, Global, Handler, Ident, Item, LoopLimit, Program, Reference,
    Rule, Statement, StatementKind, Task, Text, Value,
};
use crate::modules::{Bound, ModuleId};
use crate::symbols::Symbols;
use runa_bin::{AskForm, Event, FunctionId, Span};
use serde::Serialize;

/// A program as a UI draws it, `docs/outline.md` describes each field: its rules, globals, handlers,
/// tasks and `start`, each statement with its kind, its span and the blocks under it, every `run`
/// and `async run` with the path of the task it names. Unlike the syntax tree, its shape is a
/// contract, versioned by [`Outline::OUTLINE_VERSION`].
#[derive(Debug, Clone, Serialize)]
pub struct Outline {
    /// The top-level rules, in order.
    #[serde(rename = "rules")]
    pub list_rules: Vec<OutlineRule>,
    /// The globals, in order.
    #[serde(rename = "globals")]
    pub list_globals: Vec<OutlineGlobal>,
    /// The handlers, in order.
    #[serde(rename = "handlers")]
    pub list_handlers: Vec<OutlineHandler>,
    /// The top-level tasks, in order, each with the tasks inside it.
    #[serde(rename = "tasks")]
    pub list_tasks: Vec<OutlineTask>,
    /// The `start`, if the program has one; the first when it has more.
    pub start: Option<OutlineStart>,
}

/// The outline of one file of a cookbook: its module's name, its imports with what each resolved
/// to, and the outline of its program.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineFile {
    /// The module's name, as imports name it.
    pub module: String,
    /// The imports, in the order written.
    #[serde(rename = "imports")]
    pub list_imports: Vec<OutlineImport>,
    /// The skills it references, in the order written.
    #[serde(rename = "skills")]
    pub list_skills: Vec<OutlineSkill>,
    /// The program of the file.
    #[serde(flatten)]
    pub program: Outline,
}

/// An import, and the files it resolved to.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineImport {
    /// The module's names after its dots, joined by `.`; empty for `from . import`.
    pub module: String,
    /// For a `from` import, the names it binds; `null` for `import`.
    #[serde(rename = "names")]
    pub list_names: Option<Vec<OutlineImportName>>,
    /// The name `import <module> as <name>` binds the module by; `null` for none.
    #[serde(rename = "as")]
    pub alias: Option<String>,
    /// How many dots begin the module: 0 for an absolute import.
    pub relative: usize,
    /// The statement as written.
    pub span: Span,
    /// The path of the file of the module imported, or imported from; `null` for a package or a
    /// module not found.
    pub resolved: Option<String>,
}

/// A skill a file references, and the folder it resolved to.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineSkill {
    /// The name the file's text knows the skill by.
    pub alias: String,
    /// The folder as written, relative to the file.
    pub path: String,
    /// Where the path is written.
    pub span: Span,
    /// The skill's folder, as the files are named (from the cookbook root, after `@<name>/` for a
    /// dependency's); `null` when it names no folder holding a `SKILL.md`.
    pub resolved: Option<String>,
    /// The skill's name: its `SKILL.md`'s `name`, else its folder's.
    pub name: String,
}

/// A skill folder of a cookbook: one that its modules reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutlineSkillFolder {
    /// The folder, from the cookbook root.
    pub path: String,
    /// The skill's name: its `SKILL.md`'s `name`, else its folder's.
    pub name: String,
}

/// A name a `from` import binds.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineImportName {
    /// The name in the module imported from.
    pub name: String,
    /// The name it is bound by; `null` for its own.
    #[serde(rename = "as")]
    pub alias: Option<String>,
    /// The name as written.
    pub span: Span,
    /// The path of the file it is in: the module's own for a module, the module imported from for a
    /// task or a global; `null` when it resolved to nothing.
    pub resolved: Option<String>,
}

/// A text literal: what it says with its references written `{name}` or `{name.field}`, and the
/// references themselves.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineText {
    /// The text, escapes resolved, references written back in braces.
    pub text: String,
    /// The references it holds, in order.
    #[serde(rename = "refs")]
    pub list_refs: Vec<OutlineRef>,
    /// The literal as written, quotes included.
    pub span: Span,
}

/// A reference to a variable, a parameter, a global or a built-in name, and its field; or to a
/// global of a module.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineRef {
    /// The names before the last two, as in `{a.b.g}`, joined by `.`; left out when there are none,
    /// as for `{name}` and `{name.field}`, whose name may itself be a module's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// The name.
    pub name: String,
    /// The field, `null` for none.
    pub field: Option<String>,
    /// The reference as written.
    pub span: Span,
}

/// A name and where it is written.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineName {
    /// The name.
    pub name: String,
    /// Where it is written.
    pub span: Span,
}

/// `rule <text>`.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineRule {
    /// The rule.
    pub text: OutlineText,
    /// The statement as written.
    pub span: Span,
}

/// `let <name> = <value>` at the top level.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineGlobal {
    /// The global's name.
    pub name: String,
    /// Its value.
    pub value: OutlineValue,
    /// The statement as written.
    pub span: Span,
}

/// `start <name>`.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineStart {
    /// The task named.
    pub task: String,
    /// The path of the top-level task it names; `null` when it names none.
    pub target: Option<Vec<String>>,
    /// The statement as written.
    pub span: Span,
}

/// A handler: `on <event> [<pattern>] [if <condition>]` and its body.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineHandler {
    /// The event: `start`, `edit`, `command`, `prompt` or `idle`.
    pub event: Event,
    /// The pattern, `null` for none.
    pub pattern: Option<OutlineText>,
    /// The condition, `null` for none.
    pub condition: Option<OutlineCondition>,
    /// The body's statements.
    pub body: Vec<OutlineStatement>,
    /// The `on` line as written.
    pub span: Span,
    /// The handler as written, body included.
    pub full_span: Span,
}

/// A task, with the tasks written inside it.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineTask {
    /// The task's name.
    pub name: String,
    /// Its names from the top level down.
    #[serde(rename = "path")]
    pub list_path: Vec<String>,
    /// Its parameters, in order.
    #[serde(rename = "params")]
    pub list_params: Vec<OutlineName>,
    /// The rules at the first level of its body.
    #[serde(rename = "rules")]
    pub list_rules: Vec<OutlineRule>,
    /// The tasks at the first level of its body.
    #[serde(rename = "tasks")]
    pub list_tasks: Vec<OutlineTask>,
    /// The body's statements, without its rules and tasks.
    pub body: Vec<OutlineStatement>,
    /// The `task` line as written.
    pub span: Span,
    /// The task as written, body included.
    pub full_span: Span,
}

/// A call of a task: the name, the path of the task it resolves to, and its arguments.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineCall {
    /// The task as named.
    pub task: String,
    /// The path of the task the name resolves to from where it is written; `null` when none.
    pub target: Option<Vec<String>>,
    /// In the outline of a cookbook, the path of the file the task it resolves to is in; left out
    /// of a lone program's outline, and `null` when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_file: Option<Option<String>>,
    /// The arguments, in order.
    #[serde(rename = "args")]
    pub list_args: Vec<OutlineValue>,
    /// The call as written, from the name to the closing parenthesis.
    pub span: Span,
}

/// A statement of a block, its `kind` naming which.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineStatement {
    /// What the statement is, with its own fields.
    #[serde(flatten)]
    pub kind: OutlineStatementKind,
    /// The statement's line as written; for a block opener, without its body.
    pub span: Span,
}

/// What a statement is.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutlineStatementKind {
    /// `do <text>`.
    Do {
        /// The step.
        text: OutlineText,
    },
    /// `let <name> = <value>`.
    Let {
        /// The variable.
        name: String,
        /// The value; `null` when it did not parse.
        value: Option<OutlineValue>,
    },
    /// `if`, its `elif`s and its `else`.
    If {
        /// The `if` and each `elif`.
        #[serde(rename = "branches")]
        list_branches: Vec<OutlineBranch>,
        /// The `else`, `null` for none.
        #[serde(rename = "else")]
        otherwise: Option<OutlineElse>,
    },
    /// `for <name> in <value>`.
    For {
        /// The variable each item is kept in.
        name: String,
        /// The list walked.
        iterable: OutlineValue,
        /// The body.
        body: Vec<OutlineStatement>,
    },
    /// `while <condition> [max <n>]`.
    While {
        /// The condition.
        condition: OutlineCondition,
        /// The most rounds: as written, else the default.
        max: u32,
        /// Where `max`'s number is written; `null` when the default holds.
        max_span: Option<Span>,
        /// The body.
        body: Vec<OutlineStatement>,
    },
    /// `run <name>[(<args>)]`.
    Run {
        /// The call.
        call: OutlineCall,
    },
    /// `async run <name>[(<args>)]`.
    Async {
        /// The call.
        call: OutlineCall,
    },
    /// `wait [<name> ...]`.
    Wait {
        /// The jobs named; empty for every job.
        #[serde(rename = "names")]
        list_names: Vec<String>,
    },
    /// `break`.
    Break,
    /// `continue`.
    Continue,
    /// `warn <text>`.
    Warn {
        /// The warning.
        text: OutlineText,
    },
    /// `fail <text>`.
    Fail {
        /// Why.
        text: OutlineText,
    },
    /// `return [<value>]`.
    Return {
        /// The result, `null` for none.
        value: Option<OutlineValue>,
    },
    /// `defer` and what it runs as the task ends.
    Defer {
        /// What it runs.
        body: Vec<OutlineStatement>,
        /// Whether it was written on the `defer` line.
        is_inline: bool,
    },
}

/// `if` or `elif`, and its body.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineBranch {
    /// The condition.
    pub condition: OutlineCondition,
    /// The body.
    pub body: Vec<OutlineStatement>,
    /// The `if` or `elif` line as written.
    pub span: Span,
}

/// `else` and its body.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineElse {
    /// The body.
    pub body: Vec<OutlineStatement>,
    /// The `else` line as written.
    pub span: Span,
}

/// A value, its `kind` naming which.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutlineValue {
    /// A text literal.
    Text {
        /// The text.
        text: String,
        /// The references it holds.
        #[serde(rename = "refs")]
        list_refs: Vec<OutlineRef>,
        /// The literal as written.
        span: Span,
    },
    /// `[<text>, ...]`.
    List {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<OutlineText>,
        /// The literal as written.
        span: Span,
    },
    /// `<name>` or `<name>.<field>`, or `<module>.<global>`.
    Ref {
        /// The names before the last two, joined by `.`; left out when there are none.
        #[serde(skip_serializing_if = "Option::is_none")]
        module: Option<String>,
        /// The name.
        name: String,
        /// The field, `null` for none.
        field: Option<String>,
        /// The reference as written.
        span: Span,
    },
    /// `ask [list | text] <text>`.
    Ask {
        /// What answer it takes: `yes`, `list` or `text`.
        form: AskForm,
        /// The question.
        question: OutlineText,
        /// The value as written.
        span: Span,
    },
    /// `sh <text>`.
    Sh {
        /// The command.
        command: OutlineText,
        /// The value as written.
        span: Span,
    },
    /// `run <name>[(<args>)]`: what the task returns.
    Run {
        /// The call.
        call: OutlineCall,
        /// The value as written.
        span: Span,
    },
    /// `async run <name>[(<args>)]`: the job.
    Async {
        /// The call.
        call: OutlineCall,
        /// The value as written.
        span: Span,
    },
}

/// A condition, its `kind` naming which.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutlineCondition {
    /// `<a> or <b> ...`.
    Or {
        /// The operands.
        #[serde(rename = "operands")]
        list_operands: Vec<OutlineCondition>,
        /// The condition as written.
        span: Span,
    },
    /// `<a> and <b> ...`.
    And {
        /// The operands.
        #[serde(rename = "operands")]
        list_operands: Vec<OutlineCondition>,
        /// The condition as written.
        span: Span,
    },
    /// `not <a>`.
    Not {
        /// The operand.
        operand: Box<OutlineCondition>,
        /// The condition as written.
        span: Span,
    },
    /// `true` or `false`.
    Literal {
        /// Which.
        truth: bool,
        /// Where it is written.
        span: Span,
    },
    /// A value tested on its own.
    Value {
        /// The value.
        value: OutlineValue,
        /// The value as written.
        span: Span,
    },
    /// `<value> is empty`.
    Empty {
        /// The value.
        value: OutlineValue,
        /// The condition as written.
        span: Span,
    },
    /// `<value> == <text>`, `!=` or `contains`.
    Compare {
        /// `equals`, `not_equals` or `contains`.
        op: CompareOp,
        /// The value.
        value: OutlineValue,
        /// The text compared with.
        text: OutlineText,
        /// The condition as written.
        span: Span,
    },
}

/// Builds the outline of a parsed module, resolving each call against the program's names.
pub struct OutlineBuilder<'p, 't> {
    symbols: &'t Symbols<'p>,
    module: ModuleId,
    program: &'p Program,
    is_cookbook: bool,
}

impl Outline {
    /// The outline of a program with nothing in it.
    pub fn empty() -> Outline {
        Outline {
            list_rules: Vec::new(),
            list_globals: Vec::new(),
            list_handlers: Vec::new(),
            list_tasks: Vec::new(),
            start: None,
        }
    }

    /// The value of an outline report's `format`.
    pub const OUTLINE_FORMAT: &'static str = "runa-cc-outline";
    /// The version of the outline of a lone program: raised whenever a field is renamed, removed or
    /// changes meaning.
    pub const OUTLINE_VERSION: u32 = 1;
    /// The version of the outline of a cookbook, by file.
    pub const OUTLINE_COOKBOOK_VERSION: u32 = 2;
}

impl<'p, 't> OutlineBuilder<'p, 't> {
    /// A builder for a module of a program whose names are gathered; for a cookbook's outline, each
    /// call also names the file of the task it resolves to.
    pub fn new(
        symbols: &'t Symbols<'p>,
        module: ModuleId,
        is_cookbook: bool,
    ) -> OutlineBuilder<'p, 't> {
        OutlineBuilder {
            symbols,
            module,
            program: &symbols.module(module).program,
            is_cookbook,
        }
    }

    /// The outline of the file: its module, its imports and its program.
    pub fn build_file(&self) -> OutlineFile {
        let unit = self.symbols.unit();
        let module = unit.module(self.module);
        let file_of = |id: ModuleId| unit.file_name(id).map(str::to_string);
        let list_imports = self
            .program
            .list_items
            .iter()
            .filter_map(|item| match item {
                Item::Import(import) => Some(import),
                _ => None,
            })
            .zip(&module.list_imports)
            .map(|(import, linked)| OutlineImport {
                module: import
                    .list_path
                    .iter()
                    .map(|name| name.name.as_str())
                    .collect::<Vec<_>>()
                    .join("."),
                list_names: import.list_names.as_ref().map(|list_names| {
                    list_names
                        .iter()
                        .zip(linked.list_bound.iter().chain(std::iter::repeat(&None)))
                        .map(|(import_name, bound)| OutlineImportName {
                            name: import_name.name.name.clone(),
                            alias: import_name.alias.as_ref().map(|alias| alias.name.clone()),
                            span: import_name.name.span,
                            resolved: bound.as_ref().and_then(|bound| match bound {
                                Bound::Module(id) | Bound::Task(id, _) | Bound::Global(id, _) => {
                                    file_of(*id)
                                }
                            }),
                        })
                        .collect()
                }),
                alias: import.alias.as_ref().map(|alias| alias.name.clone()),
                relative: import.level,
                span: import.span,
                resolved: linked.module.and_then(file_of),
            })
            .collect();
        let list_skills = module
            .list_skills
            .iter()
            .map(|skill| OutlineSkill {
                alias: skill.reference.alias.clone(),
                path: skill.reference.path.clone(),
                span: skill.reference.span,
                resolved: skill
                    .folder
                    .as_ref()
                    .map(|folder| folder.shown_folder.clone()),
                name: skill.name().to_string(),
            })
            .collect();
        OutlineFile {
            module: module.name.clone(),
            list_imports,
            list_skills,
            program: self.build(),
        }
    }

    /// The outline of the program: what parsed of it, every call resolved where it can be.
    pub fn build(&self) -> Outline {
        let mut outline = Outline::empty();
        for item in &self.program.list_items {
            match item {
                Item::Rule(rule) => outline.list_rules.push(Self::rule(rule)),
                Item::Global(global) => outline.list_globals.push(self.global(global)),
                Item::Handler(handler) => outline.list_handlers.push(self.handler(handler)),
                Item::Task(task) => outline.list_tasks.push(self.task(task)),
                Item::Import(_) => {}
                Item::Start(start) => {
                    if outline.start.is_none() {
                        outline.start = Some(OutlineStart {
                            task: start.task.name.clone(),
                            target: self.path_of(
                                self.symbols
                                    .table()
                                    .top_level(self.module, &start.task.name),
                            ),
                            span: start.span,
                        });
                    }
                }
            }
        }
        outline
    }

    fn rule(rule: &Rule) -> OutlineRule {
        OutlineRule {
            text: Self::text(&rule.text),
            span: rule.span,
        }
    }

    fn global(&self, global: &Global) -> OutlineGlobal {
        OutlineGlobal {
            name: global.name.name.clone(),
            value: self.value(&global.value, None),
            span: global.span,
        }
    }

    fn handler(&self, handler: &Handler) -> OutlineHandler {
        OutlineHandler {
            event: handler.event,
            pattern: handler.pattern.as_ref().map(Self::text),
            condition: handler
                .condition
                .as_ref()
                .map(|condition| self.condition(condition, None)),
            body: self.block(&handler.body, None),
            span: handler.span,
            full_span: handler.full_span,
        }
    }

    fn task(&self, task: &Task) -> OutlineTask {
        let entry = self
            .symbols
            .table()
            .entries_of(self.module)
            .find(|entry| std::ptr::eq(entry.task, task));
        let from = entry.map(|entry| entry.id);
        OutlineTask {
            name: task.name.name.clone(),
            list_path: entry.map_or_else(
                || vec![task.name.name.clone()],
                |entry| entry.list_path.clone(),
            ),
            list_params: task.list_params.iter().map(Self::name).collect(),
            list_rules: task.list_rules.iter().map(Self::rule).collect(),
            list_tasks: task
                .list_tasks
                .iter()
                .map(|inner| self.task(inner))
                .collect(),
            body: self.block(&task.body, from),
            span: task.span,
            full_span: task.full_span,
        }
    }

    fn block(&self, block: &Block, from: Option<FunctionId>) -> Vec<OutlineStatement> {
        block
            .list_statements
            .iter()
            .map(|statement| self.statement(statement, from))
            .collect()
    }

    fn statement(&self, statement: &Statement, from: Option<FunctionId>) -> OutlineStatement {
        let kind = match &statement.kind {
            StatementKind::Do { text } => OutlineStatementKind::Do {
                text: Self::text(text),
            },
            StatementKind::Let { name, value } => OutlineStatementKind::Let {
                name: name.name.clone(),
                value: value.as_ref().map(|value| self.value(value, from)),
            },
            StatementKind::If {
                list_branches,
                otherwise,
            } => OutlineStatementKind::If {
                list_branches: list_branches
                    .iter()
                    .map(|branch| OutlineBranch {
                        condition: self.condition(&branch.condition, from),
                        body: self.block(&branch.body, from),
                        span: branch.span,
                    })
                    .collect(),
                otherwise: otherwise.as_ref().map(|branch| OutlineElse {
                    body: self.block(&branch.body, from),
                    span: branch.span,
                }),
            },
            StatementKind::For {
                name,
                iterable,
                body,
            } => OutlineStatementKind::For {
                name: name.name.clone(),
                iterable: self.value(iterable, from),
                body: self.block(body, from),
            },
            StatementKind::While {
                condition,
                max,
                body,
            } => OutlineStatementKind::While {
                condition: self.condition(condition, from),
                max: max.map_or(LoopLimit::LOOP_LIMIT_DEFAULT, |limit| limit.count),
                max_span: max.map(|limit| limit.span),
                body: self.block(body, from),
            },
            StatementKind::Run(call) => OutlineStatementKind::Run {
                call: self.call(call, from),
            },
            StatementKind::Async(call) => OutlineStatementKind::Async {
                call: self.call(call, from),
            },
            StatementKind::Wait { list_names } => OutlineStatementKind::Wait {
                list_names: list_names.iter().map(|name| name.name.clone()).collect(),
            },
            StatementKind::Break => OutlineStatementKind::Break,
            StatementKind::Continue => OutlineStatementKind::Continue,
            StatementKind::Warn { text } => OutlineStatementKind::Warn {
                text: Self::text(text),
            },
            StatementKind::Fail { reason } => OutlineStatementKind::Fail {
                text: Self::text(reason),
            },
            StatementKind::Return { value } => OutlineStatementKind::Return {
                value: value.as_ref().map(|value| self.value(value, from)),
            },
            StatementKind::Defer { body, is_inline } => OutlineStatementKind::Defer {
                body: self.block(body, from),
                is_inline: *is_inline,
            },
        };
        OutlineStatement {
            kind,
            span: statement.span,
        }
    }

    fn call(&self, call: &Call, from: Option<FunctionId>) -> OutlineCall {
        let target = self.symbols.task_of(self.module, from, call);
        OutlineCall {
            task: call.written(),
            target: self.path_of(target),
            target_file: self.is_cookbook.then(|| {
                target
                    .and_then(|id| self.symbols.table().entry(id))
                    .and_then(|entry| self.symbols.unit().file_name(entry.module))
                    .map(str::to_string)
            }),
            list_args: call
                .list_args
                .iter()
                .map(|value| self.value(value, from))
                .collect(),
            span: call.span,
        }
    }

    fn path_of(&self, id: Option<FunctionId>) -> Option<Vec<String>> {
        id.and_then(|id| self.symbols.table().entry(id))
            .map(|entry| entry.list_path.clone())
    }

    fn value(&self, value: &Value, from: Option<FunctionId>) -> OutlineValue {
        match value {
            Value::Text(text) => {
                let text = Self::text(text);
                OutlineValue::Text {
                    text: text.text,
                    list_refs: text.list_refs,
                    span: text.span,
                }
            }
            Value::List { list_items, span } => OutlineValue::List {
                list_items: list_items.iter().map(Self::text).collect(),
                span: *span,
            },
            Value::Ref(reference) => {
                let reference = Self::reference(reference);
                OutlineValue::Ref {
                    module: reference.module,
                    name: reference.name,
                    field: reference.field,
                    span: reference.span,
                }
            }
            Value::Ask {
                form,
                question,
                span,
            } => OutlineValue::Ask {
                form: *form,
                question: Self::text(question),
                span: *span,
            },
            Value::Sh { command, span } => OutlineValue::Sh {
                command: Self::text(command),
                span: *span,
            },
            Value::Run(call) => OutlineValue::Run {
                call: self.call(call, from),
                span: call.span,
            },
            Value::Async(call) => OutlineValue::Async {
                call: self.call(call, from),
                span: call.span,
            },
        }
    }

    fn condition(&self, condition: &Condition, from: Option<FunctionId>) -> OutlineCondition {
        match condition {
            Condition::Or {
                list_operands,
                span,
            } => OutlineCondition::Or {
                list_operands: list_operands
                    .iter()
                    .map(|operand| self.condition(operand, from))
                    .collect(),
                span: *span,
            },
            Condition::And {
                list_operands,
                span,
            } => OutlineCondition::And {
                list_operands: list_operands
                    .iter()
                    .map(|operand| self.condition(operand, from))
                    .collect(),
                span: *span,
            },
            Condition::Not { operand, span } => OutlineCondition::Not {
                operand: Box::new(self.condition(operand, from)),
                span: *span,
            },
            Condition::Literal { truth, span } => OutlineCondition::Literal {
                truth: *truth,
                span: *span,
            },
            Condition::Value { value } => OutlineCondition::Value {
                value: self.value(value, from),
                span: value.span(),
            },
            Condition::Empty { value, span } => OutlineCondition::Empty {
                value: self.value(value, from),
                span: *span,
            },
            Condition::Compare {
                op,
                value,
                text,
                span,
            } => OutlineCondition::Compare {
                op: *op,
                value: self.value(value, from),
                text: Self::text(text),
                span: *span,
            },
        }
    }

    fn text(text: &Text) -> OutlineText {
        OutlineText {
            text: text.plain(),
            list_refs: text.references().map(Self::reference).collect(),
            span: text.span,
        }
    }

    fn reference(reference: &Reference) -> OutlineRef {
        OutlineRef {
            module: (!reference.list_qualifier.is_empty()).then(|| {
                reference
                    .list_qualifier
                    .iter()
                    .map(|name| name.name.as_str())
                    .collect::<Vec<_>>()
                    .join(".")
            }),
            name: reference.name.name.clone(),
            field: reference.field.as_ref().map(|field| field.name.clone()),
            span: reference.span,
        }
    }

    fn name(ident: &Ident) -> OutlineName {
        OutlineName {
            name: ident.name.clone(),
            span: ident.span,
        }
    }
}
