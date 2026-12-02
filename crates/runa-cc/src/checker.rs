use crate::ast::{
    BinOp, CmpOp, Comprehension, Def, ExceptClause, Expr, ExprKind, FPart, HandlerEvent, Item,
    KeywordArg, Stmt, StmtKind, UnOp,
};
use crate::diagnostic::{Code, Diagnostic};
use crate::modules::ModuleId;
use crate::names::{ImplicitName, RunaName, TypingName};
use crate::parser::Parser;
use crate::symbols::{Meaning, Symbols};
use crate::types::{Lit, Ty};
use runa_bin::{Builtin, Constant, FailureKind, FunctionId, RollRookCall, Span};
use std::collections::{BTreeMap, BTreeSet};

/// Checks that the tasks, handlers, rules and `Start` of one module hold together: names, types,
/// flow, and every part of Python Runa refuses, reporting each fault into the module's diagnostics.
pub struct Checker<'s, 'u> {
    symbols: &'s Symbols<'u>,
    module: ModuleId,
    list_diagnostics: &'s mut Vec<Diagnostic>,
    quiet_depth: usize,
}

/// Whether a variable has been set on the paths that reach a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Assigned {
    /// On every path.
    Yes,
    /// On some paths: set at the line given.
    Maybe(usize),
    /// On none yet.
    No,
    /// It was a `for` loop's variable, and the loop, at the line given, has ended.
    LoopEnded(usize),
}

/// What the checker knows of a local variable at a place.
#[derive(Debug, Clone, PartialEq)]
struct VarState {
    ty: Ty,
    assigned: Assigned,
}

/// What the checker knows at a place in a task: each local's state, and whether the place can be
/// reached at all.
#[derive(Debug, Clone, PartialEq)]
struct Flow {
    map_vars: BTreeMap<String, VarState>,
    is_reachable: bool,
}

/// Why an expression must be computed at once, with no step: where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pure {
    /// Anywhere a step may stand.
    No,
    /// Inside an f-string's braces.
    FString,
    /// Inside a comprehension, where `Async` may still stand.
    Comprehension,
    /// A global's value, a parameter's default, or a handler's pattern.
    Constant,
    /// A handler's `when=`, where an agent turn may stand but no task call.
    When,
}

/// The function being checked: what kind it is and what it declares.
struct FunctionContext {
    id: Option<FunctionId>,
    is_handler: bool,
    set_locals: BTreeSet<String>,
    map_declared: BTreeMap<String, Ty>,
    returns: Option<Ty>,
    list_comprehension_scopes: Vec<BTreeMap<String, Ty>>,
    loop_depth: usize,
    defer_depth: usize,
    defer_loop_base: usize,
    finally_depth: usize,
    except_depth: usize,
    defer_try_depth: usize,
    set_reported_unset: BTreeSet<String>,
    list_returned: Vec<Ty>,
    map_assigned: BTreeMap<String, Ty>,
    nesting: usize,
}

impl Flow {
    fn new() -> Flow {
        Flow {
            map_vars: BTreeMap::new(),
            is_reachable: true,
        }
    }

    fn unreachable(&self) -> Flow {
        Flow {
            map_vars: self.map_vars.clone(),
            is_reachable: false,
        }
    }

    /// The state where two paths meet.
    fn merge(&self, other: &Flow) -> Flow {
        if !self.is_reachable {
            return other.clone();
        }
        if !other.is_reachable {
            return self.clone();
        }
        let mut map_vars = BTreeMap::new();
        let set_names: BTreeSet<&String> =
            self.map_vars.keys().chain(other.map_vars.keys()).collect();
        for name in set_names {
            let left = self.map_vars.get(name);
            let right = other.map_vars.get(name);
            let state = match (left, right) {
                (Some(left), Some(right)) => VarState {
                    ty: Ty::union(vec![left.ty.clone(), right.ty.clone()]),
                    assigned: Self::merge_assigned(left.assigned, right.assigned),
                },
                (Some(one), None) | (None, Some(one)) => VarState {
                    ty: one.ty.clone(),
                    assigned: Self::merge_assigned(one.assigned, Assigned::No),
                },
                (None, None) => continue,
            };
            map_vars.insert(name.clone(), state);
        }
        Flow {
            map_vars,
            is_reachable: true,
        }
    }

    fn merge_assigned(left: Assigned, right: Assigned) -> Assigned {
        match (left, right) {
            (Assigned::Yes, Assigned::Yes) => Assigned::Yes,
            (Assigned::LoopEnded(line), _) | (_, Assigned::LoopEnded(line)) => {
                Assigned::LoopEnded(line)
            }
            (Assigned::Maybe(line), _) | (_, Assigned::Maybe(line)) => Assigned::Maybe(line),
            (Assigned::Yes, Assigned::No) | (Assigned::No, Assigned::Yes) => Assigned::Maybe(0),
            (Assigned::No, Assigned::No) => Assigned::No,
        }
    }

    fn assign(&mut self, name: &str, ty: Ty) {
        self.map_vars.insert(
            name.to_string(),
            VarState {
                ty,
                assigned: Assigned::Yes,
            },
        );
    }

    fn narrow(&mut self, name: &str, ty: Ty) {
        if let Some(state) = self.map_vars.get_mut(name) {
            state.ty = ty;
        }
    }
}

impl<'s, 'u> Checker<'s, 'u> {
    /// The methods of `str`.
    pub const CHECKER_STR_METHODS: [&'static str; 19] = [
        "split",
        "rsplit",
        "splitlines",
        "join",
        "strip",
        "lstrip",
        "rstrip",
        "lower",
        "upper",
        "title",
        "startswith",
        "endswith",
        "replace",
        "find",
        "count",
        "format",
        "removeprefix",
        "removesuffix",
        "isdigit",
    ];
    /// The methods of `list`.
    pub const CHECKER_LIST_METHODS: [&'static str; 11] = [
        "append", "extend", "insert", "pop", "remove", "index", "count", "copy", "sort", "reverse",
        "clear",
    ];
    /// The methods of `dict`.
    pub const CHECKER_DICT_METHODS: [&'static str; 9] = [
        "get",
        "keys",
        "values",
        "items",
        "pop",
        "update",
        "setdefault",
        "copy",
        "clear",
    ];
    const CHECKER_MUTATING_METHODS: [&'static str; 10] = [
        "append",
        "extend",
        "insert",
        "pop",
        "remove",
        "sort",
        "reverse",
        "clear",
        "update",
        "setdefault",
    ];
    /// The calls a generator expression may be the sole argument of.
    const CHECKER_GENERATOR_CALLS: [&'static str; 10] = [
        "any", "all", "sum", "min", "max", "sorted", "list", "tuple", "dict", "join",
    ];
    /// The most rounds `MaxRounds` allows.
    pub const CHECKER_MAX_ROUNDS: i64 = 10_000;

    /// A checker of one module of a program.
    pub fn new(
        symbols: &'s Symbols<'u>,
        module: ModuleId,
        list_diagnostics: &'s mut Vec<Diagnostic>,
    ) -> Checker<'s, 'u> {
        Checker {
            symbols,
            module,
            list_diagnostics,
            quiet_depth: 0,
        }
    }

