use crate::ast::{
    Def, ExceptClause, Expr, ExprKind, FPart, Global, Handler, HandlerEvent, Item, KeywordArg,
    Program, Stmt, StmtKind,
};
use crate::checker::Checker;
use crate::modules::{Bound, ModuleId};
use crate::names::RunaName;
use crate::symbols::{Meaning, Symbols};
use runa_bin::{Constant, FunctionId, RollRookCall, Span};
use serde::Serialize;

/// A program as a UI draws it, `docs/outline.md` describes each field: its docstring, rules,
/// globals, handlers, tasks and `Start`, each statement with its kind, its span and the blocks under
/// it, every task call with the path of the task it names. Unlike the syntax tree, its shape is a
/// contract, versioned by [`Outline::OUTLINE_VERSION`].
#[derive(Debug, Clone, Serialize)]
pub struct Outline {
    /// The module's docstring.
    pub doc: Option<String>,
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
    /// The `Start`, if the program has one; the first when it has more.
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

/// A value as a UI shows it: text with the names it reads, a step, or an expression's source.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutlineValue {
    /// A string or an f-string: the text, each field written back as `{source}`, and the names its
    /// fields read.
    Text {
        /// The text, escapes resolved, fields written back in braces.
        text: String,
        /// Whether it is an f-string.
        is_fstring: bool,
        /// The names its fields read, in order.
        #[serde(rename = "refs")]
        list_refs: Vec<OutlineRef>,
        /// The literal as written.
        span: Span,
    },
    /// An agent turn that asks: `Ask`, `AskText`, `AskList`, `AskChoice`, `AskWindow`, `AskWindows`.
    Ask {
        /// `yes`, `text`, `list`, `choice`, `window` or `windows`.
        form: &'static str,
        /// The question.
        question: Box<OutlineValue>,
        /// `AskChoice`'s options.
        options: Option<Box<OutlineValue>>,
        /// `among=`.
        among: Option<Box<OutlineValue>>,
        /// `on=`.
        on: Option<Box<OutlineValue>>,
        /// The call as written.
        span: Span,
    },
    /// `Sh(command)`.
    Sh {
        /// The command.
        command: Box<OutlineValue>,
        /// The call as written.
        span: Span,
    },
    /// `GetWindows(app)`, `GetWindow(app, title=…)`, `StageWindows()`.
    Windows {
        /// `app`, `window` or `stage`.
        query: &'static str,
        /// The app.
        app: Option<Box<OutlineValue>>,
        /// The title looked for.
        title: Option<Box<OutlineValue>>,
        /// The call as written.
        span: Span,
    },
    /// A function of `rollrook` called: `Notify`, `AskUser`, `ListEvents`, `ListMail`, `ReadMail`.
    #[serde(rename = "rollrook")]
    RollRook {
        /// The function, as runa-bin names it: `notify`, `ask_user`, `list_events`, `list_mail`
        /// or `read_mail`.
        call: RollRookCall,
        /// The arguments given, each by its parameter's name, in the order of the parameters;
        /// those left to their defaults are left out.
        #[serde(rename = "args")]
        list_args: Vec<OutlineKeyword>,
        /// The call as written.
        span: Span,
    },
    /// A task called for its value.
    Call {
        /// The call.
        call: OutlineCall,
        /// The call as written.
        span: Span,
    },
    /// `Async(task, …)`: the job.
    Async {
        /// The call of the task started.
        call: OutlineCall,
        /// The call as written.
        span: Span,
    },
    /// `After(seconds, task, …)` or `Every(seconds, task, …)`: the timer.
    Timer {
        /// Whether it runs every `seconds`, `Every`, rather than once, `After`.
        every: bool,
        /// The seconds.
        seconds: Box<OutlineValue>,
        /// The call of the task it runs.
        call: OutlineCall,
        /// The call as written.
        span: Span,
    },
    /// Any other expression: its source, and the names it reads.
    Expr {
        /// The expression as written.
        source: String,
        /// The names it reads, in order.
        #[serde(rename = "refs")]
        list_refs: Vec<OutlineRef>,
        /// Where it is written.
        span: Span,
    },
}

/// A name a value reads: a variable, a parameter, a global, a built-in value, or a global of a
/// module, and the field or attribute it reads.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineRef {
    /// The module binding a dotted name reads through, `a.b` of `a.b.name`; left out for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// The name.
    pub name: String,
    /// The field or attribute read after it, `null` for none.
    pub field: Option<String>,
    /// The name as written.
    pub span: Span,
}

/// `Rule(text)`.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineRule {
    /// The rule's text.
    pub text: OutlineValue,
    /// The call as written.
    pub span: Span,
}

/// A global: `NAME = value`.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineGlobal {
    /// Its name.
    pub name: String,
    /// Its annotation as written; `null` for none.
    pub annotation: Option<String>,
    /// Its type, as the compiler computed it.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Its value as written.
    pub value: OutlineValue,
    /// Its value as the compiler computed it, a runa-bin constant; `null` when it could not.
    pub constant: Option<Constant>,
    /// The assignment as written.
    pub span: Span,
}

/// A handler: a top-level `def` decorated with its event.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineHandler {
    /// The `def`'s name.
    pub name: String,
    /// `start`, `edit`, `command`, `prompt` or `idle`.
    pub event: HandlerEvent,
    /// The pattern, a plain string; `null` for none.
    pub pattern: Option<String>,
    /// The `when=` condition; `null` for none.
    pub condition: Option<OutlineValue>,
    /// Its docstring.
    pub doc: Option<String>,
    /// Its body.
    #[serde(rename = "body")]
    pub list_body: Vec<OutlineStatement>,
    /// The decorator as written.
    pub decorator_span: Span,
    /// The `def` line.
    pub span: Span,
    /// The whole handler, decorator and body included.
    pub full_span: Span,
}

