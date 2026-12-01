use runa_bin::Span;
use serde::Serialize;

/// A name as written, and where.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ident {
    /// The name.
    pub name: String,
    /// Where it is written.
    pub span: Span,
}

/// A module as parsed: its docstring, and its top-level declarations, what did not parse or is
/// refused at the top level left out.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Program {
    /// The module's docstring.
    pub docstring: Option<String>,
    /// The declarations, in the order written.
    #[serde(rename = "items")]
    pub list_items: Vec<Item>,
}

/// A top-level declaration of a module.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    /// `import …` or `from … import …`.
    Import(Import),
    /// A task: a `def` that is not a handler.
    Task(Box<Def>),
    /// A handler: a `def` decorated `@OnStart` … `@OnIdle`.
    Handler(Box<Handler>),
    /// A global constant: `NAME = value`, `NAME: T = value`.
    Global(Global),
    /// `Rule(text)` at the top level.
    Rule(Rule),
    /// `Start(task)`.
    Start(Start),
}

/// An import of a module, or of names from a module or package.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Import {
    /// How many dots come before the module's name: 0 for an absolute import.
    pub level: usize,
    /// The module's names, as `optimize`, `diagnose` of `optimize.diagnose`; empty for `from . import`.
    #[serde(rename = "path")]
    pub list_path: Vec<Ident>,
    /// Where the module's name, dots included, is written.
    pub module_span: Span,
    /// `import … as alias`.
    pub alias: Option<Ident>,
    /// The names a `from` import binds; `None` for `import`.
    #[serde(rename = "names")]
    pub list_names: Option<Vec<ImportName>>,
    /// The whole statement.
    pub span: Span,
}

/// A name a `from` import binds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportName {
    /// The name in the module imported from.
    pub name: Ident,
    /// `as alias`.
    pub alias: Option<Ident>,
}

/// A `def`: a task, an inner task, a handler's body or a block defer.
#[derive(Debug, Clone, Serialize)]
pub struct Def {
    /// The task's name.
    pub name: Ident,
    /// The decorators, in the order written.
    #[serde(rename = "decorators")]
    pub list_decorators: Vec<Expr>,
    /// The parameters.
    #[serde(rename = "params")]
    pub list_params: Vec<Param>,
    /// The return annotation.
    pub returns: Option<Expr>,
    /// The docstring opening the body.
    pub docstring: Option<String>,
    /// The body, docstring left out.
    #[serde(rename = "body")]
    pub list_body: Vec<Stmt>,
    /// The `def` line, decorators left out.
    pub span: Span,
    /// The whole definition, decorators and body included.
    pub full_span: Span,
}

/// A parameter of a task.
#[derive(Debug, Clone, Serialize)]
pub struct Param {
    /// Its name.
    pub name: Ident,
    /// Its annotation.
    pub annotation: Option<Expr>,
    /// Its default.
    pub default: Option<Expr>,
}

/// A handler: a top-level `def` decorated with an event.
#[derive(Debug, Clone, Serialize)]
pub struct Handler {
    /// The event, as the decorator names it.
    pub event: HandlerEvent,
    /// The pattern, a plain string, for the events that take one.
    pub pattern: Option<Expr>,
    /// The `when=` condition.
    pub condition: Option<Expr>,
    /// Where the decorator is written.
    pub decorator_span: Span,
    /// The `def`.
    pub def: Def,
}

/// What sets a handler off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HandlerEvent {
    /// `@OnStart`.
    Start,
    /// `@OnEdit("<glob>")`.
    Edit,
    /// `@OnCommand("<glob>")`.
    Command,
    /// `@OnPrompt`, `@OnPrompt("<glob>")`.
    Prompt,
    /// `@OnIdle`.
    Idle,
}

/// A global constant of a module.
#[derive(Debug, Clone, Serialize)]
pub struct Global {
    /// Its name.
    pub name: Ident,
    /// Its annotation.
    pub annotation: Option<Expr>,
    /// Its value, evaluated by the compiler.
    pub value: Expr,
    /// The whole assignment.
    pub span: Span,
}

/// `Rule(text)`.
#[derive(Debug, Clone, Serialize)]
pub struct Rule {
    /// The rule's text.
    pub text: Expr,
    /// The whole call.
    pub span: Span,
}