    /// Check the module, reporting every fault.
    pub fn check(&mut self) {
        let module = self.symbols.module(self.module);
        let mut start_count = 0;
        for item in &module.program.list_items {
            match item {
                Item::Start(start) => {
                    start_count += 1;
                    if start_count > 1 {
                        self.report(
                            Diagnostic::new(
                                Code::DuplicateStart,
                                start.span,
                                "a program has one Start",
                            )
                            .with_note("keep the first and delete this one"),
                        );
                    }
                    self.check_runa_callee(start.span, "Start");
                    if !module.is_entry {
                        self.report(
                            Diagnostic::new(
                                Code::StartOutsideEntry,
                                start.span,
                                "Start stands only in the entry module",
                            )
                            .with_note(
                                "a module other than the entry declares tasks for others to call",
                            ),
                        );
                    } else if self
                        .symbols
                        .table()
                        .top_level(self.module, &start.task.name)
                        .is_none()
                    {
                        let note = if self.symbols.handlers().iter().any(|handler| {
                            handler.module == self.module
                                && handler.handler.def.name.name == start.task.name
                        }) {
                            format!("{} is a handler, which an event runs", start.task.name)
                        } else {
                            "Start names a task defined at the top level of this module".to_string()
                        };
                        self.report(
                            Diagnostic::new(
                                Code::UnknownStartTask,
                                start.task.span,
                                format!("no top-level task named {} here", start.task.name),
                            )
                            .with_note(note),
                        );
                    }
                }
                Item::Rule(rule) => {
                    self.check_runa_callee(rule.span, "Rule");
                    let mut context = self.empty_context(None);
                    let mut flow = Flow::new();
                    let ty = self.expr(&rule.text, &mut context, &mut flow, Pure::Constant);
                    self.expect_text(&rule.text, &ty);
                }
                Item::Handler(handler) => self.check_handler(handler),
                Item::Global(global) => {
                    if let Some(annotation) = &global.annotation {
                        let mut context = self.empty_context(None);
                        let declared = self.annotation(annotation, &mut context);
                        self.quiet_depth += 1;
                        let ty = self.expr(
                            &global.value,
                            &mut context,
                            &mut Flow::new(),
                            Pure::Constant,
                        );
                        self.quiet_depth -= 1;
                        if !ty.fits(&declared) {
                            self.mismatch(global.value.span, &ty, &declared, "this global");
                        }
                    }
                    self.check_binding_name(&global.name.name, global.name.span, true);
                }
                Item::Task(_) | Item::Import(_) => {}
            }
        }
        let list_entries: Vec<(FunctionId, &'u Def)> = self
            .symbols
            .table()
            .entries_of(self.module)
            .map(|entry| (entry.id, entry.task))
            .collect();
        for (id, def) in list_entries {
            self.check_function(def, Some(id), false, None);
        }
    }

    /// The type an annotation of a module spells, reporting nothing.
    pub fn annotation_type(symbols: &'s Symbols<'u>, module: ModuleId, annotation: &Expr) -> Ty {
        let mut list_unused = Vec::new();
        let mut checker = Checker::new(symbols, module, &mut list_unused);
        checker.quiet_depth = 1;
        let mut quiet = checker.empty_context(None);
        checker.annotation(annotation, &mut quiet)
    }

    /// The final type of each local of a task, as an editor shows it.
    pub fn infer_locals(
        symbols: &'s Symbols<'u>,
        module: ModuleId,
        id: FunctionId,
        def: &Def,
    ) -> Vec<(String, Ty)> {
        let mut list_unused = Vec::new();
        let mut checker = Checker::new(symbols, module, &mut list_unused);
        checker.quiet_depth = 1;
        checker
            .check_function(def, Some(id), false, None)
            .into_iter()
            .collect()
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        if self.quiet_depth == 0 {
            self.list_diagnostics.push(diagnostic);
        }
    }

    fn empty_context(&self, id: Option<FunctionId>) -> FunctionContext {
        FunctionContext {
            id,
            is_handler: false,
            set_locals: BTreeSet::new(),
            map_declared: BTreeMap::new(),
            returns: None,
            list_comprehension_scopes: Vec::new(),
            loop_depth: 0,
            defer_depth: 0,
            defer_loop_base: 0,
            finally_depth: 0,
            except_depth: 0,
            defer_try_depth: 0,
            set_reported_unset: BTreeSet::new(),
            list_returned: Vec::new(),
            map_assigned: BTreeMap::new(),
            nesting: 0,
        }
    }

    /// Report a Runa name used at the top level that this module does not import.
    fn check_runa_callee(&mut self, span: Span, name: &str) {
        let is_imported = self
            .symbols
            .module(self.module)
            .map_runa
            .values()
            .any(|binding| {
                matches!(binding, crate::modules::RunaBinding::Name(runa_name) if runa_name.as_str() == name)
                    || matches!(binding, crate::modules::RunaBinding::RunaModule)
            });
        if !is_imported {
            self.report(
                Diagnostic::new(
                    Code::UnknownName,
                    span,
                    format!("{name} is not imported here"),
                )
                .with_note(format!(
                    "add it to from runa import …: from runa import {name}"
                )),
            );
        }
    }

    fn check_handler(&mut self, handler: &'u crate::ast::Handler) {
        let decorator_name = Parser::PARSER_HANDLER_DECORATORS
            .iter()
            .find(|(_, event)| *event == handler.event)
            .map_or("OnStart", |(name, _)| *name);
        self.check_runa_callee(handler.decorator_span, decorator_name);
        let needs_pattern = matches!(handler.event, HandlerEvent::Edit | HandlerEvent::Command);
        let takes_pattern = needs_pattern || handler.event == HandlerEvent::Prompt;
        match &handler.pattern {
            Some(pattern) if !takes_pattern => self.report(
                Diagnostic::new(
                    Code::PatternNotTaken,
                    pattern.span,
                    format!("@{decorator_name} takes no pattern"),
                )
                .with_note("only @OnEdit, @OnCommand and @OnPrompt take a pattern"),
            ),
            Some(pattern) if pattern.as_str().is_none() => self.report(
                Diagnostic::new(
                    Code::ReferenceInPattern,
                    pattern.span,
                    "a handler's pattern is a plain string",
                )
                .with_note("write the glob as it is: @OnEdit(\"src/**\")"),
            ),
            None if needs_pattern => self.report(
                Diagnostic::new(
                    Code::PatternNotTaken,
                    handler.decorator_span,
                    format!("@{decorator_name} needs a pattern"),
                )
                .with_note(format!("write @{decorator_name}(\"**\") for every one")),
            ),
            _ => {}
        }
        if !handler.def.list_params.is_empty() {
            self.report(
                Diagnostic::new(
                    Code::ParameterForm,
                    handler.def.span,
                    "a handler takes no parameters",
                )
                .with_note("it reads what set it off as subject"),
            );
        }
        let returns = self.check_function(&handler.def, None, true, handler.condition.as_ref());
        drop(returns);
    }

    /// The names a task binds anywhere in its body: its assignment and `for` targets and `except …
    /// as` names, not inside inner tasks or block defers.
    pub fn collect_locals(list_body: &[Stmt], set_locals: &mut BTreeSet<String>) {
        for statement in list_body {
            match &statement.kind {
                StmtKind::Assign { target, .. }
                | StmtKind::AugAssign { target, .. }
                | StmtKind::Declare { target, .. } => Self::collect_targets(target, set_locals),
                StmtKind::For {
                    target, list_body, ..
                } => {
                    Self::collect_targets(target, set_locals);
                    Self::collect_locals(list_body, set_locals);
                }
                StmtKind::While { list_body, .. } => Self::collect_locals(list_body, set_locals),
                StmtKind::If {
                    list_branches,
                    otherwise,
                } => {
                    for branch in list_branches {
                        Self::collect_locals(&branch.list_body, set_locals);
                    }
                    if let Some(block) = otherwise {
                        Self::collect_locals(&block.list_body, set_locals);
                    }
                }
                StmtKind::Try {
                    list_body,
                    list_handlers,
                    otherwise,
                    finally,
                } => {
                    Self::collect_locals(list_body, set_locals);
                    for clause in list_handlers {
                        if let Some(name) = &clause.name {
                            set_locals.insert(name.name.clone());
                        }
                        Self::collect_locals(&clause.list_body, set_locals);
                    }
                    for block in [otherwise, finally].into_iter().flatten() {
                        Self::collect_locals(&block.list_body, set_locals);
                    }
                }
                StmtKind::Expr { .. }
                | StmtKind::Break
                | StmtKind::Continue
                | StmtKind::Pass
                | StmtKind::Return { .. }
                | StmtKind::Raise { .. }
                | StmtKind::Def(_)
                | StmtKind::Import(_) => {}
            }
        }
    }

    /// The names an assignment target binds.
    pub fn collect_targets(target: &Expr, set_locals: &mut BTreeSet<String>) {
        match &target.kind {
            ExprKind::Name { name } => {
                set_locals.insert(name.clone());
            }
            ExprKind::Tuple { list_items } | ExprKind::List { list_items } => {
                for item in list_items {
                    Self::collect_targets(item, set_locals);
                }
            }
            _ => {}
        }
    }

    /// Check a task or a handler. Returns the final type of each local.
    fn check_function(
        &mut self,
        def: &Def,
        id: Option<FunctionId>,
        is_handler: bool,
        condition: Option<&Expr>,
    ) -> BTreeMap<String, Ty> {
        let mut context = self.empty_context(id);
        context.is_handler = is_handler;
        let mut flow = Flow::new();
        let mut set_params: BTreeSet<String> = BTreeSet::new();
        for param in &def.list_params {
            if !set_params.insert(param.name.name.clone()) {
                self.report(
                    Diagnostic::new(
                        Code::DuplicateParameter,
                        param.name.span,
                        format!("{} is a parameter twice", param.name.name),
                    )
                    .with_note("give each parameter its own name"),
                );
            }
            self.check_binding_name(&param.name.name, param.name.span, false);
            let declared = param.annotation.as_ref().map_or(Ty::Any, |annotation| {
                self.annotation(annotation, &mut context)
            });
            if let Some(default) = &param.default {
                self.check_default(default, &declared, &mut context);
            }
            if param.annotation.is_some() {
                context
                    .map_declared
                    .insert(param.name.name.clone(), declared.clone());
            }
            flow.assign(&param.name.name, declared);
        }
        context.set_locals = set_params;
        Self::collect_locals(&def.list_body, &mut context.set_locals);
        for name in context.set_locals.clone() {
            flow.map_vars.entry(name).or_insert(VarState {
                ty: Ty::Never,
                assigned: Assigned::No,
            });
        }
        context.returns = def
            .returns
            .as_ref()
            .map(|annotation| self.annotation(annotation, &mut context));
        if let Some(condition) = condition {
            self.condition(condition, &mut context, &mut flow, Pure::When);
        }
        self.check_task_head(def, &mut context);
        self.block(&def.list_body, &mut context, &mut flow);
        if let Some(returns) = &context.returns {
            if flow.is_reachable && !Ty::None.fits(returns) {
                self.report(
                    Diagnostic::new(
                        Code::TypeMismatch,
                        def.span,
                        format!(
                            "{} can end without returning a {}",
                            def.name.name,
                            returns.display()
                        ),
                    )
                    .with_note("return a value on every path, or annotate the return as Optional"),
                );
            }
        }
        let mut map_types: BTreeMap<String, Ty> = context.map_assigned.clone();
        for (name, state) in flow.map_vars {
            if context.set_locals.contains(&name) && !map_types.contains_key(&name) {
                map_types.insert(name, state.ty);
            }
        }
        for param in &def.list_params {
            let declared = context
                .map_declared
                .get(&param.name.name)
                .cloned()
                .unwrap_or(Ty::Any);
            map_types.insert(param.name.name.clone(), declared);
        }
        map_types
            .into_iter()
            .map(|(name, ty)| {
                if ty == Ty::Never {
                    (name, Ty::Any)
                } else {
                    (name, ty)
                }
            })
            .collect()
    }

    /// Check the order of a task's head: its `Rule`s and inner `def`s come before its first other
    /// statement.
    fn check_task_head(&mut self, def: &Def, context: &mut FunctionContext) {
        let mut first_step: Option<usize> = None;
        for statement in &def.list_body {
            let is_head = match &statement.kind {
                StmtKind::Def(inner) => inner.list_decorators.is_empty(),
                StmtKind::Expr { value } => self.is_runa_call(value, context, RunaName::Rule),
                _ => false,
            };
            match (is_head, first_step) {
                (true, Some(line)) => {
                    let what = if matches!(statement.kind, StmtKind::Def(_)) {
                        "an inner def"
                    } else {
                        "a Rule"
                    };
                    self.report(
                        Diagnostic::new(
                            Code::RuleAfterStep,
                            statement.span,
                            format!("{what} comes before the task's first step"),
                        )
                        .with_note(format!(
                            "the first step is at line {line}; a task's rules and inner tasks hold from its start, so they come first"
                        )),
                    );
                }
                (false, None) => first_step = Some(statement.span.start.line),
                _ => {}
            }
        }
    }

    fn is_runa_call(&self, value: &Expr, context: &FunctionContext, runa_name: RunaName) -> bool {
        match &value.kind {
            ExprKind::Call { function, .. } => {
                self.callee_meaning(function, context) == Some(Meaning::Runa(runa_name))
            }
            _ => false,
        }
    }

    /// What a callee names, when it names something and is not a local or a value.
    fn callee_meaning(&self, function: &Expr, context: &FunctionContext) -> Option<Meaning> {
        if let ExprKind::Name { name } = &function.kind {
            if context.set_locals.contains(name) || Self::in_comprehension(context, name) {
                return None;
            }
        }
        if let ExprKind::Attribute { value, .. } = &function.kind {
            if let ExprKind::Name { name } = &value.kind {
                if context.set_locals.contains(name) {
                    return None;
                }
            }
        }
        self.symbols.named(self.module, context.id, function)
    }

    fn in_comprehension(context: &FunctionContext, name: &str) -> bool {
        context
            .list_comprehension_scopes
            .iter()
            .any(|scope| scope.contains_key(name))
    }

    fn check_default(&mut self, default: &Expr, declared: &Ty, context: &mut FunctionContext) {
        let mut flow = Flow::new();
        let ty = self.expr(default, context, &mut flow, Pure::Constant);
        if matches!(
            default.kind,
            ExprKind::List { .. }
                | ExprKind::Dict { .. }
                | ExprKind::ListComp { .. }
                | ExprKind::DictComp { .. }
        ) {
            self.report(
                Diagnostic::new(
                    Code::ParameterForm,
                    default.span,
                    "a default is never a list or a dict",
                )
                .with_note(
                    "default to None and make it in the task: items: Optional[list[str]] = None",
                ),
            );
        }
        if !ty.fits(declared) {
            self.mismatch(default.span, &ty, declared, "this default");
        }
    }

    /// Report binding a name Runa keeps for itself.
    fn check_binding_name(&mut self, name: &str, span: Span, is_global: bool) {
        if Parser::is_keyword(name) {
            return;
        }
        match ImplicitName::from_name(name) {
            Some(ImplicitName::Prompt) => {
                self.report(
                    Diagnostic::new(
                        Code::ShadowsBuiltin,
                        span,
                        "prompt hides the run's prompt here",
                    )
                    .with_note("give it another name to read the words the run was started with"),
                );
                return;
            }
            Some(_) => {
                self.report(
                    Diagnostic::new(
                        Code::ReservedName,
                        span,
                        format!("{name} is a built-in value and cannot be bound"),
                    )
                    .with_note("give it another name"),
                );
                return;
            }
            None => {}
        }
        let is_python = matches!(
            Symbols::builtin_meaning(name),
            Meaning::Builtin(_) | Meaning::Print | Meaning::Isinstance
        ) || Symbols::refused_builtin(name).is_some()
            || matches!(name, "Exception" | "BaseException" | "object" | "type");
        if is_python {
            self.report(
                Diagnostic::new(
                    Code::ReservedName,
                    span,
                    format!("{name} is a Python built-in and cannot be bound"),
                )
                .with_note("give it another name"),
            );
            return;
        }
        let owner = self.symbols.module(self.module);
        if owner.map_runa.contains_key(name) {
            self.report(
                Diagnostic::new(
                    Code::DuplicateBinding,
                    span,
                    format!("{name} is imported here and cannot be bound"),
                )
                .with_note("give it another name"),
            );
            return;
        }
        if !is_global && owner.module_names().contains(name) {
            self.report(
                Diagnostic::new(
                    Code::NameTakenByModule,
                    span,
                    format!("{name} is a module this module imports"),
                )
                .with_note("give the variable another name, or import the module with as <name>"),
            );
        }
    }

    fn mismatch(&mut self, span: Span, found: &Ty, expected: &Ty, what: &str) {
        self.report(
            Diagnostic::new(
                Code::TypeMismatch,
                span,
                format!(
                    "{what} is a {}, where a {} is expected",
                    found.display(),
                    expected.display()
                ),
            )
            .with_note(Self::mismatch_note(found, expected)),
        );
    }

    fn mismatch_note(found: &Ty, expected: &Ty) -> String {
        if found.may_be_none() && found.without_none().fits(expected) {
            return "rule None out first: if x is None: Fail(\"…\")".to_string();
        }
        if found.is_str() && matches!(expected, Ty::Literal(_)) {
            return "test the text against the values first, or ask with AskChoice".to_string();
        }
        "convert it, or test its type with isinstance".to_string()
    }

    fn expect_text(&mut self, expr: &Expr, ty: &Ty) {
        let is_shown = ty.is_str()
            || matches!(ty, Ty::Any | Ty::Never | Ty::Skill | Ty::Window)
            || ty.is_number();
        if !is_shown {
            self.report(
                Diagnostic::new(
                    Code::TypeMismatch,
                    expr.span,
                    format!("this is a {}, where text is expected", ty.display()),
                )
                .with_note("write it into an f-string: f\"{value}\""),
            );
        }
    }

    /// Widen a literal type to the type of its values, as a variable keeps it.
    fn widen(ty: &Ty) -> Ty {
        match ty {
            Ty::Literal(list_lits) => Ty::union(list_lits.iter().map(Lit::ty).collect()),
            Ty::Union(list_members) => Ty::union(list_members.iter().map(Self::widen).collect()),
            Ty::List(item) => Ty::List(Box::new(Self::widen(item))),
            Ty::Dict(key, value) => {
                Ty::Dict(Box::new(Self::widen(key)), Box::new(Self::widen(value)))
            }
            Ty::Tuple(list_items) => Ty::Tuple(list_items.iter().map(Self::widen).collect()),
            Ty::TupleOf(item) => Ty::TupleOf(Box::new(Self::widen(item))),
            other => other.clone(),
        }
    }

    fn nested_block(&mut self, list_body: &[Stmt], context: &mut FunctionContext, flow: &mut Flow) {
        context.nesting += 1;
        self.block(list_body, context, flow);
        context.nesting -= 1;
    }

    fn block(&mut self, list_body: &[Stmt], context: &mut FunctionContext, flow: &mut Flow) {
        let mut is_warned = false;
        for statement in list_body {
            if !flow.is_reachable && !is_warned {
                is_warned = true;
                self.report(
                    Diagnostic::new(Code::Unreachable, statement.span, "this can never run")
                        .with_note("the statement before it always leaves the block"),
                );
            }
            self.statement(statement, context, flow);
        }
    }

    fn statement(&mut self, statement: &Stmt, context: &mut FunctionContext, flow: &mut Flow) {
        match &statement.kind {
            StmtKind::Expr { value } => self.expression_statement(value, context, flow),
            StmtKind::Assign {
                target,
                annotation,
                value,
            } => {
                let declared = annotation
                    .as_ref()
                    .map(|annotation| self.annotation(annotation, context));
                if let (Some(declared), ExprKind::Name { name }) = (&declared, &target.kind) {
                    context.map_declared.insert(name.clone(), declared.clone());
                }
                let ty = self.expr(value, context, flow, Pure::No);
                if Self::is_statement_only_call(self, value, context) {
                    self.statement_only(value);
                }
                let kept = if Self::is_literal_value(value) {
                    Self::widen(&ty)
                } else {
                    ty
                };
                self.assign_target(target, kept, context, flow, value.span);
            }
            StmtKind::Declare { target, annotation } => {
                let declared = self.annotation(annotation, context);
                if let ExprKind::Name { name } = &target.kind {
                    context.map_declared.insert(name.clone(), declared);
                } else {
                    self.report(Diagnostic::new(
                        Code::AssignmentForm,
                        target.span,
                        "only a name is declared with a type",
                    ));
                }
            }
            StmtKind::AugAssign { target, op, value } => {
                let current = self.expr(target, context, flow, Pure::No);
                let ty = self.expr(value, context, flow, Pure::No);
                let result = self.binary(*op, &current, &ty, statement.span);
                self.assign_target(target, result, context, flow, value.span);
            }
            StmtKind::If {
                list_branches,
                otherwise,
            } => {
                let mut list_ends: Vec<Flow> = Vec::new();
                let mut rest = flow.clone();
                for branch in list_branches {
                    self.condition(&branch.condition, context, &mut rest, Pure::No);
                    let mut then_flow = rest.clone();
                    self.narrow(&branch.condition, true, context, &mut then_flow);
                    self.narrow(&branch.condition, false, context, &mut rest);
                    self.nested_block(&branch.list_body, context, &mut then_flow);
                    list_ends.push(then_flow);
                }
                if let Some(block) = otherwise {
                    self.nested_block(&block.list_body, context, &mut rest);
                }
                list_ends.push(rest);
                let mut merged = list_ends[0].unreachable();
                for end in &list_ends {
                    merged = merged.merge(end);
                }
                if list_ends.iter().all(|end| !end.is_reachable) {
                    merged.is_reachable = false;
                }
                *flow = merged;
            }
            StmtKind::For {
                target,
                iterable,
                list_body,
            } => {
                let mut set_bound = BTreeSet::new();
                Self::collect_targets(target, &mut set_bound);
                for name in &set_bound {
                    self.check_binding_name(name, target.span, false);
                }
                let iterable_ty = self.expr(iterable, context, flow, Pure::No);
                let item = self.item_of(&iterable_ty, iterable.span);
                let before = flow.clone();
                let mut loop_flow = before.clone();
                self.bind_loop_target(target, item.clone(), context, &mut loop_flow);
                self.quiet_depth += 1;
                context.loop_depth += 1;
                self.nested_block(list_body, context, &mut loop_flow);
                self.quiet_depth -= 1;
                let mut entry = before.merge(&loop_flow);
                entry.is_reachable = true;
                self.bind_loop_target(target, item, context, &mut entry);
                let mut body_flow = entry.clone();
                self.nested_block(list_body, context, &mut body_flow);
                context.loop_depth -= 1;
                let mut after = before.merge(&body_flow);
                after.is_reachable = before.is_reachable;
                Self::demote_loop_assignments(&before, &mut after);
                let mut set_targets = BTreeSet::new();
                Self::collect_targets(target, &mut set_targets);
                for name in set_targets {
                    if let Some(state) = after.map_vars.get_mut(&name) {
                        if before
                            .map_vars
                            .get(&name)
                            .is_none_or(|old| old.assigned != Assigned::Yes)
                        {
                            state.assigned = Assigned::LoopEnded(statement.span.start.line);
                        }
                    }
                }
                *flow = after;
            }
            StmtKind::While {
                condition,
                list_body,
            } => {
                let list_conditions = self.while_condition(condition, context, flow);
                let before = flow.clone();
                let mut loop_flow = before.clone();
                self.quiet_depth += 1;
                context.loop_depth += 1;
                for condition in &list_conditions {
                    self.condition(condition, context, &mut loop_flow, Pure::No);
                    self.narrow(condition, true, context, &mut loop_flow);
                }
                self.nested_block(list_body, context, &mut loop_flow);
                self.quiet_depth -= 1;
                let mut entry = before.merge(&loop_flow);
                entry.is_reachable = true;
                let mut body_flow = entry.clone();
                for condition in &list_conditions {
                    self.condition(condition, context, &mut body_flow, Pure::No);
                    self.narrow(condition, true, context, &mut body_flow);
                }
                self.nested_block(list_body, context, &mut body_flow);
                context.loop_depth -= 1;
                let mut after = before.merge(&body_flow);
                after.is_reachable = before.is_reachable;
                Self::demote_loop_assignments(&before, &mut after);
                let is_forever = list_conditions.len() == 1
                    && Self::is_literal_true(list_conditions[0])
                    && !Self::has_break(list_body);
                if is_forever {
                    after.is_reachable = false;
                }
                *flow = after;
            }
            StmtKind::Break | StmtKind::Continue => {
                let word = if matches!(statement.kind, StmtKind::Break) {
                    "break"
                } else {
                    "continue"
                };
                if context.loop_depth == 0 {
                    self.report(
                        Diagnostic::new(
                            Code::JumpOutsideLoop,
                            statement.span,
                            format!("{word} outside a loop"),
                        )
                        .with_note("break and continue stand inside a for or a while"),
                    );
                } else if context.defer_depth > 0 && context.loop_depth <= context.defer_loop_base {
                    self.report(
                        Diagnostic::new(
                            Code::NotInDefer,
                            statement.span,
                            format!("{word} would leave the defer"),
                        )
                        .with_note("nothing in a defer leaves it; a loop inside it may break"),
                    );
                }
                *flow = flow.unreachable();
            }
            StmtKind::Pass => {}
            StmtKind::Return { value } => {
                if context.finally_depth > 0 {
                    self.report(
                        Diagnostic::new(
                            Code::ReturnInFinally,
                            statement.span,
                            "a return inside finally",
                        )
                        .with_note("it would hide a failure the try raised; return after the try"),
                    );
                }
                if let Some(value) = value {
                    let ty = self.expr(value, context, flow, Pure::No);
                    if context.defer_depth > 0 {
                        self.report(Diagnostic::new(
                                Code::ReturnValueInDefer,
                                statement.span,
                                "a defer cannot return a value",
                            )
                            .with_note("a defer cannot change its task's result; return alone ends the defer"),
                        );
                    } else if context.is_handler {
                        self.report(
                            Diagnostic::new(
                                Code::HandlerReturnValue,
                                statement.span,
                                "a handler's return value is read by nothing",
                            )
                            .with_note("write return alone"),
                        );
                    } else if let Some(returns) = context.returns.clone() {
                        if !ty.fits(&returns) {
                            self.mismatch(value.span, &ty, &returns, "this return value");
                        }
                    }
                    context.list_returned.push(ty);
                } else if context.defer_depth == 0 {
                    if let Some(returns) = context.returns.clone() {
                        if !Ty::None.fits(&returns) {
                            self.report(
                                Diagnostic::new(
                                    Code::TypeMismatch,
                                    statement.span,
                                    format!(
                                        "this returns None, where a {} is expected",
                                        returns.display()
                                    ),
                                )
                                .with_note("return a value"),
                            );
                        }
                    }
                }
                *flow = flow.unreachable();
            }
            StmtKind::Raise { value, cause } => {
                if context.defer_depth > 0 && context.defer_try_depth == 0 {
                    self.report(
                        Diagnostic::new(Code::NotInDefer, statement.span, "a defer cannot raise")
                            .with_note("nothing in a defer leaves it; Warn instead"),
                    );
                }
                match value {
                    Some(value) => {
                        let ty = self.raised(value, context, flow);
                        if !ty.fits(&Ty::Failure(FailureKind::Failure)) {
                            self.report(
                                Diagnostic::new(
                                    Code::TypeMismatch,
                                    value.span,
                                    format!("a {} is not a failure", ty.display()),
                                )
                                .with_note("raise Failure(\"…\"), or a kind of it"),
                            );
                        }
                    }
                    None if context.except_depth == 0 => self.report(
                        Diagnostic::new(
                            Code::TypeMismatch,
                            statement.span,
                            "raise alone raises again what an except caught, and none has here",
                        )
                        .with_note("write raise Failure(\"…\")"),
                    ),
                    None => {}
                }
                if let Some(cause) = cause {
                    let ty = self.expr(cause, context, flow, Pure::No);
                    if !ty.fits(&Ty::optional(Ty::Failure(FailureKind::Failure))) {
                        self.mismatch(
                            cause.span,
                            &ty,
                            &Ty::Failure(FailureKind::Failure),
                            "the cause",
                        );
                    }
                }
                *flow = flow.unreachable();
            }
            StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            } => self.try_statement(
                list_body,
                list_handlers,
                otherwise.as_ref(),
                finally.as_ref(),
                context,
                flow,
            ),
            StmtKind::Def(def) => self.inner_def(def, statement, context, flow),
            StmtKind::Import(import) => self.report(
                Diagnostic::new(
                    Code::ImportNotTopLevel,
                    import.span,
                    "an import stands at the top level of a module",
                )
                .with_note("move it to the top of the file"),
            ),
        }
    }

    /// Note a type a local is assigned, for the type an editor shows it with.
    fn record(context: &mut FunctionContext, name: &str, ty: &Ty) {
        let known = context.map_assigned.remove(name).unwrap_or(Ty::Never);
        context
            .map_assigned
            .insert(name.to_string(), Ty::union(vec![known, ty.clone()]));
    }

    /// Whether a value is written as a literal, whose type a variable keeps widened: `"a"` as a
    /// `str`, not a `Literal["a"]`.
    fn is_literal_value(value: &Expr) -> bool {
        matches!(
            value.kind,
            ExprKind::Str { .. }
                | ExprKind::Bool { .. }
                | ExprKind::List { .. }
                | ExprKind::Tuple { .. }
                | ExprKind::Dict { .. }
                | ExprKind::ListComp { .. }
                | ExprKind::DictComp { .. }
                | ExprKind::IfExp { .. }
                | ExprKind::BoolOp { .. }
        )
    }

    fn is_literal_true(condition: &Expr) -> bool {
        matches!(condition.kind, ExprKind::Bool { value: true })
    }

