use crate::ast::{
    BinOp, CmpOp, Comprehension, Def, ExceptClause, Expr, ExprKind, FPart, Item, KeywordArg, Stmt,
    StmtKind, UnOp,
};
use crate::checker::Checker;
use crate::diagnostic::{Code, Diagnostic};
use crate::modules::ModuleId;
use crate::names::{ImplicitName, RunaName};
use crate::symbols::{Meaning, Symbols};
use runa_bin::{
    AgentField, AskForm, BinaryOp, Builtin, Clause, CompareOp, Comparison, Constant, Conversion,
    DictEntry, Event, FailureKind, FormatField, FormatPart, Function, FunctionId, FunctionKind,
    FunctionSourceMap, Generator, Global, GlobalId, Instruction, InstructionId, InstructionSource,
    Keyword, Local, Op, Param, Region, RegionId, RegionSource, Rule, RunaBin, SkillLink, Slot,
    SourceInfo, SourceMap, Span, Start, StatementId, StatementInfo, StatementKind, Target,
    TryRegion, TypeSpec, UnaryOp, ValueField, WindowQuery,
};
use std::collections::BTreeMap;

/// Compiles a checked program to runa-bin: each task and handler of each of its modules to a
/// function of instructions, each expression to a tree runa-rt evaluates.
pub struct Lowerer<'s, 'u> {
    symbols: &'s Symbols<'u>,
    map_files: BTreeMap<ModuleId, usize>,
}

/// A place in a function's instructions not yet known, bound to an instruction once reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Label(usize);

/// The labels `break` and `continue` go to in the loop they are in, and how many `finally`s
/// were open when it began.
#[derive(Debug, Clone, Copy)]
struct LoopTargets {
    head: Label,
    exit: Label,
    finally_depth: usize,
}

/// What a `return`, `break` or `continue` crossing a `finally` goes on to after it.
#[derive(Debug, Clone, Copy)]
enum Leave {
    /// `return`, its value kept in a slot.
    Return(Option<Slot>),
    /// `break`.
    Break,
    /// `continue`.
    Continue,
}

/// A `finally` open around the statements being compiled.
struct OpenFinally {
    list_leaves: Vec<(Label, Leave)>,
}

/// A defer reached in a body, whose region is compiled after the body's end.
enum PendingDefer<'u> {
    /// `Defer(callable, *args)`: the call, reading its arguments from the captured slots.
    Inline {
        region: RegionId,
        call: &'u Expr,
        list_captured: Vec<Slot>,
        span: Span,
    },
    /// A `@Defer` block, a closure over the task's slots.
    Block {
        region: RegionId,
        def: &'u Def,
        span: Span,
    },
}

/// A try region whose instructions are not yet numbered: from a label to a label, and each clause's
/// kinds, slot and label.
struct PendingTry {
    start: Label,
    end: Label,
    list_clauses: Vec<(Option<Vec<FailureKind>>, Option<Slot>, Label)>,
}

/// Builds the instructions, the source map and the slots of one function, or of one constant.
struct Builder<'u> {
    module: ModuleId,
    task: Option<FunctionId>,
    is_handler: bool,
    is_constant: bool,
    list_ops: Vec<Op>,
    list_sources: Vec<InstructionSource>,
    list_statements: Vec<StatementInfo>,
    list_statement_stack: Vec<StatementId>,
    list_labels: Vec<Option<usize>>,
    slot_count: usize,
    map_locals: BTreeMap<String, Slot>,
    list_block_scopes: Vec<BTreeMap<String, Slot>>,
    list_comprehension_scopes: Vec<BTreeMap<String, Slot>>,
    list_loops: Vec<LoopTargets>,
    list_finally: Vec<OpenFinally>,
    list_except_slots: Vec<Slot>,
    region_end: Option<Label>,
    list_regions: Vec<(RegionId, Label, Label)>,
    list_region_sources: Vec<RegionSource>,
    list_pending: Vec<PendingDefer<'u>>,
    list_try_regions: Vec<PendingTry>,
    map_units: BTreeMap<usize, Slot>,
    list_rules: Vec<Rule>,
    default_span: Span,
    list_faults: Vec<Diagnostic>,
}

impl<'s, 'u> Lowerer<'s, 'u> {
    /// The most rounds a `while` with a step runs when its condition names no `MaxRounds`.
    pub const LOWER_DEFAULT_ROUNDS: u32 = 100;

    /// A lowerer of the program whose names are given.
    pub fn new(symbols: &'s Symbols<'u>) -> Lowerer<'s, 'u> {
        let map_files = symbols
            .unit()
            .list_program
            .iter()
            .enumerate()
            .map(|(file, id)| (*id, file))
            .collect();
        Lowerer { symbols, map_files }
    }

    fn file_of(&self, module: ModuleId) -> usize {
        self.map_files.get(&module).copied().unwrap_or(0)
    }

    fn module_prefix(&self, module: ModuleId) -> Option<String> {
        let owner = self.symbols.module(module);
        (!owner.is_entry).then(|| owner.name.clone())
    }

    /// Compile the program.
    pub fn lower(&self) -> RunaBin {
        let unit = self.symbols.unit();
        let mut list_functions = Vec::new();
        let mut list_function_maps = Vec::new();
        for entry in self.symbols.table().entries() {
            let task = entry.task;
            let module = unit.module(entry.module);
            let mut builder = Builder::new(entry.module, Some(entry.id), task.span);
            let list_params = self.params(&mut builder, task, entry.module);
            builder.declare_locals(task);
            builder.body(self, &task.list_body, task.full_span);
            let mut list_rules: Vec<Rule> = Vec::new();
            if !module.is_entry {
                for item in &module.program.list_items {
                    if let Item::Rule(rule) = item {
                        list_rules.push(self.rule(entry.module, &rule.text, rule.span));
                    }
                }
            }
            list_rules.extend(std::mem::take(&mut builder.list_rules));
            let path = entry.list_path.join(".");
            let header = Function {
                id: entry.id,
                kind: FunctionKind::Task,
                name: match self.module_prefix(entry.module) {
                    Some(prefix) => format!("{prefix}.{path}"),
                    None => path,
                },
                module: self.module_name(entry.module),
                file: self.file_of(entry.module),
                list_path: entry.list_path.clone(),
                parent: entry.parent,
                list_rules,
                param_count: list_params.len(),
                list_params,
                returns: task.returns.as_ref().map(|returns| {
                    Checker::annotation_type(self.symbols, entry.module, returns).to_spec()
                }),
                doc: task.docstring.clone(),
                ..Function::EMPTY
            };
            let list_types = Checker::infer_locals(self.symbols, entry.module, entry.id, task);
            let (function, function_map) = builder.finish(header, task.full_span, &list_types);
            list_functions.push(function);
            list_function_maps.push(function_map);
        }
        let mut list_handlers = Vec::new();
        for program_handler in self.symbols.handlers() {
            let handler = program_handler.handler;
            let module_id = program_handler.module;
            let mut builder = Builder::new(module_id, None, handler.def.span);
            builder.is_handler = true;
            builder.declare_locals(&handler.def);
            if let Some(condition) = &handler.condition {
                builder.begin_statement(StatementKind::Condition, condition.span);
                let body = builder.label();
                let decline = builder.label();
                builder.branch(self, condition, body, decline);
                builder.place(decline);
                builder.emit(Op::Decline);
                builder.place(body);
                builder.end_statement();
            }
            builder.body(self, &handler.def.list_body, handler.def.full_span);
            let name = match self.module_prefix(module_id) {
                Some(prefix) => format!("{prefix}.{}", handler.def.name.name),
                None => handler.def.name.name.clone(),
            };
            let header = Function {
                id: program_handler.id,
                kind: FunctionKind::Handler,
                name: name.clone(),
                module: self.module_name(module_id),
                file: self.file_of(module_id),
                doc: handler.def.docstring.clone(),
                ..Function::EMPTY
            };
            let (function, function_map) = builder.finish(header, handler.def.full_span, &[]);
            list_functions.push(function);
            list_function_maps.push(function_map);
            list_handlers.push(runa_bin::Handler {
                name,
                event: match handler.event {
                    crate::ast::HandlerEvent::Start => Event::Start,
                    crate::ast::HandlerEvent::Edit => Event::Edit,
                    crate::ast::HandlerEvent::Command => Event::Command,
                    crate::ast::HandlerEvent::Prompt => Event::Prompt,
                    crate::ast::HandlerEvent::Idle => Event::Idle,
                },
                pattern: handler
                    .pattern
                    .as_ref()
                    .and_then(|pattern| pattern.as_str().map(str::to_string)),
                function: program_handler.id,
                file: self.file_of(module_id),
                span: handler.decorator_span,
            });
        }
        let list_globals = self
            .symbols
            .globals()
            .iter()
            .enumerate()
            .map(|(index, entry)| Global {
                name: entry.global.name.name.clone(),
                value: self
                    .symbols
                    .constant(index)
                    .cloned()
                    .unwrap_or(Constant::None),
                file: self.file_of(entry.module),
                span: entry.global.span,
            })
            .collect();
        let mut list_rules = Vec::new();
        let mut start = None;
        if let Some(entry_id) = unit.list_program.first() {
            for item in &unit.module(*entry_id).program.list_items {
                match item {
                    Item::Rule(rule) => {
                        list_rules.push(self.rule(*entry_id, &rule.text, rule.span))
                    }
                    Item::Start(start_item) => {
                        start = start.or_else(|| {
                            self.symbols
                                .table()
                                .top_level(*entry_id, &start_item.task.name)
                                .map(|function| Start {
                                    function,
                                    span: start_item.span,
                                })
                        });
                    }
                    _ => {}
                }
            }
        }
        let list_sources = unit
            .list_program
            .iter()
            .map(|id| {
                let source = unit.source(*id);
                SourceInfo {
                    name: source.file_name().map(str::to_string),
                    hash: source.hash(),
                    length: source.text().len(),
                    text: source.text().to_string(),
                    list_skills: unit
                        .module(*id)
                        .list_skills
                        .iter()
                        .filter_map(|skill| {
                            let folder = skill.folder.as_ref()?;
                            Some(SkillLink {
                                alias: skill.reference.alias.clone(),
                                path: folder.shown_folder.clone(),
                                name: folder.name.clone(),
                            })
                        })
                        .collect(),
                }
            })
            .collect();
        let mut runa_bin = RunaBin {
            format: RunaBin::RUNA_BIN_FORMAT.to_string(),
            version: RunaBin::RUNA_BIN_VERSION,
            compiler: format!("runa-cc {}", env!("CARGO_PKG_VERSION")),
            list_sources,
            list_globals,
            list_rules,
            start,
            list_handlers,
            list_functions,
            source_map: SourceMap {
                list_functions: list_function_maps,
            },
        };
        runa_bin.version = runa_bin.version_needed();
        runa_bin
    }