/// A task: a `def`, and the tasks written in it.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineTask {
    /// Its name.
    pub name: String,
    /// Its names from the top level down.
    #[serde(rename = "path")]
    pub list_path: Vec<String>,
    /// Its docstring.
    pub doc: Option<String>,
    /// Its parameters.
    #[serde(rename = "params")]
    pub list_params: Vec<OutlineParam>,
    /// Its return annotation as written; `null` for none.
    pub returns: Option<String>,
    /// What it returns, as the compiler knows it.
    pub return_type: String,
    /// Its signature as an editor shows it: `def name(param: T = default) -> R`.
    pub signature: String,
    /// Its rules, in order.
    #[serde(rename = "rules")]
    pub list_rules: Vec<OutlineRule>,
    /// The tasks written in it.
    #[serde(rename = "tasks")]
    pub list_tasks: Vec<OutlineTask>,
    /// Its locals, each with the type the compiler infers for it.
    #[serde(rename = "locals")]
    pub list_locals: Vec<OutlineLocal>,
    /// Its body, its rules and inner tasks left out.
    #[serde(rename = "body")]
    pub list_body: Vec<OutlineStatement>,
    /// The `def` line.
    pub span: Span,
    /// The whole task, body included.
    pub full_span: Span,
}

/// A parameter of a task.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineParam {
    /// Its name.
    pub name: String,
    /// Its annotation as written; `null` for none.
    pub annotation: Option<String>,
    /// Its type, `Any` when not annotated.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Its default as written; `null` for none.
    pub default: Option<String>,
    /// Its name as written.
    pub span: Span,
}

/// A local of a task and its inferred type.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineLocal {
    /// Its name.
    pub name: String,
    /// Its type.
    #[serde(rename = "type")]
    pub type_name: String,
}

/// `Start(task)`, and the path of the task it names.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineStart {
    /// The task as written.
    pub task: String,
    /// The path of the top-level task it names; `null` when it names none.
    pub target: Option<Vec<String>>,
    /// The call as written.
    pub span: Span,
}

/// A call of a task: as named, the task it resolves to, its arguments.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineCall {
    /// The task as written, module names included: `diag.check`.
    pub task: String,
    /// The path of the task it resolves to; `null` when none.
    pub target: Option<Vec<String>>,
    /// The positional arguments.
    #[serde(rename = "args")]
    pub list_args: Vec<OutlineValue>,
    /// The keyword arguments.
    #[serde(rename = "keywords")]
    pub list_keywords: Vec<OutlineKeyword>,
    /// The call as written.
    pub span: Span,
    /// In a cookbook's outline, the file of the task it resolves to; `null` when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_file: Option<Option<String>>,
}

/// A keyword argument.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineKeyword {
    /// The parameter's name.
    pub name: String,
    /// The value.
    pub value: OutlineValue,
}

/// A statement and its blocks.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineStatement {
    /// What it is, with its fields.
    #[serde(flatten)]
    pub kind: OutlineStatementKind,
    /// Its first line, through the `:` of a block opener.
    pub span: Span,
}

/// What a statement is.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutlineStatementKind {
    /// `Do(text, on=…)`.
    Do {
        /// The step.
        text: OutlineValue,
        /// `on=`.
        on: Option<OutlineValue>,
    },
    /// An assignment.
    Assign {
        /// The target as written.
        target: String,
        /// The names it binds.
        #[serde(rename = "names")]
        list_names: Vec<String>,
        /// The annotation as written.
        annotation: Option<String>,
        /// The operator of an augmented assignment, as `+`; `null` for `=`.
        op: Option<&'static str>,
        /// The value.
        value: OutlineValue,
    },
    /// An expression evaluated for what it does.
    Expr {
        /// The expression.
        value: OutlineValue,
    },
    /// `if`, its `elif`s and its `else`.
    If {
        /// The `if` and each `elif`.
        #[serde(rename = "branches")]
        list_branches: Vec<OutlineBranch>,
        /// The `else`.
        #[serde(rename = "else")]
        otherwise: Option<OutlineBlock>,
    },
    /// `for target in iterable`.
    For {
        /// The target as written.
        target: String,
        /// The names it binds.
        #[serde(rename = "names")]
        list_names: Vec<String>,
        /// What is walked.
        iterable: OutlineValue,
        /// The body.
        #[serde(rename = "body")]
        list_body: Vec<OutlineStatement>,
    },
    /// `while`: its condition, its round limit, the span of `MaxRounds` when written.
    While {
        /// The condition, `MaxRounds` left out; `null` for none.
        condition: Option<OutlineValue>,
        /// The most rounds: as written, 100 for a loop with a step, `null` for one that only
        /// computes.
        max: Option<i64>,
        /// Where `MaxRounds` is written.
        max_span: Option<Span>,
        /// The body.
        #[serde(rename = "body")]
        list_body: Vec<OutlineStatement>,
    },
    /// A task called as a statement.
    Call {
        /// The call.
        call: OutlineCall,
    },
    /// `Async(task, …)` as a statement.
    Async {
        /// The call of the task started.
        call: OutlineCall,
    },
    /// `Wait(…)`.
    Wait {
        /// The jobs; empty for every job.
        #[serde(rename = "jobs")]
        list_jobs: Vec<OutlineValue>,
    },
    /// `After(…)` or `Every(…)` as a statement.
    Timer {
        /// Whether it runs every `seconds`, `Every`, rather than once, `After`.
        every: bool,
        /// The seconds.
        seconds: OutlineValue,
        /// The call of the task it runs.
        call: OutlineCall,
    },
    /// `Sleep(seconds)`.
    Sleep {
        /// The seconds.
        seconds: OutlineValue,
    },
    /// `Cancel(timer)`.
    Cancel {
        /// The timer.
        timer: OutlineValue,
    },
    /// `break`.
    Break,
    /// `continue`.
    Continue,
    /// `pass`.
    Pass,
    /// `Warn(text)`.
    Warn {
        /// The warning.
        text: OutlineValue,
    },
    /// `Fail(text)`.
    Fail {
        /// Why.
        text: OutlineValue,
    },
    /// `print(…)`.
    Print {
        /// The values.
        #[serde(rename = "values")]
        list_values: Vec<OutlineValue>,
    },
    /// `raise [value [from cause]]`.
    Raise {
        /// The failure; `null` to raise again what an except caught.
        value: Option<OutlineValue>,
        /// The cause.
        cause: Option<OutlineValue>,
    },
    /// `return [value]`.
    Return {
        /// The value.
        value: Option<OutlineValue>,
    },
    /// `try` and its clauses.
    Try {
        /// The body.
        #[serde(rename = "body")]
        list_body: Vec<OutlineStatement>,
        /// The `except` clauses.
        #[serde(rename = "handlers")]
        list_handlers: Vec<OutlineExcept>,
        /// The `else`.
        #[serde(rename = "else")]
        otherwise: Option<OutlineBlock>,
        /// The `finally`.
        finally: Option<OutlineBlock>,
    },
    /// `Defer(callable, …)` or a `@Defer` block.
    Defer {
        /// What runs as the task ends: the call, or the block's body.
        #[serde(rename = "body")]
        list_body: Vec<OutlineStatement>,
        /// Whether it is the inline form, `Defer(callable, …)`.
        is_inline: bool,
        /// A block's name; `null` for the inline form.
        name: Option<String>,
    },
}