/// `Start(task)`.
#[derive(Debug, Clone, Serialize)]
pub struct Start {
    /// The task named.
    pub task: Ident,
    /// The whole call.
    pub span: Span,
}

/// A statement of a task's body.
#[derive(Debug, Clone, Serialize)]
pub struct Stmt {
    /// What it is.
    pub kind: StmtKind,
    /// Its first line, through the `:` of a block opener.
    pub span: Span,
}

/// What a statement is.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StmtKind {
    /// An expression evaluated for what it does: an agent turn, a call, a method.
    Expr {
        /// The expression.
        value: Expr,
    },
    /// `target = value`, `target: T = value`.
    Assign {
        /// The target: a name, an item, or a tuple of targets.
        target: Expr,
        /// The annotation.
        annotation: Option<Expr>,
        /// The value.
        value: Expr,
    },
    /// `name: T`, an annotation with no value.
    Declare {
        /// The name.
        target: Expr,
        /// The annotation.
        annotation: Expr,
    },
    /// `target op= value`.
    AugAssign {
        /// The target: a name or an item.
        target: Expr,
        /// The operator.
        op: BinOp,
        /// The value.
        value: Expr,
    },
    /// `if` with its `elif`s and its `else`.
    If {
        /// The `if` and each `elif`: its condition, body and line.
        #[serde(rename = "branches")]
        list_branches: Vec<Branch>,
        /// The `else`: its body and line.
        otherwise: Option<Block>,
    },
    /// `for target in iterable:`.
    For {
        /// The target: a name or a tuple of names.
        target: Expr,
        /// What is walked.
        iterable: Expr,
        /// The body.
        #[serde(rename = "body")]
        list_body: Vec<Stmt>,
    },
    /// `while condition:`.
    While {
        /// The condition, `MaxRounds(n)` as its first `and` operand included.
        condition: Expr,
        /// The body.
        #[serde(rename = "body")]
        list_body: Vec<Stmt>,
    },
    /// `break`.
    Break,
    /// `continue`.
    Continue,
    /// `pass`.
    Pass,
    /// `return [value]`.
    Return {
        /// The value.
        value: Option<Expr>,
    },
    /// `raise [value [from cause]]`.
    Raise {
        /// The failure raised; `None` to raise again the one an `except` caught.
        value: Option<Expr>,
        /// The cause.
        cause: Option<Expr>,
    },
    /// `try` with its `except`s, `else` and `finally`.
    Try {
        /// The body.
        #[serde(rename = "body")]
        list_body: Vec<Stmt>,
        /// The `except` clauses.
        #[serde(rename = "handlers")]
        list_handlers: Vec<ExceptClause>,
        /// The `else`.
        otherwise: Option<Block>,
        /// The `finally`.
        finally: Option<Block>,
    },
    /// A `def` in a task: an inner task or a `@Defer` block.
    Def(Box<Def>),
    /// An `import` in a task, refused.
    Import(Import),
}

/// An `if` or `elif`.
#[derive(Debug, Clone, Serialize)]
pub struct Branch {
    /// The condition.
    pub condition: Expr,
    /// The body.
    #[serde(rename = "body")]
    pub list_body: Vec<Stmt>,
    /// Its line.
    pub span: Span,
}

/// A block under an `else` or a `finally`.
#[derive(Debug, Clone, Serialize)]
pub struct Block {
    /// The body.
    #[serde(rename = "body")]
    pub list_body: Vec<Stmt>,
    /// The line of its keyword.
    pub span: Span,
}

/// An `except` clause.
#[derive(Debug, Clone, Serialize)]
pub struct ExceptClause {
    /// The kinds caught: a name or a tuple of names; `None` for a bare `except:`, refused.
    pub kinds: Option<Expr>,
    /// `as name`.
    pub name: Option<Ident>,
    /// The body.
    #[serde(rename = "body")]
    pub list_body: Vec<Stmt>,
    /// Its line.
    pub span: Span,
}

/// An expression, and where it is written.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// Where it is written.
    pub span: Span,
}