    fn module_name(&self, module: ModuleId) -> String {
        let owner = self.symbols.module(module);
        if owner.is_entry {
            String::new()
        } else {
            owner.name.clone()
        }
    }

    /// A rule, its text reading its module's globals, the agent and the run's prompt.
    fn rule(&self, module: ModuleId, text: &Expr, span: Span) -> Rule {
        let mut builder = Builder::constant(module, span);
        let text = builder.pure(self, text);
        Rule {
            text,
            file: self.file_of(module),
            span,
        }
    }

    fn params(&self, builder: &mut Builder<'u>, task: &Def, module: ModuleId) -> Vec<Param> {
        let mut list_params = Vec::new();
        for param in &task.list_params {
            let slot = builder.new_slot();
            builder.map_locals.insert(param.name.name.clone(), slot);
            list_params.push(Param {
                name: param.name.name.clone(),
                type_spec: param.annotation.as_ref().map(|annotation| {
                    Checker::annotation_type(self.symbols, module, annotation).to_spec()
                }),
                default: param
                    .default
                    .as_ref()
                    .and_then(|default| self.constant_of(module, default)),
            });
        }
        list_params
    }

    /// The value of a constant expression of a module: a default, or what a global's dependants
    /// read; `None` when it cannot be computed before the run.
    pub fn constant_of(&self, module: ModuleId, expr: &Expr) -> Option<Constant> {
        let mut builder = Builder::constant(module, expr.span);
        let lowered = builder.pure(self, expr);
        if !builder.list_faults.is_empty() {
            return None;
        }
        runa_eval::Evaluator::eval_constant(
            &lowered,
            builder.slot_count,
            &self.symbols.list_constants,
        )
        .ok()
    }

    /// The expression of a global's value, its global reads as `global` operands; with the faults
    /// that keep it from being computed before the run.
    pub fn constant_expr(
        &self,
        module: ModuleId,
        expr: &Expr,
    ) -> (runa_bin::Expr, usize, Vec<Diagnostic>) {
        let mut builder = Builder::constant(module, expr.span);
        let lowered = builder.pure(self, expr);
        (lowered, builder.slot_count, builder.list_faults)
    }

    /// The task a call names, when it names one.
    fn task_of(&self, builder: &Builder<'u>, function: &Expr) -> Option<FunctionId> {
        match builder.meaning(self, function) {
            Some(Meaning::Task(id)) => Some(id),
            _ => None,
        }
    }

    /// The arguments of a call of a task, one per parameter in order: those given, by position
    /// and by name, and the defaults of the rest.
    fn task_arguments(
        &self,
        builder: &mut Builder<'u>,
        id: FunctionId,
        list_args: &'u [Expr],
        list_keywords: &'u [KeywordArg],
    ) -> Vec<runa_bin::Expr> {
        let Some(entry) = self.symbols.table().entry(id) else {
            return Vec::new();
        };
        let mut list_values: Vec<Option<runa_bin::Expr>> = vec![None; entry.task.list_params.len()];
        for (position, arg) in list_args.iter().enumerate() {
            let value = builder.value(self, arg);
            if let Some(place) = list_values.get_mut(position) {
                *place = Some(value);
            }
        }
        for keyword in list_keywords {
            let value = builder.value(self, &keyword.value);
            if let Some(position) = entry
                .task
                .list_params
                .iter()
                .position(|param| param.name.name == keyword.name.name)
            {
                list_values[position] = Some(value);
            }
        }
        list_values
            .into_iter()
            .zip(&entry.task.list_params)
            .map(|(value, param)| {
                value.unwrap_or_else(|| {
                    let constant = param
                        .default
                        .as_ref()
                        .and_then(|default| self.constant_of(entry.module, default))
                        .unwrap_or(Constant::None);
                    runa_bin::Expr::constant(constant)
                })
            })
            .collect()
    }
}