/// An `if` or `elif`.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineBranch {
    /// The condition.
    pub condition: OutlineValue,
    /// The body.
    #[serde(rename = "body")]
    pub list_body: Vec<OutlineStatement>,
    /// Its line.
    pub span: Span,
}

/// An `else` or a `finally` and its body.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineBlock {
    /// The body.
    #[serde(rename = "body")]
    pub list_body: Vec<OutlineStatement>,
    /// Its line.
    pub span: Span,
}

/// An `except` clause.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineExcept {
    /// The kinds it catches, as written; empty for a bare `except:`.
    #[serde(rename = "kinds")]
    pub list_kinds: Vec<String>,
    /// The name it binds the failure to.
    pub name: Option<String>,
    /// The body.
    #[serde(rename = "body")]
    pub list_body: Vec<OutlineStatement>,
    /// Its line.
    pub span: Span,
}

/// Builds the outline of a parsed module, resolving each call against the program's names.
pub struct OutlineBuilder<'p, 't> {
    symbols: &'t Symbols<'p>,
    module: ModuleId,
    program: &'p Program,
    is_cookbook: bool,
}

impl Outline {
    /// The value of an outline report's `format`.
    pub const OUTLINE_FORMAT: &'static str = "runa-cc-outline";
    /// The version of the outline of a lone program: raised whenever a field is renamed, removed or
    /// changes meaning. Version 3 is the outline of Runa's Python syntax.
    pub const OUTLINE_VERSION: u32 = 3;
    /// The version of the outline of a cookbook, by file.
    pub const OUTLINE_COOKBOOK_VERSION: u32 = 4;