/// What an expression is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExprKind {
    /// A name.
    Name {
        /// The name.
        name: String,
    },
    /// `None`.
    None,
    /// `True` or `False`.
    Bool {
        /// The truth.
        value: bool,
    },
    /// An integer.
    Int {
        /// The integer.
        value: i64,
    },
    /// A float.
    Float {
        /// The number.
        value: f64,
    },
    /// A plain string, adjacent strings joined.
    Str {
        /// The text.
        value: String,
        /// Whether any part was triple-quoted.
        is_triple: bool,
    },
    /// An f-string, adjacent strings joined into it.
    FString {
        /// The parts.
        #[serde(rename = "parts")]
        list_parts: Vec<FPart>,
    },
    /// `...`, only in a `tuple[T, ...]` annotation.
    Ellipsis,
    /// `[a, b]`.
    List {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Expr>,
    },
    /// `(a, b)`, `a, b`.
    Tuple {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Expr>,
    },
    /// `{k: v}`.
    Dict {
        /// The entries.
        #[serde(rename = "entries")]
        list_entries: Vec<(Expr, Expr)>,
    },
    /// `-x`, `+x`, `not x`.
    Unary {
        /// The operator.
        op: UnOp,
        /// The operand.
        operand: Box<Expr>,
    },
    /// An arithmetic operator.
    Binary {
        /// The operator.
        op: BinOp,
        /// The left operand.
        left: Box<Expr>,
        /// The right operand.
        right: Box<Expr>,
    },
    /// `a and b`, `a or b`, flattened.
    BoolOp {
        /// Whether it is `and`; else `or`.
        is_and: bool,
        /// The operands.
        #[serde(rename = "operands")]
        list_operands: Vec<Expr>,
    },
    /// A chain of comparisons.
    Compare {
        /// The first operand.
        left: Box<Expr>,
        /// Each operator and the operand on its right.
        #[serde(rename = "comparisons")]
        list_comparisons: Vec<(CmpOp, Expr)>,
    },
    /// `then if test else otherwise`.
    IfExp {
        /// The condition.
        test: Box<Expr>,
        /// The value when it holds.
        then: Box<Expr>,
        /// The value when it does not.
        otherwise: Box<Expr>,
    },
    /// A call.
    Call {
        /// What is called.
        function: Box<Expr>,
        /// The positional arguments.
        #[serde(rename = "args")]
        list_args: Vec<Expr>,
        /// The keyword arguments.
        #[serde(rename = "keywords")]
        list_keywords: Vec<KeywordArg>,
    },
    /// `value.attribute`.
    Attribute {
        /// The value.
        value: Box<Expr>,
        /// The attribute.
        attribute: Ident,
    },
    /// `value[index]`.
    Subscript {
        /// The value.
        value: Box<Expr>,
        /// The index, a slice, or a tuple of them.
        index: Box<Expr>,
    },
    /// `lower:upper:step`, only as a subscript.
    Slice {
        /// The first index.
        lower: Option<Box<Expr>>,
        /// The index just past the last.
        upper: Option<Box<Expr>>,
        /// The step.
        step: Option<Box<Expr>>,
    },
    /// `[element for … in … if …]`.
    ListComp {
        /// The item kept.
        element: Box<Expr>,
        /// The `for` clauses.
        #[serde(rename = "generators")]
        list_generators: Vec<Comprehension>,
    },
    /// `{key: value for … in …}`.
    DictComp {
        /// The key kept.
        key: Box<Expr>,
        /// The value kept.
        value: Box<Expr>,
        /// The `for` clauses.
        #[serde(rename = "generators")]
        list_generators: Vec<Comprehension>,
    },
    /// `(element for … in …)`, allowed only as the sole argument of a few built-ins.
    Generator {
        /// The item kept.
        element: Box<Expr>,
        /// The `for` clauses.
        #[serde(rename = "generators")]
        list_generators: Vec<Comprehension>,
    },
    /// What did not parse, or what is refused, already reported.
    Error,
}

/// A part of an f-string.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FPart {
    /// Text kept as written.
    Text {
        /// The text.
        text: String,
    },
    /// A replacement field.
    Field {
        /// The value shown.
        value: Expr,
        /// `r`, `s` or `a` after `!`.
        conversion: Option<char>,
        /// The format spec.
        spec: Option<Vec<FPart>>,
        /// The whole field, braces included.
        span: Span,
    },
}

/// A keyword argument.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeywordArg {
    /// The parameter's name.
    pub name: Ident,
    /// The value.
    pub value: Expr,
}

/// A `for` clause of a comprehension.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Comprehension {
    /// The target.
    pub target: Expr,
    /// What is walked.
    pub iterable: Expr,
    /// The conditions.
    #[serde(rename = "conditions")]
    pub list_conditions: Vec<Expr>,
}

