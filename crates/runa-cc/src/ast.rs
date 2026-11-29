use runa_bin::{AskForm, Event, Span};
use serde::Serialize;

/// A parsed program: its top-level statements in the order written.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Program {
    /// The top-level statements.
    #[serde(rename = "items")]
    pub list_items: Vec<Item>,
}

/// A top-level statement.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    /// `rule <text>`.
    Rule(Rule),
    /// `on <event> [<pattern>] [if <condition>]` and its body.
    Handler(Box<Handler>),
    /// `task <name>` and its body.
    Task(Box<Task>),
    /// `start <name>`.
    Start(StartItem),
    /// `let <name> = <text or list>`.
    Global(Global),
    /// `import <module> [as <name>]` or `from <module> import <name> [as <name>], ...`.
    Import(Import),
}

/// A name as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ident {
    /// The name.
    pub name: String,
    /// Where it is written.
    pub span: Span,
}

/// A text literal: plain pieces and references, filled in as the program runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Text {
    /// The pieces, in order; escapes are already resolved.
    #[serde(rename = "parts")]
    pub list_parts: Vec<TextPart>,
    /// The literal as written, quotes included.
    pub span: Span,
}

/// A piece of a text literal.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TextPart {
    /// Text kept as written.
    Literal {
        /// The text.
        text: String,
    },
    /// `{name}` or `{name.field}`.
    Reference(Reference),
}

/// A reference to a variable or a global, or to one of its fields; or, after a module's name, to a
/// global of that module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reference {
    /// The names before the last two, as in `{a.b.g}`: the module a global is read from. Empty for
    /// `{name}` and `{name.field}`, whose first name may itself be a module's (`{diag.threshold}`).
    #[serde(rename = "qualifier", skip_serializing_if = "Vec::is_empty")]
    pub list_qualifier: Vec<Ident>,
    /// The name.
    pub name: Ident,
    /// The field, if one is named.
    pub field: Option<Ident>,
    /// The reference as written, braces included inside text.
    pub span: Span,
}

/// `rule <text>`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rule {
    /// The rule.
    pub text: Text,
    /// The statement as written.
    pub span: Span,
}

/// A handler.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Handler {
    /// The event.
    pub event: Event,
    /// Where the event is written.
    pub event_span: Span,
    /// The pattern, for `edit`, `command` and `prompt`.
    pub pattern: Option<Text>,
    /// The condition after `if`.
    pub condition: Option<Condition>,
    /// The body.
    pub body: Block,
    /// The `on` line as written.
    pub span: Span,
    /// The handler as written, body included.
    pub full_span: Span,
}

/// A task.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Task {
    /// The task's name.
    pub name: Ident,
    /// The task's parameters, in order; empty for a task written without parentheses.
    #[serde(rename = "params")]
    pub list_params: Vec<Ident>,
    /// The rules written at the first level of its body.
    #[serde(rename = "rules")]
    pub list_rules: Vec<Rule>,
    /// The tasks written at the first level of its body.
    #[serde(rename = "tasks")]
    pub list_tasks: Vec<Task>,
    /// The statements of its body, without its rules and tasks.
    pub body: Block,
    /// The `task` line as written.
    pub span: Span,
    /// The task as written, body included.
    pub full_span: Span,
}

/// `start <name>`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StartItem {
    /// The task named.
    pub task: Ident,
    /// The statement as written.
    pub span: Span,
}

/// An import: `import <module> [as <name>]`, or `from <module> import <name> [as <name>], ...`
/// with the module relative to the importing one's package after one or more dots.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Import {
    /// How many dots begin the module: 0 for an absolute import, 1 for the importing module's own
    /// package, and one more for each package up.
    pub level: usize,
    /// The module's names after the dots, as written; empty for `from . import`.
    #[serde(rename = "path")]
    pub list_path: Vec<Ident>,
    /// The names a `from` import binds; `None` for `import`.
    #[serde(rename = "names")]
    pub list_names: Option<Vec<ImportName>>,
    /// The name `import <module> as <name>` binds the module by.
    pub alias: Option<Ident>,
    /// The module as written, dots included.
    pub module_span: Span,
    /// The statement as written.
    pub span: Span,
}

/// A name a `from` import binds: a task, a global or a module, and the name it is bound by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportName {
    /// The name in the module imported from.
    pub name: Ident,
    /// The name it is bound by, after `as`.
    pub alias: Option<Ident>,
}

