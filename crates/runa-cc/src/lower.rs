use crate::ast::{
    Block, Call, CompareOp, Condition, Handler, Item, LoopLimit, Reference, Statement,
    StatementKind, Text, TextPart, Value,
};
use crate::checker::Checker;
use crate::modules::ModuleId;
use crate::scope::{Resolution, Scopes};
use crate::symbols::{ReferenceTarget, Symbols};
use runa_bin::{
    Function, FunctionId, FunctionKind, FunctionSourceMap, Global, GlobalId, GlobalValue,
    Instruction, InstructionId, InstructionSource, Local, Op, Operand, Part, Region, RegionId,
    RegionSource, Rule, RunaBin, SkillLink, Slot, SourceInfo, SourceMap, Span, Start, StatementId,
    StatementInfo, Template, Test, ValueKind,
};
use std::collections::BTreeMap;

/// Compiles a checked program to runa-bin: each task and handler of each of its modules to a
/// function of instructions.
pub struct Lowerer<'p, 't> {
    symbols: &'t Symbols<'p>,
    map_globals: BTreeMap<ModuleId, BTreeMap<String, usize>>,
    map_files: BTreeMap<ModuleId, usize>,
}

/// What the lowering keeps of a variable: its slot, the kind of value in it, and its debug entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SlotBinding {
    slot: Slot,
    kind: ValueKind,
}

/// A place in a function's instructions not yet known, bound to an instruction once it is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Label(usize);

/// The labels `break` and `continue` go to in the loop they are in.
#[derive(Debug, Clone, Copy)]
struct LoopTargets {
    head: Label,
    exit: Label,
}

/// A `defer` reached in a body, whose region is compiled after the body's end.
struct PendingDefer<'p> {
    region: RegionId,
    defer_instruction: usize,
    body: &'p Block,
    scopes: Scopes<SlotBinding>,
    span: Span,
}

/// Where a condition goes on: when it holds, and when it does not.
#[derive(Debug, Clone, Copy)]
struct BranchTargets {
    then: Label,
    otherwise: Label,
}

/// Builds the instructions, the source map and the slots of one function.
struct FunctionBuilder<'p, 'l> {
    lowerer: &'l Lowerer<'p, 'l>,
    module: ModuleId,
    task: Option<FunctionId>,
    list_ops: Vec<Op>,
    list_sources: Vec<InstructionSource>,
    list_statements: Vec<StatementInfo>,
    list_statement_stack: Vec<StatementId>,
    list_labels: Vec<Option<usize>>,
    slot_count: usize,
    list_locals: Vec<Local>,
    list_open_locals: Vec<Vec<usize>>,
    scopes: Scopes<SlotBinding>,
    list_loops: Vec<LoopTargets>,
    region_end: Option<Label>,
    list_regions: Vec<Region>,
    list_region_sources: Vec<RegionSource>,
    list_pending: Vec<PendingDefer<'p>>,
    default_span: Span,
}

impl<'p, 't> Lowerer<'p, 't> {
    /// A lowering of a checked program whose names are gathered over its modules, in the order of
    /// the unit's program.
    pub fn new(symbols: &'t Symbols<'p>) -> Lowerer<'p, 't> {
        let unit = symbols.unit();
        let mut map_globals = BTreeMap::new();
        let mut map_files = BTreeMap::new();
        for (file, id) in unit.list_program.iter().enumerate() {
            map_globals.insert(*id, symbols.globals_seen(*id));
            map_files.insert(*id, file);
        }
        Lowerer {
            symbols,
            map_globals,
            map_files,
        }
    }