/// An operator of one operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnOp {
    /// `-`.
    Neg,
    /// `+`.
    Pos,
    /// `not`.
    Not,
}

/// An arithmetic operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BinOp {
    /// `+`.
    Add,
    /// `-`.
    Sub,
    /// `*`.
    Mul,
    /// `/`.
    Div,
    /// `//`.
    FloorDiv,
    /// `%`.
    Mod,
    /// `**`.
    Pow,
    /// `|`: a union of types in an annotation; Runa has no bitwise or.
    BitOr,
}

/// A comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CmpOp {
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `<`.
    Lt,
    /// `<=`.
    Le,
    /// `>`.
    Gt,
    /// `>=`.
    Ge,
    /// `in`.
    In,
    /// `not in`.
    NotIn,
    /// `is`.
    Is,
    /// `is not`.
    IsNot,
}

impl Import {
    /// The module's name as written, dots included: `..shared`, `optimize.diagnose`.
    pub fn module_text(&self) -> String {
        let names = self
            .list_path
            .iter()
            .map(|name| name.name.as_str())
            .collect::<Vec<_>>()
            .join(".");
        format!("{}{names}", ".".repeat(self.level))
    }
}

impl ImportName {
    /// The name the import binds: the alias when there is one.
    pub fn bound(&self) -> &Ident {
        self.alias.as_ref().unwrap_or(&self.name)
    }
}

impl Expr {
    /// The name this expression is, if it is a bare name.
    pub fn as_name(&self) -> Option<&str> {
        match &self.kind {
            ExprKind::Name { name } => Some(name),
            _ => None,
        }
    }

    /// The text of a plain string literal, if it is one.
    pub fn as_str(&self) -> Option<&str> {
        match &self.kind {
            ExprKind::Str { value, .. } => Some(value),
            _ => None,
        }
    }