/// `let <name> = <text or list>` at the top level.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Global {
    /// The global's name.
    pub name: Ident,
    /// Its value: a text or a list literal.
    pub value: Value,
    /// The statement as written.
    pub span: Span,
}

/// A block: the statements indented under the line that opens it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Block {
    /// The statements, in order.
    pub list_statements: Vec<Statement>,
}

/// A statement in a block.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Statement {
    /// What the statement is.
    #[serde(flatten)]
    pub kind: StatementKind,
    /// The statement's line as written; for a block opener, without its body.
    pub span: Span,
}

/// What a statement in a block is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StatementKind {
    /// `do <text>`.
    Do {
        /// The step.
        text: Text,
    },
    /// `let <name> = <value>`.
    Let {
        /// The variable.
        name: Ident,
        /// The value; `null` when it did not parse.
        value: Option<Value>,
    },
    /// `if`, its `elif`s and its `else`.
    If {
        /// The `if` and each `elif`, in order.
        #[serde(rename = "branches")]
        list_branches: Vec<Branch>,
        /// The `else`, if there is one.
        #[serde(rename = "else")]
        otherwise: Option<ElseBranch>,
    },
    /// `for <name> in <value>`.
    For {
        /// The variable each item is kept in.
        name: Ident,
        /// The list walked.
        iterable: Value,
        /// The body.
        body: Block,
    },
    /// `while <condition> [max <n>]`.
    While {
        /// The condition.
        condition: Condition,
        /// The most rounds, as written.
        max: Option<LoopLimit>,
        /// The body.
        body: Block,
    },
    /// `run <name>[(<args>)]`.
    Run(Call),
    /// `async run <name>[(<args>)]`.
    Async(Call),
    /// `wait [<name> ...]`.
    Wait {
        /// The jobs named; empty for every job the task started.
        #[serde(rename = "names")]
        list_names: Vec<Ident>,
    },
    /// `break`.
    Break,
    /// `continue`.
    Continue,
    /// `warn <text>`.
    Warn {
        /// The warning.
        text: Text,
    },
    /// `fail <text>`.
    Fail {
        /// Why.
        reason: Text,
    },
    /// `return [<value>]`.
    Return {
        /// The result, if one is given.
        value: Option<Value>,
    },
    /// `defer do`, `defer run`, or `defer` and a block.
    Defer {
        /// What the defer runs: for `defer do` and `defer run`, that one statement.
        body: Block,
        /// Whether it was written on the `defer` line.
        is_inline: bool,
    },
}

/// `if <condition>` or `elif <condition>`, and its body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Branch {
    /// The condition.
    pub condition: Condition,
    /// The body.
    pub body: Block,
    /// The `if` or `elif` line as written.
    pub span: Span,
}

/// `else` and its body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElseBranch {
    /// The body.
    pub body: Block,
    /// The `else` line as written.
    pub span: Span,
}

/// `max <n>` after a `while`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LoopLimit {
    /// The number.
    pub count: u32,
    /// Where it is written.
    pub span: Span,
}

/// A value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Value {
    /// A text literal.
    Text(Text),
    /// `[<text>, ...]`.
    List {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Text>,
        /// The literal as written.
        span: Span,
    },
    /// `<name>` or `<name>.<field>`.
    Ref(Reference),
    /// `ask [list | text] <text>`.
    Ask {
        /// What answer it takes.
        form: AskForm,
        /// The question.
        question: Text,
        /// The value as written.
        span: Span,
    },
    /// `sh <text>`.
    Sh {
        /// The command.
        command: Text,
        /// The value as written.
        span: Span,
    },
    /// `run <name>[(<args>)]`, as the value of a `let`: what the task returns.
    Run(Call),
    /// `async run <name>[(<args>)]`, as the value of a `let`: the job.
    Async(Call),
}

/// A call of a task: its name and the arguments given to its parameters.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Call {
    /// The names before the task's, as in `run a.b.t`: the module the task is of; empty for a task
    /// of the calling module's own or one it imports by name.
    #[serde(rename = "qualifier", skip_serializing_if = "Vec::is_empty")]
    pub list_qualifier: Vec<Ident>,
    /// The task named.
    pub task: Ident,
    /// The arguments, in order.
    #[serde(rename = "args")]
    pub list_args: Vec<Value>,
    /// The call as written, from the task's name to the closing parenthesis.
    pub span: Span,
}