    fn has_break(list_body: &[Stmt]) -> bool {
        list_body.iter().any(|statement| match &statement.kind {
            StmtKind::Break => true,
            StmtKind::If {
                list_branches,
                otherwise,
            } => {
                list_branches
                    .iter()
                    .any(|branch| Self::has_break(&branch.list_body))
                    || otherwise
                        .as_ref()
                        .is_some_and(|block| Self::has_break(&block.list_body))
            }
            StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            } => {
                Self::has_break(list_body)
                    || list_handlers
                        .iter()
                        .any(|clause| Self::has_break(&clause.list_body))
                    || [otherwise, finally]
                        .into_iter()
                        .flatten()
                        .any(|block| Self::has_break(&block.list_body))
            }
            _ => false,
        })
    }

    /// After a loop, a variable first set inside it may be unset: the loop may not have run.
    fn demote_loop_assignments(before: &Flow, after: &mut Flow) {
        for (name, state) in &mut after.map_vars {
            let was_set = before
                .map_vars
                .get(name)
                .is_some_and(|old| old.assigned == Assigned::Yes);
            if !was_set && state.assigned == Assigned::Yes {
                state.assigned = Assigned::Maybe(0);
            }
        }
    }

    /// Check a `while` condition's `MaxRounds(n)`, when it begins with one. Returns the conditions
    /// left to test each round, in order.
    fn while_condition<'e>(
        &mut self,
        condition: &'e Expr,
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) -> Vec<&'e Expr> {
        let ExprKind::BoolOp {
            is_and: true,
            list_operands,
        } = &condition.kind
        else {
            if self.is_runa_call(condition, context, RunaName::MaxRounds) {
                self.report(
                    Diagnostic::new(
                        Code::MaxRoundsPlace,
                        condition.span,
                        "MaxRounds stands before the condition it limits",
                    )
                    .with_note("write while MaxRounds(5) and …:"),
                );
                return Vec::new();
            }
            return vec![condition];
        };
        let Some(first) = list_operands.first() else {
            return vec![condition];
        };
        if !self.is_runa_call(first, context, RunaName::MaxRounds) {
            return vec![condition];
        }
        if let ExprKind::Call {
            list_args,
            list_keywords,
            ..
        } = &first.kind
        {
            let limit = match (list_args.as_slice(), list_keywords.is_empty()) {
                ([argument], true) => {
                    let ty = self.expr(argument, context, flow, Pure::Constant);
                    if !ty.fits(&Ty::Int) {
                        self.mismatch(argument.span, &ty, &Ty::Int, "the limit");
                    }
                    self.constant_int(argument)
                }
                _ => None,
            };
            match limit {
                Some(limit) if (1..=Self::CHECKER_MAX_ROUNDS).contains(&limit) => {}
                Some(limit) => self.report(
                    Diagnostic::new(
                        Code::LoopLimitOutOfRange,
                        first.span,
                        format!("MaxRounds({limit}) is out of range"),
                    )
                    .with_note(format!(
                        "a loop runs 1 to {} rounds",
                        Self::CHECKER_MAX_ROUNDS
                    )),
                ),
                None => self.report(
                    Diagnostic::new(
                        Code::LoopLimitOutOfRange,
                        first.span,
                        "MaxRounds takes one int known before the run",
                    )
                    .with_note("write MaxRounds(5), or a global int"),
                ),
            }
        }
        list_operands[1..].iter().collect()
    }

    /// The value of an int literal or of a global int.
    pub fn constant_int(&self, expr: &Expr) -> Option<i64> {
        match &expr.kind {
            ExprKind::Int { value } => Some(*value),
            ExprKind::Name { name } => match self.symbols.meaning(self.module, None, name) {
                Meaning::Global(index) => match self.symbols.constant(index) {
                    Some(Constant::Int { value }) => Some(*value),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    fn try_statement(
        &mut self,
        list_body: &[Stmt],
        list_handlers: &[ExceptClause],
        otherwise: Option<&crate::ast::Block>,
        finally: Option<&crate::ast::Block>,
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) {
        let before = flow.clone();
        if context.defer_depth > 0 {
            context.defer_try_depth += 1;
        }
        let mut body_flow = before.clone();
        self.nested_block(list_body, context, &mut body_flow);
        if context.defer_depth > 0 {
            context.defer_try_depth -= 1;
        }
        let mut partial = before.merge(&body_flow);
        partial.is_reachable = true;
        Self::demote_loop_assignments(&before, &mut partial);
        let mut list_ends = Vec::new();
        for clause in list_handlers {
            let mut handler_flow = partial.clone();
            let kind_ty = self.except_kinds(clause, context);
            if let Some(name) = &clause.name {
                self.check_binding_name(&name.name, name.span, false);
                Self::record(context, &name.name, &kind_ty);
                handler_flow.assign(&name.name, kind_ty);
            }
            let is_only_pass = clause
                .list_body
                .iter()
                .all(|statement| matches!(statement.kind, StmtKind::Pass));
            if is_only_pass {
                self.report(
                    Diagnostic::new(
                        Code::ExceptPass,
                        clause.span,
                        "this except drops the failure and says nothing",
                    )
                    .with_note("Warn of it, or let it propagate"),
                );
            }
            context.except_depth += 1;
            self.nested_block(&clause.list_body, context, &mut handler_flow);
            context.except_depth -= 1;
            list_ends.push(handler_flow);
        }
        let mut body_end = body_flow;
        if let Some(block) = otherwise {
            self.nested_block(&block.list_body, context, &mut body_end);
        }
        list_ends.push(body_end);
        let mut merged = list_ends[0].unreachable();
        for end in &list_ends {
            merged = merged.merge(end);
        }
        if list_ends.iter().all(|end| !end.is_reachable) {
            merged.is_reachable = false;
        }
        if let Some(block) = finally {
            let mut finally_flow = partial.merge(&merged);
            finally_flow.is_reachable = true;
            context.finally_depth += 1;
            self.nested_block(&block.list_body, context, &mut finally_flow);
            context.finally_depth -= 1;
            if !finally_flow.is_reachable {
                merged.is_reachable = false;
            }
        }
        *flow = merged;
    }

    /// Check the kinds an `except` names. Returns the type of the failure it binds.
    fn except_kinds(&mut self, clause: &ExceptClause, context: &mut FunctionContext) -> Ty {
        let Some(kinds) = &clause.kinds else {
            self.report(
                Diagnostic::new(
                    Code::BroadExcept,
                    clause.span,
                    "a bare except catches what it should not",
                )
                .with_note("catch Failure, or the kind you expect"),
            );
            return Ty::Failure(FailureKind::Failure);
        };
        let list_kinds: Vec<&Expr> = match &kinds.kind {
            ExprKind::Tuple { list_items } => list_items.iter().collect(),
            _ => vec![kinds],
        };
        let mut list_types = Vec::new();
        for kind in list_kinds {
            match self.failure_kind(kind, context) {
                Some(failure) => list_types.push(Ty::Failure(failure)),
                None => {
                    let written = Symbols::dotted(kind).unwrap_or_default();
                    let (code, note) = if matches!(written.as_str(), "Exception" | "BaseException")
                    {
                        (Code::BroadExcept, "catch Failure, or the kind you expect")
                    } else {
                        (
                            Code::TypeMismatch,
                            "catch Failure, ValueError, TypeError, KeyError, IndexError or ZeroDivisionError",
                        )
                    };
                    self.report(
                        Diagnostic::new(
                            code,
                            kind.span,
                            format!("{written} is not a kind of failure Runa raises"),
                        )
                        .with_note(note),
                    );
                    list_types.push(Ty::Failure(FailureKind::Failure));
                }
            }
        }
        Ty::union(list_types)
    }

    /// The failure kind a name stands for, if it stands for one.
    fn failure_kind(&self, expr: &Expr, context: &FunctionContext) -> Option<FailureKind> {
        match self.callee_meaning(expr, context)? {
            Meaning::Builtin(builtin) => builtin.failure_kind(),
            Meaning::Runa(RunaName::Failure) => Some(FailureKind::Failure),
            _ => None,
        }
    }

    /// The type of what a `raise` raises: a failure kind alone counts as a call of it.
    fn raised(&mut self, value: &Expr, context: &mut FunctionContext, flow: &mut Flow) -> Ty {
        if let Some(kind) = self.failure_kind(value, context) {
            return Ty::Failure(kind);
        }
        self.expr(value, context, flow, Pure::No)
    }

    fn inner_def(
        &mut self,
        def: &Def,
        statement: &Stmt,
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) {
        let Some(decorator) = def.list_decorators.first() else {
            let _ = statement;
            let is_first_level = context.nesting == 0 && context.defer_depth == 0;
            if !is_first_level {
                self.report(Diagnostic::new(
                        Code::MisplacedRuleOrTask,
                        def.span,
                        "an inner task is defined at the first level of a task",
                    )
                    .with_note("move the def to the task's first level, before its first step, or to the top level"),
                );
            }
            return;
        };
        let meaning = self.callee_meaning(decorator, context);
        if meaning != Some(Meaning::Runa(RunaName::Defer)) {
            let name = Parser::last_name(decorator).unwrap_or("this");
            self.report(
                Diagnostic::new(
                    Code::NotInRuna,
                    decorator.span,
                    format!("{name} is not a decorator Runa knows here"),
                )
                .with_note("inside a task, a def is an inner task, or a block decorated @Defer"),
            );
            return;
        }
        if context.defer_depth > 0 {
            self.report(
                Diagnostic::new(
                    Code::NotInDefer,
                    decorator.span,
                    "a defer cannot hold a defer",
                )
                .with_note("keep the second defer in the task instead"),
            );
        }
        if !def.list_params.is_empty() || def.returns.is_some() {
            self.report(
                Diagnostic::new(
                    Code::ParameterForm,
                    def.span,
                    "a @Defer block takes no parameters and returns nothing",
                )
                .with_note("it reads the task's variables as they are when it runs"),
            );
        }
        let mut defer_flow = flow.clone();
        for state in defer_flow.map_vars.values_mut() {
            if state.assigned != Assigned::No {
                state.assigned = Assigned::Yes;
            }
        }
        let mut set_inner = BTreeSet::new();
        Self::collect_locals(&def.list_body, &mut set_inner);
        let list_new: Vec<String> = set_inner
            .iter()
            .filter(|name| !context.set_locals.contains(*name))
            .cloned()
            .collect();
        for name in &list_new {
            context.set_locals.insert(name.clone());
            defer_flow.map_vars.insert(
                name.clone(),
                VarState {
                    ty: Ty::Never,
                    assigned: Assigned::No,
                },
            );
        }
        context.defer_depth += 1;
        let saved_base = context.defer_loop_base;
        context.defer_loop_base = context.loop_depth;
        let saved_finally = context.finally_depth;
        context.finally_depth = 0;
        self.block(&def.list_body, context, &mut defer_flow);
        context.finally_depth = saved_finally;
        context.defer_loop_base = saved_base;
        context.defer_depth -= 1;
        for name in &list_new {
            context.set_locals.remove(name);
        }
    }

    fn is_statement_only_call(&self, value: &Expr, context: &FunctionContext) -> bool {
        match &value.kind {
            ExprKind::Call { function, .. } => match self.callee_meaning(function, context) {
                Some(Meaning::Runa(runa_name)) => runa_name.is_statement_only(),
                Some(Meaning::Print) => true,
                _ => false,
            },
            _ => false,
        }
    }

    fn statement_only(&mut self, value: &Expr) {
        let name = match &value.kind {
            ExprKind::Call { function, .. } => Parser::last_name(function).unwrap_or("this"),
            _ => "this",
        };
        self.report(
            Diagnostic::new(
                Code::TypeMismatch,
                value.span,
                format!("{name}(…) gives no value"),
            )
            .with_note(format!("call {name} as a statement of its own")),
        );
    }

    fn expression_statement(
        &mut self,
        value: &Expr,
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) {
        if let ExprKind::Str { .. } = value.kind {
            self.report(Diagnostic::new(Code::TextDoesNothing, value.span, "this text does nothing")
                    .with_note("did you mean Do(\"…\")? Only the text opening a module or a def is its docstring"),
            );
            return;
        }
        if let ExprKind::Call {
            function,
            list_args,
            list_keywords,
        } = &value.kind
        {
            match self.callee_meaning(function, context) {
                Some(Meaning::Runa(runa_name)) if runa_name.is_ask() => {
                    self.expr(value, context, flow, Pure::No);
                    self.report(
                        Diagnostic::new(
                            Code::AnswerUnused,
                            value.span,
                            format!("the answer to {} is not used", runa_name.as_str()),
                        )
                        .with_note(
                            "did you mean Do(\"…\")? Or keep the answer: answer = Ask(\"…\")",
                        ),
                    );
                    return;
                }
                Some(Meaning::Runa(RunaName::Rule)) => {
                    if context.defer_depth > 0 || context.nesting > 0 {
                        self.report(
                            Diagnostic::new(
                                Code::MisplacedRuleOrTask,
                                value.span,
                                "a Rule stands at the top level or the first level of a task",
                            )
                            .with_note("a task's rules hold from its start to its end"),
                        );
                    }
                    if context.is_handler {
                        self.report(
                            Diagnostic::new(
                                Code::MisplacedRuleOrTask,
                                value.span,
                                "a handler holds no Rule",
                            )
                            .with_note("put the rule at the top level, or in a task"),
                        );
                    }
                    if let [text] = list_args.as_slice() {
                        let ty = self.expr(text, context, &mut Flow::new(), Pure::Constant);
                        self.expect_text(text, &ty);
                    } else {
                        self.report(Diagnostic::new(
                            Code::ArityMismatch,
                            value.span,
                            "Rule takes one text",
                        ));
                    }
                    return;
                }
                Some(Meaning::Runa(RunaName::Defer)) => {
                    self.inline_defer(value, list_args, list_keywords, context, flow);
                    return;
                }
                Some(Meaning::Runa(RunaName::Fail))
                    if context.defer_depth > 0 && context.defer_try_depth == 0 =>
                {
                    self.report(
                        Diagnostic::new(Code::NotInDefer, value.span, "a defer cannot raise")
                            .with_note("nothing in a defer leaves it; Warn instead"),
                    );
                }
                Some(Meaning::Runa(RunaName::Start)) => {
                    self.report(
                        Diagnostic::new(
                            Code::StartOutsideEntry,
                            value.span,
                            "Start stands at the top level of the entry module",
                        )
                        .with_note("call the task instead"),
                    );
                    return;
                }
                _ => {}
            }
        }
        self.expr_statement_value(value, context, flow);
    }

    fn expr_statement_value(
        &mut self,
        value: &Expr,
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) {
        let ty = self.expr_allowing_statement(value, context, flow);
        if ty == Ty::Never {
            *flow = flow.unreachable();
        }
    }

    fn inline_defer(
        &mut self,
        value: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) {
        if context.defer_depth > 0 {
            self.report(
                Diagnostic::new(Code::NotInDefer, value.span, "a defer cannot hold a defer")
                    .with_note("keep the second defer in the task instead"),
            );
        }
        let Some(callable) = list_args.first() else {
            self.report(
                Diagnostic::new(
                    Code::ArityMismatch,
                    value.span,
                    "Defer takes what to call, then its arguments",
                )
                .with_note("write Defer(Do, \"…\")"),
            );
            return;
        };
        if let ExprKind::Call { function, .. } = &callable.kind {
            let name = Parser::last_name(function).unwrap_or("this");
            self.report(
                Diagnostic::new(
                    Code::CallsNow,
                    callable.span,
                    format!("this runs {name} now"),
                )
                .with_note(format!(
                    "write Defer({name}, …), and the arguments after it"
                )),
            );
            return;
        }
        let list_rest = &list_args[1..];
        for arg in list_rest {
            if Self::reads_error(arg) {
                self.report(
                    Diagnostic::new(
                        Code::ErrorOutsideDefer,
                        arg.span,
                        "error is read when the Defer line runs, before the task ends",
                    )
                    .with_note("read error in a block @Defer"),
                );
            }
        }
        match self.callee_meaning(callable, context) {
            Some(Meaning::Runa(runa_name @ (RunaName::Do | RunaName::Warn | RunaName::Sh))) => {
                self.runa_call(
                    runa_name,
                    value,
                    list_rest,
                    list_keywords,
                    context,
                    flow,
                    Pure::No,
                );
            }
            Some(Meaning::Print) => {
                for arg in list_rest {
                    self.expr(arg, context, flow, Pure::No);
                }
            }
            Some(Meaning::Task(id)) => {
                self.task_arguments(id, value.span, list_rest, list_keywords, context, flow);
            }
            _ => self.report(
                Diagnostic::new(
                    Code::CallsNow,
                    callable.span,
                    "Defer keeps a call of Do, Warn, print, Sh or a task",
                )
                .with_note("write a block @Defer for anything else"),
            ),
        }
    }

    fn reads_error(expr: &Expr) -> bool {
        let mut is_read = false;
        expr.visit(&mut |inner| is_read |= inner.as_name() == Some("error"));
        is_read
    }

    fn assign_target(
        &mut self,
        target: &Expr,
        ty: Ty,
        context: &mut FunctionContext,
        flow: &mut Flow,
        value_span: Span,
    ) {
        match &target.kind {
            ExprKind::Name { name } => {
                self.check_binding_name(name, target.span, false);
                let declared = context.map_declared.get(name).cloned();
                let kept = match declared {
                    Some(declared) => {
                        if !ty.fits(&declared) {
                            self.mismatch(
                                value_span,
                                &ty,
                                &declared,
                                &format!("the value of {name}"),
                            );
                        }
                        declared
                    }
                    None => ty,
                };
                Self::record(context, name, &kept);
                flow.assign(name, kept);
            }
            ExprKind::Tuple { list_items } | ExprKind::List { list_items } => {
                let list_item_types: Vec<Ty> = match &ty {
                    Ty::Tuple(list_types) if list_types.len() == list_items.len() => {
                        list_types.clone()
                    }
                    Ty::Tuple(list_types) => {
                        self.report(Diagnostic::new(
                            Code::TypeMismatch,
                            value_span,
                            format!(
                                "{} values are unpacked into {} targets",
                                list_types.len(),
                                list_items.len()
                            ),
                        ));
                        vec![Ty::Any; list_items.len()]
                    }
                    other => {
                        let item = self.item_of(other, value_span);
                        vec![item; list_items.len()]
                    }
                };
                for (item, item_ty) in list_items.iter().zip(list_item_types) {
                    self.assign_target(item, item_ty, context, flow, value_span);
                }
            }
            ExprKind::Subscript { value, index } => {
                self.check_global_mutation(value, target.span, context);
                let container = self.expr(value, context, flow, Pure::No);
                let index_ty = self.expr(index, context, flow, Pure::No);
                match &container {
                    Ty::List(item) => {
                        if !index_ty.fits(&Ty::Int) {
                            self.mismatch(index.span, &index_ty, &Ty::Int, "a list's index");
                        }
                        if !ty.fits(item) && item.is_known() && **item != Ty::Never {
                            self.mismatch(value_span, &ty, item, "this item");
                        }
                    }
                    Ty::Dict(key, item) => {
                        if !index_ty.fits(key) && key.is_known() && **key != Ty::Never {
                            self.mismatch(index.span, &index_ty, key, "this key");
                        }
                        if !ty.fits(item) && item.is_known() && **item != Ty::Never {
                            self.mismatch(value_span, &ty, item, "this value");
                        }
                    }
                    Ty::Any => {}
                    other => self.report(
                        Diagnostic::new(
                            Code::TypeMismatch,
                            target.span,
                            format!("a {} cannot be changed by an item", other.display()),
                        )
                        .with_note("only a list's item and a dict's key are assigned"),
                    ),
                }
            }
            ExprKind::Attribute { .. } => self.report(
                Diagnostic::new(
                    Code::NotSupported,
                    target.span,
                    "Runa has no attributes to set",
                )
                .with_note("keep the value in a dict: record[\"field\"] = value"),
            ),
            ExprKind::Error => {}
            _ => self.report(
                Diagnostic::new(Code::AssignmentForm, target.span, "this cannot be assigned")
                    .with_note("assign a name, an item, or a tuple of them"),
            ),
        }
    }

    fn check_global_mutation(&mut self, value: &Expr, span: Span, context: &FunctionContext) {
        let ExprKind::Name { name } = &value.kind else {
            return;
        };
        if context.set_locals.contains(name) || Self::in_comprehension(context, name) {
            return;
        }
        if let Meaning::Global(_) = self.symbols.meaning(self.module, context.id, name) {
            self.report(
                Diagnostic::new(
                    Code::GlobalMutated,
                    span,
                    format!("{name} is a global, which never changes"),
                )
                .with_note(format!("copy it first: items = list({name})")),
            );
        }
    }

    fn bind_loop_target(
        &mut self,
        target: &Expr,
        item: Ty,
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) {
        match &target.kind {
            ExprKind::Name { name } => {
                let kept = context
                    .map_declared
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| Self::widen(&item));
                Self::record(context, name, &kept);
                flow.assign(name, kept);
            }
            ExprKind::Tuple { list_items } | ExprKind::List { list_items } => {
                let list_types: Vec<Ty> = match &item {
                    Ty::Tuple(list_types) if list_types.len() == list_items.len() => {
                        list_types.clone()
                    }
                    other => vec![other.item().unwrap_or(Ty::Any); list_items.len()],
                };
                for (inner, inner_ty) in list_items.iter().zip(list_types) {
                    self.bind_loop_target(inner, inner_ty, context, flow);
                }
            }
            _ => self.report(Diagnostic::new(
                Code::AssignmentForm,
                target.span,
                "a loop's target is a name or a tuple of names",
            )),
        }
    }

    fn item_of(&mut self, ty: &Ty, span: Span) -> Ty {
        match ty.item() {
            Some(item) => item,
            None => {
                self.report(
                    Diagnostic::new(
                        Code::NotIterable,
                        span,
                        format!("a {} cannot be walked", ty.display()),
                    )
                    .with_note(Self::iterable_note(ty)),
                );
                Ty::Any
            }
        }
    }

    fn iterable_note(ty: &Ty) -> String {
        match ty {
            Ty::ShResult => "walk its lines: for line in result.out.splitlines()".to_string(),
            Ty::Job(_) => "walk its result: for item in job.result".to_string(),
            _ => "walk a list, tuple, str, dict or range".to_string(),
        }
    }

    /// Check a condition: an expression tested for truth.
    fn condition(
        &mut self,
        condition: &Expr,
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) {
        let ty = self.expr(condition, context, flow, pure);
        self.check_truth(condition, &ty, context);
    }

    fn check_truth(&mut self, condition: &Expr, ty: &Ty, context: &FunctionContext) {
        match &condition.kind {
            ExprKind::BoolOp { list_operands, .. } => {
                for operand in list_operands {
                    if let Some(operand_ty) = self.quick_type(operand, context) {
                        self.check_truth(operand, &operand_ty, context);
                    }
                }
                return;
            }
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => {
                if let Some(operand_ty) = self.quick_type(operand, context) {
                    self.check_truth(operand, &operand_ty, context);
                }
                return;
            }
            _ => {}
        }
        if let Ty::Job(_) = ty {
            self.report(
                Diagnostic::new(
                    Code::JobAsCondition,
                    condition.span,
                    "a job is not true or false",
                )
                .with_note("test job.done, job.error or job.result"),
            );
        }
        if let ExprKind::Call { function, .. } = &condition.kind {
            if let Some(Meaning::Runa(runa_name @ (RunaName::AskText | RunaName::AskList))) =
                self.callee_meaning(function, context)
            {
                self.report(
                    Diagnostic::new(
                        Code::AnswerAsCondition,
                        condition.span,
                        format!(
                            "this tests whether the answer to {} is empty, not yes or no",
                            runa_name.as_str()
                        ),
                    )
                    .with_note("ask a yes or no question with Ask"),
                );
            }
        }
    }

    /// The type of an operand already checked as part of a larger condition, without reporting.
    fn quick_type(&mut self, expr: &Expr, context: &FunctionContext) -> Option<Ty> {
        match &expr.kind {
            ExprKind::Name { name } if context.set_locals.contains(name) => None,
            ExprKind::Call { function, .. } => match self.callee_meaning(function, context)? {
                Meaning::Runa(RunaName::AskText) => Some(Ty::Str),
                Meaning::Runa(RunaName::AskList) => Some(Ty::List(Box::new(Ty::Str))),
                Meaning::Runa(RunaName::Async) => Some(Ty::Job(Box::new(Ty::Any))),
                Meaning::Runa(RunaName::After | RunaName::Every) => Some(Ty::Timer),
                _ => None,
            },
            _ => None,
        }
    }

    /// Narrow the types of names by a condition holding (`truth`) or not.
    fn narrow(
        &mut self,
        condition: &Expr,
        truth: bool,
        context: &FunctionContext,
        flow: &mut Flow,
    ) {
        match &condition.kind {
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.narrow(operand, !truth, context, flow),
            ExprKind::BoolOp {
                is_and,
                list_operands,
            } => {
                if *is_and == truth {
                    for operand in list_operands {
                        self.narrow(operand, truth, context, flow);
                    }
                }
            }
            ExprKind::Compare {
                left,
                list_comparisons,
            } if list_comparisons.len() == 1 => {
                let (op, right) = &list_comparisons[0];
                let Some(name) = left.as_name() else {
                    return;
                };
                if !context.set_locals.contains(name) {
                    return;
                }
                let is_none_test = matches!(right.kind, ExprKind::None)
                    && matches!(op, CmpOp::Is | CmpOp::IsNot | CmpOp::Eq | CmpOp::Ne);
                if !is_none_test {
                    return;
                }
                let is_none = matches!(op, CmpOp::Is | CmpOp::Eq) == truth;
                let Some(state) = flow.map_vars.get(name) else {
                    return;
                };
                let narrowed = if is_none {
                    Ty::None
                } else {
                    state.ty.without_none()
                };
                flow.narrow(name, narrowed);
            }
            ExprKind::Name { name } if context.set_locals.contains(name) => {
                if truth {
                    if let Some(state) = flow.map_vars.get(name) {
                        let narrowed = state.ty.without_none();
                        flow.narrow(name, narrowed);
                    }
                }
            }
            ExprKind::Call {
                function,
                list_args,
                ..
            } => {
                if self.callee_meaning(function, context) != Some(Meaning::Isinstance) || !truth {
                    return;
                }
                let [value, types] = list_args.as_slice() else {
                    return;
                };
                let Some(name) = value.as_name() else {
                    return;
                };
                if !context.set_locals.contains(name) {
                    return;
                }
                let mut quiet = self.empty_context(context.id);
                self.quiet_depth += 1;
                let narrowed = self.isinstance_types(types, &mut quiet);
                self.quiet_depth -= 1;
                flow.narrow(name, narrowed);
            }
            _ => {}
        }
    }

    /// The type an `isinstance` tests for, from its second argument.
    fn isinstance_types(&mut self, types: &Expr, context: &mut FunctionContext) -> Ty {
        let list_types: Vec<&Expr> = match &types.kind {
            ExprKind::Tuple { list_items } => list_items.iter().collect(),
            _ => vec![types],
        };
        let mut list_found = Vec::new();
        for ty in list_types {
            let found = match ty.as_name() {
                Some("list") => Ty::List(Box::new(Ty::Any)),
                Some("dict") => Ty::Dict(Box::new(Ty::Any), Box::new(Ty::Any)),
                Some("tuple") => Ty::TupleOf(Box::new(Ty::Any)),
                _ => self.annotation(ty, context),
            };
            list_found.push(found);
        }
        Ty::union(list_found)
    }

    /// Check an expression where a statement stands: a call that gives no value is allowed.
    fn expr_allowing_statement(
        &mut self,
        value: &Expr,
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) -> Ty {
        if let ExprKind::Call {
            function,
            list_args,
            list_keywords,
        } = &value.kind
        {
            match self.callee_meaning(function, context) {
                Some(Meaning::Runa(runa_name)) if runa_name.is_statement_only() => {
                    return self.runa_call(
                        runa_name,
                        value,
                        list_args,
                        list_keywords,
                        context,
                        flow,
                        Pure::No,
                    );
                }
                Some(Meaning::Print) => {
                    return self.print_call(
                        value,
                        list_args,
                        list_keywords,
                        context,
                        flow,
                        Pure::No,
                    );
                }
                _ => {}
            }
        }
        self.expr(value, context, flow, Pure::No)
    }

    fn print_call(
        &mut self,
        value: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        for arg in list_args {
            self.expr(arg, context, flow, pure);
        }
        for keyword in list_keywords {
            if keyword.name.name == "sep" {
                let ty = self.expr(&keyword.value, context, flow, pure);
                if !ty.fits(&Ty::optional(Ty::Str)) {
                    self.mismatch(keyword.value.span, &ty, &Ty::Str, "sep");
                }
            } else {
                self.report(
                    Diagnostic::new(
                        Code::NotBuiltin,
                        keyword.name.span,
                        format!("print takes no {}= in Runa", keyword.name.name),
                    )
                    .with_note("print writes one line to the run's trace; it takes sep= alone"),
                );
            }
        }
        let _ = value;
        Ty::None
    }

    /// Check an expression and give its type.
    fn expr(
        &mut self,
        expr: &Expr,
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        match &expr.kind {
            ExprKind::Name { name } => self.name(name, expr.span, context, flow, pure),
            ExprKind::None => Ty::None,
            ExprKind::Bool { .. } => Ty::Bool,
            ExprKind::Int { .. } => Ty::Int,
            ExprKind::Float { .. } => Ty::Float,
            ExprKind::Str { value, .. } => {
                self.check_plain_text(value, expr.span, context, flow);
                Ty::Literal(vec![Lit::Str(value.clone())])
            }
            ExprKind::FString { list_parts } => {
                self.fparts(list_parts, context, flow, pure);
                Ty::Str
            }
            ExprKind::Ellipsis => {
                self.report(Diagnostic::new(
                    Code::TypeMismatch,
                    expr.span,
                    "... stands only in tuple[T, ...]",
                ));
                Ty::Any
            }
            ExprKind::List { list_items } => {
                let list_types: Vec<Ty> = list_items
                    .iter()
                    .map(|item| self.expr(item, context, flow, pure))
                    .map(|ty| Self::widen(&ty))
                    .collect();
                if list_types.is_empty() {
                    Ty::List(Box::new(Ty::empty_item()))
                } else {
                    Ty::List(Box::new(Ty::union(list_types)))
                }
            }
            ExprKind::Tuple { list_items } => Ty::Tuple(
                list_items
                    .iter()
                    .map(|item| self.expr(item, context, flow, pure))
                    .collect(),
            ),
            ExprKind::Dict { list_entries } => {
                let mut list_keys = Vec::new();
                let mut list_values = Vec::new();
                for (key, value) in list_entries {
                    let key_ty = self.expr(key, context, flow, pure);
                    self.check_key(key, &key_ty);
                    list_keys.push(Self::widen(&key_ty));
                    let value_ty = self.expr(value, context, flow, pure);
                    list_values.push(Self::widen(&value_ty));
                }
                if list_entries.is_empty() {
                    Ty::Dict(Box::new(Ty::empty_item()), Box::new(Ty::empty_item()))
                } else {
                    Ty::Dict(
                        Box::new(Ty::union(list_keys)),
                        Box::new(Ty::union(list_values)),
                    )
                }
            }
            ExprKind::Unary { op, operand } => {
                let ty = self.expr(operand, context, flow, pure);
                match op {
                    UnOp::Not => Ty::Bool,
                    UnOp::Neg | UnOp::Pos => {
                        if ty.is_known() && !ty.is_number() {
                            self.report(Diagnostic::new(
                                Code::TypeMismatch,
                                expr.span,
                                format!("a {} has no sign", ty.display()),
                            ));
                            return Ty::Any;
                        }
                        if matches!(ty, Ty::Bool | Ty::Literal(_)) {
                            Ty::Int
                        } else {
                            ty
                        }
                    }
                }
            }
            ExprKind::Binary { op, left, right } => {
                if *op == BinOp::BitOr {
                    self.expr(left, context, flow, pure);
                    self.expr(right, context, flow, pure);
                    self.report(Diagnostic::new(Code::NotYetSupported, expr.span, "Runa has no | on values")
                            .with_note("Runa has no bitwise operators or sets yet; | stands only in annotations"),
                    );
                    return Ty::Any;
                }
                let left_ty = self.expr(left, context, flow, pure);
                let right_ty = self.expr(right, context, flow, pure);
                self.binary(*op, &left_ty, &right_ty, expr.span)
            }
            ExprKind::BoolOp {
                is_and,
                list_operands,
            } => {
                let mut list_types = Vec::new();
                let mut operand_flow = flow.clone();
                for operand in list_operands {
                    if self.is_runa_call(operand, context, RunaName::MaxRounds) {
                        self.report(Diagnostic::new(
                                Code::MaxRoundsPlace,
                                operand.span,
                                "MaxRounds stands only as the first operand of a while condition's and",
                            )
                            .with_note("write while MaxRounds(5) and …:"),
                        );
                        continue;
                    }
                    list_types.push(self.expr(operand, context, &mut operand_flow, pure));
                    self.narrow(operand, *is_and, context, &mut operand_flow);
                }
                Ty::union(list_types)
            }
            ExprKind::Compare {
                left,
                list_comparisons,
            } => self.compare(left, list_comparisons, context, flow, pure),
            ExprKind::IfExp {
                test,
                then,
                otherwise,
            } => {
                self.condition(test, context, flow, pure);
                let mut then_flow = flow.clone();
                self.narrow(test, true, context, &mut then_flow);
                let then_ty = self.expr(then, context, &mut then_flow, pure);
                let mut else_flow = flow.clone();
                self.narrow(test, false, context, &mut else_flow);
                let else_ty = self.expr(otherwise, context, &mut else_flow, pure);
                Ty::union(vec![then_ty, else_ty])
            }
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => self.call(
                expr,
                function,
                list_args,
                list_keywords,
                context,
                flow,
                pure,
            ),
            ExprKind::Attribute { value, attribute } => self.attribute(
                expr,
                value,
                &attribute.name,
                attribute.span,
                context,
                flow,
                pure,
            ),
            ExprKind::Subscript { value, index } => {
                self.subscript(value, index, context, flow, pure)
            }
            ExprKind::Slice { .. } => {
                self.report(Diagnostic::new(
                    Code::TypeMismatch,
                    expr.span,
                    "a slice stands only in brackets",
                ));
                Ty::Any
            }
            ExprKind::ListComp {
                element,
                list_generators,
            } => {
                let item = self.comprehension(
                    list_generators,
                    context,
                    flow,
                    pure,
                    |checker, context, flow, inner| {
                        vec![checker.expr(element, context, flow, inner)]
                    },
                );
                Ty::List(Box::new(Self::widen(&item[0])))
            }
            ExprKind::DictComp {
                key,
                value,
                list_generators,
            } => {
                let list_types = self.comprehension(
                    list_generators,
                    context,
                    flow,
                    pure,
                    |checker, context, flow, inner| {
                        let key_ty = checker.expr(key, context, flow, inner);
                        checker.check_key(key, &key_ty);
                        vec![key_ty, checker.expr(value, context, flow, inner)]
                    },
                );
                Ty::Dict(
                    Box::new(Self::widen(&list_types[0])),
                    Box::new(Self::widen(&list_types[1])),
                )
            }
            ExprKind::Generator { .. } => {
                self.report(Diagnostic::new(
                        Code::StepInComprehension,
                        expr.span,
                        "a generator expression stands only as the sole argument of any, all, sum, min, max, sorted, list, tuple, dict or str.join",
                    )
                    .with_note("make a list: [… for … in …]"),
                );
                Ty::Any
            }
            ExprKind::Error => Ty::Any,
        }
    }

    fn check_key(&mut self, key: &Expr, ty: &Ty) {
        let is_key = ty.members().iter().all(|member| {
            matches!(
                member,
                Ty::Any | Ty::Never | Ty::Str | Ty::Int | Ty::Bool | Ty::Literal(_)
            )
        });
        if !is_key {
            self.report(
                Diagnostic::new(
                    Code::TypeMismatch,
                    key.span,
                    format!("a {} cannot be a dict's key", ty.display()),
                )
                .with_note("a key is a str, an int or a bool"),
            );
        }
    }

    /// Check a comprehension's clauses, then its element with the clauses' names bound.
    fn comprehension(
        &mut self,
        list_generators: &[Comprehension],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
        element: impl FnOnce(&mut Self, &mut FunctionContext, &mut Flow, Pure) -> Vec<Ty>,
    ) -> Vec<Ty> {
        let inner = match pure {
            Pure::No | Pure::When => Pure::Comprehension,
            other => other,
        };
        let mut pushed = 0;
        for (position, generator) in list_generators.iter().enumerate() {
            let iterable_pure = if position == 0 { pure } else { inner };
            let iterable_ty = self.expr(&generator.iterable, context, flow, iterable_pure);
            let item = self.item_of(&iterable_ty, generator.iterable.span);
            let mut map_scope = BTreeMap::new();
            Self::bind_comprehension_target(&generator.target, item, &mut map_scope);
            context.list_comprehension_scopes.push(map_scope);
            pushed += 1;
            for condition in &generator.list_conditions {
                self.condition(condition, context, flow, inner);
            }
        }
        let list_types = element(self, context, flow, inner);
        for _ in 0..pushed {
            context.list_comprehension_scopes.pop();
        }
        list_types
    }

    fn bind_comprehension_target(target: &Expr, item: Ty, map_scope: &mut BTreeMap<String, Ty>) {
        match &target.kind {
            ExprKind::Name { name } => {
                map_scope.insert(name.clone(), Self::widen(&item));
            }
            ExprKind::Tuple { list_items } | ExprKind::List { list_items } => {
                let list_types: Vec<Ty> = match &item {
                    Ty::Tuple(list_types) if list_types.len() == list_items.len() => {
                        list_types.clone()
                    }
                    other => vec![other.item().unwrap_or(Ty::Any); list_items.len()],
                };
                for (inner, inner_ty) in list_items.iter().zip(list_types) {
                    Self::bind_comprehension_target(inner, inner_ty, map_scope);
                }
            }
            _ => {}
        }
    }

    fn fparts(
        &mut self,
        list_parts: &[FPart],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) {
        let inner = match pure {
            Pure::No | Pure::When => Pure::FString,
            other => other,
        };
        for part in list_parts {
            match part {
                FPart::Text { text } => self.check_at_skill(text),
                FPart::Field { value, spec, .. } => {
                    self.expr(value, context, flow, inner);
                    if let Some(list_spec) = spec {
                        self.fparts(list_spec, context, flow, inner);
                    }
                }
            }
        }
    }

    /// Warn of `{name}` in a plain string naming a variable in scope, and of `@skill`.
    fn check_plain_text(&mut self, text: &str, span: Span, context: &FunctionContext, flow: &Flow) {
        self.check_at_skill(text);
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                break;
            };
            let inside = &after[..close];
            let name = inside
                .split(['.', '!', ':', '['])
                .next()
                .unwrap_or_default();
            let is_name = !name.is_empty()
                && name
                    .chars()
                    .next()
                    .is_some_and(crate::lexer::Lexer::is_name_start)
                && name.chars().all(crate::lexer::Lexer::is_name_char);
            if is_name {
                let is_variable = flow.map_vars.contains_key(name)
                    || Self::in_comprehension(context, name)
                    || matches!(
                        self.symbols.meaning(self.module, context.id, name),
                        Meaning::Global(_)
                    );
                if is_variable {
                    self.report(
                        Diagnostic::new(
                            Code::NotFString,
                            span,
                            format!("this text is not an f-string; {{{inside}}} is not filled in"),
                        )
                        .with_note("write f\"…\" to fill it in"),
                    );
                    return;
                }
            }
            rest = &after[close + 1..];
        }
    }

    fn check_at_skill(&mut self, text: &str) {
        let module = self.symbols.module(self.module);
        if module.list_skills.is_empty() {
            return;
        }
        for (index, _) in text.match_indices('@') {
            let word: String = text[index + 1..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if word.is_empty() {
                continue;
            }
            let found = module
                .list_skills
                .iter()
                .find(|skill| skill.reference.alias == word || skill.name() == word);
            if let Some(skill) = found {
                let alias = skill.reference.alias.clone();
                self.report(
                    Diagnostic::new(
                        Code::AtSkill,
                        skill.reference.span,
                        format!("@{word} is plain text; it names no skill to the agent"),
                    )
                    .with_note(format!("write {{{alias}}} in an f-string")),
                );
                return;
            }
        }
    }

    fn name(
        &mut self,
        name: &str,
        span: Span,
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        for scope in context.list_comprehension_scopes.iter().rev() {
            if let Some(ty) = scope.get(name) {
                return ty.clone();
            }
        }
        if context.set_locals.contains(name) && pure != Pure::Constant {
            let Some(state) = flow.map_vars.get(name).cloned() else {
                return Ty::Any;
            };
            match state.assigned {
                Assigned::Yes => {}
                Assigned::Maybe(line) | Assigned::LoopEnded(line)
                    if !context.set_reported_unset.contains(name) =>
                {
                    context.set_reported_unset.insert(name.to_string());
                    let (code, message, note) = if matches!(state.assigned, Assigned::LoopEnded(_))
                    {
                        (
                            Code::LoopVariableAfterLoop,
                            format!("{name} is the for loop's variable, read after the loop"),
                            format!(
                                "keep what you need in another variable inside the loop at line {line}"
                            ),
                        )
                    } else {
                        (
                            Code::PossiblyUnset,
                            format!("{name} may be unset here"),
                            "it is not set on every path that reaches here; set it before the if, loop or try".to_string(),
                        )
                    };
                    self.report(Diagnostic::new(code, span, message).with_note(note));
                }
                Assigned::No
                    if !context.set_reported_unset.contains(name) && context.defer_depth == 0 =>
                {
                    context.set_reported_unset.insert(name.to_string());
                    self.report(
                        Diagnostic::new(
                            Code::PossiblyUnset,
                            span,
                            format!("{name} is read before it is set"),
                        )
                        .with_note("a name set anywhere in a task is its local; set it first"),
                    );
                }
                _ => {}
            }
            return if state.ty == Ty::Never {
                Ty::Any
            } else {
                state.ty
            };
        }
        match self.symbols.meaning(self.module, context.id, name) {
            Meaning::Global(index) => self.symbols.global_type(index),
            Meaning::Task(_) => {
                self.report(
                    Diagnostic::new(
                        Code::NotSupported,
                        span,
                        format!("{name} is a task, not a value"),
                    )
                    .with_note(
                        "Runa has no function values; call it, or pass it to Async or Defer",
                    ),
                );
                Ty::Any
            }
            Meaning::Handler => {
                self.report(
                    Diagnostic::new(
                        Code::UnknownTask,
                        span,
                        format!("{name} is a handler, which an event runs"),
                    )
                    .with_note("a handler is neither called nor read"),
                );
                Ty::Any
            }
            Meaning::Module(_) | Meaning::RunaModule | Meaning::TypingModule => {
                self.report(
                    Diagnostic::new(
                        Code::NotSupported,
                        span,
                        format!("{name} is a module, not a value"),
                    )
                    .with_note(format!("read a task or a global of it: {name}.<name>")),
                );
                Ty::Any
            }
            Meaning::Runa(runa_name) => {
                self.report(
                    Diagnostic::new(
                        Code::NotSupported,
                        span,
                        format!("{} is not a value", runa_name.as_str()),
                    )
                    .with_note("Runa has no function values; call it"),
                );
                Ty::Any
            }
            Meaning::Typing(_) => {
                self.report(Diagnostic::new(
                    Code::TypeMismatch,
                    span,
                    format!("{name} is a type, read only in annotations"),
                ));
                Ty::Any
            }
            Meaning::Builtin(builtin) if builtin.failure_kind().is_some() => {
                self.report(
                    Diagnostic::new(
                        Code::NotSupported,
                        span,
                        format!("{name} is a kind of failure, not a value"),
                    )
                    .with_note(format!("make one: {name}(\"…\")")),
                );
                Ty::Any
            }
            Meaning::Builtin(_) | Meaning::Print | Meaning::Isinstance => {
                self.report(
                    Diagnostic::new(
                        Code::NotSupported,
                        span,
                        format!("{name} is a function, not a value"),
                    )
                    .with_note("Runa has no function values; call it"),
                );
                Ty::Any
            }
            Meaning::Implicit(implicit) => self.implicit(implicit, name, span, context, pure),
            Meaning::Unresolved => Ty::Never,
            Meaning::Unknown => {
                self.unknown_name(name, span, context);
                Ty::Never
            }
        }
    }

    fn implicit(
        &mut self,
        implicit: ImplicitName,
        name: &str,
        span: Span,
        context: &FunctionContext,
        pure: Pure,
    ) -> Ty {
        match implicit {
            ImplicitName::Prompt => {
                if pure == Pure::Constant && context.id.is_none() && !context.is_handler {
                    return Ty::Str;
                }
                Ty::Str
            }
            ImplicitName::Error => {
                if context.defer_depth == 0 {
                    self.report(
                        Diagnostic::new(
                            Code::ErrorOutsideDefer,
                            span,
                            "error is read only in a block defer",
                        )
                        .with_note("catch the failure instead: try … except Failure as failure"),
                    );
                }
                Ty::Str
            }
            ImplicitName::Agent => {
                self.report(
                    Diagnostic::new(Code::UnknownField, span, "agent is read by its fields")
                        .with_note("read agent.model or agent.harness"),
                );
                Ty::Any
            }
            ImplicitName::Subject => {
                if !context.is_handler {
                    self.report(Diagnostic::new(Code::UnknownName, span, format!("{name} is read only in a handler"))
                            .with_note("a handler reads what set it off as subject; pass a task what it needs as an argument"),
                    );
                }
                Ty::Str
            }
        }
    }

    fn unknown_name(&mut self, name: &str, span: Span, context: &FunctionContext) {
        if let Some(runa_name) =
            RunaName::from_name(name).or_else(|| RunaName::from_rollrook_name(name))
        {
            let module_name = runa_name.module();
            self.report(
                Diagnostic::new(
                    Code::UnknownName,
                    span,
                    format!("{name} is not imported here"),
                )
                .with_note(format!(
                    "add it to from {module_name} import …: from {module_name} import {name}"
                )),
            );
            return;
        }
        if TypingName::from_name(name).is_some() {
            self.report(
                Diagnostic::new(
                    Code::UnknownName,
                    span,
                    format!("{name} is not imported here"),
                )
                .with_note(format!("from typing import {name}")),
            );
            return;
        }
        if let Some(note) = Symbols::refused_builtin(name) {
            let code = match name {
                "exec" | "eval" => Code::NotSupported,
                "set" | "frozenset" => Code::NotYetSupported,
                _ => Code::NotBuiltin,
            };
            self.report(
                Diagnostic::new(code, span, format!("{name} is not a Runa built-in"))
                    .with_note(note),
            );
            return;
        }
        if name.starts_with("__") && name.ends_with("__") {
            self.report(Diagnostic::new(
                Code::NotBuiltin,
                span,
                format!("Runa has no {name}"),
            ));
            return;
        }
        let mut diagnostic = Diagnostic::new(
            Code::UnknownName,
            span,
            format!("nothing is named {name} here"),
        )
        .with_label("not defined");
        if let Some(id) = context.id {
            let mut parent = self
                .symbols
                .table()
                .entry(id)
                .and_then(|entry| entry.parent);
            while let Some(parent_id) = parent {
                let Some(entry) = self.symbols.table().entry(parent_id) else {
                    break;
                };
                let mut set_outer = BTreeSet::new();
                Self::collect_locals(&entry.task.list_body, &mut set_outer);
                set_outer.extend(
                    entry
                        .task
                        .list_params
                        .iter()
                        .map(|param| param.name.name.clone()),
                );
                if set_outer.contains(name) {
                    diagnostic = diagnostic.with_note(format!(
                        "{name} is a variable of {}; an inner task is not a closure: pass it as an argument",
                        entry.task.name.name
                    ));
                    break;
                }
                parent = entry.parent;
            }
        }
        let mut list_known: Vec<String> = context.set_locals.iter().cloned().collect();
        list_known.extend(
            self.symbols
                .table()
                .names_seen_from(self.module, context.id),
        );
        if let Some(near) = Self::nearest(name, &list_known) {
            diagnostic = diagnostic.with_note(format!("did you mean {near}?"));
        }
        self.report(diagnostic);
    }

    fn nearest(name: &str, list_known: &[String]) -> Option<String> {
        list_known
            .iter()
            .filter(|known| known.as_str() != name)
            .map(|known| (Self::distance(name, known), known))
            .filter(|(distance, known)| *distance <= 2 && *distance < known.len())
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, known)| known.clone())
    }

    fn distance(left: &str, right: &str) -> usize {
        let list_right: Vec<char> = right.chars().collect();
        let mut list_previous: Vec<usize> = (0..=list_right.len()).collect();
        for (row, left_char) in left.chars().enumerate() {
            let mut list_current = vec![row + 1];
            for (column, right_char) in list_right.iter().enumerate() {
                let cost = usize::from(left_char != *right_char);
                let value = (list_previous[column] + cost)
                    .min(list_previous[column + 1] + 1)
                    .min(list_current[column] + 1);
                list_current.push(value);
            }
            list_previous = list_current;
        }
        list_previous[list_right.len()]
    }

    fn binary(&mut self, op: BinOp, left: &Ty, right: &Ty, span: Span) -> Ty {
        if !left.is_known() || !right.is_known() || *left == Ty::Never || *right == Ty::Never {
            return if op == BinOp::Div { Ty::Float } else { Ty::Any };
        }
        let symbol = match op {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::FloorDiv => "//",
            BinOp::Mod => "%",
            BinOp::Pow => "**",
            BinOp::BitOr => "|",
        };
        if left.is_number() && right.is_number() {
            let is_float = matches!(left, Ty::Float) || matches!(right, Ty::Float);
            return match op {
                BinOp::Div => Ty::Float,
                BinOp::Pow if !is_float => Ty::union(vec![Ty::Int, Ty::Float]),
                _ if is_float => Ty::Float,
                _ => Ty::Int,
            };
        }
        if op == BinOp::Mod && left.is_str() {
            self.report(
                Diagnostic::new(
                    Code::NotYetSupported,
                    span,
                    "Runa has no %-formatting of text",
                )
                .with_note("use an f-string"),
            );
            return Ty::Str;
        }
        let result = match (op, left, right) {
            (BinOp::Add, l, r) if l.is_str() && r.is_str() => Some(Ty::Str),
            (BinOp::Add, Ty::List(l), Ty::List(r)) => Some(Ty::List(Box::new(Ty::union(vec![
                (**l).clone(),
                (**r).clone(),
            ])))),
            (BinOp::Add, Ty::Tuple(l), Ty::Tuple(r)) => {
                Some(Ty::Tuple(l.iter().chain(r).cloned().collect()))
            }
            (BinOp::Add, Ty::Tuple(_) | Ty::TupleOf(_), Ty::Tuple(_) | Ty::TupleOf(_)) => {
                Some(Ty::TupleOf(Box::new(Ty::Any)))
            }
            (BinOp::Mul, l, r) if l.is_str() && r.fits(&Ty::Int) => Some(Ty::Str),
            (BinOp::Mul, l, r) if r.is_str() && l.fits(&Ty::Int) => Some(Ty::Str),
            (BinOp::Mul, Ty::List(item), r) if r.fits(&Ty::Int) => Some(Ty::List(item.clone())),
            (BinOp::Mul, l, Ty::List(item)) if l.fits(&Ty::Int) => Some(Ty::List(item.clone())),
            (BinOp::Mul, Ty::Tuple(_) | Ty::TupleOf(_), r) if r.fits(&Ty::Int) => {
                Some(Ty::TupleOf(Box::new(Ty::Any)))
            }
            _ => None,
        };
        if let Some(result) = result {
            return result;
        }
        if matches!(left, Ty::Union(_)) || matches!(right, Ty::Union(_)) {
            return Ty::Any;
        }
        self.report(
            Diagnostic::new(
                Code::TypeMismatch,
                span,
                format!(
                    "{} {symbol} {} does not compute",
                    Self::widen(left).display(),
                    Self::widen(right).display()
                ),
            )
            .with_note("convert one side first: str(n), int(text)"),
        );
        Ty::Any
    }

    fn compare(
        &mut self,
        left: &Expr,
        list_comparisons: &[(CmpOp, Expr)],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        let mut left_ty = self.expr(left, context, flow, pure);
        let mut left_expr = left;
        for (op, right) in list_comparisons {
            let right_ty = self.expr(right, context, flow, pure);
            match op {
                CmpOp::Is | CmpOp::IsNot => {
                    let is_none = matches!(right.kind, ExprKind::None)
                        || matches!(left_expr.kind, ExprKind::None);
                    if !is_none {
                        self.report(
                            Diagnostic::new(
                                Code::IsNotNone,
                                right.span,
                                "is compares only with None",
                            )
                            .with_note("compare values with == and !="),
                        );
                    }
                }
                CmpOp::In | CmpOp::NotIn => {
                    let is_container = matches!(
                        right_ty,
                        Ty::Any
                            | Ty::Never
                            | Ty::Str
                            | Ty::List(_)
                            | Ty::Tuple(_)
                            | Ty::TupleOf(_)
                            | Ty::Dict(..)
                            | Ty::Range
                            | Ty::Literal(_)
                            | Ty::Union(_)
                    );
                    if !is_container {
                        self.report(
                            Diagnostic::new(
                                Code::TypeMismatch,
                                right.span,
                                format!(
                                    "in looks inside a str, list, tuple, dict or range, not a {}",
                                    right_ty.display()
                                ),
                            )
                            .with_note(Self::iterable_note(&right_ty)),
                        );
                    } else if right_ty.is_str()
                        && left_ty.is_known()
                        && !left_ty.is_str()
                        && left_ty != Ty::Never
                    {
                        self.mismatch(
                            left_expr.span,
                            &left_ty,
                            &Ty::Str,
                            "what in looks for in a str",
                        );
                    }
                }
                CmpOp::Eq | CmpOp::Ne => {
                    self.check_literal_equal(left_expr, &left_ty, right, &right_ty)
                }
                CmpOp::Lt | CmpOp::Le | CmpOp::Gt | CmpOp::Ge => {
                    let is_ordered = (left_ty.is_number() && right_ty.is_number())
                        || (left_ty.is_str() && right_ty.is_str())
                        || !left_ty.is_known()
                        || !right_ty.is_known()
                        || matches!(
                            (&left_ty, &right_ty),
                            (Ty::List(_), Ty::List(_))
                                | (Ty::Tuple(_) | Ty::TupleOf(_), Ty::Tuple(_) | Ty::TupleOf(_))
                        )
                        || matches!(left_ty, Ty::Union(_))
                        || matches!(right_ty, Ty::Union(_));
                    if !is_ordered {
                        self.report(
                            Diagnostic::new(
                                Code::TypeMismatch,
                                right.span,
                                format!(
                                    "a {} and a {} have no order",
                                    left_ty.display(),
                                    right_ty.display()
                                ),
                            )
                            .with_note("compare numbers with numbers, and text with text"),
                        );
                    }
                }
            }
            left_ty = right_ty;
            left_expr = right;
        }
        Ty::Bool
    }

    fn check_literal_equal(&mut self, left: &Expr, left_ty: &Ty, right: &Expr, right_ty: &Ty) {
        let pairs = [
            (left, left_ty, right, right_ty),
            (right, right_ty, left, left_ty),
        ];
        for (_, declared, other, other_ty) in pairs {
            let Ty::Literal(list_lits) = declared else {
                continue;
            };
            let ExprKind::Str { value, .. } = &other.kind else {
                continue;
            };
            if matches!(other_ty, Ty::Literal(_)) && !list_lits.contains(&Lit::Str(value.clone())) {
                let is_variable = !matches!(left.kind, ExprKind::Str { .. })
                    || !matches!(right.kind, ExprKind::Str { .. });
                if is_variable {
                    self.report(
                        Diagnostic::new(
                            Code::LiteralNeverEqual,
                            other.span,
                            format!("a {} is never {value:?}", declared.display()),
                        )
                        .with_note("compare it with one of its values"),
                    );
                }
                return;
            }
        }
    }

    fn subscript(
        &mut self,
        value: &Expr,
        index: &Expr,
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        let container = self.expr(value, context, flow, pure);
        if let ExprKind::Slice { lower, upper, step } = &index.kind {
            for bound in [lower, upper, step].into_iter().flatten() {
                let ty = self.expr(bound, context, flow, pure);
                if !ty.fits(&Ty::optional(Ty::Int)) {
                    self.mismatch(bound.span, &ty, &Ty::Int, "a slice's bound");
                }
            }
            return match &container {
                Ty::Literal(_) => Ty::Str,
                Ty::Tuple(_) => Ty::TupleOf(Box::new(container.item().unwrap_or(Ty::Any))),
                Ty::Str | Ty::List(_) | Ty::TupleOf(_) | Ty::Any => container,
                other => {
                    self.report(
                        Diagnostic::new(
                            Code::TypeMismatch,
                            index.span,
                            format!("a {} cannot be sliced", other.display()),
                        )
                        .with_note("slice a str, a list or a tuple"),
                    );
                    Ty::Any
                }
            };
        }
        let index_ty = self.expr(index, context, flow, pure);
        match &container {
            Ty::Str | Ty::Literal(_) => {
                if !index_ty.fits(&Ty::Int) {
                    self.mismatch(index.span, &index_ty, &Ty::Int, "a str's index");
                }
                Ty::Str
            }
            Ty::List(item) | Ty::TupleOf(item) => {
                if !index_ty.fits(&Ty::Int) {
                    self.mismatch(index.span, &index_ty, &Ty::Int, "the index");
                }
                if **item == Ty::Never {
                    Ty::Any
                } else {
                    (**item).clone()
                }
            }
            Ty::Tuple(list_items) => {
                if !index_ty.fits(&Ty::Int) {
                    self.mismatch(index.span, &index_ty, &Ty::Int, "a tuple's index");
                }
                match &index.kind {
                    ExprKind::Int { value } => {
                        let length = i64::try_from(list_items.len()).unwrap_or(i64::MAX);
                        let position = if *value < 0 { length + value } else { *value };
                        usize::try_from(position)
                            .ok()
                            .and_then(|position| list_items.get(position))
                            .cloned()
                            .unwrap_or_else(|| {
                                self.report(Diagnostic::new(
                                    Code::TypeMismatch,
                                    index.span,
                                    format!("a tuple of {} has no item {value}", list_items.len()),
                                ));
                                Ty::Any
                            })
                    }
                    _ => Ty::union(list_items.clone()),
                }
            }
            Ty::Dict(key, item) => {
                if !index_ty.fits(key) && key.is_known() && **key != Ty::Never {
                    self.mismatch(index.span, &index_ty, key, "this key");
                }
                if **item == Ty::Never {
                    Ty::Any
                } else {
                    (**item).clone()
                }
            }
            Ty::Any | Ty::Never | Ty::Union(_) => Ty::Any,
            other => {
                self.report(
                    Diagnostic::new(
                        Code::TypeMismatch,
                        value.span,
                        format!("a {} cannot be indexed", other.display()),
                    )
                    .with_note("index a str, a list, a tuple or a dict"),
                );
                Ty::Any
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn attribute(
        &mut self,
        expr: &Expr,
        value: &Expr,
        attribute: &str,
        attribute_span: Span,
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        if let Some(meaning) = self.qualified_meaning(value, attribute, context) {
            return match meaning {
                Meaning::Global(index) => self.symbols.global_type(index),
                Meaning::Unresolved => Ty::Any,
                Meaning::Unknown => {
                    let prefix = Symbols::dotted(value).unwrap_or_default();
                    self.report(
                        Diagnostic::new(
                            Code::UnknownName,
                            attribute_span,
                            format!("{prefix} has no {attribute}"),
                        )
                        .with_note("a module brings its top-level tasks and globals"),
                    );
                    Ty::Any
                }
                _ => {
                    let dotted = Symbols::dotted(expr).unwrap_or_default();
                    self.report(
                        Diagnostic::new(
                            Code::NotSupported,
                            expr.span,
                            format!("{dotted} is not a value"),
                        )
                        .with_note("Runa has no function values; call it"),
                    );
                    Ty::Any
                }
            };
        }
        if value.as_name() == Some("agent") && self.is_implicit(value, context) {
            if ImplicitName::IMPLICIT_AGENT_FIELDS.contains(&attribute) {
                return Ty::Str;
            }
            self.report(
                Diagnostic::new(
                    Code::UnknownField,
                    attribute_span,
                    format!("agent has no {attribute}"),
                )
                .with_note("read agent.model or agent.harness"),
            );
            return Ty::Any;
        }
        let value_ty = self.expr(value, context, flow, pure);
        self.field(&value_ty, attribute, attribute_span)
    }

    fn is_implicit(&self, value: &Expr, context: &FunctionContext) -> bool {
        matches!(
            self.callee_meaning(value, context),
            Some(Meaning::Implicit(_))
        )
    }

    /// What `value.attribute` names when `value` is a module binding, `runa`, `rollrook` or
    /// `typing`.
    fn qualified_meaning(
        &self,
        value: &Expr,
        attribute: &str,
        context: &FunctionContext,
    ) -> Option<Meaning> {
        if let ExprKind::Name { name } = &value.kind {
            if context.set_locals.contains(name) || Self::in_comprehension(context, name) {
                return None;
            }
        }
        let prefix = Symbols::dotted(value)?;
        let first = prefix.split('.').next().unwrap_or_default();
        if context.set_locals.contains(first) {
            return None;
        }
        self.symbols.qualified(self.module, &prefix, attribute)
    }

    fn field(&mut self, value_ty: &Ty, attribute: &str, span: Span) -> Ty {
        if *value_ty == Ty::Never {
            return Ty::Never;
        }
        let found = match (value_ty, attribute) {
            (Ty::ShResult, "ok") => Some(Ty::Bool),
            (Ty::ShResult, "out") => Some(Ty::Str),
            (Ty::ShResult, "code") => Some(Ty::Int),
            (Ty::Job(result), "result") => Some((**result).clone()),
            (Ty::Job(_), "error") => Some(Ty::Str),
            (Ty::Job(_), "done") => Some(Ty::Bool),
            (Ty::Window, "app" | "title") => Some(Ty::Str),
            (Ty::Failure(_), "message") => Some(Ty::Str),
            (Ty::Any, "ok" | "done") => Some(Ty::Bool),
            (Ty::Any, "code") => Some(Ty::Int),
            (Ty::Any, "out" | "error" | "app" | "title" | "message") => Some(Ty::Str),
            (Ty::Any, "result") => Some(Ty::Any),
            (Ty::Union(list_members), _) => {
                let list_found: Option<Vec<Ty>> = list_members
                    .iter()
                    .map(|member| self.field_quiet(member, attribute))
                    .collect();
                list_found.map(Ty::union)
            }
            _ => None,
        };
        if let Some(found) = found {
            return found;
        }
        let is_method = Self::CHECKER_STR_METHODS.contains(&attribute)
            || Self::CHECKER_LIST_METHODS.contains(&attribute)
            || Self::CHECKER_DICT_METHODS.contains(&attribute);
        let has_without_none = matches!(value_ty, Ty::Union(_))
            && value_ty.may_be_none()
            && self
                .field_quiet(&value_ty.without_none(), attribute)
                .is_some();
        let (code, note) = if has_without_none {
            (
                Code::TypeMismatch,
                "rule None out first: if x is None: Fail(\"…\")".to_string(),
            )
        } else if is_method {
            (
                Code::NotSupported,
                "Runa has no function values; call the method".to_string(),
            )
        } else {
            (Code::UnknownField, Self::fields_note(value_ty))
        };
        self.report(
            Diagnostic::new(
                code,
                span,
                format!("a {} has no {attribute}", value_ty.display()),
            )
            .with_note(note),
        );
        Ty::Any
    }

    fn field_quiet(&self, value_ty: &Ty, attribute: &str) -> Option<Ty> {
        match (value_ty, attribute) {
            (Ty::ShResult, "ok") | (Ty::Job(_), "done") => Some(Ty::Bool),
            (Ty::ShResult, "out")
            | (Ty::Job(_), "error")
            | (Ty::Window, "app" | "title")
            | (Ty::Failure(_), "message") => Some(Ty::Str),
            (Ty::ShResult, "code") => Some(Ty::Int),
            (Ty::Job(result), "result") => Some((**result).clone()),
            (Ty::Any, _) => Some(Ty::Any),
            _ => None,
        }
    }

    fn fields_note(value_ty: &Ty) -> String {
        match value_ty {
            Ty::ShResult => "a ShResult has ok, out and code".to_string(),
            Ty::Job(_) => "a job has result, error and done".to_string(),
            Ty::Window => "a window has app and title".to_string(),
            Ty::Failure(_) => "a failure has message".to_string(),
            _ => "Runa's values have no attributes but their methods; ShResult, Job, Window and Failure have fields".to_string(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn call(
        &mut self,
        expr: &Expr,
        function: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        let meaning = self.callee_meaning(function, context);
        match meaning {
            Some(Meaning::Task(id)) => {
                self.refuse_step(expr.span, pure, "a task call", false);
                self.task_arguments(id, expr.span, list_args, list_keywords, context, flow)
            }
            Some(Meaning::Runa(runa_name)) => {
                if runa_name.is_statement_only() {
                    self.runa_call(
                        runa_name,
                        expr,
                        list_args,
                        list_keywords,
                        context,
                        flow,
                        pure,
                    );
                    self.statement_only(expr);
                    return Ty::Any;
                }
                self.runa_call(
                    runa_name,
                    expr,
                    list_args,
                    list_keywords,
                    context,
                    flow,
                    pure,
                )
            }
            Some(Meaning::Builtin(builtin)) => {
                self.builtin_call(builtin, expr, list_args, list_keywords, context, flow, pure)
            }
            Some(Meaning::Print) => {
                self.print_call(expr, list_args, list_keywords, context, flow, pure);
                self.statement_only(expr);
                Ty::None
            }
            Some(Meaning::Isinstance) => {
                if let [value, types] = list_args {
                    self.expr(value, context, flow, pure);
                    self.isinstance_types(types, context);
                } else {
                    self.report(Diagnostic::new(
                        Code::ArityMismatch,
                        expr.span,
                        "isinstance takes a value and a type",
                    ));
                }
                Ty::Bool
            }
            Some(Meaning::Handler) => {
                let name = Parser::last_name(function).unwrap_or_default();
                self.report(
                    Diagnostic::new(
                        Code::UnknownTask,
                        function.span,
                        format!("{name} is a handler, which an event runs"),
                    )
                    .with_note("a handler is not called; move the steps into a task both can call"),
                );
                Ty::Any
            }
            Some(Meaning::Unresolved) => {
                for arg in list_args {
                    self.expr(arg, context, flow, pure);
                }
                Ty::Any
            }
            Some(Meaning::Unknown) if matches!(function.kind, ExprKind::Attribute { .. }) => {
                let prefix = match &function.kind {
                    ExprKind::Attribute { value, attribute } => (
                        Symbols::dotted(value).unwrap_or_default(),
                        attribute.name.clone(),
                    ),
                    _ => (String::new(), String::new()),
                };
                self.report(
                    Diagnostic::new(
                        Code::UnknownTask,
                        function.span,
                        format!("{} has no task named {}", prefix.0, prefix.1),
                    )
                    .with_note("a module brings its top-level tasks and globals"),
                );
                Ty::Any
            }
            Some(Meaning::Unknown) => {
                let name = function.as_name().unwrap_or_default().to_string();
                self.unknown_name(&name, function.span, context);
                for arg in list_args {
                    self.expr(arg, context, flow, pure);
                }
                Ty::Any
            }
            Some(
                Meaning::Typing(_)
                | Meaning::Module(_)
                | Meaning::RunaModule
                | Meaning::TypingModule
                | Meaning::Global(_)
                | Meaning::Implicit(_),
            ) => {
                let written = Symbols::dotted(function).unwrap_or_default();
                self.report(
                    Diagnostic::new(
                        Code::NotSupported,
                        function.span,
                        format!("{written} is not called"),
                    )
                    .with_note("Runa has no function values"),
                );
                Ty::Any
            }
            None => self.method_call(
                expr,
                function,
                list_args,
                list_keywords,
                context,
                flow,
                pure,
            ),
        }
    }

    fn refuse_step(&mut self, span: Span, pure: Pure, what: &str, is_async: bool) {
        let refused = match pure {
            Pure::No => None,
            Pure::FString => Some((
                Code::HiddenStep,
                format!("{what} inside an f-string's braces would be a hidden step"),
                "keep it in a variable first",
            )),
            Pure::Comprehension if is_async => None,
            Pure::Comprehension => Some((
                Code::StepInComprehension,
                format!("{what} inside a comprehension"),
                "write a for loop, so each step shows in the trace",
            )),
            Pure::Constant => Some((
                Code::GlobalNeedsRun,
                format!("{what} needs the run, and this is fixed before it"),
                "a global, a default and a rule's text are computed by the compiler; do it in a task",
            )),
            Pure::When if what == "a task call" || is_async => Some((
                Code::HiddenStep,
                format!("{what} in when= would run each time the event happens"),
                "test only what the handler can compute; call tasks in its body",
            )),
            Pure::When => None,
        };
        if let Some((code, message, note)) = refused {
            self.report(Diagnostic::new(code, span, message).with_note(note));
        }
    }

    /// Check a task's arguments against its parameters. Returns what the task returns.
    fn task_arguments(
        &mut self,
        id: FunctionId,
        span: Span,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) -> Ty {
        let Some(entry) = self.symbols.table().entry(id) else {
            return Ty::Any;
        };
        let task = entry.task;
        let task_module = entry.module;
        let list_params = &task.list_params;
        let mut list_given: Vec<bool> = vec![false; list_params.len()];
        for (position, arg) in list_args.iter().enumerate() {
            let ty = self.expr(arg, context, flow, Pure::No);
            match list_params.get(position) {
                Some(param) => {
                    list_given[position] = true;
                    self.check_argument(param, task_module, &ty, arg.span);
                }
                None => {
                    self.report(Diagnostic::new(
                        Code::ArityMismatch,
                        arg.span,
                        format!("{} takes {} arguments", task.name.name, list_params.len()),
                    ));
                    break;
                }
            }
        }
        for keyword in list_keywords {
            let ty = self.expr(&keyword.value, context, flow, Pure::No);
            match list_params
                .iter()
                .position(|param| param.name.name == keyword.name.name)
            {
                Some(position) if list_given[position] => self.report(Diagnostic::new(
                    Code::ArityMismatch,
                    keyword.name.span,
                    format!("{} is given twice", keyword.name.name),
                )),
                Some(position) => {
                    list_given[position] = true;
                    self.check_argument(
                        &list_params[position],
                        task_module,
                        &ty,
                        keyword.value.span,
                    );
                }
                None => self.report(Diagnostic::new(
                    Code::ArityMismatch,
                    keyword.name.span,
                    format!("{} has no parameter {}", task.name.name, keyword.name.name),
                )),
            }
        }
        let list_missing: Vec<&str> = list_params
            .iter()
            .zip(&list_given)
            .filter(|(param, given)| !**given && param.default.is_none())
            .map(|(param, _)| param.name.name.as_str())
            .collect();
        if !list_missing.is_empty() {
            self.report(
                Diagnostic::new(
                    Code::ArityMismatch,
                    span,
                    format!(
                        "{} is not given {}",
                        task.name.name,
                        list_missing.join(", ")
                    ),
                )
                .with_note("give every parameter without a default a value"),
            );
        }
        self.task_returns(id)
    }

    fn check_argument(
        &mut self,
        param: &crate::ast::Param,
        task_module: ModuleId,
        ty: &Ty,
        span: Span,
    ) {
        let Some(annotation) = &param.annotation else {
            return;
        };
        let declared = Checker::annotation_type(self.symbols, task_module, annotation);
        if !ty.fits(&declared) {
            self.mismatch(
                span,
                ty,
                &declared,
                &format!("the argument for {}", param.name.name),
            );
        }
    }

    /// What a task returns: its annotation, else `None` when it returns no value, else unknown.
    pub fn task_returns(&mut self, id: FunctionId) -> Ty {
        let Some(entry) = self.symbols.table().entry(id) else {
            return Ty::Any;
        };
        let task = entry.task;
        let module = entry.module;
        if let Some(returns) = &task.returns {
            return Checker::annotation_type(self.symbols, module, returns);
        }
        if Self::returns_value(&task.list_body) {
            Ty::Any
        } else {
            Ty::None
        }
    }

    fn returns_value(list_body: &[Stmt]) -> bool {
        list_body.iter().any(|statement| match &statement.kind {
            StmtKind::Return { value } => value.is_some(),
            StmtKind::If {
                list_branches,
                otherwise,
            } => {
                list_branches
                    .iter()
                    .any(|branch| Self::returns_value(&branch.list_body))
                    || otherwise
                        .as_ref()
                        .is_some_and(|block| Self::returns_value(&block.list_body))
            }
            StmtKind::For { list_body, .. } | StmtKind::While { list_body, .. } => {
                Self::returns_value(list_body)
            }
            StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            } => {
                Self::returns_value(list_body)
                    || list_handlers
                        .iter()
                        .any(|clause| Self::returns_value(&clause.list_body))
                    || [otherwise, finally]
                        .into_iter()
                        .flatten()
                        .any(|block| Self::returns_value(&block.list_body))
            }
            _ => false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn runa_call(
        &mut self,
        runa_name: RunaName,
        expr: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        if let Some(call) = runa_name.rollrook_call() {
            self.refuse_step(expr.span, pure, "a call to RollRook", false);
            return self.rollrook_call(call, expr, list_args, list_keywords, context, flow, pure);
        }
        let what = if runa_name.is_turn() {
            "an agent turn"
        } else if runa_name.is_outside() {
            if runa_name == RunaName::Sh {
                "Sh"
            } else {
                "a window query"
            }
        } else {
            ""
        };
        if !what.is_empty() {
            self.refuse_step(expr.span, pure, what, false);
        }
        let signature: (&[&str], &[&str]) = match runa_name {
            RunaName::Notify
            | RunaName::AskUser
            | RunaName::ListEvents
            | RunaName::ListMail
            | RunaName::ReadMail => return Ty::Any,
            RunaName::Do | RunaName::Ask | RunaName::AskText | RunaName::AskList => {
                (&["text"], &["on"])
            }
            RunaName::AskChoice => (&["question", "options"], &["on"]),
            RunaName::AskWindow | RunaName::AskWindows => (&["question"], &["among", "on"]),
            RunaName::Sh => (&["command"], &[]),
            RunaName::GetWindows => (&["app"], &[]),
            RunaName::GetWindow => (&["app"], &["title"]),
            RunaName::StageWindows => (&[], &[]),
            RunaName::Warn | RunaName::Fail | RunaName::Failure => (&["text"], &[]),
            RunaName::Wait => {
                for arg in list_args {
                    let ty = self.expr(arg, context, flow, pure);
                    if !matches!(ty, Ty::Job(_) | Ty::Any) {
                        self.report(
                            Diagnostic::new(
                                Code::NotAJob,
                                arg.span,
                                format!("a {} is not a job", ty.display()),
                            )
                            .with_note(
                                "Wait takes the jobs Async gave; Wait() waits for every one",
                            ),
                        );
                    }
                }
                return Ty::None;
            }
            RunaName::Async => {
                self.refuse_step(expr.span, pure, "Async", true);
                return self.async_call(expr, list_args, list_keywords, context, flow);
            }
            RunaName::After | RunaName::Every => {
                self.refuse_timer(expr.span, pure, runa_name);
                return self.timer_call(runa_name, expr, list_args, list_keywords, context, flow);
            }
            RunaName::Sleep => {
                let list_types = self.runa_arguments(
                    runa_name,
                    expr,
                    &["seconds"],
                    &[],
                    list_args,
                    list_keywords,
                    context,
                    flow,
                    pure,
                );
                if let (Some(seconds), Some(ty)) = (
                    Self::positional_or_keyword(list_args, list_keywords, "seconds"),
                    list_types.first(),
                ) {
                    self.check_seconds(runa_name, seconds, ty);
                }
                return Ty::None;
            }
            RunaName::Cancel => {
                let list_types = self.runa_arguments(
                    runa_name,
                    expr,
                    &["timer"],
                    &[],
                    list_args,
                    list_keywords,
                    context,
                    flow,
                    pure,
                );
                if let (Some(timer), Some(ty)) = (list_args.first(), list_types.first())
                    && !ty.fits(&Ty::Timer)
                {
                    self.report(
                        Diagnostic::new(
                            Code::NotATimer,
                            timer.span,
                            format!("a {} is not a timer", Self::widen(ty).display()),
                        )
                        .with_note("Cancel takes the timer After or Every gave"),
                    );
                }
                return Ty::None;
            }
            RunaName::Skill => {
                self.report(
                    Diagnostic::new(
                        Code::SkillOutsideGlobal,
                        expr.span,
                        "a Skill is declared as a global",
                    )
                    .with_note(
                        "write it at the top level: design = Skill(\"./skills/frontend-design\")",
                    ),
                );
                return Ty::Skill;
            }
            RunaName::MaxRounds => {
                self.report(
                    Diagnostic::new(
                        Code::MaxRoundsPlace,
                        expr.span,
                        "MaxRounds stands only as the first operand of a while condition's and",
                    )
                    .with_note("write while MaxRounds(5) and …:"),
                );
                return Ty::Any;
            }
            RunaName::OnStart
            | RunaName::OnEdit
            | RunaName::OnCommand
            | RunaName::OnPrompt
            | RunaName::OnIdle => {
                self.report(
                    Diagnostic::new(
                        Code::NotInRuna,
                        expr.span,
                        format!("{} is a decorator", runa_name.as_str()),
                    )
                    .with_note("write it as @… on a top-level def"),
                );
                return Ty::Any;
            }
            RunaName::Window | RunaName::Job | RunaName::ShResult | RunaName::Timer => {
                self.report(Diagnostic::new(
                    Code::NotSupported,
                    expr.span,
                    format!("{} is a type, which is not called", runa_name.as_str()),
                ));
                return Ty::Any;
            }
            RunaName::Rule | RunaName::Start | RunaName::Defer => return Ty::None,
        };
        let (list_positional, list_named) = signature;
        let list_types = self.runa_arguments(
            runa_name,
            expr,
            list_positional,
            list_named,
            list_args,
            list_keywords,
            context,
            flow,
            pure,
        );
        let text_index = 0;
        if let (Some(first), Some(first_ty)) = (list_args.first(), list_types.first()) {
            if !list_positional.is_empty() && text_index == 0 {
                match runa_name {
                    RunaName::GetWindows | RunaName::GetWindow | RunaName::Sh => {
                        if !first_ty.fits(&Ty::Str) {
                            self.mismatch(first.span, first_ty, &Ty::Str, "this");
                        }
                    }
                    _ => self.expect_text(first, first_ty),
                }
            }
        }
        match runa_name {
            RunaName::Do | RunaName::Warn => Ty::None,
            RunaName::Fail => Ty::Never,
            RunaName::Failure => Ty::Failure(FailureKind::Failure),
            RunaName::Ask => Ty::Bool,
            RunaName::AskText => Ty::Str,
            RunaName::AskList => Ty::List(Box::new(Ty::Str)),
            RunaName::AskChoice => self.choice_type(list_args.get(1)),
            RunaName::AskWindow | RunaName::GetWindow => Ty::optional(Ty::Window),
            RunaName::AskWindows | RunaName::GetWindows | RunaName::StageWindows => {
                Ty::List(Box::new(Ty::Window))
            }
            RunaName::Sh => Ty::ShResult,
            _ => Ty::Any,
        }
    }

    /// Check a call of a function of `rollrook`: its arguments, by position or keyword, against its
    /// parameters. Returns what it gives.
    #[allow(clippy::too_many_arguments)]
    fn rollrook_call(
        &mut self,
        call: RollRookCall,
        expr: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        let list_params = call.params();
        let takes = list_params
            .iter()
            .map(|(param, _)| *param)
            .collect::<Vec<_>>()
            .join(", ");
        let mut list_types: Vec<Option<Ty>> = vec![None; list_params.len()];
        for (position, arg) in list_args.iter().enumerate() {
            let ty = self.expr(arg, context, flow, pure);
            match list_types.get_mut(position) {
                Some(slot) => *slot = Some(ty),
                None => self.report(
                    Diagnostic::new(
                        Code::ArityMismatch,
                        arg.span,
                        format!(
                            "{} takes {} arguments at most",
                            call.as_str(),
                            list_params.len()
                        ),
                    )
                    .with_note(format!("it takes {takes}")),
                ),
            }
        }
        for keyword in list_keywords {
            let name = keyword.name.name.as_str();
            let ty = self.expr(&keyword.value, context, flow, pure);
            let Some(position) = list_params.iter().position(|(param, _)| *param == name) else {
                self.report(
                    Diagnostic::new(
                        Code::ArityMismatch,
                        keyword.name.span,
                        format!("{} takes no {name}=", call.as_str()),
                    )
                    .with_note(format!("it takes {takes}")),
                );
                continue;
            };
            if list_types[position].is_some() {
                self.report(Diagnostic::new(
                    Code::ArityMismatch,
                    keyword.name.span,
                    format!("{name} is given twice"),
                ));
                continue;
            }
            list_types[position] = Some(ty);
        }
        for ((param, default), ty) in list_params.iter().zip(&list_types) {
            if default.is_none() && ty.is_none() {
                self.report(Diagnostic::new(
                    Code::ArityMismatch,
                    expr.span,
                    format!("{} takes {param}", call.as_str()),
                ));
            }
        }
        let list_bound = RunaName::bound_arguments(call, list_args, list_keywords);
        for (((param, _), ty), bound) in list_params.iter().zip(&list_types).zip(&list_bound) {
            let (Some(ty), Some(arg)) = (ty, bound) else {
                continue;
            };
            let expected = match *param {
                "title" | "body" | "question" => {
                    self.expect_text(arg, ty);
                    continue;
                }
                "level" => {
                    if let Some(level) = arg.as_str()
                        && !RollRookCall::ROLLROOK_NOTIFY_LEVELS.contains(&level)
                    {
                        self.report(
                            Diagnostic::new(
                                Code::TypeMismatch,
                                arg.span,
                                format!("{level:?} is not a level of Notify"),
                            )
                            .with_note("level is \"info\", \"warning\" or \"error\""),
                        );
                        continue;
                    }
                    Ty::Str
                }
                "choices" => Ty::optional(Ty::union(vec![
                    Ty::List(Box::new(Ty::Str)),
                    Ty::TupleOf(Box::new(Ty::Str)),
                ])),
                "days" | "limit" => Ty::Int,
                "query" => Ty::optional(Ty::Str),
                "unread" => Ty::Bool,
                "id" => Ty::union(vec![Ty::Str, Ty::Int]),
                _ => Ty::Any,
            };
            if !ty.fits(&expected) {
                self.mismatch(arg.span, ty, &expected, &format!("{param}="));
            }
        }
        let record = || Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str));
        match call {
            RollRookCall::Notify => Ty::None,
            RollRookCall::AskUser => match list_bound.get(1).copied().flatten() {
                Some(choices) if !matches!(choices.kind, ExprKind::None) => {
                    self.choice_type(Some(choices))
                }
                _ => Ty::Str,
            },
            RollRookCall::ListEvents | RollRookCall::ListMail => Ty::List(Box::new(record())),
            RollRookCall::ReadMail => record(),
        }
    }

    /// Check the arguments of a Runa function against its parameters, and `on=` and `among=`
    /// against windows. Returns the types of the positional arguments.
    #[allow(clippy::too_many_arguments)]
    fn runa_arguments(
        &mut self,
        runa_name: RunaName,
        expr: &Expr,
        list_positional: &[&str],
        list_named: &[&str],
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Vec<Ty> {
        let mut list_types = Vec::new();
        for arg in list_args {
            list_types.push(self.expr(arg, context, flow, pure));
        }
        let mut set_given: BTreeSet<&str> = BTreeSet::new();
        for keyword in list_keywords {
            let name = keyword.name.name.as_str();
            let ty = self.expr(&keyword.value, context, flow, pure);
            if let Some(position) = list_positional.iter().position(|param| *param == name) {
                if position < list_args.len() {
                    self.report(Diagnostic::new(
                        Code::ArityMismatch,
                        keyword.name.span,
                        format!("{name} is given twice"),
                    ));
                }
                set_given.insert(list_positional[position]);
                if list_types.len() == position {
                    list_types.push(ty);
                }
                continue;
            }
            if !list_named.contains(&name) {
                self.report(
                    Diagnostic::new(
                        Code::ArityMismatch,
                        keyword.name.span,
                        format!("{} takes no {name}=", runa_name.as_str()),
                    )
                    .with_note(Self::takes_note(list_named)),
                );
                continue;
            }
            match name {
                "on" => {
                    let is_windows =
                        ty.fits(&Ty::Window) || ty.fits(&Ty::List(Box::new(Ty::Window)));
                    if !is_windows {
                        self.mismatch(
                            keyword.value.span,
                            &ty,
                            &Ty::union(vec![Ty::Window, Ty::List(Box::new(Ty::Window))]),
                            "on=",
                        );
                    }
                }
                "among" if !ty.fits(&Ty::List(Box::new(Ty::Window))) => {
                    self.mismatch(
                        keyword.value.span,
                        &ty,
                        &Ty::List(Box::new(Ty::Window)),
                        "among=",
                    );
                }
                "title" if !ty.fits(&Ty::optional(Ty::Str)) => {
                    self.mismatch(keyword.value.span, &ty, &Ty::Str, "title=");
                }
                _ => {}
            }
        }
        let given = list_args.len() + set_given.len();
        if list_args.len() > list_positional.len() {
            self.report(
                Diagnostic::new(
                    Code::ArityMismatch,
                    expr.span,
                    format!(
                        "{} takes {} positional arguments",
                        runa_name.as_str(),
                        list_positional.len()
                    ),
                )
                .with_note(Self::takes_note(list_named)),
            );
        } else if given < list_positional.len() && runa_name != RunaName::Failure {
            self.report(Diagnostic::new(
                Code::ArityMismatch,
                expr.span,
                format!(
                    "{} takes {}",
                    runa_name.as_str(),
                    list_positional.join(", ")
                ),
            ));
        }
        if runa_name == RunaName::AskChoice {
            if let (Some(options), Some(options_ty)) = (list_args.get(1), list_types.get(1)) {
                let is_text_list = options_ty.fits(&Ty::List(Box::new(Ty::Str)))
                    || options_ty.fits(&Ty::TupleOf(Box::new(Ty::Str)));
                if !is_text_list {
                    self.mismatch(
                        options.span,
                        options_ty,
                        &Ty::List(Box::new(Ty::Str)),
                        "the options",
                    );
                }
            }
        }
        list_types
    }

    fn takes_note(list_named: &[&str]) -> String {
        if list_named.is_empty() {
            "it takes no keyword arguments".to_string()
        } else {
            format!(
                "it takes {}",
                list_named
                    .iter()
                    .map(|name| format!("{name}="))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }

    /// The type `AskChoice` answers with: a `Literal` of its options when they are known.
    fn choice_type(&self, options: Option<&Expr>) -> Ty {
        let Some(options) = options else {
            return Ty::Str;
        };
        let list_values: Option<Vec<Lit>> = match &options.kind {
            ExprKind::List { list_items } | ExprKind::Tuple { list_items } => list_items
                .iter()
                .map(|item| item.as_str().map(|text| Lit::Str(text.to_string())))
                .collect(),
            ExprKind::Name { name } => match self.symbols.meaning(self.module, None, name) {
                Meaning::Global(index) => match self.symbols.constant(index) {
                    Some(Constant::List { list_items } | Constant::Tuple { list_items }) => {
                        list_items
                            .iter()
                            .map(|item| match item {
                                Constant::Str { value } => Some(Lit::Str(value.clone())),
                                _ => None,
                            })
                            .collect()
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        match list_values {
            Some(list_values) if !list_values.is_empty() => Ty::Literal(list_values),
            _ => Ty::Str,
        }
    }

    fn async_call(
        &mut self,
        expr: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) -> Ty {
        let Some(task) = list_args.first() else {
            self.report(
                Diagnostic::new(
                    Code::ArityMismatch,
                    expr.span,
                    "Async takes a task, then its arguments",
                )
                .with_note("write Async(task, …)"),
            );
            return Ty::Job(Box::new(Ty::Any));
        };
        if let ExprKind::Call { function, .. } = &task.kind {
            let name = Parser::last_name(function).unwrap_or("this");
            self.report(
                Diagnostic::new(Code::CallsNow, task.span, format!("this runs {name} now"))
                    .with_note(format!(
                        "write Async({name}, …), and the arguments after it"
                    )),
            );
            return Ty::Job(Box::new(Ty::Any));
        }
        match self.callee_meaning(task, context) {
            Some(Meaning::Task(id)) => {
                let result = self.task_arguments(
                    id,
                    expr.span,
                    &list_args[1..],
                    list_keywords,
                    context,
                    flow,
                );
                Ty::Job(Box::new(result))
            }
            Some(Meaning::Handler) => {
                self.report(
                    Diagnostic::new(
                        Code::UnknownTask,
                        task.span,
                        "a handler is not started as a job",
                    )
                    .with_note("move the steps into a task"),
                );
                Ty::Job(Box::new(Ty::Any))
            }
            Some(Meaning::Unresolved) => Ty::Job(Box::new(Ty::Any)),
            _ => {
                self.report(
                    Diagnostic::new(Code::UnknownTask, task.span, "Async starts a task")
                        .with_note("name a task: Async(task, …)"),
                );
                Ty::Job(Box::new(Ty::Any))
            }
        }
    }

    /// Refuse `After` or `Every` where a step may not stand: in an f-string, a comprehension, a
    /// global's value or a handler's `when=`.
    fn refuse_timer(&mut self, span: Span, pure: Pure, runa_name: RunaName) {
        if pure == Pure::When {
            self.report(
                Diagnostic::new(
                    Code::HiddenStep,
                    span,
                    format!(
                        "{} in when= would set a timer each time the event happens",
                        runa_name.as_str()
                    ),
                )
                .with_note("set timers in the handler's body"),
            );
            return;
        }
        self.refuse_step(span, pure, runa_name.as_str(), false);
    }

    /// The argument given by position, else by keyword, of a name.
    fn positional_or_keyword<'a>(
        list_args: &'a [Expr],
        list_keywords: &'a [KeywordArg],
        name: &str,
    ) -> Option<&'a Expr> {
        list_args.first().or_else(|| {
            list_keywords
                .iter()
                .find(|keyword| keyword.name.name == name)
                .map(|keyword| &keyword.value)
        })
    }

    /// The value of a number literal, a negated one, or a global number.
    fn constant_number(&self, expr: &Expr) -> Option<f64> {
        match &expr.kind {
            ExprKind::Float { value } => Some(*value),
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.constant_number(operand).map(|value| -value),
            ExprKind::Name { name } => match self.symbols.meaning(self.module, None, name) {
                Meaning::Global(index) => match self.symbols.constant(index) {
                    Some(Constant::Float { value }) => Some(*value),
                    Some(Constant::Int { value }) => Some(*value as f64),
                    _ => None,
                },
                _ => None,
            },
            _ => self.constant_int(expr).map(|value| value as f64),
        }
    }

    /// Check the seconds of `Sleep`, `After` or `Every`: a number, and, when known before the run,
    /// 0 or more, or at least [`runa_bin::Op::TIMER_EVERY_MIN_SECONDS`] for `Every`.
    fn check_seconds(&mut self, runa_name: RunaName, seconds: &Expr, ty: &Ty) {
        if !ty.fits(&Ty::Float) {
            self.report(
                Diagnostic::new(
                    Code::SecondsNotNumber,
                    seconds.span,
                    format!(
                        "the seconds are an int or a float, not {}",
                        Self::widen(ty).display()
                    ),
                )
                .with_note(if runa_name == RunaName::Sleep {
                    "write Sleep(5)".to_string()
                } else {
                    format!("write {}(5, task, …)", runa_name.as_str())
                }),
            );
            return;
        }
        let Some(value) = self.constant_number(seconds) else {
            return;
        };
        let least = if runa_name == RunaName::Every {
            runa_bin::Op::TIMER_EVERY_MIN_SECONDS
        } else {
            0.0
        };
        if value.is_nan() || value < least {
            let note = if runa_name == RunaName::Every {
                "Every runs its task at most once a second; give it 1 or more"
            } else {
                "give it 0 or more"
            };
            self.report(
                Diagnostic::new(
                    Code::SecondsOutOfRange,
                    seconds.span,
                    format!("{} cannot wait {value} seconds", runa_name.as_str()),
                )
                .with_note(note),
            );
        }
    }

    fn timer_call(
        &mut self,
        runa_name: RunaName,
        expr: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
    ) -> Ty {
        let name = runa_name.as_str();
        let (Some(seconds), Some(task)) = (list_args.first(), list_args.get(1)) else {
            if let Some(first) = list_args.first() {
                self.expr(first, context, flow, Pure::No);
            }
            self.report(
                Diagnostic::new(
                    Code::ArityMismatch,
                    expr.span,
                    format!("{name} takes the seconds, a task, then its arguments"),
                )
                .with_note(format!("write {name}(5, task, …)")),
            );
            return Ty::Timer;
        };
        let mut is_refused = false;
        for arg in [seconds, task] {
            if let ExprKind::Call { function, .. } = &arg.kind
                && matches!(
                    self.callee_meaning(function, context),
                    Some(Meaning::Task(_) | Meaning::Handler)
                )
            {
                let called = Parser::last_name(function).unwrap_or("this");
                self.report(
                    Diagnostic::new(Code::CallsNow, arg.span, format!("this runs {called} now"))
                        .with_note(format!(
                            "write {name}(5, {called}, …), and the arguments after it"
                        )),
                );
                is_refused = true;
            }
        }
        if is_refused {
            return Ty::Timer;
        }
        if matches!(
            self.callee_meaning(seconds, context),
            Some(Meaning::Task(_) | Meaning::Handler)
        ) {
            let named = Parser::last_name(seconds).unwrap_or("task");
            self.report(
                Diagnostic::new(
                    Code::SecondsNotNumber,
                    seconds.span,
                    format!("{name} takes the seconds before the task"),
                )
                .with_note(format!("write {name}(5, {named}, …)")),
            );
            return Ty::Timer;
        }
        let seconds_ty = self.expr(seconds, context, flow, Pure::No);
        self.check_seconds(runa_name, seconds, &seconds_ty);
        match self.callee_meaning(task, context) {
            Some(Meaning::Task(id)) => {
                self.task_arguments(id, expr.span, &list_args[2..], list_keywords, context, flow);
            }
            Some(Meaning::Handler) => {
                self.report(
                    Diagnostic::new(
                        Code::UnknownTask,
                        task.span,
                        "a handler is not run by a timer",
                    )
                    .with_note("move the steps into a task"),
                );
            }
            Some(Meaning::Unresolved) => {}
            _ => {
                self.report(
                    Diagnostic::new(Code::UnknownTask, task.span, format!("{name} runs a task"))
                        .with_note(format!("name a task: {name}(5, task, …)")),
                );
            }
        }
        Ty::Timer
    }

    #[allow(clippy::too_many_arguments)]
    fn builtin_call(
        &mut self,
        builtin: Builtin,
        expr: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        let is_generator_ok = Self::CHECKER_GENERATOR_CALLS.contains(&builtin.as_str());
        let mut list_types = Vec::new();
        for arg in list_args {
            let ty = match &arg.kind {
                ExprKind::Generator {
                    element,
                    list_generators,
                } if is_generator_ok && list_args.len() == 1 => {
                    let item = self.comprehension(
                        list_generators,
                        context,
                        flow,
                        pure,
                        |checker, context, flow, inner| {
                            vec![checker.expr(element, context, flow, inner)]
                        },
                    );
                    Ty::List(Box::new(item[0].clone()))
                }
                _ => self.expr(arg, context, flow, pure),
            };
            list_types.push(ty);
        }
        let mut map_keywords: BTreeMap<&str, Ty> = BTreeMap::new();
        for keyword in list_keywords {
            let ty = self.expr(&keyword.value, context, flow, pure);
            map_keywords.insert(keyword.name.name.as_str(), ty);
        }
        let (min_args, max_args, list_allowed): (usize, usize, &[&str]) = match builtin {
            Builtin::Len
            | Builtin::Abs
            | Builtin::Reversed
            | Builtin::Any
            | Builtin::All
            | Builtin::Repr => (1, 1, &[]),
            Builtin::Range => (1, 3, &[]),
            Builtin::Str | Builtin::Float | Builtin::Bool | Builtin::List | Builtin::Tuple => {
                (0, 1, &[])
            }
            Builtin::Int => (0, 2, &["base"]),
            Builtin::Dict => (0, 1, &["*"]),
            Builtin::Enumerate => (1, 2, &["start"]),
            Builtin::Zip => (0, usize::MAX, &["strict"]),
            Builtin::Min | Builtin::Max => (1, usize::MAX, &["default"]),
            Builtin::Sum => (1, 2, &["start"]),
            Builtin::Sorted => (1, 1, &["reverse"]),
            Builtin::Round => (1, 2, &["ndigits"]),
            Builtin::Failure
            | Builtin::ValueError
            | Builtin::TypeError
            | Builtin::KeyError
            | Builtin::IndexError
            | Builtin::ZeroDivisionError => (0, 1, &[]),
        };
        if list_args.len() < min_args || list_args.len() > max_args {
            self.report(Diagnostic::new(
                Code::ArityMismatch,
                expr.span,
                format!(
                    "{} does not take {} arguments",
                    builtin.as_str(),
                    list_args.len()
                ),
            ));
        }
        for keyword in list_keywords {
            let name = keyword.name.name.as_str();
            if list_allowed.contains(&"*") || list_allowed.contains(&name) {
                continue;
            }
            let (code, note) = if name == "key" {
                (
                    Code::NotSupported,
                    "Runa has no function values; sort a list of tuples to sort by a field"
                        .to_string(),
                )
            } else {
                (Code::NotBuiltin, Self::takes_note(list_allowed))
            };
            self.report(
                Diagnostic::new(
                    code,
                    keyword.name.span,
                    format!("{} takes no {name}= in Runa", builtin.as_str()),
                )
                .with_note(note),
            );
        }
        let first = list_types.first().cloned().unwrap_or(Ty::Any);
        let item = |checker: &mut Self, ty: &Ty, span: Span| checker.item_of(ty, span);
        let first_span = list_args.first().map_or(expr.span, |arg| arg.span);
        match builtin {
            Builtin::Len => {
                let is_sized = matches!(
                    first,
                    Ty::Any
                        | Ty::Never
                        | Ty::Str
                        | Ty::Literal(_)
                        | Ty::List(_)
                        | Ty::Dict(..)
                        | Ty::Tuple(_)
                        | Ty::TupleOf(_)
                        | Ty::Range
                        | Ty::Union(_)
                );
                if !is_sized {
                    self.report(
                        Diagnostic::new(
                            Code::TypeMismatch,
                            first_span,
                            format!("a {} has no length", first.display()),
                        )
                        .with_note("len takes a str, list, tuple, dict or range"),
                    );
                }
                Ty::Int
            }
            Builtin::Range => {
                for (arg, ty) in list_args.iter().zip(&list_types) {
                    if !ty.fits(&Ty::Int) {
                        self.mismatch(arg.span, ty, &Ty::Int, "range's argument");
                    }
                }
                Ty::Range
            }
            Builtin::Str | Builtin::Repr => Ty::Str,
            Builtin::Int => Ty::Int,
            Builtin::Float => Ty::Float,
            Builtin::Bool | Builtin::Any | Builtin::All => {
                if matches!(builtin, Builtin::Any | Builtin::All) {
                    item(self, &first, first_span);
                }
                Ty::Bool
            }
            Builtin::List => {
                if list_args.is_empty() {
                    return Ty::List(Box::new(Ty::empty_item()));
                }
                Ty::List(Box::new(item(self, &first, first_span)))
            }
            Builtin::Tuple => {
                if list_args.is_empty() {
                    return Ty::Tuple(Vec::new());
                }
                Ty::TupleOf(Box::new(item(self, &first, first_span)))
            }
            Builtin::Dict => match &first {
                Ty::Dict(..) => first.clone(),
                _ if list_args.is_empty() => {
                    let value = Ty::union(map_keywords.values().map(Self::widen).collect());
                    if map_keywords.is_empty() {
                        Ty::Dict(Box::new(Ty::empty_item()), Box::new(Ty::empty_item()))
                    } else {
                        Ty::Dict(Box::new(Ty::Str), Box::new(value))
                    }
                }
                other => match item(self, other, first_span) {
                    Ty::Tuple(list_pair) if list_pair.len() == 2 => Ty::Dict(
                        Box::new(list_pair[0].clone()),
                        Box::new(list_pair[1].clone()),
                    ),
                    _ => Ty::Dict(Box::new(Ty::Any), Box::new(Ty::Any)),
                },
            },
            Builtin::Enumerate => Ty::List(Box::new(Ty::Tuple(vec![
                Ty::Int,
                item(self, &first, first_span),
            ]))),
            Builtin::Zip => {
                let mut list_items = Vec::new();
                for (arg, ty) in list_args.iter().zip(&list_types) {
                    list_items.push(item(self, ty, arg.span));
                }
                Ty::List(Box::new(Ty::Tuple(list_items)))
            }
            Builtin::Min | Builtin::Max => {
                let element = if list_args.len() == 1 {
                    item(self, &first, first_span)
                } else {
                    Ty::union(list_types.clone())
                };
                match map_keywords.get("default") {
                    Some(default) => Ty::union(vec![element, default.clone()]),
                    None => element,
                }
            }
            Builtin::Sum => {
                let element = item(self, &first, first_span);
                if element.is_known() && !element.is_number() && element != Ty::Never {
                    self.report(
                        Diagnostic::new(
                            Code::TypeMismatch,
                            first_span,
                            format!("sum adds numbers, not {}", element.display()),
                        )
                        .with_note("join text with \"\".join(…)"),
                    );
                }
                if matches!(element, Ty::Float) {
                    Ty::Float
                } else if element.is_known() {
                    Ty::Int
                } else {
                    Ty::Any
                }
            }
            Builtin::Sorted | Builtin::Reversed => {
                Ty::List(Box::new(item(self, &first, first_span)))
            }
            Builtin::Abs => {
                if first.is_known() && !first.is_number() {
                    self.mismatch(first_span, &first, &Ty::Float, "abs's argument");
                    Ty::Any
                } else if matches!(first, Ty::Bool) {
                    Ty::Int
                } else {
                    first
                }
            }
            Builtin::Round => {
                if list_args.len() == 1 || matches!(first, Ty::Int | Ty::Bool) {
                    Ty::Int
                } else {
                    Ty::Float
                }
            }
            Builtin::Failure
            | Builtin::ValueError
            | Builtin::TypeError
            | Builtin::KeyError
            | Builtin::IndexError
            | Builtin::ZeroDivisionError => {
                Ty::Failure(builtin.failure_kind().unwrap_or(FailureKind::Failure))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn method_call(
        &mut self,
        expr: &Expr,
        function: &Expr,
        list_args: &[Expr],
        list_keywords: &[KeywordArg],
        context: &mut FunctionContext,
        flow: &mut Flow,
        pure: Pure,
    ) -> Ty {
        let ExprKind::Attribute { value, attribute } = &function.kind else {
            self.expr(function, context, flow, pure);
            for arg in list_args {
                self.expr(arg, context, flow, pure);
            }
            self.report(
                Diagnostic::new(
                    Code::NotSupported,
                    function.span,
                    "only tasks, built-ins and methods are called",
                )
                .with_note("Runa has no function values"),
            );
            return Ty::Any;
        };
        let method = attribute.name.as_str();
        let receiver = self.expr(value, context, flow, pure);
        if receiver == Ty::Never {
            for arg in list_args {
                self.expr(arg, context, flow, pure);
            }
            return Ty::Never;
        }
        if Self::CHECKER_MUTATING_METHODS.contains(&method) {
            self.check_global_mutation(value, function.span, context);
        }
        let is_join = method == "join";
        let mut list_types = Vec::new();
        for arg in list_args {
            let ty = match &arg.kind {
                ExprKind::Generator {
                    element,
                    list_generators,
                } if is_join && list_args.len() == 1 => {
                    let item = self.comprehension(
                        list_generators,
                        context,
                        flow,
                        pure,
                        |checker, context, flow, inner| {
                            vec![checker.expr(element, context, flow, inner)]
                        },
                    );
                    Ty::List(Box::new(item[0].clone()))
                }
                _ => self.expr(arg, context, flow, pure),
            };
            list_types.push(ty);
        }
        for keyword in list_keywords {
            self.expr(&keyword.value, context, flow, pure);
        }
        let receiver_kind = match &receiver {
            Ty::Str | Ty::Literal(_) if receiver.is_str() => Some("str"),
            Ty::List(_) => Some("list"),
            Ty::Dict(..) => Some("dict"),
            Ty::Any | Ty::Never => None,
            Ty::Union(_) => None,
            other => {
                self.report(
                    Diagnostic::new(
                        Code::NotBuiltin,
                        attribute.span,
                        format!("a {} has no method {method}", other.display()),
                    )
                    .with_note(Self::fields_note(other)),
                );
                return Ty::Any;
            }
        };
        let is_listed = |kind: &str| match kind {
            "str" => Self::CHECKER_STR_METHODS.contains(&method),
            "list" => Self::CHECKER_LIST_METHODS.contains(&method),
            _ => Self::CHECKER_DICT_METHODS.contains(&method),
        };
        match receiver_kind {
            Some(kind) if !is_listed(kind) => {
                self.report(
                    Diagnostic::new(
                        Code::NotBuiltin,
                        attribute.span,
                        format!("{kind} has no method {method} in Runa"),
                    )
                    .with_note(format!(
                        "{kind}'s methods are {}",
                        match kind {
                            "str" => Self::CHECKER_STR_METHODS.join(", "),
                            "list" => Self::CHECKER_LIST_METHODS.join(", "),
                            _ => Self::CHECKER_DICT_METHODS.join(", "),
                        }
                    )),
                );
                return Ty::Any;
            }
            None if !["str", "list", "dict"].iter().any(|kind| is_listed(kind)) => {
                self.report(
                    Diagnostic::new(
                        Code::NotBuiltin,
                        attribute.span,
                        format!("Runa has no method {method}"),
                    )
                    .with_note("str, list and dict have the methods docs/python-syntax.md lists"),
                );
                return Ty::Any;
            }
            _ => {}
        }
        if method == "sort"
            && list_keywords
                .iter()
                .any(|keyword| keyword.name.name == "key")
        {
            self.report(
                Diagnostic::new(Code::NotSupported, expr.span, "sort takes no key= in Runa")
                    .with_note(
                        "Runa has no function values; sort a list of tuples to sort by a field",
                    ),
            );
        }
        let element = receiver.item().unwrap_or(Ty::Any);
        match (receiver_kind, method) {
            (Some("str"), "split" | "rsplit" | "splitlines") => Ty::List(Box::new(Ty::Str)),
            (Some("str"), "join") => {
                if let (Some(arg), Some(ty)) = (list_args.first(), list_types.first()) {
                    let item_ty = self.item_of(ty, arg.span);
                    if item_ty.is_known() && !item_ty.is_str() && item_ty != Ty::Never {
                        self.mismatch(arg.span, &item_ty, &Ty::Str, "each item join joins");
                    }
                }
                Ty::Str
            }
            (Some("str"), "startswith" | "endswith" | "isdigit") => Ty::Bool,
            (Some("str"), "find" | "count") => Ty::Int,
            (Some("str"), _) => Ty::Str,
            (
                Some("list"),
                "append" | "extend" | "insert" | "remove" | "sort" | "reverse" | "clear",
            ) => {
                if let (Ty::List(item), Some(arg), Some(ty)) =
                    (&receiver, list_args.last(), list_types.last())
                {
                    let is_item = method == "append" || method == "insert";
                    if is_item
                        && !ty.fits(item)
                        && item.is_known()
                        && **item != Ty::Never
                        && !Self::widen(ty).fits(item)
                    {
                        self.mismatch(arg.span, ty, item, "the item");
                    }
                }
                Ty::None
            }
            (Some("list"), "pop") => element,
            (Some("list"), "index" | "count") => Ty::Int,
            (Some("list"), "copy") => receiver.clone(),
            (Some("dict"), "get") => {
                let value_ty = match &receiver {
                    Ty::Dict(_, value) => (**value).clone(),
                    _ => Ty::Any,
                };
                match list_types.get(1) {
                    Some(default) => Ty::union(vec![value_ty, default.clone()]),
                    None => Ty::optional(value_ty),
                }
            }
            (Some("dict"), "keys") => Ty::List(Box::new(element)),
            (Some("dict"), "values") => match &receiver {
                Ty::Dict(_, value) => Ty::List(value.clone()),
                _ => Ty::List(Box::new(Ty::Any)),
            },
            (Some("dict"), "items") => match &receiver {
                Ty::Dict(key, value) => Ty::List(Box::new(Ty::Tuple(vec![
                    (**key).clone(),
                    (**value).clone(),
                ]))),
                _ => Ty::List(Box::new(Ty::Tuple(vec![Ty::Any, Ty::Any]))),
            },
            (Some("dict"), "pop" | "setdefault") => match &receiver {
                Ty::Dict(_, value) => (**value).clone(),
                _ => Ty::Any,
            },
            (Some("dict"), "copy") => receiver.clone(),
            (Some("dict"), "update" | "clear") => Ty::None,
            _ => Ty::Any,
        }
    }

    /// The type an annotation spells, reporting what Runa does not read.
    fn annotation(&mut self, annotation: &Expr, context: &mut FunctionContext) -> Ty {
        match &annotation.kind {
            ExprKind::None => Ty::None,
            ExprKind::Name { name } => self.annotation_name(name, annotation, context),
            ExprKind::Attribute { value, attribute } => {
                match self.qualified_meaning(value, &attribute.name, context) {
                    Some(Meaning::Typing(typing_name)) => self.typing_bare(typing_name, annotation),
                    Some(Meaning::Runa(runa_name)) if runa_name.is_type() => {
                        Self::runa_type(runa_name, None)
                    }
                    _ => self.bad_annotation(annotation),
                }
            }
            ExprKind::Binary {
                op: BinOp::BitOr,
                left,
                right,
            } => {
                let left_ty = self.annotation(left, context);
                let right_ty = self.annotation(right, context);
                Ty::union(vec![left_ty, right_ty])
            }
            ExprKind::Subscript { value, index } => {
                self.annotation_subscript(value, index, annotation, context)
            }
            ExprKind::Str { .. } => {
                self.report(
                    Diagnostic::new(
                        Code::TypeMismatch,
                        annotation.span,
                        "Runa reads no annotations in quotes",
                    )
                    .with_note("write the type itself"),
                );
                Ty::Any
            }
            _ => self.bad_annotation(annotation),
        }
    }

    fn bad_annotation(&mut self, annotation: &Expr) -> Ty {
        self.report(Diagnostic::new(Code::TypeMismatch, annotation.span, "this is not a type Runa reads")
                .with_note("annotate with str, int, float, bool, None, list[T], dict[K, V], tuple[…], T | None, Literal[…], Any, Window, Job[T], ShResult, Skill or Failure"),
        );
        Ty::Any
    }

    fn annotation_name(
        &mut self,
        name: &str,
        annotation: &Expr,
        context: &mut FunctionContext,
    ) -> Ty {
        match name {
            "str" => return Ty::Str,
            "int" => return Ty::Int,
            "float" => return Ty::Float,
            "bool" => return Ty::Bool,
            "list" => return Ty::List(Box::new(Ty::Any)),
            "dict" => return Ty::Dict(Box::new(Ty::Any), Box::new(Ty::Any)),
            "tuple" => return Ty::TupleOf(Box::new(Ty::Any)),
            "range" => return Ty::Range,
            "set" | "frozenset" | "bytes" | "complex" => {
                self.report(Diagnostic::new(
                    Code::NotYetSupported,
                    annotation.span,
                    format!("Runa has no {name} yet"),
                ));
                return Ty::Any;
            }
            _ => {}
        }
        match self.symbols.meaning(self.module, context.id, name) {
            Meaning::Typing(typing_name) => self.typing_bare(typing_name, annotation),
            Meaning::Runa(runa_name) if runa_name.is_type() => Self::runa_type(runa_name, None),
            Meaning::Builtin(builtin) if builtin.failure_kind().is_some() => {
                Ty::Failure(builtin.failure_kind().unwrap_or(FailureKind::Failure))
            }
            Meaning::Unknown
                if [
                    "Callable",
                    "Protocol",
                    "TypeVar",
                    "TypedDict",
                    "Iterable",
                    "Sequence",
                    "Mapping",
                    "Set",
                    "FrozenSet",
                    "NoReturn",
                    "Generic",
                    "Type",
                    "Iterator",
                    "Generator",
                    "Awaitable",
                    "Coroutine",
                    "ClassVar",
                    "Final",
                    "Annotated",
                    "Never",
                    "Self",
                ]
                .contains(&name) =>
            {
                self.report(Diagnostic::new(Code::TypingName, annotation.span, format!("Runa reads no {name}"))
                        .with_note("Runa reads List, Dict, Tuple, Optional, Union, Literal and Any from typing"),
                );
                Ty::Any
            }
            Meaning::Unknown => {
                self.unknown_name(name, annotation.span, context);
                Ty::Any
            }
            Meaning::Unresolved => Ty::Any,
            _ => self.bad_annotation(annotation),
        }
    }

    fn typing_bare(&mut self, typing_name: TypingName, annotation: &Expr) -> Ty {
        match typing_name {
            TypingName::Any => Ty::Any,
            TypingName::List => Ty::List(Box::new(Ty::Any)),
            TypingName::Dict => Ty::Dict(Box::new(Ty::Any), Box::new(Ty::Any)),
            TypingName::Tuple => Ty::TupleOf(Box::new(Ty::Any)),
            TypingName::Optional | TypingName::Union | TypingName::Literal => {
                self.report(
                    Diagnostic::new(
                        Code::TypeMismatch,
                        annotation.span,
                        "this type takes its members in brackets",
                    )
                    .with_note("write Optional[T], Union[A, B] or Literal[\"a\", \"b\"]"),
                );
                Ty::Any
            }
        }
    }

    fn runa_type(runa_name: RunaName, result: Option<Ty>) -> Ty {
        match runa_name {
            RunaName::Window => Ty::Window,
            RunaName::ShResult => Ty::ShResult,
            RunaName::Timer => Ty::Timer,
            RunaName::Skill => Ty::Skill,
            RunaName::Failure => Ty::Failure(FailureKind::Failure),
            _ => Ty::Job(Box::new(result.unwrap_or(Ty::Any))),
        }
    }

    fn annotation_subscript(
        &mut self,
        value: &Expr,
        index: &Expr,
        annotation: &Expr,
        context: &mut FunctionContext,
    ) -> Ty {
        let list_members: Vec<&Expr> = match &index.kind {
            ExprKind::Tuple { list_items } => list_items.iter().collect(),
            _ => vec![index],
        };
        let base = match &value.kind {
            ExprKind::Name { name } if matches!(name.as_str(), "list" | "dict" | "tuple") => {
                name.clone()
            }
            _ => match self.symbols.named(self.module, context.id, value) {
                Some(Meaning::Typing(TypingName::List)) => "list".to_string(),
                Some(Meaning::Typing(TypingName::Dict)) => "dict".to_string(),
                Some(Meaning::Typing(TypingName::Tuple)) => "tuple".to_string(),
                Some(Meaning::Typing(TypingName::Optional)) => "Optional".to_string(),
                Some(Meaning::Typing(TypingName::Union)) => "Union".to_string(),
                Some(Meaning::Typing(TypingName::Literal)) => "Literal".to_string(),
                Some(Meaning::Runa(RunaName::Job)) => "Job".to_string(),
                Some(Meaning::Unknown) => {
                    let name = Symbols::dotted(value).unwrap_or_default();
                    return self.annotation_name(&name, annotation, context);
                }
                _ => return self.bad_annotation(annotation),
            },
        };
        let arity = |count: usize, checker: &mut Self, context: &FunctionContext| {
            if list_members.len() != count {
                let _ = context;
                checker.report(Diagnostic::new(
                    Code::TypeMismatch,
                    index.span,
                    format!("{base} takes {count} types"),
                ));
                false
            } else {
                true
            }
        };
        match base.as_str() {
            "list" => {
                if !arity(1, self, context) {
                    return Ty::List(Box::new(Ty::Any));
                }
                Ty::List(Box::new(self.annotation(list_members[0], context)))
            }
            "dict" => {
                if !arity(2, self, context) {
                    return Ty::Dict(Box::new(Ty::Any), Box::new(Ty::Any));
                }
                let key = self.annotation(list_members[0], context);
                let item = self.annotation(list_members[1], context);
                Ty::Dict(Box::new(key), Box::new(item))
            }
            "tuple" => {
                if let [
                    item,
                    Expr {
                        kind: ExprKind::Ellipsis,
                        ..
                    },
                ] = list_members.as_slice()
                {
                    return Ty::TupleOf(Box::new(self.annotation(item, context)));
                }
                if let [
                    Expr {
                        kind: ExprKind::Tuple { list_items },
                        ..
                    },
                ] = list_members.as_slice()
                {
                    if list_items.is_empty() {
                        return Ty::Tuple(Vec::new());
                    }
                }
                Ty::Tuple(
                    list_members
                        .iter()
                        .map(|member| self.annotation(member, context))
                        .collect(),
                )
            }
            "Optional" => {
                if !arity(1, self, context) {
                    return Ty::Any;
                }
                Ty::optional(self.annotation(list_members[0], context))
            }
            "Union" => Ty::union(
                list_members
                    .iter()
                    .map(|member| self.annotation(member, context))
                    .collect(),
            ),
            "Job" => {
                if !arity(1, self, context) {
                    return Ty::Job(Box::new(Ty::Any));
                }
                Ty::Job(Box::new(self.annotation(list_members[0], context)))
            }
            _ => {
                let mut list_lits = Vec::new();
                for member in list_members {
                    match &member.kind {
                        ExprKind::Str { value, .. } => list_lits.push(Lit::Str(value.clone())),
                        ExprKind::Int { value } => list_lits.push(Lit::Int(*value)),
                        ExprKind::Bool { value } => list_lits.push(Lit::Bool(*value)),
                        _ => {
                            self.report(
                                Diagnostic::new(
                                    Code::TypeMismatch,
                                    member.span,
                                    "a Literal holds str, int and bool values",
                                )
                                .with_note("write Literal[\"a\", \"b\"]"),
                            );
                        }
                    }
                }
                Ty::Literal(list_lits)
            }
        }
    }
}