    /// Compile the program.
    pub fn lower(&self) -> RunaBin {
        let unit = self.symbols.unit();
        let mut list_functions = Vec::new();
        let mut list_function_maps = Vec::new();
        for entry in self.symbols.table().entries() {
            let task = entry.task;
            let module = unit.module(entry.module);
            let mut builder = FunctionBuilder::new(self, entry.module, Some(entry.id), task.span);
            builder.params(&task.list_params);
            builder.body(&task.body, task.span);
            let list_module_rules: Vec<&crate::ast::Rule> = if module.is_entry {
                Vec::new()
            } else {
                module
                    .program
                    .list_items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Rule(rule) => Some(rule),
                        _ => None,
                    })
                    .collect()
            };
            let list_rules = list_module_rules
                .into_iter()
                .chain(&task.list_rules)
                .map(|rule| self.rule(entry.module, rule))
                .collect();
            let path = entry.list_path.join(".");
            let header = Function {
                id: entry.id,
                kind: FunctionKind::Task,
                name: if module.is_entry {
                    path
                } else {
                    format!("{}.{path}", module.name)
                },
                module: self.module_name(entry.module),
                file: self.file_of(entry.module),
                list_path: entry.list_path.clone(),
                parent: entry.parent,
                list_rules,
                param_count: task.list_params.len(),
                ..Function::EMPTY
            };
            let (function, function_map) = builder.finish(header, task.full_span);
            list_functions.push(function);
            list_function_maps.push(function_map);
        }
        let mut list_handlers = Vec::new();
        for module_id in &unit.list_program {
            for item in &unit.module(*module_id).program.list_items {
                let Item::Handler(handler) = item else {
                    continue;
                };
                let id = FunctionId(list_functions.len());
                let mut builder = FunctionBuilder::new(self, *module_id, None, handler.span);
                builder.handler(handler);
                let header = Function {
                    id,
                    kind: FunctionKind::Handler,
                    name: Self::handler_name(handler),
                    module: self.module_name(*module_id),
                    file: self.file_of(*module_id),
                    ..Function::EMPTY
                };
                let (function, function_map) = builder.finish(header, handler.full_span);
                list_functions.push(function);
                list_function_maps.push(function_map);
                list_handlers.push(runa_bin::Handler {
                    event: handler.event,
                    pattern: handler.pattern.as_ref().map(Text::plain),
                    function: id,
                    file: self.file_of(*module_id),
                    span: handler.span,
                });
            }
        }
        let list_globals = self
            .symbols
            .globals()
            .iter()
            .map(|entry| Global {
                name: entry.global.name.name.clone(),
                value: match &entry.global.value {
                    Value::List { list_items, .. } => GlobalValue::List {
                        list_items: list_items.iter().map(Text::plain).collect(),
                    },
                    Value::Text(text) => GlobalValue::Text { text: text.plain() },
                    _ => GlobalValue::Text {
                        text: String::new(),
                    },
                },
                file: self.file_of(entry.module),
                span: entry.global.span,
            })
            .collect();
        let mut list_rules = Vec::new();
        let mut start = None;
        if let Some(entry_id) = unit.list_program.first() {
            for item in &unit.module(*entry_id).program.list_items {
                match item {
                    Item::Rule(rule) => list_rules.push(self.rule(*entry_id, rule)),
                    Item::Start(start_item) => {
                        start = self
                            .symbols
                            .table()
                            .top_level(*entry_id, &start_item.task.name)
                            .map(|function| Start {
                                function,
                                span: start_item.span,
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
        runa_bin.version = runa_bin.lowest_version();
        runa_bin
    }

    /// A rule of a module, its text reading the module's globals, the agent and the run's prompt.
    fn rule(&self, module: ModuleId, rule: &crate::ast::Rule) -> Rule {
        Rule {
            text: self.fixed_template(module, &rule.text),
            file: self.file_of(module),
            span: rule.span,
        }
    }

    /// The name runa-bin gives a module: its own, or empty for the entry.
    fn module_name(&self, module: ModuleId) -> String {
        let module = self.symbols.module(module);
        if module.is_entry {
            String::new()
        } else {
            module.name.clone()
        }
    }

    /// The index in the runa-bin's sources of a module's file.
    fn file_of(&self, module: ModuleId) -> usize {
        self.map_files.get(&module).copied().unwrap_or(0)
    }

    fn handler_name(handler: &Handler) -> String {
        let event = Self::event_word(handler.event);
        match &handler.pattern {
            Some(pattern) => format!("on {event} {:?}", pattern.plain()),
            None => format!("on {event}"),
        }
    }

    fn event_word(event: runa_bin::Event) -> &'static str {
        match event {
            runa_bin::Event::Start => "start",
            runa_bin::Event::Edit => "edit",
            runa_bin::Event::Command => "command",
            runa_bin::Event::Prompt => "prompt",
            runa_bin::Event::Idle => "idle",
        }
    }

    /// A rule's text, which reads only its module's globals and the agent.
    fn fixed_template(&self, module: ModuleId, text: &Text) -> Template {
        self.template(module, text, &Scopes::new())
    }

    fn template(&self, module: ModuleId, text: &Text, scopes: &Scopes<SlotBinding>) -> Template {
        Template {
            list_parts: text
                .list_parts
                .iter()
                .map(|part| match part {
                    TextPart::Literal { text } => Part::Text(text.clone()),
                    TextPart::Reference(reference) => {
                        Part::Ref(self.reference(module, reference, scopes))
                    }
                })
                .collect(),
        }
    }

    /// The globals a module reads by name.
    fn globals_of(&self, module: ModuleId) -> &BTreeMap<String, usize> {
        static EMPTY: BTreeMap<String, usize> = BTreeMap::new();
        self.map_globals.get(&module).unwrap_or(&EMPTY)
    }

    /// The index of the module global a checked reference reads through a module's name, if it
    /// reads one.
    fn module_global(&self, module: ModuleId, reference: &Reference) -> Option<usize> {
        match self.symbols.reference_target(module, reference) {
            ReferenceTarget::Global { module, name } => {
                self.symbols.module_global(module, &name.name)
            }
            _ => None,
        }
    }

    /// The operand a checked reference reads.
    fn reference(
        &self,
        module: ModuleId,
        reference: &Reference,
        scopes: &Scopes<SlotBinding>,
    ) -> Operand {
        if let Some(index) = self.module_global(module, reference) {
            return Operand::Global {
                global: GlobalId(index),
            };
        }
        let field_name = reference.field.as_ref().map(|field| field.name.as_str());
        match scopes.resolve(&reference.name.name, self.globals_of(module)) {
            Some(Resolution::Variable(binding)) => Operand::Slot {
                slot: binding.slot,
                field: field_name
                    .and_then(|name| Checker::field_of(binding.kind, name))
                    .map(|(field, _)| field),
            },
            Some(Resolution::Global(index)) => Operand::Global {
                global: GlobalId(index),
            },
            Some(Resolution::Agent) => match field_name.and_then(Checker::agent_field) {
                Some(field) => Operand::Agent { field },
                None => Operand::Error,
            },
            Some(Resolution::Subject) => Operand::Subject,
            Some(Resolution::Prompt) => Operand::Prompt,
            Some(Resolution::Error) | None => Operand::Error,
        }
    }

    /// The kind of value a checked reference reads.
    fn reference_kind(
        &self,
        module: ModuleId,
        reference: &Reference,
        scopes: &Scopes<SlotBinding>,
    ) -> ValueKind {
        if let Some(index) = self.module_global(module, reference) {
            return self.symbols.global_kind(index);
        }
        let field_name = reference.field.as_ref().map(|field| field.name.as_str());
        let kind = match scopes.resolve(&reference.name.name, self.globals_of(module)) {
            Some(Resolution::Variable(binding)) => binding.kind,
            Some(Resolution::Global(index)) => self.symbols.global_kind(index),
            Some(
                Resolution::Error | Resolution::Agent | Resolution::Subject | Resolution::Prompt,
            )
            | None => ValueKind::Text,
        };
        field_name
            .and_then(|name| Checker::field_of(kind, name))
            .map_or(kind, |(_, field_kind)| field_kind)
    }

    fn task_of(&self, module: ModuleId, from: Option<FunctionId>, call: &Call) -> FunctionId {
        self.symbols
            .task_of(module, from, call)
            .unwrap_or(FunctionId(0))
    }
}

impl<'p, 'l> FunctionBuilder<'p, 'l> {
    fn new(
        lowerer: &'l Lowerer<'p, 'l>,
        module: ModuleId,
        task: Option<FunctionId>,
        default_span: Span,
    ) -> FunctionBuilder<'p, 'l> {
        FunctionBuilder {
            lowerer,
            module,
            task,
            list_ops: Vec::new(),
            list_sources: Vec::new(),
            list_statements: Vec::new(),
            list_statement_stack: Vec::new(),
            list_labels: Vec::new(),
            slot_count: 0,
            list_locals: Vec::new(),
            list_open_locals: vec![Vec::new()],
            scopes: Scopes::new(),
            list_loops: Vec::new(),
            region_end: None,
            list_regions: Vec::new(),
            list_region_sources: Vec::new(),
            list_pending: Vec::new(),
            default_span,
        }
    }

    /// Compile a task's body, its end, and the defer regions it keeps.
    fn body(&mut self, body: &'p Block, end_span: Span) {
        self.block(body);
        self.begin_statement(runa_bin::StatementKind::End, end_span);
        self.emit(Op::End);
        self.end_statement();
        self.regions();
    }

    fn handler(&mut self, handler: &'p Handler) {
        if let Some(condition) = &handler.condition {
            let admitted = self.label();
            let declined = self.label();
            self.begin_statement(runa_bin::StatementKind::Condition, condition.span());
            self.condition(
                condition,
                BranchTargets {
                    then: admitted,
                    otherwise: declined,
                },
            );
            self.place(declined);
            self.emit(Op::Decline);
            self.end_statement();
            self.place(admitted);
        }
        self.block(&handler.body);
        self.begin_statement(runa_bin::StatementKind::End, handler.span);
        self.emit(Op::End);
        self.end_statement();
        self.regions();
    }

    fn regions(&mut self) {
        let list_pending = std::mem::take(&mut self.list_pending);
        for pending in list_pending {
            let entry = self.list_ops.len();
            let first_slot = self.slot_count;
            let saved = std::mem::replace(&mut self.scopes, pending.scopes.clone());
            let end = self.label();
            self.region_end = Some(end);
            let saved_loops = std::mem::take(&mut self.list_loops);
            self.block(pending.body);
            self.place(end);
            self.begin_statement(runa_bin::StatementKind::End, pending.span);
            let end_index = self.list_ops.len();
            self.emit(Op::DeferEnd);
            self.end_statement();
            self.list_loops = saved_loops;
            self.region_end = None;
            self.scopes = saved;
            let mut list_read = Vec::new();
            for op in &self.list_ops[entry..] {
                list_read.extend(op.slots());
            }
            list_read.retain(|slot| slot.0 < first_slot);
            list_read.sort();
            list_read.dedup();
            for (name, binding) in pending.scopes.visible() {
                if list_read.contains(&binding.slot) {
                    self.list_locals.push(Local {
                        name,
                        slot: binding.slot,
                        kind: binding.kind,
                        from: InstructionId(entry),
                        to: InstructionId(end_index + 1),
                    });
                }
            }
            if let Op::Defer { capture, .. } = &mut self.list_ops[pending.defer_instruction] {
                *capture = list_read;
            }
            self.list_regions.push(Region {
                id: pending.region,
                entry: InstructionId(entry),
                end: InstructionId(end_index),
            });
            self.list_region_sources.push(RegionSource {
                region: pending.region,
                span: pending.span,
            });
        }
    }

    fn block(&mut self, block: &'p Block) {
        self.push_scope();
        for statement in &block.list_statements {
            self.statement(statement);
        }
        self.pop_scope();
    }

    fn statement(&mut self, statement: &'p Statement) {
        let lowerer = self.lowerer;
        let span = statement.span;
        match &statement.kind {
            StatementKind::Do { text } => {
                self.begin_statement(runa_bin::StatementKind::Do, span);
                let text = lowerer.template(self.module, text, &self.scopes);
                self.emit(Op::Do { text });
                self.end_statement();
            }
            StatementKind::Let { name, value } => {
                let Some(value) = value else {
                    return;
                };
                let kind = match value {
                    Value::Async(_) => runa_bin::StatementKind::Async,
                    Value::Run(_) => runa_bin::StatementKind::Run,
                    _ => runa_bin::StatementKind::Let,
                };
                self.begin_statement(kind, span);
                let dest = self.new_slot();
                let value_kind = match value {
                    Value::Ask {
                        form,
                        question,
                        span,
                    } => {
                        let question = lowerer.template(self.module, question, &self.scopes);
                        self.emit_at(
                            Op::Ask {
                                form: *form,
                                question,
                                dest,
                            },
                            *span,
                        );
                        Checker::kind_of_ask(*form)
                    }
                    Value::Sh { command, span } => {
                        let command = lowerer.template(self.module, command, &self.scopes);
                        self.emit_at(Op::Sh { command, dest }, *span);
                        ValueKind::Command
                    }
                    Value::Run(call) => {
                        self.call(call, false, Some(dest));
                        ValueKind::Any
                    }
                    Value::Async(call) => {
                        self.call(call, true, Some(dest));
                        ValueKind::Job
                    }
                    other => {
                        let value_kind = self.value_kind(other);
                        let operand = self.operand(other);
                        self.emit(Op::Let {
                            dest,
                            value: operand,
                        });
                        value_kind
                    }
                };
                self.end_statement();
                self.declare(
                    &name.name,
                    SlotBinding {
                        slot: dest,
                        kind: value_kind,
                    },
                );
            }
            StatementKind::If {
                list_branches,
                otherwise,
            } => {
                let end = self.label();
                let branch_count = list_branches.len();
                for (index, branch) in list_branches.iter().enumerate() {
                    let kind = if index == 0 {
                        runa_bin::StatementKind::If
                    } else {
                        runa_bin::StatementKind::Elif
                    };
                    self.begin_statement(kind, branch.span);
                    let then = self.label();
                    let next = self.label();
                    self.condition(
                        &branch.condition,
                        BranchTargets {
                            then,
                            otherwise: next,
                        },
                    );
                    self.place(then);
                    self.block(&branch.body);
                    let is_last = index + 1 == branch_count && otherwise.is_none();
                    if !is_last {
                        self.emit(Op::Jump {
                            target: InstructionId(end.0),
                        });
                    }
                    self.end_statement();
                    self.place(next);
                }
                if let Some(otherwise) = otherwise {
                    self.block(&otherwise.body);
                }
                self.place(end);
            }
            StatementKind::For {
                name,
                iterable,
                body,
            } => {
                self.begin_statement(runa_bin::StatementKind::For, span);
                let list = self.operand(iterable);
                let iter = self.new_slot();
                self.emit(Op::IterStart { dest: iter, list });
                let head = self.label();
                let exit = self.label();
                self.place(head);
                self.add_entry();
                let item = self.new_slot();
                self.emit(Op::IterNext {
                    iter,
                    item,
                    done: InstructionId(exit.0),
                });
                self.push_scope();
                self.declare(
                    &name.name,
                    SlotBinding {
                        slot: item,
                        kind: ValueKind::Text,
                    },
                );
                self.list_loops.push(LoopTargets { head, exit });
                self.block(body);
                self.list_loops.pop();
                self.emit(Op::Jump {
                    target: InstructionId(head.0),
                });
                self.pop_scope();
                self.end_statement();
                self.place(exit);
            }
            StatementKind::While {
                condition,
                max,
                body,
            } => {
                self.begin_statement(runa_bin::StatementKind::While, span);
                let counter = self.new_slot();
                self.emit(Op::RoundStart { counter });
                let head = self.label();
                let enter = self.label();
                let exit = self.label();
                self.place(head);
                self.add_entry();
                self.emit(Op::Round {
                    counter,
                    max: max.map_or(LoopLimit::LOOP_LIMIT_DEFAULT, |limit| limit.count),
                    done: InstructionId(exit.0),
                });
                self.condition(
                    condition,
                    BranchTargets {
                        then: enter,
                        otherwise: exit,
                    },
                );
                self.place(enter);
                self.list_loops.push(LoopTargets { head, exit });
                self.block(body);
                self.list_loops.pop();
                self.emit(Op::Jump {
                    target: InstructionId(head.0),
                });
                self.end_statement();
                self.place(exit);
            }
            StatementKind::Run(call) => {
                self.begin_statement(runa_bin::StatementKind::Run, span);
                self.call(call, false, None);
                self.end_statement();
            }
            StatementKind::Async(call) => {
                self.begin_statement(runa_bin::StatementKind::Async, span);
                self.call(call, true, None);
                self.end_statement();
            }
            StatementKind::Wait { list_names } => {
                self.begin_statement(runa_bin::StatementKind::Wait, span);
                let jobs = if list_names.is_empty() {
                    None
                } else {
                    Some(
                        list_names
                            .iter()
                            .filter_map(|name| {
                                self.scopes.variable(&name.name).map(|binding| binding.slot)
                            })
                            .collect(),
                    )
                };
                self.emit(Op::Wait { jobs });
                self.end_statement();
            }
            StatementKind::Break | StatementKind::Continue => {
                let is_break = matches!(statement.kind, StatementKind::Break);
                let kind = if is_break {
                    runa_bin::StatementKind::Break
                } else {
                    runa_bin::StatementKind::Continue
                };
                self.begin_statement(kind, span);
                if let Some(targets) = self.list_loops.last().copied() {
                    let target = if is_break { targets.exit } else { targets.head };
                    self.emit(Op::Jump {
                        target: InstructionId(target.0),
                    });
                }
                self.end_statement();
            }
            StatementKind::Warn { text } => {
                self.begin_statement(runa_bin::StatementKind::Warn, span);
                let text = lowerer.template(self.module, text, &self.scopes);
                self.emit(Op::Warn { text });
                self.end_statement();
            }
            StatementKind::Fail { reason } => {
                self.begin_statement(runa_bin::StatementKind::Fail, span);
                let reason = lowerer.template(self.module, reason, &self.scopes);
                self.emit(Op::Fail { reason });
                self.end_statement();
            }
            StatementKind::Return { value } => {
                self.begin_statement(runa_bin::StatementKind::Return, span);
                if let Some(end) = self.region_end {
                    self.emit(Op::Jump {
                        target: InstructionId(end.0),
                    });
                } else {
                    let value = value.as_ref().map(|value| self.operand(value));
                    self.emit(Op::Return { value });
                }
                self.end_statement();
            }
            StatementKind::Defer { body, .. } => {
                self.begin_statement(runa_bin::StatementKind::Defer, span);
                let region = RegionId(self.list_regions.len() + self.list_pending.len());
                let defer_instruction = self.list_ops.len();
                self.emit(Op::Defer {
                    region,
                    capture: Vec::new(),
                });
                self.end_statement();
                self.list_pending.push(PendingDefer {
                    region,
                    defer_instruction,
                    body,
                    scopes: self.scopes.clone(),
                    span,
                });
            }
        }
    }

    /// Compile a call: read its arguments, then run its task, or start it beside, with them.
    fn call(&mut self, call: &Call, is_async: bool, dest: Option<Slot>) {
        let function = self.lowerer.task_of(self.module, self.task, call);
        let list_args = call.list_args.iter().map(|arg| self.operand(arg)).collect();
        self.emit(if is_async {
            Op::Spawn {
                function,
                list_args,
                dest,
            }
        } else {
            Op::Call {
                function,
                list_args,
                dest,
            }
        });
    }

    /// Give a task's parameters the first slots, where a call puts its arguments.
    fn params(&mut self, list_params: &[crate::ast::Ident]) {
        for param in list_params {
            let slot = self.new_slot();
            self.declare(
                &param.name,
                SlotBinding {
                    slot,
                    kind: ValueKind::Any,
                },
            );
        }
    }

    /// Compile a condition to branches: on to `then` when it holds, to `otherwise` when it does not,
    /// testing `and` and `or` operands from left to right only as far as needed.
    fn condition(&mut self, condition: &Condition, targets: BranchTargets) {
        let lowerer = self.lowerer;
        let BranchTargets { then, otherwise } = targets;
        match condition {
            Condition::Or { list_operands, .. } => {
                let last_index = list_operands.len().saturating_sub(1);
                for (index, operand) in list_operands.iter().enumerate() {
                    if index == last_index {
                        self.condition(operand, targets);
                    } else {
                        let next = self.label();
                        self.condition(
                            operand,
                            BranchTargets {
                                then,
                                otherwise: next,
                            },
                        );
                        self.place(next);
                    }
                }
            }
            Condition::And { list_operands, .. } => {
                let last_index = list_operands.len().saturating_sub(1);
                for (index, operand) in list_operands.iter().enumerate() {
                    if index == last_index {
                        self.condition(operand, targets);
                    } else {
                        let next = self.label();
                        self.condition(
                            operand,
                            BranchTargets {
                                then: next,
                                otherwise,
                            },
                        );
                        self.place(next);
                    }
                }
            }
            Condition::Not { operand, .. } => self.condition(
                operand,
                BranchTargets {
                    then: otherwise,
                    otherwise: then,
                },
            ),
            Condition::Literal { truth, .. } => {
                let target = if *truth { then } else { otherwise };
                self.emit(Op::Jump {
                    target: InstructionId(target.0),
                });
            }
            Condition::Value { value } => {
                let value = self.operand(value);
                self.branch(Test::Truthy { value }, targets);
            }
            Condition::Empty { value, .. } => {
                let value = self.operand(value);
                self.branch(Test::Empty { value }, targets);
            }
            Condition::Compare {
                op, value, text, ..
            } => {
                let value = self.operand(value);
                let text = lowerer.template(self.module, text, &self.scopes);
                let test = match op {
                    CompareOp::Equals => Test::Equals { value, text },
                    CompareOp::NotEquals => Test::NotEquals { value, text },
                    CompareOp::Contains => Test::Contains { value, text },
                };
                self.branch(test, targets);
            }
        }
    }

    fn branch(&mut self, test: Test, targets: BranchTargets) {
        self.emit(Op::Branch {
            test,
            then: InstructionId(targets.then.0),
            otherwise: InstructionId(targets.otherwise.0),
        });
    }

    /// The operand a value is read by, compiling the question or the command it needs first.
    fn operand(&mut self, value: &Value) -> Operand {
        let lowerer = self.lowerer;
        match value {
            Value::Text(text) => Operand::Text {
                text: lowerer.template(self.module, text, &self.scopes),
            },
            Value::List { list_items, .. } => Operand::List {
                list_items: list_items
                    .iter()
                    .map(|item| lowerer.template(self.module, item, &self.scopes))
                    .collect(),
            },
            Value::Ref(reference) => lowerer.reference(self.module, reference, &self.scopes),
            Value::Ask {
                form,
                question,
                span,
            } => {
                let dest = self.new_slot();
                let question = lowerer.template(self.module, question, &self.scopes);
                self.emit_at(
                    Op::Ask {
                        form: *form,
                        question,
                        dest,
                    },
                    *span,
                );
                Operand::Slot {
                    slot: dest,
                    field: None,
                }
            }
            Value::Sh { command, span } => {
                let dest = self.new_slot();
                let command = lowerer.template(self.module, command, &self.scopes);
                self.emit_at(Op::Sh { command, dest }, *span);
                Operand::Slot {
                    slot: dest,
                    field: None,
                }
            }
            Value::Run(_) | Value::Async(_) => Operand::Error,
        }
    }

    fn value_kind(&self, value: &Value) -> ValueKind {
        let lowerer = self.lowerer;
        match value {
            Value::Text(_) => ValueKind::Text,
            Value::List { .. } => ValueKind::List,
            Value::Ref(reference) => lowerer.reference_kind(self.module, reference, &self.scopes),
            Value::Ask { form, .. } => Checker::kind_of_ask(*form),
            Value::Sh { .. } => ValueKind::Command,
            Value::Run(_) => ValueKind::Any,
            Value::Async(_) => ValueKind::Job,
        }
    }

    fn new_slot(&mut self) -> Slot {
        let slot = Slot(self.slot_count);
        self.slot_count += 1;
        slot
    }

    fn declare(&mut self, name: &str, binding: SlotBinding) {
        self.scopes.declare(name, binding);
        let SlotBinding { slot, kind } = binding;
        let index = self.list_locals.len();
        self.list_locals.push(Local {
            name: name.to_string(),
            slot,
            kind,
            from: InstructionId(self.list_ops.len()),
            to: InstructionId(self.list_ops.len()),
        });
        if let Some(open) = self.list_open_locals.last_mut() {
            open.push(index);
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push();
        self.list_open_locals.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
        let end = InstructionId(self.list_ops.len());
        for index in self.list_open_locals.pop().unwrap_or_default() {
            self.list_locals[index].to = end;
        }
    }

    fn label(&mut self) -> Label {
        self.list_labels.push(None);
        Label(self.list_labels.len() - 1)
    }

    fn place(&mut self, label: Label) {
        self.list_labels[label.0] = Some(self.list_ops.len());
    }

    fn begin_statement(&mut self, kind: runa_bin::StatementKind, span: Span) {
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

    fn current_statement(&self) -> Option<&StatementInfo> {
        self.list_statement_stack
            .last()
            .and_then(|id| self.list_statements.get(id.0))
    }

    fn emit(&mut self, op: Op) {
        let span = self
            .current_statement()
            .map_or(self.default_span, |statement| statement.span);
        self.emit_at(op, span);
    }

    fn emit_at(&mut self, op: Op, span: Span) {
        let statement = self
            .list_statement_stack
            .last()
            .copied()
            .unwrap_or(StatementId(0));
        self.list_ops.push(op);
        self.list_sources
            .push(InstructionSource { span, statement });
    }

    /// The function, from its header, and its source map, every label bound to its instruction.
    ///
    /// # Arguments
    ///
    /// * `header` - the function with all but its slots, regions and instructions
    /// * `span` - the task or handler as written
    fn finish(mut self, header: Function, span: Span) -> (Function, FunctionSourceMap) {
        let id = header.id;
        let end = InstructionId(self.list_ops.len());
        for list_open in std::mem::take(&mut self.list_open_locals) {
            for index in list_open {
                self.list_locals[index].to = end;
            }
        }
        let list_labels = std::mem::take(&mut self.list_labels);
        let list_instructions = self
            .list_ops
            .into_iter()
            .enumerate()
            .map(|(index, mut op)| {
                for target in op.targets_mut() {
                    *target = InstructionId(
                        list_labels
                            .get(target.0)
                            .copied()
                            .flatten()
                            .unwrap_or(index),
                    );
                }
                Instruction {
                    id: InstructionId(index),
                    op,
                }
            })
            .collect();
        self.list_regions.sort_by_key(|region| region.id);
        self.list_region_sources.sort_by_key(|source| source.region);
        let function = Function {
            slot_count: self.slot_count,
            list_regions: self.list_regions,
            list_instructions,
            ..header
        };
        let function_map = FunctionSourceMap {
            function: id,
            span,
            list_statements: self.list_statements,
            list_instructions: self.list_sources,
            list_locals: self.list_locals,
            list_regions: self.list_region_sources,
        };
        (function, function_map)
    }
}