    /// The outline of a program with nothing in it.
    pub fn empty() -> Outline {
        Outline {
            doc: None,
            list_rules: Vec::new(),
            list_globals: Vec::new(),
            list_handlers: Vec::new(),
            list_tasks: Vec::new(),
            start: None,
        }
    }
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
        outline.doc = self.program.docstring.clone();
        for item in &self.program.list_items {
            match item {
                Item::Rule(rule) => outline.list_rules.push(OutlineRule {
                    text: self.value(&rule.text, None),
                    span: rule.span,
                }),
                Item::Global(global) => outline.list_globals.push(self.global(global)),
                Item::Handler(handler) => outline.list_handlers.push(self.handler(handler)),
                Item::Task(task) => {
                    if let Some(id) = self.symbols.table().top_level(self.module, &task.name.name) {
                        if self
                            .symbols
                            .table()
                            .entry(id)
                            .is_some_and(|entry| std::ptr::eq(entry.task, task.as_ref()))
                        {
                            outline.list_tasks.push(self.task(task, id));
                        }
                    }
                }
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

    fn source(&self, span: Span) -> String {
        let text = self.symbols.unit().source(self.module).text();
        text.get(span.start.offset..span.end.offset)
            .unwrap_or_default()
            .to_string()
    }

    fn global(&self, global: &Global) -> OutlineGlobal {
        let index = self.symbols.module_global(self.module, &global.name.name);
        OutlineGlobal {
            name: global.name.name.clone(),
            annotation: global
                .annotation
                .as_ref()
                .map(|annotation| self.source(annotation.span)),
            type_name: index.map_or_else(
                || "Any".to_string(),
                |index| self.symbols.global_type(index).display(),
            ),
            value: self.value(&global.value, None),
            constant: index.and_then(|index| self.symbols.constant(index).cloned()),
            span: global.span,
        }
    }

    fn handler(&self, handler: &Handler) -> OutlineHandler {
        OutlineHandler {
            name: handler.def.name.name.clone(),
            event: handler.event,
            pattern: handler
                .pattern
                .as_ref()
                .and_then(|pattern| pattern.as_str().map(str::to_string)),
            condition: handler
                .condition
                .as_ref()
                .map(|condition| self.value(condition, None)),
            doc: handler.def.docstring.clone(),
            list_body: self.block(&handler.def.list_body, None),
            decorator_span: handler.decorator_span,
            span: handler.def.span,
            full_span: handler.def.full_span,
        }
    }

    fn task(&self, task: &Def, id: FunctionId) -> OutlineTask {
        let list_path = self
            .path_of(Some(id))
            .unwrap_or_else(|| vec![task.name.name.clone()]);
        let mut list_tasks = Vec::new();
        let mut list_rules = Vec::new();
        for statement in &task.list_body {
            match &statement.kind {
                StmtKind::Def(inner) if inner.list_decorators.is_empty() => {
                    let inner_id = self
                        .symbols
                        .table()
                        .entry(id)
                        .and_then(|entry| entry.map_children.get(&inner.name.name).copied());
                    if let Some(inner_id) = inner_id {
                        if self
                            .symbols
                            .table()
                            .entry(inner_id)
                            .is_some_and(|entry| std::ptr::eq(entry.task, inner.as_ref()))
                        {
                            list_tasks.push(self.task(inner, inner_id));
                        }
                    }
                }
                StmtKind::Expr { value }
                    if self.runa_call(value, Some(id)) == Some(RunaName::Rule) =>
                {
                    if let ExprKind::Call { list_args, .. } = &value.kind {
                        if let Some(text) = list_args.first() {
                            list_rules.push(OutlineRule {
                                text: self.value(text, Some(id)),
                                span: statement.span,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        let list_params: Vec<OutlineParam> = task
            .list_params
            .iter()
            .map(|param| OutlineParam {
                name: param.name.name.clone(),
                annotation: param
                    .annotation
                    .as_ref()
                    .map(|annotation| self.source(annotation.span)),
                type_name: param.annotation.as_ref().map_or_else(
                    || "Any".to_string(),
                    |annotation| {
                        Checker::annotation_type(self.symbols, self.module, annotation).display()
                    },
                ),
                default: param
                    .default
                    .as_ref()
                    .map(|default| self.source(default.span)),
                span: param.name.span,
            })
            .collect();
        let returns = task
            .returns
            .as_ref()
            .map(|returns| self.source(returns.span));
        let return_type = match &task.returns {
            Some(annotation) => {
                Checker::annotation_type(self.symbols, self.module, annotation).display()
            }
            None => "Any".to_string(),
        };
        let signature = format!(
            "def {}({}){}",
            task.name.name,
            list_params
                .iter()
                .map(|param| {
                    let mut text = param.name.clone();
                    if let Some(annotation) = &param.annotation {
                        text.push_str(&format!(": {annotation}"));
                    }
                    if let Some(default) = &param.default {
                        text.push_str(&format!(" = {default}"));
                    }
                    text
                })
                .collect::<Vec<_>>()
                .join(", "),
            returns
                .as_ref()
                .map(|returns| format!(" -> {returns}"))
                .unwrap_or_default()
        );
        let list_locals = Checker::infer_locals(self.symbols, self.module, id, task)
            .into_iter()
            .filter(|(name, _)| {
                !task
                    .list_params
                    .iter()
                    .any(|param| param.name.name == *name)
            })
            .map(|(name, ty)| OutlineLocal {
                name,
                type_name: ty.display(),
            })
            .collect();
        OutlineTask {
            name: task.name.name.clone(),
            list_path,
            doc: task.docstring.clone(),
            list_params,
            returns,
            return_type,
            signature,
            list_rules,
            list_tasks,
            list_locals,
            list_body: self.block(&task.list_body, Some(id)),
            span: task.span,
            full_span: task.full_span,
        }
    }

    fn path_of(&self, id: Option<FunctionId>) -> Option<Vec<String>> {
        id.and_then(|id| self.symbols.table().entry(id))
            .map(|entry| entry.list_path.clone())
    }

    fn file_of_task(&self, id: Option<FunctionId>) -> Option<String> {
        let entry = self.symbols.table().entry(id?)?;
        self.symbols
            .unit()
            .file_name(entry.module)
            .map(str::to_string)
    }

    fn runa_call(&self, value: &Expr, from: Option<FunctionId>) -> Option<RunaName> {
        let ExprKind::Call { function, .. } = &value.kind else {
            return None;
        };
        match self.symbols.named(self.module, from, function)? {
            Meaning::Runa(runa_name) => Some(runa_name),
            _ => None,
        }
    }

    fn task_meaning(
        &self,
        function: &Expr,
        from: Option<FunctionId>,
    ) -> Option<Option<FunctionId>> {
        let meaning = self.symbols.named(self.module, from, function)?;
        match meaning {
            Meaning::Task(id) => Some(Some(id)),
            Meaning::Unknown | Meaning::Unresolved => None,
            _ => None,
        }
    }

    fn block(&self, list_body: &[Stmt], from: Option<FunctionId>) -> Vec<OutlineStatement> {
        list_body
            .iter()
            .filter_map(|statement| self.statement(statement, from))
            .collect()
    }

    fn names_of(target: &Expr) -> Vec<String> {
        let mut set_names = std::collections::BTreeSet::new();
        Checker::collect_targets(target, &mut set_names);
        let mut list_names = Vec::new();
        target.visit(&mut |inner| {
            if let Some(name) = inner.as_name() {
                if set_names.contains(name)
                    && !list_names.iter().any(|known: &String| known == name)
                {
                    list_names.push(name.to_string());
                }
            }
        });
        list_names
    }

    fn statement(&self, statement: &Stmt, from: Option<FunctionId>) -> Option<OutlineStatement> {
        let kind = match &statement.kind {
            StmtKind::Expr { value } => self.expression_statement(value, from)?,
            StmtKind::Assign {
                target,
                annotation,
                value,
            } => OutlineStatementKind::Assign {
                target: self.source(target.span),
                list_names: Self::names_of(target),
                annotation: annotation
                    .as_ref()
                    .map(|annotation| self.source(annotation.span)),
                op: None,
                value: self.value(value, from),
            },
            StmtKind::AugAssign { target, op, value } => OutlineStatementKind::Assign {
                target: self.source(target.span),
                list_names: Self::names_of(target),
                annotation: None,
                op: Some(match op {
                    crate::ast::BinOp::Add => "+",
                    crate::ast::BinOp::Sub => "-",
                    crate::ast::BinOp::Mul => "*",
                    crate::ast::BinOp::Div => "/",
                    crate::ast::BinOp::FloorDiv => "//",
                    crate::ast::BinOp::Mod => "%",
                    crate::ast::BinOp::Pow => "**",
                    crate::ast::BinOp::BitOr => "|",
                }),
                value: self.value(value, from),
            },
            StmtKind::Declare { .. } | StmtKind::Import(_) => return None,
            StmtKind::If {
                list_branches,
                otherwise,
            } => OutlineStatementKind::If {
                list_branches: list_branches
                    .iter()
                    .map(|branch| OutlineBranch {
                        condition: self.value(&branch.condition, from),
                        list_body: self.block(&branch.list_body, from),
                        span: branch.span,
                    })
                    .collect(),
                otherwise: otherwise.as_ref().map(|block| OutlineBlock {
                    list_body: self.block(&block.list_body, from),
                    span: block.span,
                }),
            },
            StmtKind::For {
                target,
                iterable,
                list_body,
            } => OutlineStatementKind::For {
                target: self.source(target.span),
                list_names: Self::names_of(target),
                iterable: self.value(iterable, from),
                list_body: self.block(list_body, from),
            },
            StmtKind::While {
                condition,
                list_body,
            } => self.while_loop(condition, list_body, from),
            StmtKind::Break => OutlineStatementKind::Break,
            StmtKind::Continue => OutlineStatementKind::Continue,
            StmtKind::Pass => OutlineStatementKind::Pass,
            StmtKind::Return { value } => OutlineStatementKind::Return {
                value: value.as_ref().map(|value| self.value(value, from)),
            },
            StmtKind::Raise { value, cause } => OutlineStatementKind::Raise {
                value: value.as_ref().map(|value| self.value(value, from)),
                cause: cause.as_ref().map(|cause| self.value(cause, from)),
            },
            StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            } => OutlineStatementKind::Try {
                list_body: self.block(list_body, from),
                list_handlers: list_handlers
                    .iter()
                    .map(|clause| self.except(clause, from))
                    .collect(),
                otherwise: otherwise.as_ref().map(|block| OutlineBlock {
                    list_body: self.block(&block.list_body, from),
                    span: block.span,
                }),
                finally: finally.as_ref().map(|block| OutlineBlock {
                    list_body: self.block(&block.list_body, from),
                    span: block.span,
                }),
            },
            StmtKind::Def(def) => {
                if def.list_decorators.is_empty() {
                    return None;
                }
                OutlineStatementKind::Defer {
                    list_body: self.block(&def.list_body, from),
                    is_inline: false,
                    name: Some(def.name.name.clone()),
                }
            }
        };
        Some(OutlineStatement {
            kind,
            span: statement.span,
        })
    }

    fn except(&self, clause: &ExceptClause, from: Option<FunctionId>) -> OutlineExcept {
        let list_kinds = match &clause.kinds {
            None => Vec::new(),
            Some(kinds) => match &kinds.kind {
                ExprKind::Tuple { list_items } => list_items
                    .iter()
                    .map(|item| self.source(item.span))
                    .collect(),
                _ => vec![self.source(kinds.span)],
            },
        };
        OutlineExcept {
            list_kinds,
            name: clause.name.as_ref().map(|name| name.name.clone()),
            list_body: self.block(&clause.list_body, from),
            span: clause.span,
        }
    }

    fn while_loop(
        &self,
        condition: &Expr,
        list_body: &[Stmt],
        from: Option<FunctionId>,
    ) -> OutlineStatementKind {
        let mut max: Option<i64> = None;
        let mut max_span = None;
        let mut rest = Some(condition);
        if let ExprKind::BoolOp {
            is_and: true,
            list_operands,
        } = &condition.kind
        {
            if let Some(first) = list_operands.first() {
                if self.runa_call(first, from) == Some(RunaName::MaxRounds) {
                    max_span = Some(first.span);
                    if let ExprKind::Call { list_args, .. } = &first.kind {
                        max = list_args.first().and_then(|arg| match &arg.kind {
                            ExprKind::Int { value } => Some(*value),
                            ExprKind::Name { name } => {
                                match self.symbols.meaning(self.module, from, name) {
                                    Meaning::Global(index) => match self.symbols.constant(index) {
                                        Some(Constant::Int { value }) => Some(*value),
                                        _ => None,
                                    },
                                    _ => None,
                                }
                            }
                            _ => None,
                        });
                    }
                    rest = None;
                    if list_operands.len() > 1 {
                        let start = list_operands[1].span;
                        let end = list_operands.last().map_or(start, |last| last.span);
                        let source = self.source(start.to(end));
                        let mut list_refs = Vec::new();
                        for operand in &list_operands[1..] {
                            list_refs.extend(self.refs(operand, from));
                        }
                        return OutlineStatementKind::While {
                            condition: Some(if list_operands.len() == 2 {
                                self.value(&list_operands[1], from)
                            } else {
                                OutlineValue::Expr {
                                    source,
                                    list_refs,
                                    span: start.to(end),
                                }
                            }),
                            max,
                            max_span,
                            list_body: self.block(list_body, from),
                        };
                    }
                }
            }
        }
        if max_span.is_none() {
            let mut has_step = self.has_step(condition, from);
            for statement in list_body {
                has_step |= self.statement_has_step(statement, from);
            }
            if has_step {
                max = Some(i64::from(crate::lower::Lowerer::LOWER_DEFAULT_ROUNDS));
            }
        }
        OutlineStatementKind::While {
            condition: rest.map(|condition| self.value(condition, from)),
            max,
            max_span,
            list_body: self.block(list_body, from),
        }
    }

    fn has_step(&self, expr: &Expr, from: Option<FunctionId>) -> bool {
        let mut has_step = false;
        expr.visit(&mut |inner| {
            if let ExprKind::Call { function, .. } = &inner.kind {
                match self.symbols.named(self.module, from, function) {
                    Some(Meaning::Task(_)) => has_step = true,
                    Some(Meaning::Runa(runa_name))
                        if runa_name.is_turn()
                            || runa_name.is_outside()
                            || runa_name == RunaName::Async
                            || runa_name.is_timer()
                            || runa_name == RunaName::Sleep =>
                    {
                        has_step = true
                    }
                    _ => {}
                }
            }
        });
        has_step
    }

    fn statement_has_step(&self, statement: &Stmt, from: Option<FunctionId>) -> bool {
        match &statement.kind {
            StmtKind::Expr { value }
            | StmtKind::Assign { value, .. }
            | StmtKind::AugAssign { value, .. } => self.has_step(value, from),
            StmtKind::If {
                list_branches,
                otherwise,
            } => {
                list_branches.iter().any(|branch| {
                    self.has_step(&branch.condition, from)
                        || branch
                            .list_body
                            .iter()
                            .any(|inner| self.statement_has_step(inner, from))
                }) || otherwise
                    .iter()
                    .flat_map(|block| &block.list_body)
                    .any(|inner| self.statement_has_step(inner, from))
            }
            StmtKind::For {
                iterable,
                list_body,
                ..
            } => {
                self.has_step(iterable, from)
                    || list_body
                        .iter()
                        .any(|inner| self.statement_has_step(inner, from))
            }
            StmtKind::While {
                condition,
                list_body,
            } => {
                self.has_step(condition, from)
                    || list_body
                        .iter()
                        .any(|inner| self.statement_has_step(inner, from))
            }
            StmtKind::Return { value: Some(value) } => self.has_step(value, from),
            StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            } => list_body
                .iter()
                .chain(list_handlers.iter().flat_map(|clause| &clause.list_body))
                .chain(otherwise.iter().flat_map(|block| &block.list_body))
                .chain(finally.iter().flat_map(|block| &block.list_body))
                .any(|inner| self.statement_has_step(inner, from)),
            _ => false,
        }
    }

    fn expression_statement(
        &self,
        value: &Expr,
        from: Option<FunctionId>,
    ) -> Option<OutlineStatementKind> {
        let ExprKind::Call {
            function,
            list_args,
            list_keywords,
        } = &value.kind
        else {
            return Some(OutlineStatementKind::Expr {
                value: self.value(value, from),
            });
        };
        let meaning = self.symbols.named(self.module, from, function);
        let first = || {
            list_args
                .first()
                .map_or_else(|| self.empty_text(value.span), |arg| self.value(arg, from))
        };
        Some(match meaning {
            Some(Meaning::Runa(RunaName::Do)) => OutlineStatementKind::Do {
                text: first(),
                on: Self::keyword(list_keywords, "on").map(|on| self.value(on, from)),
            },
            Some(Meaning::Runa(RunaName::Warn)) => OutlineStatementKind::Warn { text: first() },
            Some(Meaning::Runa(RunaName::Fail)) => OutlineStatementKind::Fail { text: first() },
            Some(Meaning::Runa(RunaName::Wait)) => OutlineStatementKind::Wait {
                list_jobs: list_args.iter().map(|arg| self.value(arg, from)).collect(),
            },
            Some(Meaning::Runa(RunaName::Rule)) => return None,
            Some(Meaning::Runa(RunaName::Async)) => OutlineStatementKind::Async {
                call: self.async_call(list_args, list_keywords, value.span, from),
            },
            Some(Meaning::Runa(runa_name)) if runa_name.is_timer() => OutlineStatementKind::Timer {
                every: runa_name == RunaName::Every,
                seconds: first(),
                call: self.async_call(
                    list_args.get(1..).unwrap_or(&[]),
                    list_keywords,
                    value.span,
                    from,
                ),
            },
            Some(Meaning::Runa(RunaName::Sleep)) => {
                OutlineStatementKind::Sleep { seconds: first() }
            }
            Some(Meaning::Runa(RunaName::Cancel)) => {
                OutlineStatementKind::Cancel { timer: first() }
            }
            Some(Meaning::Runa(RunaName::Defer)) => {
                let body = list_args.first().map(|callable| {
                    let call = Expr {
                        kind: ExprKind::Call {
                            function: Box::new(callable.clone()),
                            list_args: list_args[1..].to_vec(),
                            list_keywords: list_keywords.clone(),
                        },
                        span: value.span,
                    };
                    let statement = Stmt {
                        kind: StmtKind::Expr { value: call },
                        span: value.span,
                    };
                    self.statement(&statement, from)
                });
                OutlineStatementKind::Defer {
                    list_body: body.flatten().into_iter().collect(),
                    is_inline: true,
                    name: None,
                }
            }
            Some(Meaning::Print) => OutlineStatementKind::Print {
                list_values: list_args.iter().map(|arg| self.value(arg, from)).collect(),
            },
            Some(Meaning::Task(id)) => OutlineStatementKind::Call {
                call: self.call(
                    function,
                    Some(id),
                    list_args,
                    list_keywords,
                    value.span,
                    from,
                ),
            },
            _ => OutlineStatementKind::Expr {
                value: self.value(value, from),
            },
        })
    }

    fn keyword<'e>(list_keywords: &'e [KeywordArg], name: &str) -> Option<&'e Expr> {
        list_keywords
            .iter()
            .find(|keyword| keyword.name.name == name)
            .map(|keyword| &keyword.value)
    }

    fn empty_text(&self, span: Span) -> OutlineValue {
        OutlineValue::Text {
            text: String::new(),
            is_fstring: false,
            list_refs: Vec::new(),
            span,
        }
    }

    fn call(
        &self,
        function: &Expr,
        id: Option<FunctionId>,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        span: Span,
        from: Option<FunctionId>,
    ) -> OutlineCall {
        OutlineCall {
            task: Symbols::dotted(function).unwrap_or_else(|| self.source(function.span)),
            target: self.path_of(id),
            list_args: list_args.iter().map(|arg| self.value(arg, from)).collect(),
            list_keywords: list_keywords
                .iter()
                .map(|keyword| OutlineKeyword {
                    name: keyword.name.name.clone(),
                    value: self.value(&keyword.value, from),
                })
                .collect(),
            span,
            target_file: self.is_cookbook.then(|| self.file_of_task(id)),
        }
    }

    fn async_call(
        &self,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        span: Span,
        from: Option<FunctionId>,
    ) -> OutlineCall {
        match list_args.first() {
            Some(task) => {
                let id = self.task_meaning(task, from).flatten();
                self.call(task, id, &list_args[1..], list_keywords, span, from)
            }
            None => OutlineCall {
                task: String::new(),
                target: None,
                list_args: Vec::new(),
                list_keywords: Vec::new(),
                span,
                target_file: self.is_cookbook.then_some(None),
            },
        }
    }

    /// The outline of a value.
    fn value(&self, expr: &Expr, from: Option<FunctionId>) -> OutlineValue {
        match &expr.kind {
            ExprKind::Str { value, .. } => {
                return OutlineValue::Text {
                    text: value.clone(),
                    is_fstring: false,
                    list_refs: Vec::new(),
                    span: expr.span,
                };
            }
            ExprKind::FString { list_parts } => {
                let mut text = String::new();
                let mut list_refs = Vec::new();
                self.fstring_text(list_parts, &mut text, &mut list_refs, from);
                return OutlineValue::Text {
                    text,
                    is_fstring: true,
                    list_refs,
                    span: expr.span,
                };
            }
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => {
                let keyword = |name: &str| {
                    Self::keyword(list_keywords, name)
                        .map(|value| Box::new(self.value(value, from)))
                };
                match self.symbols.named(self.module, from, function) {
                    Some(Meaning::Runa(runa_name)) if runa_name.is_ask() => {
                        return OutlineValue::Ask {
                            form: match runa_name {
                                RunaName::Ask => "yes",
                                RunaName::AskList => "list",
                                RunaName::AskChoice => "choice",
                                RunaName::AskWindow => "window",
                                RunaName::AskWindows => "windows",
                                _ => "text",
                            },
                            question: Box::new(list_args.first().map_or_else(
                                || self.empty_text(expr.span),
                                |arg| self.value(arg, from),
                            )),
                            options: list_args.get(1).map(|arg| Box::new(self.value(arg, from))),
                            among: keyword("among"),
                            on: keyword("on"),
                            span: expr.span,
                        };
                    }
                    Some(Meaning::Runa(RunaName::Sh)) => {
                        return OutlineValue::Sh {
                            command: Box::new(list_args.first().map_or_else(
                                || self.empty_text(expr.span),
                                |arg| self.value(arg, from),
                            )),
                            span: expr.span,
                        };
                    }
                    Some(Meaning::Runa(
                        runa_name @ (RunaName::GetWindows
                        | RunaName::GetWindow
                        | RunaName::StageWindows),
                    )) => {
                        return OutlineValue::Windows {
                            query: match runa_name {
                                RunaName::GetWindows => "app",
                                RunaName::GetWindow => "window",
                                _ => "stage",
                            },
                            app: list_args.first().map(|arg| Box::new(self.value(arg, from))),
                            title: keyword("title"),
                            span: expr.span,
                        };
                    }
                    Some(Meaning::Runa(runa_name)) if runa_name.rollrook_call().is_some() => {
                        if let Some(call) = runa_name.rollrook_call() {
                            let list_bound =
                                RunaName::bound_arguments(call, list_args, list_keywords);
                            return OutlineValue::RollRook {
                                call,
                                list_args: call
                                    .params()
                                    .into_iter()
                                    .zip(list_bound)
                                    .filter_map(|((name, _), bound)| {
                                        bound.map(|arg| OutlineKeyword {
                                            name: name.to_string(),
                                            value: self.value(arg, from),
                                        })
                                    })
                                    .collect(),
                                span: expr.span,
                            };
                        }
                    }
                    Some(Meaning::Runa(RunaName::Async)) => {
                        return OutlineValue::Async {
                            call: self.async_call(list_args, list_keywords, expr.span, from),
                            span: expr.span,
                        };
                    }
                    Some(Meaning::Runa(runa_name)) if runa_name.is_timer() => {
                        return OutlineValue::Timer {
                            every: runa_name == RunaName::Every,
                            seconds: Box::new(list_args.first().map_or_else(
                                || self.empty_text(expr.span),
                                |arg| self.value(arg, from),
                            )),
                            call: self.async_call(
                                list_args.get(1..).unwrap_or(&[]),
                                list_keywords,
                                expr.span,
                                from,
                            ),
                            span: expr.span,
                        };
                    }
                    Some(Meaning::Task(id)) => {
                        return OutlineValue::Call {
                            call: self.call(
                                function,
                                Some(id),
                                list_args,
                                list_keywords,
                                expr.span,
                                from,
                            ),
                            span: expr.span,
                        };
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        OutlineValue::Expr {
            source: self.source(expr.span),
            list_refs: self.refs(expr, from),
            span: expr.span,
        }
    }

    fn fstring_text(
        &self,
        list_parts: &[FPart],
        text: &mut String,
        list_refs: &mut Vec<OutlineRef>,
        from: Option<FunctionId>,
    ) {
        for part in list_parts {
            match part {
                FPart::Text { text: piece } => {
                    text.push_str(&piece.replace('{', "{{").replace('}', "}}"))
                }
                FPart::Field {
                    value,
                    conversion,
                    spec,
                    ..
                } => {
                    text.push('{');
                    text.push_str(&self.source(value.span));
                    if let Some(conversion) = conversion {
                        text.push('!');
                        text.push(*conversion);
                    }
                    if let Some(list_spec) = spec {
                        text.push(':');
                        self.fstring_text(list_spec, text, list_refs, from);
                    }
                    text.push('}');
                    list_refs.extend(self.refs(value, from));
                }
            }
        }
    }

    /// The names an expression reads, each with the field or attribute after it, outside the
    /// comprehension variables it binds itself.
    fn refs(&self, expr: &Expr, from: Option<FunctionId>) -> Vec<OutlineRef> {
        let mut list_refs = Vec::new();
        self.collect_refs(expr, from, &mut list_refs);
        list_refs
    }

    fn collect_refs(&self, expr: &Expr, from: Option<FunctionId>, list_refs: &mut Vec<OutlineRef>) {
        match &expr.kind {
            ExprKind::Name { name } => list_refs.push(OutlineRef {
                module: None,
                name: name.clone(),
                field: None,
                span: expr.span,
            }),
            ExprKind::Attribute { value, attribute } => {
                if let Some(dotted) = Symbols::dotted(value) {
                    let mut list_names: Vec<&str> = dotted.split('.').collect();
                    if list_names.len() >= 2 {
                        let name = list_names.pop().unwrap_or_default().to_string();
                        list_refs.push(OutlineRef {
                            module: Some(list_names.join(".")),
                            name,
                            field: Some(attribute.name.clone()),
                            span: expr.span,
                        });
                    } else {
                        list_refs.push(OutlineRef {
                            module: None,
                            name: dotted,
                            field: Some(attribute.name.clone()),
                            span: expr.span,
                        });
                    }
                    return;
                }
                self.collect_refs(value, from, list_refs);
            }
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => {
                if let ExprKind::Attribute { value, .. } = &function.kind {
                    let is_named = matches!(
                        self.symbols.named(self.module, from, function),
                        Some(Meaning::Task(_) | Meaning::Runa(_) | Meaning::Global(_))
                    );
                    if !is_named || Symbols::dotted(value).is_none() {
                        self.collect_refs(value, from, list_refs);
                    }
                }
                for arg in list_args {
                    self.collect_refs(arg, from, list_refs);
                }
                for keyword in list_keywords {
                    self.collect_refs(&keyword.value, from, list_refs);
                }
            }
            ExprKind::ListComp {
                element,
                list_generators,
            }
            | ExprKind::Generator {
                element,
                list_generators,
            } => {
                let mut list_inner = Vec::new();
                self.collect_refs(element, from, &mut list_inner);
                let mut set_bound = std::collections::BTreeSet::new();
                for generator in list_generators {
                    self.collect_refs(&generator.iterable, from, list_refs);
                    Checker::collect_targets(&generator.target, &mut set_bound);
                    for condition in &generator.list_conditions {
                        self.collect_refs(condition, from, &mut list_inner);
                    }
                }
                list_refs.extend(
                    list_inner
                        .into_iter()
                        .filter(|reference| !set_bound.contains(&reference.name)),
                );
            }
            ExprKind::DictComp {
                key,
                value,
                list_generators,
            } => {
                let mut list_inner = Vec::new();
                self.collect_refs(key, from, &mut list_inner);
                self.collect_refs(value, from, &mut list_inner);
                let mut set_bound = std::collections::BTreeSet::new();
                for generator in list_generators {
                    self.collect_refs(&generator.iterable, from, list_refs);
                    Checker::collect_targets(&generator.target, &mut set_bound);
                    for condition in &generator.list_conditions {
                        self.collect_refs(condition, from, &mut list_inner);
                    }
                }
                list_refs.extend(
                    list_inner
                        .into_iter()
                        .filter(|reference| !set_bound.contains(&reference.name)),
                );
            }
            ExprKind::FString { list_parts } => {
                let mut text = String::new();
                self.fstring_text(list_parts, &mut text, list_refs, from);
            }
            _ => {
                for child in expr.children() {
                    self.collect_refs(child, from, list_refs);
                }
            }
        }
    }
}