/// A condition: what `if`, `elif`, `while` and a handler's `if` test.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Condition {
    /// `<a> or <b> ...`.
    Or {
        /// The operands, two or more.
        #[serde(rename = "operands")]
        list_operands: Vec<Condition>,
        /// The condition as written.
        span: Span,
    },
    /// `<a> and <b> ...`.
    And {
        /// The operands, two or more.
        #[serde(rename = "operands")]
        list_operands: Vec<Condition>,
        /// The condition as written.
        span: Span,
    },
    /// `not <a>`.
    Not {
        /// The operand.
        operand: Box<Condition>,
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
        value: Value,
    },
    /// `<value> is empty`.
    Empty {
        /// The value.
        value: Value,
        /// The condition as written.
        span: Span,
    },
    /// `<value> == <text>`, `<value> != <text>` or `<value> contains <text>`.
    Compare {
        /// The comparison.
        op: CompareOp,
        /// The value.
        value: Value,
        /// The text compared with.
        text: Text,
        /// The condition as written.
        span: Span,
    },
}

/// A comparison of a value's text with a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    /// `==`.
    Equals,
    /// `!=`.
    NotEquals,
    /// `contains`.
    Contains,
}

impl LoopLimit {
    /// The rounds a `while` with no `max` runs at most.
    pub const LOOP_LIMIT_DEFAULT: u32 = 100;
}

impl Value {
    /// The value as written.
    pub fn span(&self) -> Span {
        match self {
            Value::Text(text) => text.span,
            Value::Ref(reference) => reference.span,
            Value::Run(call) | Value::Async(call) => call.span,
            Value::List { span, .. } | Value::Ask { span, .. } | Value::Sh { span, .. } => *span,
        }
    }
}

impl Condition {
    /// The condition as written.
    pub fn span(&self) -> Span {
        match self {
            Condition::Value { value } => value.span(),
            Condition::Or { span, .. }
            | Condition::And { span, .. }
            | Condition::Not { span, .. }
            | Condition::Literal { span, .. }
            | Condition::Empty { span, .. }
            | Condition::Compare { span, .. } => *span,
        }
    }
}

impl Text {
    /// The references the text holds, in order.
    pub fn references(&self) -> impl Iterator<Item = &Reference> {
        self.list_parts.iter().filter_map(|part| match part {
            TextPart::Reference(reference) => Some(reference),
            TextPart::Literal { .. } => None,
        })
    }

    /// The text with its references written back as `{name}`, for a pattern or a global that
    /// takes none.
    pub fn plain(&self) -> String {
        self.list_parts
            .iter()
            .map(|part| match part {
                TextPart::Literal { text } => text.clone(),
                TextPart::Reference(reference) => format!("{{{}}}", reference.written()),
            })
            .collect()
    }
}

impl Import {
    /// The module as written: its dots, then its names joined by `.`.
    pub fn module_text(&self) -> String {
        let list_names: Vec<&str> = self
            .list_path
            .iter()
            .map(|name| name.name.as_str())
            .collect();
        format!("{}{}", ".".repeat(self.level), list_names.join("."))
    }
}

impl ImportName {
    /// The name it is bound by: its alias, else its own.
    pub fn bound(&self) -> &Ident {
        self.alias.as_ref().unwrap_or(&self.name)
    }
}

impl Call {
    /// The task as written, after its module's names when it has them.
    pub fn written(&self) -> String {
        self.list_qualifier
            .iter()
            .chain(std::iter::once(&self.task))
            .map(|name| name.name.as_str())
            .collect::<Vec<_>>()
            .join(".")
    }
}

impl Reference {
    /// A reference from its names as written, `a.b.c` and so on: one is a name, two a name and its
    /// field (or a module's name and its global), more the names of a module and its global's.
    /// `None` for no names.
    pub fn from_names(mut list_names: Vec<Ident>, span: Span) -> Option<Reference> {
        if list_names.len() > 2 {
            let name = list_names.pop()?;
            return Some(Reference {
                list_qualifier: list_names,
                name,
                field: None,
                span,
            });
        }
        let mut names = list_names.into_iter();
        let name = names.next()?;
        Some(Reference {
            list_qualifier: Vec::new(),
            name,
            field: names.next(),
            span,
        })
    }

    /// The reference as written, without braces.
    pub fn written(&self) -> String {
        self.list_qualifier
            .iter()
            .chain(std::iter::once(&self.name))
            .chain(self.field.as_ref())
            .map(|name| name.name.as_str())
            .collect::<Vec<_>>()
            .join(".")
    }
}

impl Block {
    /// Whether the block holds no statement.
    pub fn is_empty(&self) -> bool {
        self.list_statements.is_empty()
    }
}