impl<'u> Builder<'u> {
    fn new(module: ModuleId, task: Option<FunctionId>, default_span: Span) -> Builder<'u> {
        Builder {
            module,
            task,
            is_handler: false,
            is_constant: false,
            list_ops: Vec::new(),
            list_sources: Vec::new(),
            list_statements: Vec::new(),
            list_statement_stack: Vec::new(),
            list_labels: Vec::new(),
            slot_count: 0,
            map_locals: BTreeMap::new(),
            list_block_scopes: Vec::new(),
            list_comprehension_scopes: Vec::new(),
            list_loops: Vec::new(),
            list_finally: Vec::new(),
            list_except_slots: Vec::new(),
            region_end: None,
            list_regions: Vec::new(),
            list_region_sources: Vec::new(),
            list_pending: Vec::new(),
            list_try_regions: Vec::new(),
            map_units: BTreeMap::new(),
            list_rules: Vec::new(),
            default_span,
            list_faults: Vec::new(),
        }
    }

    fn constant(module: ModuleId, span: Span) -> Builder<'u> {
        let mut builder = Builder::new(module, None, span);
        builder.is_constant = true;
        builder
    }

    /// Give every local of a task a slot of its own for the whole task, as Python scopes them.
    fn declare_locals(&mut self, def: &Def) {
        let mut set_locals = std::collections::BTreeSet::new();
        Checker::collect_locals(&def.list_body, &mut set_locals);
        for name in set_locals {
            if !self.map_locals.contains_key(&name) {
                let slot = self.new_slot();
                self.map_locals.insert(name, slot);
            }
        }
    }

    fn new_slot(&mut self) -> Slot {
        self.slot_count += 1;
        Slot(self.slot_count - 1)
    }

    fn label(&mut self) -> Label {
        self.list_labels.push(None);
        Label(self.list_labels.len() - 1)
    }

    fn place(&mut self, label: Label) {
        self.list_labels[label.0] = Some(self.list_ops.len());
    }

    fn begin_statement(&mut self, kind: StatementKind, span: Span) {
        let id = StatementId(self.list_statements.len());
        self.list_statements.push(StatementInfo {
            id,
            kind,
            span,
            list_entries: vec![InstructionId(self.list_ops.len())],
        });
        self.list_statement_stack.push(id);
    }

    /// Mark the next instruction as a place the current statement begins again: a loop's head.
    fn add_entry(&mut self) {
        let next = InstructionId(self.list_ops.len());
        if let Some(statement) = self
            .list_statement_stack
            .last()
            .and_then(|id| self.list_statements.get_mut(id.0))
        {
            statement.list_entries.push(next);
        }
    }

    fn end_statement(&mut self) {
        self.list_statement_stack.pop();
    }

    fn emit(&mut self, op: Op) {
        let span = self
            .list_statement_stack
            .last()
            .and_then(|id| self.list_statements.get(id.0))
            .map_or(self.default_span, |statement| statement.span);
        self.emit_at(op, span);
    }

    fn emit_at(&mut self, op: Op, span: Span) {
        if self.is_constant {
            return;
        }
        let statement = self
            .list_statement_stack
            .last()
            .copied()
            .unwrap_or(StatementId(0));
        self.list_ops.push(op);
        self.list_sources
            .push(InstructionSource { span, statement });
    }

    fn jump(&mut self, label: Label) {
        self.emit(Op::Jump {
            target: InstructionId(label.0),
        });
    }

    fn is_terminated(&self) -> bool {
        self.list_ops.last().is_some_and(Op::is_terminator)
            && !self.list_labels.contains(&Some(self.list_ops.len()))
    }

    /// Compile a body, its `end`, then its defer regions.
    fn body(&mut self, lowerer: &Lowerer<'_, 'u>, list_body: &'u [Stmt], end_span: Span) {
        self.block(lowerer, list_body);
        let end_line = Span {
            start: end_span.end,
            end: end_span.end,
        };
        self.begin_statement(StatementKind::End, end_line);
        self.emit(Op::End);
        self.end_statement();
        self.regions(lowerer);
    }

    fn regions(&mut self, lowerer: &Lowerer<'_, 'u>) {
        let list_pending = std::mem::take(&mut self.list_pending);
        for pending in list_pending {
            let entry = self.label();
            let end = self.label();
            self.place(entry);
            self.region_end = Some(end);
            let saved_loops = std::mem::take(&mut self.list_loops);
            let (region, span) = match pending {
                PendingDefer::Inline {
                    region,
                    call,
                    list_captured,
                    span,
                } => {
                    self.begin_statement(StatementKind::Defer, span);
                    self.inline_defer_call(lowerer, call, &list_captured);
                    self.end_statement();
                    (region, span)
                }
                PendingDefer::Block { region, def, span } => {
                    let mut map_scope = BTreeMap::new();
                    let mut set_inner = std::collections::BTreeSet::new();
                    Checker::collect_locals(&def.list_body, &mut set_inner);
                    for name in set_inner {
                        if !self.map_locals.contains_key(&name) {
                            let slot = self.new_slot();
                            map_scope.insert(name, slot);
                        }
                    }
                    self.list_block_scopes.push(map_scope);
                    self.block(lowerer, &def.list_body);
                    self.list_block_scopes.pop();
                    (region, span)
                }
            };
            self.list_loops = saved_loops;
            self.place(end);
            let end_line = Span {
                start: span.end,
                end: span.end,
            };
            self.begin_statement(StatementKind::End, end_line);
            self.emit(Op::DeferEnd);
            self.end_statement();
            self.region_end = None;
            self.list_regions.push((region, entry, end));
            self.list_region_sources.push(RegionSource { region, span });
        }
    }

    fn block(&mut self, lowerer: &Lowerer<'_, 'u>, list_body: &'u [Stmt]) {
        for statement in list_body {
            self.statement(lowerer, statement);
        }
    }

    fn local_slot(&self, name: &str) -> Option<Slot> {
        for scope in self.list_comprehension_scopes.iter().rev() {
            if let Some(slot) = scope.get(name) {
                return Some(*slot);
            }
        }
        for scope in self.list_block_scopes.iter().rev() {
            if let Some(slot) = scope.get(name) {
                return Some(*slot);
            }
        }
        self.map_locals.get(name).copied()
    }

    /// What a callee names, when it names something and is not a local.
    fn meaning(&self, lowerer: &Lowerer<'_, 'u>, function: &Expr) -> Option<Meaning> {
        if let ExprKind::Name { name } = &function.kind {
            if self.local_slot(name).is_some() {
                return None;
            }
        }
        if let ExprKind::Attribute { value, .. } = &function.kind {
            let first = Symbols::dotted(value)?;
            let first = first.split('.').next().unwrap_or_default();
            if self.local_slot(first).is_some() {
                return None;
            }
        }
        lowerer.symbols.named(self.module, self.task, function)
    }

    fn runa_call<'e>(
        &self,
        lowerer: &Lowerer<'_, 'u>,
        expr: &'e Expr,
    ) -> Option<(RunaName, &'e [Expr], &'e [KeywordArg])> {
        let ExprKind::Call {
            function,
            list_args,
            list_keywords,
        } = &expr.kind
        else {
            return None;
        };
        match self.meaning(lowerer, function)? {
            Meaning::Runa(runa_name) => Some((runa_name, list_args, list_keywords)),
            _ => None,
        }
    }

    fn keyword<'e>(list_keywords: &'e [KeywordArg], name: &str) -> Option<&'e Expr> {
        list_keywords
            .iter()
            .find(|keyword| keyword.name.name == name)
            .map(|keyword| &keyword.value)
    }

    fn statement(&mut self, lowerer: &Lowerer<'_, 'u>, statement: &'u Stmt) {
        match &statement.kind {
            StmtKind::Expr { value } => self.expression_statement(lowerer, value, statement.span),
            StmtKind::Assign { target, value, .. } => {
                self.begin_statement(StatementKind::Assign, statement.span);
                self.assign(lowerer, target, value);
                self.end_statement();
            }
            StmtKind::Declare { .. } | StmtKind::Pass | StmtKind::Import(_) => {}
            StmtKind::AugAssign { target, op, value } => {
                self.begin_statement(StatementKind::Assign, statement.span);
                let (lowered_target, current) = self.target_and_value(lowerer, target);
                let right = self.value(lowerer, value);
                let combined = runa_bin::Expr::Binary {
                    op: Self::binary_op(*op),
                    left: Box::new(current),
                    right: Box::new(right),
                };
                self.emit(Op::Assign {
                    target: lowered_target,
                    value: combined,
                });
                self.end_statement();
            }
            StmtKind::If {
                list_branches,
                otherwise,
            } => {
                let after = self.label();
                for (position, branch) in list_branches.iter().enumerate() {
                    let kind = if position == 0 {
                        StatementKind::If
                    } else {
                        StatementKind::Elif
                    };
                    self.begin_statement(kind, branch.span);
                    let then = self.label();
                    let next = self.label();
                    self.branch(lowerer, &branch.condition, then, next);
                    self.place(then);
                    self.block(lowerer, &branch.list_body);
                    if !self.is_terminated() {
                        self.jump(after);
                    }
                    self.place(next);
                    self.end_statement();
                }
                if let Some(block) = otherwise {
                    self.block(lowerer, &block.list_body);
                }
                self.place(after);
            }
            StmtKind::For {
                target,
                iterable,
                list_body,
            } => {
                self.begin_statement(StatementKind::For, statement.span);
                let cursor = self.new_slot();
                let iterable = self.value(lowerer, iterable);
                self.emit(Op::IterStart {
                    dest: cursor,
                    iterable,
                });
                let head = self.label();
                let exit = self.label();
                self.place(head);
                self.add_entry();
                let item = self.target(lowerer, target);
                self.emit(Op::IterNext {
                    iter: cursor,
                    item,
                    done: InstructionId(exit.0),
                });
                self.list_loops.push(LoopTargets {
                    head,
                    exit,
                    finally_depth: self.list_finally.len(),
                });
                self.block(lowerer, list_body);
                self.list_loops.pop();
                self.jump(head);
                self.place(exit);
                self.end_statement();
            }
            StmtKind::While {
                condition,
                list_body,
            } => self.while_loop(lowerer, condition, list_body, statement.span),
            StmtKind::Break | StmtKind::Continue => {
                let is_break = matches!(statement.kind, StmtKind::Break);
                let kind = if is_break {
                    StatementKind::Break
                } else {
                    StatementKind::Continue
                };
                self.begin_statement(kind, statement.span);
                let leave = if is_break {
                    Leave::Break
                } else {
                    Leave::Continue
                };
                self.leave(leave);
                self.end_statement();
            }
            StmtKind::Return { value } => {
                self.begin_statement(StatementKind::Return, statement.span);
                if let Some(end) = self.region_end {
                    self.jump(end);
                } else if self.list_finally.is_empty() {
                    let value = value.as_ref().map(|value| self.value(lowerer, value));
                    self.emit(Op::Return { value });
                } else {
                    let slot = value.as_ref().map(|value| {
                        let lowered = self.value(lowerer, value);
                        let slot = self.new_slot();
                        self.emit(Op::Assign {
                            target: Target::Slot { slot },
                            value: lowered,
                        });
                        slot
                    });
                    self.leave(Leave::Return(slot));
                }
                self.end_statement();
            }
            StmtKind::Raise { value, cause } => {
                self.begin_statement(StatementKind::Raise, statement.span);
                let value = match value {
                    Some(value) => self.raised(lowerer, value),
                    None => runa_bin::Expr::Slot {
                        slot: self.list_except_slots.last().copied().unwrap_or(Slot(0)),
                    },
                };
                let cause = cause.as_ref().map(|cause| self.value(lowerer, cause));
                self.emit(Op::Raise { value, cause });
                self.end_statement();
            }
            StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            } => self.try_statement(
                lowerer,
                statement.span,
                list_body,
                list_handlers,
                otherwise
                    .as_ref()
                    .map(|block| (&block.list_body[..], block.span)),
                finally
                    .as_ref()
                    .map(|block| (&block.list_body[..], block.span)),
            ),
            StmtKind::Def(def) => {
                if def.list_decorators.is_empty() {
                    return;
                }
                self.begin_statement(StatementKind::Defer, def.span);
                let region = RegionId(self.list_regions.len() + self.list_pending.len());
                self.emit(Op::Defer {
                    region,
                    capture: Vec::new(),
                });
                self.list_pending.push(PendingDefer::Block {
                    region,
                    def,
                    span: def.span,
                });
                self.end_statement();
            }
        }
    }

    /// Leave by `return`, `break` or `continue`, through the `finally`s it crosses.
    fn leave(&mut self, leave: Leave) {
        let crossed_from = match leave {
            Leave::Return(_) => 0,
            Leave::Break | Leave::Continue => self
                .list_loops
                .last()
                .map_or(self.list_finally.len(), |targets| targets.finally_depth),
        };
        if self.list_finally.len() > crossed_from {
            let label = self.label();
            self.jump(label);
            if let Some(open) = self.list_finally.last_mut() {
                open.list_leaves.push((label, leave));
            }
            return;
        }
        match leave {
            Leave::Return(slot) => self.emit(Op::Return {
                value: slot.map(|slot| runa_bin::Expr::Slot { slot }),
            }),
            Leave::Break => {
                if let Some(targets) = self.list_loops.last().copied() {
                    self.jump(targets.exit);
                }
            }
            Leave::Continue => {
                if let Some(targets) = self.list_loops.last().copied() {
                    self.jump(targets.head);
                }
            }
        }
    }

    fn try_statement(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        span: Span,
        list_body: &'u [Stmt],
        list_handlers: &'u [ExceptClause],
        otherwise: Option<(&'u [Stmt], Span)>,
        finally: Option<(&'u [Stmt], Span)>,
    ) {
        self.begin_statement(StatementKind::Try, span);
        self.end_statement();
        if finally.is_some() {
            self.list_finally.push(OpenFinally {
                list_leaves: Vec::new(),
            });
        }
        let body_start = self.label();
        let body_end = self.label();
        let else_label = self.label();
        let after_handlers = self.label();
        self.place(body_start);
        self.block(lowerer, list_body);
        self.place(body_end);
        if !self.is_terminated() {
            self.jump(else_label);
        }
        let mut list_clauses = Vec::new();
        for clause in list_handlers {
            let target = self.label();
            self.place(target);
            let dest = match &clause.name {
                Some(name) => self
                    .local_slot(&name.name)
                    .unwrap_or_else(|| self.new_slot()),
                None => self.new_slot(),
            };
            self.begin_statement(StatementKind::Except, clause.span);
            self.end_statement();
            let kinds = self.except_kinds(lowerer, clause);
            list_clauses.push((Some(kinds), Some(dest), target));
            self.list_except_slots.push(dest);
            self.block(lowerer, &clause.list_body);
            self.list_except_slots.pop();
            if !self.is_terminated() {
                self.jump(after_handlers);
            }
        }
        self.place(else_label);
        if let Some((list_else, else_span)) = otherwise {
            self.begin_statement(StatementKind::Else, else_span);
            self.end_statement();
            self.block(lowerer, list_else);
        }
        self.place(after_handlers);
        let protected_end = self.label();
        self.place(protected_end);
        if !list_clauses.is_empty() {
            self.list_try_regions.push(PendingTry {
                start: body_start,
                end: body_end,
                list_clauses,
            });
        }
        let Some((list_finally, finally_span)) = finally else {
            return;
        };
        let open = self.list_finally.pop();
        let after = self.label();
        self.begin_statement(StatementKind::Finally, finally_span);
        self.end_statement();
        self.block(lowerer, list_finally);
        if !self.is_terminated() {
            self.jump(after);
        }
        let failure_slot = self.new_slot();
        let on_failure = self.label();
        self.place(on_failure);
        self.block(lowerer, list_finally);
        if !self.is_terminated() {
            self.emit(Op::Raise {
                value: runa_bin::Expr::Slot { slot: failure_slot },
                cause: None,
            });
        }
        self.list_try_regions.push(PendingTry {
            start: body_start,
            end: protected_end,
            list_clauses: vec![(None, Some(failure_slot), on_failure)],
        });
        for (label, leave) in open.map(|open| open.list_leaves).unwrap_or_default() {
            self.place(label);
            self.block(lowerer, list_finally);
            if !self.is_terminated() {
                self.leave(leave);
            }
        }
        self.place(after);
    }

    fn except_kinds(&self, lowerer: &Lowerer<'_, 'u>, clause: &ExceptClause) -> Vec<FailureKind> {
        let Some(kinds) = &clause.kinds else {
            return vec![FailureKind::Failure];
        };
        let list_kinds: Vec<&Expr> = match &kinds.kind {
            ExprKind::Tuple { list_items } => list_items.iter().collect(),
            _ => vec![kinds],
        };
        list_kinds
            .into_iter()
            .map(|kind| match self.meaning(lowerer, kind) {
                Some(Meaning::Builtin(builtin)) => {
                    builtin.failure_kind().unwrap_or(FailureKind::Failure)
                }
                _ => FailureKind::Failure,
            })
            .collect()
    }

    /// The failure a `raise` raises: a failure kind alone is a call of it with no message.
    fn raised(&mut self, lowerer: &Lowerer<'_, 'u>, value: &'u Expr) -> runa_bin::Expr {
        match self.meaning(lowerer, value) {
            Some(Meaning::Builtin(builtin)) if builtin.failure_kind().is_some() => {
                runa_bin::Expr::Call {
                    function: builtin,
                    list_args: Vec::new(),
                    list_kwargs: Vec::new(),
                }
            }
            Some(Meaning::Runa(RunaName::Failure)) => runa_bin::Expr::Call {
                function: Builtin::Failure,
                list_args: Vec::new(),
                list_kwargs: Vec::new(),
            },
            _ => self.value(lowerer, value),
        }
    }

    fn while_loop(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        condition: &'u Expr,
        list_body: &'u [Stmt],
        span: Span,
    ) {
        self.begin_statement(StatementKind::While, span);
        let mut limit: Option<u32> = None;
        let mut rest: Vec<&'u Expr> = vec![condition];
        if let ExprKind::BoolOp {
            is_and: true,
            list_operands,
        } = &condition.kind
        {
            if let Some((RunaName::MaxRounds, list_args, _)) = list_operands
                .first()
                .and_then(|first| self.runa_call(lowerer, first))
            {
                limit = list_args
                    .first()
                    .and_then(|arg| lowerer.constant_of(self.module, arg))
                    .and_then(|constant| match constant {
                        Constant::Int { value } => u32::try_from(value).ok(),
                        _ => None,
                    });
                rest = list_operands[1..].iter().collect();
            }
        }
        let has_step = rest.iter().any(|operand| self.has_steps(lowerer, operand))
            || self.body_has_steps(lowerer, list_body);
        let limit = limit.or(has_step.then_some(Lowerer::LOWER_DEFAULT_ROUNDS));
        let counter = limit.map(|_| self.new_slot());
        if let Some(counter) = counter {
            self.emit(Op::RoundStart { counter });
        }
        let head = self.label();
        let exit = self.label();
        self.place(head);
        self.add_entry();
        if let (Some(counter), Some(max)) = (counter, limit) {
            self.emit(Op::Round {
                counter,
                max,
                done: InstructionId(exit.0),
            });
        }
        for operand in rest {
            let next = self.label();
            self.branch(lowerer, operand, next, exit);
            self.place(next);
        }
        self.list_loops.push(LoopTargets {
            head,
            exit,
            finally_depth: self.list_finally.len(),
        });
        self.block(lowerer, list_body);
        self.list_loops.pop();
        self.jump(head);
        self.place(exit);
        self.end_statement();
    }

    fn body_has_steps(&self, lowerer: &Lowerer<'_, 'u>, list_body: &[Stmt]) -> bool {
        let mut has_step = false;
        for statement in list_body {
            Self::visit_statement_exprs(statement, &mut |expr| {
                has_step |= self.has_steps(lowerer, expr);
            });
        }
        has_step
    }

    fn visit_statement_exprs(statement: &Stmt, visitor: &mut impl FnMut(&Expr)) {
        match &statement.kind {
            StmtKind::Expr { value } => visitor(value),
            StmtKind::Assign { target, value, .. } | StmtKind::AugAssign { target, value, .. } => {
                visitor(target);
                visitor(value);
            }
            StmtKind::If {
                list_branches,
                otherwise,
            } => {
                for branch in list_branches {
                    visitor(&branch.condition);
                    for inner in &branch.list_body {
                        Self::visit_statement_exprs(inner, visitor);
                    }
                }
                for inner in otherwise.iter().flat_map(|block| &block.list_body) {
                    Self::visit_statement_exprs(inner, visitor);
                }
            }
            StmtKind::For {
                iterable,
                list_body,
                ..
            } => {
                visitor(iterable);
                for inner in list_body {
                    Self::visit_statement_exprs(inner, visitor);
                }
            }
            StmtKind::While {
                condition,
                list_body,
            } => {
                visitor(condition);
                for inner in list_body {
                    Self::visit_statement_exprs(inner, visitor);
                }
            }
            StmtKind::Return { value } => value.iter().for_each(&mut *visitor),
            StmtKind::Raise { value, cause } => {
                value.iter().chain(cause.iter()).for_each(&mut *visitor)
            }
            StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            } => {
                for inner in list_body
                    .iter()
                    .chain(list_handlers.iter().flat_map(|clause| &clause.list_body))
                    .chain(otherwise.iter().flat_map(|block| &block.list_body))
                    .chain(finally.iter().flat_map(|block| &block.list_body))
                {
                    Self::visit_statement_exprs(inner, visitor);
                }
            }
            StmtKind::Declare { .. }
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Pass
            | StmtKind::Def(_)
            | StmtKind::Import(_) => {}
        }
    }

    fn expression_statement(&mut self, lowerer: &Lowerer<'_, 'u>, value: &'u Expr, span: Span) {
        if let Some((runa_name, list_args, list_keywords)) = self.runa_call(lowerer, value) {
            match runa_name {
                RunaName::Do => {
                    self.begin_statement(StatementKind::Do, span);
                    let text = list_args
                        .first()
                        .map_or(runa_bin::Expr::constant(Constant::str("")), |text| {
                            self.value(lowerer, text)
                        });
                    let on = Self::keyword(list_keywords, "on").map(|on| self.value(lowerer, on));
                    self.emit(Op::Do { text, on });
                    self.end_statement();
                    return;
                }
                RunaName::Warn => {
                    self.begin_statement(StatementKind::Warn, span);
                    let text = list_args
                        .first()
                        .map_or(runa_bin::Expr::constant(Constant::str("")), |text| {
                            self.value(lowerer, text)
                        });
                    self.emit(Op::Warn { text });
                    self.end_statement();
                    return;
                }
                RunaName::Fail => {
                    self.begin_statement(StatementKind::Fail, span);
                    let list_message: Vec<runa_bin::Expr> = list_args
                        .iter()
                        .take(1)
                        .map(|text| self.value(lowerer, text))
                        .collect();
                    self.emit(Op::Raise {
                        value: runa_bin::Expr::Call {
                            function: Builtin::Failure,
                            list_args: list_message,
                            list_kwargs: Vec::new(),
                        },
                        cause: None,
                    });
                    self.end_statement();
                    return;
                }
                RunaName::Wait => {
                    self.begin_statement(StatementKind::Wait, span);
                    let jobs = if list_args.is_empty() {
                        None
                    } else {
                        Some(
                            list_args
                                .iter()
                                .map(|arg| self.value(lowerer, arg))
                                .collect(),
                        )
                    };
                    self.emit(Op::Wait { jobs });
                    self.end_statement();
                    return;
                }
                RunaName::Rule => {
                    if let Some(text) = list_args.first() {
                        let mut builder = Builder::constant(self.module, span);
                        let text = builder.pure(lowerer, text);
                        self.list_rules.push(Rule {
                            text,
                            file: lowerer.file_of(self.module),
                            span,
                        });
                    }
                    return;
                }
                RunaName::Defer => {
                    self.inline_defer(lowerer, list_args, span);
                    return;
                }
                RunaName::Start => return,
                RunaName::Sh => {
                    self.begin_statement(StatementKind::Sh, span);
                    let slot = self.unit(lowerer, value);
                    let _ = slot;
                    self.end_statement();
                    return;
                }
                RunaName::Async => {
                    self.begin_statement(StatementKind::Async, span);
                    self.spawn(lowerer, list_args, list_keywords, None);
                    self.end_statement();
                    return;
                }
                RunaName::After | RunaName::Every => {
                    self.begin_statement(StatementKind::Timer, span);
                    self.set_timer(lowerer, runa_name, list_args, list_keywords, None, span);
                    self.end_statement();
                    return;
                }
                RunaName::Sleep => {
                    self.begin_statement(StatementKind::Sleep, span);
                    let seconds = list_args
                        .first()
                        .or_else(|| Self::keyword(list_keywords, "seconds"))
                        .map_or(
                            runa_bin::Expr::constant(Constant::Int { value: 0 }),
                            |seconds| self.value(lowerer, seconds),
                        );
                    self.emit(Op::Sleep { seconds });
                    self.end_statement();
                    return;
                }
                RunaName::Cancel => {
                    self.begin_statement(StatementKind::Cancel, span);
                    let timer = list_args
                        .first()
                        .or_else(|| Self::keyword(list_keywords, "timer"))
                        .map_or(runa_bin::Expr::constant(Constant::None), |timer| {
                            self.value(lowerer, timer)
                        });
                    self.emit(Op::Cancel { timer });
                    self.end_statement();
                    return;
                }
                _ if runa_name.rollrook_call().is_some() => {
                    self.begin_statement(StatementKind::RollRook, span);
                    self.rollrook(lowerer, runa_name, list_args, list_keywords, None, span);
                    self.end_statement();
                    return;
                }
                _ => {}
            }
        }
        if let ExprKind::Call {
            function,
            list_args,
            list_keywords,
        } = &value.kind
        {
            if let Some(id) = lowerer.task_of(self, function) {
                self.begin_statement(StatementKind::Call, span);
                let list_values = lowerer.task_arguments(self, id, list_args, list_keywords);
                self.emit(Op::Call {
                    function: id,
                    list_args: list_values,
                    dest: None,
                });
                self.end_statement();
                return;
            }
            if self.meaning(lowerer, function) == Some(Meaning::Print) {
                self.begin_statement(StatementKind::Print, span);
                let list_values = list_args
                    .iter()
                    .map(|arg| self.value(lowerer, arg))
                    .collect();
                let sep = Self::keyword(list_keywords, "sep").map(|sep| self.value(lowerer, sep));
                self.emit(Op::Print { list_values, sep });
                self.end_statement();
                return;
            }
        }
        self.begin_statement(StatementKind::Expr, span);
        let lowered = self.value(lowerer, value);
        if !matches!(
            lowered,
            runa_bin::Expr::Slot { .. } | runa_bin::Expr::Const { .. }
        ) {
            self.emit(Op::Eval { value: lowered });
        }
        self.end_statement();
    }

    fn inline_defer(&mut self, lowerer: &Lowerer<'_, 'u>, list_args: &'u [Expr], span: Span) {
        self.begin_statement(StatementKind::Defer, span);
        let Some(callable) = list_args.first() else {
            self.end_statement();
            return;
        };
        let mut list_captured = Vec::new();
        for arg in &list_args[1..] {
            let value = self.value(lowerer, arg);
            let slot = self.new_slot();
            self.emit(Op::Assign {
                target: Target::Slot { slot },
                value,
            });
            list_captured.push(slot);
        }
        let region = RegionId(self.list_regions.len() + self.list_pending.len());
        self.emit(Op::Defer {
            region,
            capture: list_captured.clone(),
        });
        self.list_pending.push(PendingDefer::Inline {
            region,
            call: callable,
            list_captured,
            span,
        });
        self.end_statement();
    }

    /// The call an inline defer keeps, run as its region: the callable on the captured values.
    fn inline_defer_call(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        callable: &'u Expr,
        list_captured: &[Slot],
    ) {
        let list_values: Vec<runa_bin::Expr> = list_captured
            .iter()
            .map(|slot| runa_bin::Expr::Slot { slot: *slot })
            .collect();
        match self.meaning(lowerer, callable) {
            Some(Meaning::Runa(RunaName::Do)) => {
                let text = list_values
                    .into_iter()
                    .next()
                    .unwrap_or(runa_bin::Expr::constant(Constant::str("")));
                self.emit(Op::Do { text, on: None });
            }
            Some(Meaning::Runa(RunaName::Warn)) => {
                let text = list_values
                    .into_iter()
                    .next()
                    .unwrap_or(runa_bin::Expr::constant(Constant::str("")));
                self.emit(Op::Warn { text });
            }
            Some(Meaning::Runa(RunaName::Sh)) => {
                let command = list_values
                    .into_iter()
                    .next()
                    .unwrap_or(runa_bin::Expr::constant(Constant::str("")));
                let dest = self.new_slot();
                self.emit(Op::Sh { command, dest });
            }
            Some(Meaning::Print) => self.emit(Op::Print {
                list_values,
                sep: None,
            }),
            Some(Meaning::Task(id)) => {
                let param_count = lowerer
                    .symbols
                    .table()
                    .entry(id)
                    .map_or(0, |entry| entry.task.list_params.len());
                let mut list_args = list_values;
                if let Some(entry) = lowerer.symbols.table().entry(id) {
                    for param in entry.task.list_params.iter().skip(list_args.len()) {
                        let constant = param
                            .default
                            .as_ref()
                            .and_then(|default| lowerer.constant_of(entry.module, default))
                            .unwrap_or(Constant::None);
                        list_args.push(runa_bin::Expr::constant(constant));
                    }
                }
                list_args.truncate(param_count);
                self.emit(Op::Call {
                    function: id,
                    list_args,
                    dest: None,
                });
            }
            _ => {}
        }
    }

    fn spawn(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        list_args: &'u [Expr],
        list_keywords: &'u [KeywordArg],
        dest: Option<Slot>,
    ) {
        let Some(task) = list_args.first() else {
            return;
        };
        let Some(id) = lowerer.task_of(self, task) else {
            return;
        };
        let list_values = lowerer.task_arguments(self, id, &list_args[1..], list_keywords);
        self.emit(Op::Spawn {
            function: id,
            list_args: list_values,
            dest,
        });
    }

    /// Set a timer: `After` or `Every`, the seconds first, then the task and its arguments.
    fn set_timer(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        runa_name: RunaName,
        list_args: &'u [Expr],
        list_keywords: &'u [KeywordArg],
        dest: Option<Slot>,
        span: Span,
    ) {
        let (Some(seconds), Some(task)) = (list_args.first(), list_args.get(1)) else {
            return;
        };
        let Some(id) = lowerer.task_of(self, task) else {
            return;
        };
        let seconds = self.value(lowerer, seconds);
        let list_values = lowerer.task_arguments(self, id, &list_args[2..], list_keywords);
        self.emit_at(
            Op::Timer {
                function: id,
                list_args: list_values,
                seconds,
                every: runa_name == RunaName::Every,
                dest,
            },
            span,
        );
    }

    fn assign(&mut self, lowerer: &Lowerer<'_, 'u>, target: &'u Expr, value: &'u Expr) {
        let lowered = self.value(lowerer, value);
        let target = self.target(lowerer, target);
        self.emit(Op::Assign {
            target,
            value: lowered,
        });
    }

    /// An augmented assignment's target, its own expressions read once, and its current value.
    fn target_and_value(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        target: &'u Expr,
    ) -> (Target, runa_bin::Expr) {
        match &target.kind {
            ExprKind::Subscript { value, index } => {
                let container = self.spill(lowerer, value);
                let key = self.spill(lowerer, index);
                let current = runa_bin::Expr::Index {
                    value: Box::new(container.clone()),
                    index: Box::new(key.clone()),
                };
                (
                    Target::Index {
                        value: container,
                        index: key,
                    },
                    current,
                )
            }
            _ => {
                let lowered = self.target(lowerer, target);
                let current = self.value(lowerer, target);
                (lowered, current)
            }
        }
    }

    /// Keep a value in a new slot, giving the slot to read it.
    fn spill(&mut self, lowerer: &Lowerer<'_, 'u>, value: &'u Expr) -> runa_bin::Expr {
        let lowered = self.value(lowerer, value);
        if matches!(
            lowered,
            runa_bin::Expr::Slot { .. } | runa_bin::Expr::Const { .. }
        ) {
            return lowered;
        }
        let slot = self.new_slot();
        self.emit(Op::Assign {
            target: Target::Slot { slot },
            value: lowered,
        });
        runa_bin::Expr::Slot { slot }
    }

    fn target(&mut self, lowerer: &Lowerer<'_, 'u>, target: &'u Expr) -> Target {
        match &target.kind {
            ExprKind::Name { name } => {
                let slot = match self.local_slot(name) {
                    Some(slot) => slot,
                    None => {
                        let slot = self.new_slot();
                        self.map_locals.insert(name.clone(), slot);
                        slot
                    }
                };
                Target::Slot { slot }
            }
            ExprKind::Tuple { list_items } | ExprKind::List { list_items } => Target::Unpack {
                list_targets: list_items
                    .iter()
                    .map(|item| self.target(lowerer, item))
                    .collect(),
            },
            ExprKind::Subscript { value, index } => Target::Index {
                value: self.value(lowerer, value),
                index: self.value(lowerer, index),
            },
            _ => Target::Slot {
                slot: self.new_slot(),
            },
        }
    }

    /// Compile a condition into branches: to `then` when it is true, to `otherwise` when not,
    /// evaluating no more than needed, and each step in it before the branch that tests it.
    fn branch(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        condition: &'u Expr,
        then: Label,
        otherwise: Label,
    ) {
        if !self.has_steps(lowerer, condition) {
            let test = self.pure(lowerer, condition);
            match test {
                runa_bin::Expr::Const {
                    value: Constant::Bool { value: true },
                } => self.jump(then),
                runa_bin::Expr::Const {
                    value: Constant::Bool { value: false },
                } => self.jump(otherwise),
                test => self.emit(Op::Branch {
                    test,
                    then: InstructionId(then.0),
                    otherwise: InstructionId(otherwise.0),
                }),
            }
            return;
        }
        match &condition.kind {
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.branch(lowerer, operand, otherwise, then),
            ExprKind::BoolOp {
                is_and,
                list_operands,
            } => {
                let last = list_operands.len().saturating_sub(1);
                for (position, operand) in list_operands.iter().enumerate() {
                    if position == last {
                        self.branch(lowerer, operand, then, otherwise);
                        break;
                    }
                    let next = self.label();
                    if *is_and {
                        self.branch(lowerer, operand, next, otherwise);
                    } else {
                        self.branch(lowerer, operand, then, next);
                    }
                    self.place(next);
                }
            }
            _ => {
                let test = self.value(lowerer, condition);
                self.emit(Op::Branch {
                    test,
                    then: InstructionId(then.0),
                    otherwise: InstructionId(otherwise.0),
                });
            }
        }
    }

    /// Whether an expression holds a step: an agent turn, a task call, `Sh`, a window query or
    /// `Async`, outside f-strings and comprehensions, where none is allowed but `Async`.
    fn has_steps(&self, lowerer: &Lowerer<'_, 'u>, expr: &Expr) -> bool {
        let mut has_step = false;
        expr.visit(&mut |inner| {
            if self.is_step_call(lowerer, inner) {
                has_step = true;
            }
        });
        has_step
    }

    fn is_step_call(&self, lowerer: &Lowerer<'_, 'u>, expr: &Expr) -> bool {
        let ExprKind::Call { function, .. } = &expr.kind else {
            return false;
        };
        match self.meaning(lowerer, function) {
            Some(Meaning::Task(_)) => true,
            Some(Meaning::Runa(runa_name)) => {
                runa_name.is_turn()
                    || runa_name.is_outside()
                    || runa_name == RunaName::Async
                    || runa_name.is_timer()
                    || runa_name == RunaName::Sleep
            }
            _ => false,
        }
    }

    /// Compile an expression that may hold steps: each step, and each part that holds one under a
    /// short-circuit, becomes instructions keeping its value in a slot, in the order written; the
    /// rest becomes one expression reading those slots.
    fn value(&mut self, lowerer: &Lowerer<'_, 'u>, expr: &'u Expr) -> runa_bin::Expr {
        if !self.has_steps(lowerer, expr) {
            return self.pure(lowerer, expr);
        }
        if self.is_unit(lowerer, expr) {
            let slot = self.unit(lowerer, expr);
            return runa_bin::Expr::Slot { slot };
        }
        let mut list_units: Vec<&'u Expr> = Vec::new();
        self.collect_units(lowerer, expr, &mut list_units);
        for unit in list_units {
            let slot = self.unit(lowerer, unit);
            self.map_units
                .insert(std::ptr::from_ref(unit) as usize, slot);
        }
        self.pure(lowerer, expr)
    }

    /// Whether an expression holding steps is compiled whole to instructions: a step itself, or a
    /// short-circuit or comprehension holding one.
    fn is_unit(&self, lowerer: &Lowerer<'_, 'u>, expr: &Expr) -> bool {
        if self.is_step_call(lowerer, expr) {
            return true;
        }
        match &expr.kind {
            ExprKind::BoolOp { .. }
            | ExprKind::IfExp { .. }
            | ExprKind::ListComp { .. }
            | ExprKind::DictComp { .. }
            | ExprKind::Generator { .. } => self.has_steps(lowerer, expr),
            ExprKind::Compare {
                list_comparisons, ..
            } => list_comparisons.len() > 1 && self.has_steps(lowerer, expr),
            _ => false,
        }
    }

    fn collect_units(
        &self,
        lowerer: &Lowerer<'_, 'u>,
        expr: &'u Expr,
        list_units: &mut Vec<&'u Expr>,
    ) {
        if self.is_unit(lowerer, expr) {
            list_units.push(expr);
            return;
        }
        let mut list_children: Vec<&'u Expr> = Vec::new();
        match &expr.kind {
            ExprKind::List { list_items } | ExprKind::Tuple { list_items } => {
                list_children.extend(list_items)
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
            ExprKind::Compare {
                left,
                list_comparisons,
            } => {
                list_children.push(left);
                list_children.extend(list_comparisons.iter().map(|(_, right)| right));
            }
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => {
                if let ExprKind::Attribute { value, .. } = &function.kind {
                    list_children.push(value);
                }
                list_children.extend(list_args);
                list_children.extend(list_keywords.iter().map(|keyword| &keyword.value));
            }
            ExprKind::Attribute { value, .. } => list_children.push(value),
            ExprKind::Subscript { value, index } => {
                list_children.push(value);
                list_children.push(index);
            }
            ExprKind::Slice { lower, upper, step } => {
                list_children.extend(
                    [lower, upper, step]
                        .into_iter()
                        .flatten()
                        .map(|bound| bound.as_ref()),
                );
            }
            ExprKind::FString { list_parts } => {
                for part in list_parts {
                    if let FPart::Field { value, .. } = part {
                        list_children.push(value);
                    }
                }
            }
            _ => {}
        }
        for child in list_children {
            if self.has_steps(lowerer, child) {
                self.collect_units(lowerer, child, list_units);
            }
        }
    }

    /// Compile a call of a function of `rollrook` to a `rollrook` instruction, each parameter given
    /// its argument or its default, keeping the answer in `dest` when there is one.
    fn rollrook(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        runa_name: RunaName,
        list_args: &'u [Expr],
        list_keywords: &'u [KeywordArg],
        dest: Option<Slot>,
        span: Span,
    ) {
        let Some(call) = runa_name.rollrook_call() else {
            return;
        };
        let list_bound = RunaName::bound_arguments(call, list_args, list_keywords);
        let list_values = call
            .params()
            .into_iter()
            .zip(list_bound)
            .map(|((_, default), bound)| match bound {
                Some(arg) => self.value(lowerer, arg),
                None => runa_bin::Expr::constant(default.unwrap_or(Constant::None)),
            })
            .collect();
        self.emit_at(
            Op::RollRook {
                call,
                list_args: list_values,
                dest,
            },
            span,
        );
    }

    /// Compile a unit to instructions keeping its value in a slot.
    fn unit(&mut self, lowerer: &Lowerer<'_, 'u>, expr: &'u Expr) -> Slot {
        match &expr.kind {
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => {
                let dest = self.new_slot();
                match self.meaning(lowerer, function) {
                    Some(Meaning::Task(id)) => {
                        let list_values =
                            lowerer.task_arguments(self, id, list_args, list_keywords);
                        self.emit_at(
                            Op::Call {
                                function: id,
                                list_args: list_values,
                                dest: Some(dest),
                            },
                            expr.span,
                        );
                    }
                    Some(Meaning::Runa(RunaName::Async)) => {
                        self.spawn(lowerer, list_args, list_keywords, Some(dest))
                    }
                    Some(Meaning::Runa(runa_name)) if runa_name.is_timer() => self.set_timer(
                        lowerer,
                        runa_name,
                        list_args,
                        list_keywords,
                        Some(dest),
                        expr.span,
                    ),
                    Some(Meaning::Runa(RunaName::Sh)) => {
                        let command = list_args
                            .first()
                            .map_or(runa_bin::Expr::constant(Constant::str("")), |command| {
                                self.value(lowerer, command)
                            });
                        self.emit_at(Op::Sh { command, dest }, expr.span);
                    }
                    Some(Meaning::Runa(
                        runa_name @ (RunaName::GetWindows
                        | RunaName::GetWindow
                        | RunaName::StageWindows),
                    )) => {
                        let app = list_args.first().map(|app| self.value(lowerer, app));
                        let title = Self::keyword(list_keywords, "title")
                            .map(|title| self.value(lowerer, title));
                        let query = match runa_name {
                            RunaName::GetWindows => WindowQuery::App,
                            RunaName::GetWindow => WindowQuery::Window,
                            _ => WindowQuery::Stage,
                        };
                        self.emit_at(
                            Op::Windows {
                                query,
                                app,
                                title,
                                dest,
                            },
                            expr.span,
                        );
                    }
                    Some(Meaning::Runa(runa_name)) if runa_name.rollrook_call().is_some() => {
                        self.rollrook(
                            lowerer,
                            runa_name,
                            list_args,
                            list_keywords,
                            Some(dest),
                            expr.span,
                        );
                    }
                    Some(Meaning::Runa(runa_name)) if runa_name.is_ask() => {
                        let form = match runa_name {
                            RunaName::Ask => AskForm::Yes,
                            RunaName::AskList => AskForm::List,
                            RunaName::AskChoice => AskForm::Choice,
                            RunaName::AskWindow => AskForm::Window,
                            RunaName::AskWindows => AskForm::Windows,
                            _ => AskForm::Text,
                        };
                        let question = list_args
                            .first()
                            .map_or(runa_bin::Expr::constant(Constant::str("")), |question| {
                                self.value(lowerer, question)
                            });
                        let options = list_args
                            .get(1)
                            .or_else(|| Self::keyword(list_keywords, "options"))
                            .map(|options| self.value(lowerer, options));
                        let among = Self::keyword(list_keywords, "among")
                            .map(|among| self.value(lowerer, among));
                        let on =
                            Self::keyword(list_keywords, "on").map(|on| self.value(lowerer, on));
                        self.emit_at(
                            Op::Ask {
                                form,
                                question,
                                options,
                                among,
                                on,
                                dest,
                            },
                            expr.span,
                        );
                    }
                    _ => {
                        let value = self.pure(lowerer, expr);
                        self.emit(Op::Assign {
                            target: Target::Slot { slot: dest },
                            value,
                        });
                    }
                }
                dest
            }
            ExprKind::BoolOp {
                is_and,
                list_operands,
            } => {
                let dest = self.new_slot();
                let done = self.label();
                let last = list_operands.len().saturating_sub(1);
                for (position, operand) in list_operands.iter().enumerate() {
                    let value = self.value(lowerer, operand);
                    self.emit(Op::Assign {
                        target: Target::Slot { slot: dest },
                        value,
                    });
                    if position == last {
                        break;
                    }
                    let next = self.label();
                    let (then, otherwise) = if *is_and { (next, done) } else { (done, next) };
                    self.emit(Op::Branch {
                        test: runa_bin::Expr::Slot { slot: dest },
                        then: InstructionId(then.0),
                        otherwise: InstructionId(otherwise.0),
                    });
                    self.place(next);
                }
                self.place(done);
                dest
            }
            ExprKind::IfExp {
                test,
                then,
                otherwise,
            } => {
                let dest = self.new_slot();
                let then_label = self.label();
                let else_label = self.label();
                let done = self.label();
                self.branch(lowerer, test, then_label, else_label);
                self.place(then_label);
                let value = self.value(lowerer, then);
                self.emit(Op::Assign {
                    target: Target::Slot { slot: dest },
                    value,
                });
                self.jump(done);
                self.place(else_label);
                let value = self.value(lowerer, otherwise);
                self.emit(Op::Assign {
                    target: Target::Slot { slot: dest },
                    value,
                });
                self.place(done);
                dest
            }
            ExprKind::Compare {
                left,
                list_comparisons,
            } => {
                let dest = self.new_slot();
                let done = self.label();
                let mut left_value = self.spill(lowerer, left);
                for (op, right) in list_comparisons {
                    let right_value = self.spill(lowerer, right);
                    self.emit(Op::Assign {
                        target: Target::Slot { slot: dest },
                        value: runa_bin::Expr::Compare {
                            left: Box::new(left_value),
                            list_comparisons: vec![Comparison {
                                op: Self::compare_op(*op),
                                right: right_value.clone(),
                            }],
                        },
                    });
                    let next = self.label();
                    self.emit(Op::Branch {
                        test: runa_bin::Expr::Slot { slot: dest },
                        then: InstructionId(next.0),
                        otherwise: InstructionId(done.0),
                    });
                    self.place(next);
                    left_value = right_value;
                }
                self.place(done);
                dest
            }
            ExprKind::ListComp {
                element,
                list_generators,
            }
            | ExprKind::Generator {
                element,
                list_generators,
            } => self.comprehension_loop(
                lowerer,
                list_generators,
                |builder, lowerer, dest| {
                    let value = builder.value(lowerer, element);
                    builder.emit(Op::Eval {
                        value: runa_bin::Expr::Method {
                            receiver: Box::new(runa_bin::Expr::Slot { slot: dest }),
                            method: "append".to_string(),
                            list_args: vec![value],
                            list_kwargs: Vec::new(),
                        },
                    });
                },
                false,
            ),
            ExprKind::DictComp {
                key,
                value,
                list_generators,
            } => self.comprehension_loop(
                lowerer,
                list_generators,
                |builder, lowerer, dest| {
                    let key_value = builder.value(lowerer, key);
                    let item_value = builder.value(lowerer, value);
                    builder.emit(Op::Assign {
                        target: Target::Index {
                            value: runa_bin::Expr::Slot { slot: dest },
                            index: key_value,
                        },
                        value: item_value,
                    });
                },
                true,
            ),
            _ => {
                let dest = self.new_slot();
                let value = self.pure(lowerer, expr);
                self.emit(Op::Assign {
                    target: Target::Slot { slot: dest },
                    value,
                });
                dest
            }
        }
    }

    /// Compile a comprehension holding `Async` to loops, each item kept by `keep`.
    fn comprehension_loop(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        list_generators: &'u [Comprehension],
        keep: impl FnOnce(&mut Self, &Lowerer<'_, 'u>, Slot),
        is_dict: bool,
    ) -> Slot {
        let dest = self.new_slot();
        let empty = if is_dict {
            runa_bin::Expr::Dict {
                list_entries: Vec::new(),
            }
        } else {
            runa_bin::Expr::List {
                list_items: Vec::new(),
            }
        };
        self.emit(Op::Assign {
            target: Target::Slot { slot: dest },
            value: empty,
        });
        let mut list_heads: Vec<(Label, Label)> = Vec::new();
        self.list_comprehension_scopes.push(BTreeMap::new());
        for generator in list_generators {
            let cursor = self.new_slot();
            let iterable = self.value(lowerer, &generator.iterable);
            self.emit(Op::IterStart {
                dest: cursor,
                iterable,
            });
            let head = self.label();
            let exit = self.label();
            self.place(head);
            let item = self.comprehension_target(&generator.target);
            self.emit(Op::IterNext {
                iter: cursor,
                item,
                done: InstructionId(exit.0),
            });
            for condition in &generator.list_conditions {
                let pass = self.label();
                self.branch(lowerer, condition, pass, head);
                self.place(pass);
            }
            list_heads.push((head, exit));
        }
        keep(self, lowerer, dest);
        for (head, exit) in list_heads.into_iter().rev() {
            self.jump(head);
            self.place(exit);
        }
        self.list_comprehension_scopes.pop();
        dest
    }

    /// The target of a comprehension's clause, its names given slots in the innermost scope.
    fn comprehension_target(&mut self, target: &Expr) -> Target {
        match &target.kind {
            ExprKind::Name { name } => {
                let slot = self.new_slot();
                if let Some(scope) = self.list_comprehension_scopes.last_mut() {
                    scope.insert(name.clone(), slot);
                }
                Target::Slot { slot }
            }
            ExprKind::Tuple { list_items } | ExprKind::List { list_items } => Target::Unpack {
                list_targets: list_items
                    .iter()
                    .map(|item| self.comprehension_target(item))
                    .collect(),
            },
            _ => Target::Slot {
                slot: self.new_slot(),
            },
        }
    }

    fn fault(&mut self, span: Span, message: String, note: &str) {
        self.list_faults
            .push(Diagnostic::new(Code::GlobalNeedsRun, span, message).with_note(note));
    }

    /// Compile an expression holding no step to one expression tree.
    fn pure(&mut self, lowerer: &Lowerer<'_, 'u>, expr: &'u Expr) -> runa_bin::Expr {
        if let Some(slot) = self.map_units.get(&(std::ptr::from_ref(expr) as usize)) {
            return runa_bin::Expr::Slot { slot: *slot };
        }
        match &expr.kind {
            ExprKind::Name { name } => self.name(lowerer, name, expr.span),
            ExprKind::None => runa_bin::Expr::constant(Constant::None),
            ExprKind::Bool { value } => runa_bin::Expr::constant(Constant::Bool { value: *value }),
            ExprKind::Int { value } => runa_bin::Expr::constant(Constant::Int { value: *value }),
            ExprKind::Float { value } => {
                runa_bin::Expr::constant(Constant::Float { value: *value })
            }
            ExprKind::Str { value, .. } => runa_bin::Expr::constant(Constant::str(value.clone())),
            ExprKind::FString { list_parts } => runa_bin::Expr::Format {
                list_parts: self.format_parts(lowerer, list_parts),
            },
            ExprKind::Ellipsis | ExprKind::Error | ExprKind::Slice { .. } => {
                runa_bin::Expr::constant(Constant::None)
            }
            ExprKind::List { list_items } => runa_bin::Expr::List {
                list_items: list_items
                    .iter()
                    .map(|item| self.pure(lowerer, item))
                    .collect(),
            },
            ExprKind::Tuple { list_items } => {
                let list_lowered: Vec<runa_bin::Expr> = list_items
                    .iter()
                    .map(|item| self.pure(lowerer, item))
                    .collect();
                runa_bin::Expr::Tuple {
                    list_items: list_lowered,
                }
            }
            ExprKind::Dict { list_entries } => runa_bin::Expr::Dict {
                list_entries: list_entries
                    .iter()
                    .map(|(key, value)| DictEntry {
                        key: self.pure(lowerer, key),
                        value: self.pure(lowerer, value),
                    })
                    .collect(),
            },
            ExprKind::Unary { op, operand } => {
                let operand = self.pure(lowerer, operand);
                if let (
                    UnOp::Neg,
                    runa_bin::Expr::Const {
                        value: Constant::Float { value },
                    },
                ) = (op, &operand)
                {
                    return runa_bin::Expr::constant(Constant::Float { value: -value });
                }
                runa_bin::Expr::Unary {
                    op: match op {
                        UnOp::Neg => UnaryOp::Neg,
                        UnOp::Pos => UnaryOp::Pos,
                        UnOp::Not => UnaryOp::Not,
                    },
                    operand: Box::new(operand),
                }
            }
            ExprKind::Binary { op, left, right } => runa_bin::Expr::Binary {
                op: Self::binary_op(*op),
                left: Box::new(self.pure(lowerer, left)),
                right: Box::new(self.pure(lowerer, right)),
            },
            ExprKind::BoolOp {
                is_and,
                list_operands,
            } => {
                let list_lowered = list_operands
                    .iter()
                    .map(|operand| self.pure(lowerer, operand))
                    .collect();
                if *is_and {
                    runa_bin::Expr::And {
                        list_operands: list_lowered,
                    }
                } else {
                    runa_bin::Expr::Or {
                        list_operands: list_lowered,
                    }
                }
            }
            ExprKind::Compare {
                left,
                list_comparisons,
            } => runa_bin::Expr::Compare {
                left: Box::new(self.pure(lowerer, left)),
                list_comparisons: list_comparisons
                    .iter()
                    .map(|(op, right)| Comparison {
                        op: Self::compare_op(*op),
                        right: self.pure(lowerer, right),
                    })
                    .collect(),
            },
            ExprKind::IfExp {
                test,
                then,
                otherwise,
            } => runa_bin::Expr::If {
                test: Box::new(self.pure(lowerer, test)),
                then: Box::new(self.pure(lowerer, then)),
                otherwise: Box::new(self.pure(lowerer, otherwise)),
            },
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => self.pure_call(lowerer, expr, function, list_args, list_keywords),
            ExprKind::Attribute { value, attribute } => {
                self.pure_attribute(lowerer, expr, value, &attribute.name)
            }
            ExprKind::Subscript { value, index } => {
                let value = self.pure(lowerer, value);
                match &index.kind {
                    ExprKind::Slice { lower, upper, step } => runa_bin::Expr::Slice {
                        value: Box::new(value),
                        lower: lower
                            .as_ref()
                            .map(|bound| Box::new(self.pure(lowerer, bound))),
                        upper: upper
                            .as_ref()
                            .map(|bound| Box::new(self.pure(lowerer, bound))),
                        step: step
                            .as_ref()
                            .map(|bound| Box::new(self.pure(lowerer, bound))),
                    },
                    _ => runa_bin::Expr::Index {
                        value: Box::new(value),
                        index: Box::new(self.pure(lowerer, index)),
                    },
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
                let list_lowered = self.generators(lowerer, list_generators);
                let element = self.pure(lowerer, element);
                self.end_generators(list_generators.len());
                runa_bin::Expr::ListComp {
                    element: Box::new(element),
                    list_generators: list_lowered,
                }
            }
            ExprKind::DictComp {
                key,
                value,
                list_generators,
            } => {
                let list_lowered = self.generators(lowerer, list_generators);
                let key = self.pure(lowerer, key);
                let value = self.pure(lowerer, value);
                self.end_generators(list_generators.len());
                runa_bin::Expr::DictComp {
                    key: Box::new(key),
                    value: Box::new(value),
                    list_generators: list_lowered,
                }
            }
        }
    }

    fn generators(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        list_generators: &'u [Comprehension],
    ) -> Vec<Generator> {
        let mut list_lowered = Vec::new();
        for generator in list_generators {
            let iterable = self.pure(lowerer, &generator.iterable);
            self.list_comprehension_scopes.push(BTreeMap::new());
            let target = self.comprehension_target(&generator.target);
            let list_conditions = generator
                .list_conditions
                .iter()
                .map(|condition| self.pure(lowerer, condition))
                .collect();
            list_lowered.push(Generator {
                target,
                iterable,
                list_conditions,
            });
        }
        list_lowered
    }

    fn end_generators(&mut self, count: usize) {
        for _ in 0..count {
            self.list_comprehension_scopes.pop();
        }
    }

    fn format_parts(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        list_parts: &'u [FPart],
    ) -> Vec<FormatPart> {
        list_parts
            .iter()
            .map(|part| match part {
                FPart::Text { text } => FormatPart::Text(text.clone()),
                FPart::Field {
                    value,
                    conversion,
                    spec,
                    ..
                } => FormatPart::Field(FormatField {
                    value: self.pure(lowerer, value),
                    conversion: match conversion {
                        Some('r') => Some(Conversion::R),
                        Some('s') => Some(Conversion::S),
                        _ => None,
                    },
                    spec: spec
                        .as_ref()
                        .map(|list_spec| self.format_parts(lowerer, list_spec)),
                }),
            })
            .collect()
    }

    fn name(&mut self, lowerer: &Lowerer<'_, 'u>, name: &str, span: Span) -> runa_bin::Expr {
        if let Some(slot) = self.local_slot(name) {
            return runa_bin::Expr::Slot { slot };
        }
        match lowerer.symbols.meaning(self.module, self.task, name) {
            Meaning::Global(index) => runa_bin::Expr::Global {
                global: GlobalId(index),
            },
            Meaning::Implicit(implicit) => {
                if self.is_constant
                    && matches!(implicit, ImplicitName::Error | ImplicitName::Subject)
                {
                    self.fault(
                        span,
                        format!("{name} needs the run, and this is fixed before it"),
                        "a global is computed by the compiler; read it in a task",
                    );
                }
                match implicit {
                    ImplicitName::Prompt => runa_bin::Expr::Prompt,
                    ImplicitName::Error => runa_bin::Expr::Error,
                    ImplicitName::Subject => runa_bin::Expr::Subject,
                    ImplicitName::Agent => runa_bin::Expr::constant(Constant::None),
                }
            }
            _ => {
                if self.is_constant {
                    self.fault(
                        span,
                        format!("{name} is not a value a global can read"),
                        "a global reads literals, built-ins and other globals",
                    );
                }
                runa_bin::Expr::constant(Constant::None)
            }
        }
    }

    fn pure_attribute(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        expr: &'u Expr,
        value: &'u Expr,
        attribute: &str,
    ) -> runa_bin::Expr {
        if let Some(prefix) = Symbols::dotted(value) {
            let first = prefix.split('.').next().unwrap_or_default();
            if self.local_slot(first).is_none() {
                if let Some(Meaning::Global(index)) =
                    lowerer.symbols.qualified(self.module, &prefix, attribute)
                {
                    return runa_bin::Expr::Global {
                        global: GlobalId(index),
                    };
                }
                if prefix == "agent" {
                    if let Meaning::Implicit(ImplicitName::Agent) =
                        lowerer.symbols.meaning(self.module, self.task, "agent")
                    {
                        if self.is_constant {
                            self.fault(
                                expr.span,
                                "agent needs the run, and this is fixed before it".to_string(),
                                "read agent in a task or a rule",
                            );
                        }
                        let field = if attribute == "harness" {
                            AgentField::Harness
                        } else {
                            AgentField::Model
                        };
                        return runa_bin::Expr::Agent { field };
                    }
                }
            }
        }
        let field = match attribute {
            "ok" => ValueField::Ok,
            "out" => ValueField::Out,
            "code" => ValueField::Code,
            "result" => ValueField::Result,
            "error" => ValueField::Error,
            "done" => ValueField::Done,
            "app" => ValueField::App,
            "title" => ValueField::Title,
            _ => ValueField::Message,
        };
        runa_bin::Expr::Field {
            value: Box::new(self.pure(lowerer, value)),
            field,
        }
    }

    fn pure_call(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        expr: &'u Expr,
        function: &'u Expr,
        list_args: &'u [Expr],
        list_keywords: &'u [KeywordArg],
    ) -> runa_bin::Expr {
        match self.meaning(lowerer, function) {
            Some(Meaning::Builtin(builtin)) => runa_bin::Expr::Call {
                function: builtin,
                list_args: list_args
                    .iter()
                    .map(|arg| self.pure(lowerer, arg))
                    .collect(),
                list_kwargs: self.keywords(lowerer, list_keywords),
            },
            Some(Meaning::Runa(RunaName::Failure)) => runa_bin::Expr::Call {
                function: Builtin::Failure,
                list_args: list_args
                    .iter()
                    .map(|arg| self.pure(lowerer, arg))
                    .collect(),
                list_kwargs: Vec::new(),
            },
            Some(Meaning::Isinstance) => {
                let value = list_args
                    .first()
                    .map_or(runa_bin::Expr::constant(Constant::None), |value| {
                        self.pure(lowerer, value)
                    });
                let list_types = list_args
                    .get(1)
                    .map(|types| self.isinstance_specs(lowerer, types))
                    .unwrap_or_default();
                runa_bin::Expr::Isinstance {
                    value: Box::new(value),
                    list_types,
                }
            }
            Some(_) => {
                if self.is_constant {
                    let name = Symbols::dotted(function).unwrap_or_default();
                    self.fault(expr.span, format!("{name}(…) needs the run, and a global is fixed before it"), "a global is computed by the compiler from literals, built-ins and other globals; do it in a task");
                }
                runa_bin::Expr::constant(Constant::None)
            }
            None => match &function.kind {
                ExprKind::Attribute { value, attribute } => runa_bin::Expr::Method {
                    receiver: Box::new(self.pure(lowerer, value)),
                    method: attribute.name.clone(),
                    list_args: list_args
                        .iter()
                        .map(|arg| self.pure(lowerer, arg))
                        .collect(),
                    list_kwargs: self.keywords(lowerer, list_keywords),
                },
                _ => runa_bin::Expr::constant(Constant::None),
            },
        }
    }

    fn keywords(
        &mut self,
        lowerer: &Lowerer<'_, 'u>,
        list_keywords: &'u [KeywordArg],
    ) -> Vec<Keyword> {
        list_keywords
            .iter()
            .map(|keyword| Keyword {
                name: keyword.name.name.clone(),
                value: self.pure(lowerer, &keyword.value),
            })
            .collect()
    }

    fn isinstance_specs(&self, lowerer: &Lowerer<'_, 'u>, types: &Expr) -> Vec<TypeSpec> {
        let list_types: Vec<&Expr> = match &types.kind {
            ExprKind::Tuple { list_items } => list_items.iter().collect(),
            _ => vec![types],
        };
        list_types
            .into_iter()
            .map(|ty| match ty.as_name() {
                Some("list") => TypeSpec::List {
                    item: Box::new(TypeSpec::Any),
                },
                Some("dict") => TypeSpec::Dict {
                    key: Box::new(TypeSpec::Any),
                    value: Box::new(TypeSpec::Any),
                },
                Some("tuple") => TypeSpec::TupleOf {
                    item: Box::new(TypeSpec::Any),
                },
                _ => Checker::annotation_type(lowerer.symbols, self.module, ty).to_spec(),
            })
            .collect()
    }

    fn binary_op(op: BinOp) -> BinaryOp {
        match op {
            BinOp::Add | BinOp::BitOr => BinaryOp::Add,
            BinOp::Sub => BinaryOp::Sub,
            BinOp::Mul => BinaryOp::Mul,
            BinOp::Div => BinaryOp::Div,
            BinOp::FloorDiv => BinaryOp::FloorDiv,
            BinOp::Mod => BinaryOp::Mod,
            BinOp::Pow => BinaryOp::Pow,
        }
    }

    fn compare_op(op: CmpOp) -> CompareOp {
        match op {
            CmpOp::Eq => CompareOp::Eq,
            CmpOp::Ne => CompareOp::Ne,
            CmpOp::Lt => CompareOp::Lt,
            CmpOp::Le => CompareOp::Le,
            CmpOp::Gt => CompareOp::Gt,
            CmpOp::Ge => CompareOp::Ge,
            CmpOp::In => CompareOp::In,
            CmpOp::NotIn => CompareOp::NotIn,
            CmpOp::Is => CompareOp::Is,
            CmpOp::IsNot => CompareOp::IsNot,
        }
    }

    /// The function, from its header, and its source map, every label bound to its instruction.
    fn finish(
        self,
        header: Function,
        span: Span,
        list_types: &[(String, crate::types::Ty)],
    ) -> (Function, FunctionSourceMap) {
        let id = header.id;
        let instruction_count = self.list_ops.len();
        let list_labels = self.list_labels;
        let resolve = |label: usize, fallback: usize| {
            InstructionId(
                list_labels
                    .get(label)
                    .copied()
                    .flatten()
                    .unwrap_or(fallback),
            )
        };
        let list_instructions = self
            .list_ops
            .into_iter()
            .enumerate()
            .map(|(index, mut op)| {
                for target in op.targets_mut() {
                    *target = resolve(target.0, index);
                }
                Instruction {
                    id: InstructionId(index),
                    op,
                }
            })
            .collect();
        let mut list_regions: Vec<Region> = self
            .list_regions
            .iter()
            .map(|(region, entry, end)| Region {
                id: *region,
                entry: resolve(entry.0, 0),
                end: resolve(end.0, 0),
            })
            .collect();
        list_regions.sort_by_key(|region| region.id);
        let list_try_regions = self
            .list_try_regions
            .iter()
            .map(|pending| TryRegion {
                start: resolve(pending.start.0, 0),
                end: resolve(pending.end.0, 0),
                list_clauses: pending
                    .list_clauses
                    .iter()
                    .map(|(kinds, dest, target)| Clause {
                        kinds: kinds.clone(),
                        dest: *dest,
                        target: resolve(target.0, 0),
                    })
                    .collect(),
            })
            .collect();
        let mut list_region_sources = self.list_region_sources;
        list_region_sources.sort_by_key(|source| source.region);
        let list_locals = self
            .map_locals
            .iter()
            .map(|(name, slot)| Local {
                name: name.clone(),
                slot: *slot,
                type_name: list_types
                    .iter()
                    .find(|(local, _)| local == name)
                    .map_or_else(|| "Any".to_string(), |(_, ty)| ty.display()),
                from: InstructionId(0),
                to: InstructionId(instruction_count),
            })
            .collect();
        let function = Function {
            slot_count: self.slot_count,
            list_regions,
            list_try_regions,
            list_instructions,
            ..header
        };
        let function_map = FunctionSourceMap {
            function: id,
            span,
            list_statements: self.list_statements,
            list_instructions: self.list_sources,
            list_locals,
            list_regions: list_region_sources,
        };
        (function, function_map)
    }
}

impl<'s, 'u> Lowerer<'s, 'u> {
    /// Evaluate every global of the program, in the order their values read one another, keeping
    /// each one's value and type; reports a cycle, a skill not declared as its whole value, and a
    /// value that needs the run or cannot be computed, each into its module's diagnostics.
    pub fn evaluate_globals(
        symbols: &mut Symbols<'u>,
        list_module_diagnostics: &mut [Vec<Diagnostic>],
    ) {
        let global_count = symbols.globals().len();
        let mut list_exprs: Vec<Option<(runa_bin::Expr, usize)>> = vec![None; global_count];
        let mut list_constants: Vec<Option<Constant>> = vec![None; global_count];
        let mut list_reports: Vec<(ModuleId, Diagnostic)> = Vec::new();
        {
            let lowerer = Lowerer::new(symbols);
            for (index, entry) in symbols.globals().iter().enumerate() {
                let value = &entry.global.value;
                let builder = Builder::constant(entry.module, value.span);
                if let Some((RunaName::Skill, list_args, _)) = builder.runa_call(&lowerer, value) {
                    let module = symbols.module(entry.module);
                    let is_plain = matches!(list_args, [path] if path.as_str().is_some());
                    if !is_plain {
                        list_reports.push((
                            entry.module,
                            Diagnostic::new(
                                Code::SkillOutsideGlobal,
                                value.span,
                                "a skill's path is one plain string",
                            )
                            .with_note("write Skill(\"./skills/frontend-design\")"),
                        ));
                        continue;
                    }
                    list_constants[index] = module
                        .list_skills
                        .iter()
                        .find(|skill| skill.reference.alias == entry.global.name.name)
                        .and_then(|skill| skill.folder.as_ref())
                        .map(|folder| Constant::Skill {
                            name: folder.name.clone(),
                            path: folder.shown_folder.clone(),
                        });
                    continue;
                }
                let (lowered, slot_count, list_faults) = lowerer.constant_expr(entry.module, value);
                if list_faults.is_empty() {
                    list_exprs[index] = Some((lowered, slot_count));
                } else {
                    list_reports.extend(list_faults.into_iter().map(|fault| (entry.module, fault)));
                }
            }
        }
        let mut list_state = vec![0u8; global_count];
        let mut list_order: Vec<usize> = Vec::new();
        for index in 0..global_count {
            Self::visit_global(
                index,
                &list_exprs,
                &mut list_state,
                &mut list_order,
                symbols,
                &mut list_reports,
            );
        }
        for index in list_order {
            let Some((expr, slot_count)) = &list_exprs[index] else {
                continue;
            };
            let mut list_reads = Vec::new();
            expr.collect_globals(&mut list_reads);
            let is_waiting = list_reads
                .iter()
                .any(|read| list_constants.get(read.0).is_some_and(Option::is_none));
            if is_waiting {
                continue;
            }
            let entry = symbols.globals()[index];
            match runa_eval::Evaluator::eval_constant(expr, *slot_count, &list_constants) {
                Ok(constant) => list_constants[index] = Some(constant),
                Err(failure) => list_reports.push((
                    entry.module,
                    Diagnostic::new(
                        Code::GlobalNeedsRun,
                        entry.global.value.span,
                        format!("this global cannot be computed: {}", failure.message),
                    )
                    .with_note(format!(
                        "the compiler computes every global; it raised {}",
                        failure.kind.as_str()
                    )),
                )),
            }
        }
        symbols.list_global_types = list_constants
            .iter()
            .zip(symbols.globals())
            .map(|(constant, entry)| match &entry.global.annotation {
                Some(annotation) => Checker::annotation_type(symbols, entry.module, annotation),
                None => constant
                    .as_ref()
                    .map_or(crate::types::Ty::Any, crate::types::Ty::of_constant),
            })
            .collect();
        symbols.list_constants = list_constants;
        for (module, diagnostic) in list_reports {
            if let Some(list_diagnostics) = list_module_diagnostics.get_mut(module.0) {
                list_diagnostics.push(diagnostic);
            }
        }
    }

    fn visit_global(
        index: usize,
        list_exprs: &[Option<(runa_bin::Expr, usize)>],
        list_state: &mut [u8],
        list_order: &mut Vec<usize>,
        symbols: &Symbols<'u>,
        list_reports: &mut Vec<(ModuleId, Diagnostic)>,
    ) {
        match list_state[index] {
            2 => return,
            1 => {
                let entry = symbols.globals()[index];
                list_reports.push((
                    entry.module,
                    Diagnostic::new(
                        Code::GlobalCycle,
                        entry.global.name.span,
                        format!(
                            "{} reads itself through other globals",
                            entry.global.name.name
                        ),
                    )
                    .with_note("a global's value may read only globals that do not read it back"),
                ));
                list_state[index] = 2;
                return;
            }
            _ => {}
        }
        list_state[index] = 1;
        let mut list_reads = Vec::new();
        if let Some((expr, _)) = &list_exprs[index] {
            expr.collect_globals(&mut list_reads);
        }
        for read in list_reads {
            if read.0 < list_state.len() {
                Self::visit_global(
                    read.0,
                    list_exprs,
                    list_state,
                    list_order,
                    symbols,
                    list_reports,
                );
            }
        }
        if list_state[index] == 1 {
            list_state[index] = 2;
            list_order.push(index);
        }
    }
}