    /// Call a function on this expression and every expression inside it, outermost first.
    pub fn visit<'e>(&'e self, visitor: &mut impl FnMut(&'e Expr)) {
        visitor(self);
        match &self.kind {
            ExprKind::Name { .. }
            | ExprKind::None
            | ExprKind::Bool { .. }
            | ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Str { .. }
            | ExprKind::Ellipsis
            | ExprKind::Error => {}
            ExprKind::FString { list_parts } => FPart::visit_all(list_parts, visitor),
            ExprKind::List { list_items } | ExprKind::Tuple { list_items } => {
                list_items.iter().for_each(|item| item.visit(visitor));
            }
            ExprKind::Dict { list_entries } => {
                for (key, value) in list_entries {
                    key.visit(visitor);
                    value.visit(visitor);
                }
            }
            ExprKind::Unary { operand, .. } => operand.visit(visitor),
            ExprKind::Binary { left, right, .. } => {
                left.visit(visitor);
                right.visit(visitor);
            }
            ExprKind::BoolOp { list_operands, .. } => {
                list_operands
                    .iter()
                    .for_each(|operand| operand.visit(visitor));
            }
            ExprKind::Compare {
                left,
                list_comparisons,
            } => {
                left.visit(visitor);
                list_comparisons
                    .iter()
                    .for_each(|(_, right)| right.visit(visitor));
            }
            ExprKind::IfExp {
                test,
                then,
                otherwise,
            } => {
                test.visit(visitor);
                then.visit(visitor);
                otherwise.visit(visitor);
            }
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => {
                function.visit(visitor);
                list_args.iter().for_each(|arg| arg.visit(visitor));
                list_keywords
                    .iter()
                    .for_each(|keyword| keyword.value.visit(visitor));
            }
            ExprKind::Attribute { value, .. } => value.visit(visitor),
            ExprKind::Subscript { value, index } => {
                value.visit(visitor);
                index.visit(visitor);
            }
            ExprKind::Slice { lower, upper, step } => {
                for bound in [lower, upper, step].into_iter().flatten() {
                    bound.visit(visitor);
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
                Comprehension::visit_all(list_generators, visitor);
                element.visit(visitor);
            }
            ExprKind::DictComp {
                key,
                value,
                list_generators,
            } => {
                Comprehension::visit_all(list_generators, visitor);
                key.visit(visitor);
                value.visit(visitor);
            }
        }
    }
}

impl Expr {
    /// The expressions directly inside this one, in the order Python evaluates them; a
    /// comprehension's are its iterables, targets, conditions and element.
    pub fn children(&self) -> Vec<&Expr> {
        let mut list_children: Vec<&Expr> = Vec::new();
        match &self.kind {
            ExprKind::Name { .. }
            | ExprKind::None
            | ExprKind::Bool { .. }
            | ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Str { .. }
            | ExprKind::Ellipsis
            | ExprKind::Error => {}
            ExprKind::FString { list_parts } => FPart::fields(list_parts, &mut list_children),
            ExprKind::List { list_items } | ExprKind::Tuple { list_items } => {
                list_children.extend(list_items);
            }
            ExprKind::Dict { list_entries } => {
                for (key, value) in list_entries {
                    list_children.push(key);
                    list_children.push(value);
                }
            }
            ExprKind::Unary { operand, .. } => list_children.push(operand),
            ExprKind::Binary { left, right, .. } => {
                list_children.push(left);
                list_children.push(right);
            }
            ExprKind::BoolOp { list_operands, .. } => list_children.extend(list_operands),
            ExprKind::Compare {
                left,
                list_comparisons,
            } => {
                list_children.push(left);
                list_children.extend(list_comparisons.iter().map(|(_, right)| right));
            }
            ExprKind::IfExp {
                test,
                then,
                otherwise,
            } => {
                list_children.push(test);
                list_children.push(then);
                list_children.push(otherwise);
            }
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => {
                list_children.push(function);
                list_children.extend(list_args);
                list_children.extend(list_keywords.iter().map(|keyword| &keyword.value));
            }
            ExprKind::Attribute { value, .. } => list_children.push(value),
            ExprKind::Subscript { value, index } => {
                list_children.push(value);
                list_children.push(index);
            }
            ExprKind::Slice { lower, upper, step } => {
                list_children.extend([lower, upper, step].into_iter().flatten().map(Box::as_ref));
            }
            ExprKind::ListComp {
                element,
                list_generators,
            }
            | ExprKind::Generator {
                element,
                list_generators,
            } => {
                for generator in list_generators {
                    list_children.push(&generator.iterable);
                    list_children.push(&generator.target);
                    list_children.extend(&generator.list_conditions);
                }
                list_children.push(element);
            }
            ExprKind::DictComp {
                key,
                value,
                list_generators,
            } => {
                for generator in list_generators {
                    list_children.push(&generator.iterable);
                    list_children.push(&generator.target);
                    list_children.extend(&generator.list_conditions);
                }
                list_children.push(key);
                list_children.push(value);
            }
        }
        list_children
    }
}

impl FPart {
    fn fields<'e>(list_parts: &'e [FPart], list_children: &mut Vec<&'e Expr>) {
        for part in list_parts {
            if let FPart::Field { value, spec, .. } = part {
                list_children.push(value);
                if let Some(list_spec) = spec {
                    FPart::fields(list_spec, list_children);
                }
            }
        }
    }

    fn visit_all<'e>(list_parts: &'e [FPart], visitor: &mut impl FnMut(&'e Expr)) {
        for part in list_parts {
            if let FPart::Field { value, spec, .. } = part {
                value.visit(visitor);
                if let Some(list_spec) = spec {
                    FPart::visit_all(list_spec, visitor);
                }
            }
        }
    }
}

impl Comprehension {
    fn visit_all<'e>(list_generators: &'e [Comprehension], visitor: &mut impl FnMut(&'e Expr)) {
        for generator in list_generators {
            generator.iterable.visit(visitor);
            generator.target.visit(visitor);
            generator
                .list_conditions
                .iter()
                .for_each(|condition| condition.visit(visitor));
        }
    }
}

impl Stmt {
    /// Whether the run never goes on past this statement to the next: `return`, `raise`, `break`,
    /// `continue`, or a call of `Fail`.
    pub fn is_terminal(&self) -> bool {
        match &self.kind {
            StmtKind::Return { .. }
            | StmtKind::Raise { .. }
            | StmtKind::Break
            | StmtKind::Continue => true,
            StmtKind::Expr { value } => value.is_fail_call(),
            _ => false,
        }
    }
}

impl Expr {
    /// Whether this expression is a call of `Fail` by its bare name.
    pub fn is_fail_call(&self) -> bool {
        match &self.kind {
            ExprKind::Call { function, .. } => function.as_name() == Some("Fail"),
            _ => false,
        }
    }
}
