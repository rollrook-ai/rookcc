use crate::error::RunaBinError;
use crate::expr::{Constant, Expr, FailureKind, TypeSpec};
use crate::instruction::{FunctionId, Instruction, InstructionId, Op, RegionId, Slot};
use crate::source_map::{SourceMap, StatementInfo};
use crate::span::Span;
use serde::{Deserialize, Serialize};

/// A compiled Runa program: what runa-rt runs and runa-gdb debugs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunaBin {
    /// Always `runa-bin`.
    pub format: String,
    /// The format's version: [`RunaBin::RUNA_BIN_VERSION`] for a program that uses timers or calls
    /// RollRook, else [`RunaBin::RUNA_BIN_VERSION_BASE`], the lowest version that holds it; this
    /// crate reads both.
    pub version: u32,
    /// The compiler that wrote it, as `runa-cc <version>`.
    pub compiler: String,
    /// The files the program was compiled from, the entry first; a file index elsewhere is an index
    /// into it.
    #[serde(rename = "sources")]
    pub list_sources: Vec<SourceInfo>,
    /// The program's globals: the constants its modules assign at their top level, evaluated by the
    /// compiler.
    #[serde(rename = "globals")]
    pub list_globals: Vec<Global>,
    /// The program's standing rules, told to the agent once a session.
    #[serde(rename = "rules")]
    pub list_rules: Vec<Rule>,
    /// The task run as the program is loaded, after the `on start` handlers.
    pub start: Option<Start>,
    /// The program's handlers, in the order written.
    #[serde(rename = "handlers")]
    pub list_handlers: Vec<Handler>,
    /// Every task and handler, compiled; a [`FunctionId`] is an index into it.
    #[serde(rename = "functions")]
    pub list_functions: Vec<Function>,
    /// Where each instruction came from, and the names of the slots.
    pub source_map: SourceMap,
}

/// A file a program was compiled from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    /// The file's path from the cookbook root, or the file name of a lone file; `null` for source
    /// from a string.
    pub name: Option<String>,
    /// `sha256:` and the SHA-256 of the source's UTF-8 bytes, in lower-case hex.
    pub hash: String,
    /// The source's length in bytes.
    pub length: usize,
    /// The source itself, for a debugger to show.
    pub text: String,
    /// The skills the file declares, by the global each is kept in, in the order written.
    #[serde(rename = "skills", default, skip_serializing_if = "Vec::is_empty")]
    pub list_skills: Vec<SkillLink>,
}

/// A skill a file declares: the global it is kept in, and its folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillLink {
    /// The global the skill is kept in, `design` of `design = Skill("./skills/frontend-design")`.
    pub alias: String,
    /// The skill's folder, a path from the cookbook root, after `@<dependency>/` for a
    /// dependency's.
    pub path: String,
    /// The skill's name, as its `SKILL.md` gives it, else its folder's: the name an agent has it
    /// installed under.
    pub name: String,
}

/// A global of the program: a constant of its module.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Global {
    /// Its name.
    pub name: String,
    /// Its value, as the compiler evaluated it.
    pub value: Constant,
    /// The index in `sources` of the file it is written in.
    pub file: usize,
    /// Where it is written.
    pub span: Span,
}

/// A standing rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// The rule's text, a value read from the globals of its module, `agent` and `prompt`, shown as
    /// text each time the rule is told.
    pub text: Expr,
    /// The index in `sources` of the file it is written in.
    pub file: usize,
    /// Where it is written.
    pub span: Span,
}

/// The task run as the program is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    /// The task.
    pub function: FunctionId,
    /// Where `start` is written.
    pub span: Span,
}

/// A handler: when its event happens, and its pattern matches, its function runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handler {
    /// The name of the handler's `def`, as the trace shows it.
    pub name: String,
    /// The event.
    pub event: Event,
    /// The glob a path or a command must match, for `edit` and `command`; the text a prompt must
    /// contain, for `prompt`; `null` for none.
    pub pattern: Option<String>,
    /// The handler's function, whose prologue tests the handler's `when=`.
    pub function: FunctionId,
    /// The index in `sources` of the file it is written in.
    pub file: usize,
    /// Where its decorator is written.
    pub span: Span,
}

/// What sets a handler off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// The program is loaded into a session, before the start task.
    Start,
    /// The agent wrote or edited a file.
    Edit,
    /// The agent ran a shell command.
    Command,
    /// The user's prompt arrived.
    Prompt,
    /// The agent finished a turn with no step of the program waiting.
    Idle,
}

/// A task or a handler, compiled: a list of instructions run in a frame of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Function {
    /// The function's id, equal to its index in the program.
    pub id: FunctionId,
    /// Whether it is a task or a handler.
    pub kind: FunctionKind,
    /// The task's name with the names of the tasks around it, joined by `.`, after its module's
    /// name and a `.` when it is not of the entry; for a handler, its `def`'s name, likewise.
    pub name: String,
    /// The module it is written in, as imports name it; empty for the entry module.
    pub module: String,
    /// The index in `sources` of the file it is written in; every span of the function and of its
    /// source map is in that file.
    pub file: usize,
    /// The task's names from the top level of its module down; empty for a handler.
    #[serde(rename = "path")]
    pub list_path: Vec<String>,
    /// The task this one is written in; `null` at the top level and for a handler.
    pub parent: Option<FunctionId>,
    /// The task's own rules, in force while it runs.
    #[serde(rename = "rules")]
    pub list_rules: Vec<Rule>,
    /// How many parameters the task takes; a call puts its arguments in the first slots, in order.
    pub param_count: usize,
    /// The task's parameters, in order: their names, annotated types and defaults.
    #[serde(rename = "params")]
    pub list_params: Vec<Param>,
    /// The task's annotated return type; `null` when it is not annotated.
    pub returns: Option<TypeSpec>,
    /// The task's or handler's docstring; `null` for none.
    pub doc: Option<String>,
    /// How many slots its frame holds.
    pub slot_count: usize,
    /// Its defer regions; a [`RegionId`] is an index into it.
    #[serde(rename = "regions")]
    pub list_regions: Vec<Region>,
    /// Its try regions, innermost first: where a failure raised in the function goes on.
    #[serde(rename = "try_regions")]
    pub list_try_regions: Vec<TryRegion>,
    /// Its instructions; the frame begins at the first one.
    #[serde(rename = "instructions")]
    pub list_instructions: Vec<Instruction>,
}

/// Whether a function is a task or a handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FunctionKind {
    /// A task.
    Task,
    /// A handler.
    Handler,
}

/// A defer region: the instructions a `defer` keeps, from its entry to its `defer_end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    /// The region's id, equal to its index in the function.
    pub id: RegionId,
    /// The region's first instruction.
    pub entry: InstructionId,
    /// The region's `defer_end`.
    pub end: InstructionId,
}

/// A parameter of a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    /// Its name.
    pub name: String,
    /// Its annotated type, which a value given it is checked against; `null` when not annotated.
    #[serde(rename = "type")]
    pub type_spec: Option<TypeSpec>,
    /// Its default, which a run's launch may leave it at; `null` for none.
    pub default: Option<Constant>,
}

/// A try region: the instructions `[start, end)` a `try` protects, and where a failure raised in
/// them goes on. Regions are listed innermost first; a failure raised at an instruction goes to the
/// first region holding it whose clauses match, and leaves the frame when none does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryRegion {
    /// The first instruction protected.
    pub start: InstructionId,
    /// The instruction just past the last protected.
    pub end: InstructionId,
    /// The clauses, tried in order.
    #[serde(rename = "clauses")]
    pub list_clauses: Vec<Clause>,
}

/// A clause of a try region: the failures it catches, where it keeps the failure and where the run
/// goes on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clause {
    /// The kinds it catches, `Failure` catching every one; `null` for every failure, as a
    /// `finally` does.
    pub kinds: Option<Vec<FailureKind>>,
    /// The slot the failure is kept in; `null` for none.
    pub dest: Option<Slot>,
    /// Where the run goes on.
    pub target: InstructionId,
}

impl RunaBin {
    /// The value of `format`.
    pub const RUNA_BIN_FORMAT: &'static str = "runa-bin";
    /// The version of the format this crate reads and writes: version 5 with timers (`sleep`,
    /// `timer`, `cancel`, and `Timer` values and types) and calls to RollRook (`rollrook`).
    pub const RUNA_BIN_VERSION: u32 = 6;
    /// The version a program that uses no timers and calls no RollRook is written as, which readers of version 5 still
    /// read: typed values, expressions, failures that propagate and try regions.
    pub const RUNA_BIN_VERSION_BASE: u32 = 5;
    /// The instructions version 6 added, by their `op`.
    pub const RUNA_BIN_VERSION_6_OPS: [&'static str; 4] = ["sleep", "timer", "cancel", "rollrook"];
    /// The `type` of a `Timer` constant and of the `Timer` type, which version 6 added.
    pub const RUNA_BIN_TIMER_TYPE: &'static str = "timer";

    /// Read a runa-bin from its JSON, checking its format, its version and that it holds together.
    ///
    /// # Errors
    ///
    /// [`RunaBinError::Json`] when the text is not a runa-bin's JSON, [`RunaBinError::Format`] or
    /// [`RunaBinError::Version`] when it is another format or version, and
    /// [`RunaBinError::Invalid`] when it refers to what it does not hold.
    pub fn from_json(text: &str) -> Result<RunaBin, RunaBinError> {
        let header: serde_json::Value = serde_json::from_str(text)?;
        let format = header.get("format").and_then(serde_json::Value::as_str);
        if format != Some(RunaBin::RUNA_BIN_FORMAT) {
            return Err(RunaBinError::Format {
                found: format.unwrap_or_default().to_string(),
            });
        }
        let version = header.get("version").and_then(serde_json::Value::as_u64);
        let is_read = version.is_some_and(|version| {
            version == u64::from(RunaBin::RUNA_BIN_VERSION)
                || version == u64::from(RunaBin::RUNA_BIN_VERSION_BASE)
        });
        if !is_read {
            return Err(RunaBinError::Version {
                found: version.unwrap_or_default(),
                oldest: RunaBin::RUNA_BIN_VERSION_BASE,
                supported: RunaBin::RUNA_BIN_VERSION,
            });
        }
        let runa_bin: RunaBin = serde_json::from_value(header)?;
        runa_bin.validate()?;
        Ok(runa_bin)
    }

    /// The lowest version of the format that holds the program: [`RunaBin::RUNA_BIN_VERSION`] when
    /// anything in it is version 6's (a `sleep`, `timer`, `cancel` or `rollrook` instruction, a
    /// `Timer` constant or type, anywhere); else [`RunaBin::RUNA_BIN_VERSION_BASE`], which readers
    /// of version 5 read.
    pub fn version_needed(&self) -> u32 {
        match serde_json::to_value(self) {
            Ok(json) if !RunaBin::holds_version_6(&json) => RunaBin::RUNA_BIN_VERSION_BASE,
            _ => RunaBin::RUNA_BIN_VERSION,
        }
    }

    /// Whether a runa-bin's JSON holds anything of version 6: an instruction whose `op`, or a
    /// constant or type whose `type`, is one version 6 added.
    fn holds_version_6(json: &serde_json::Value) -> bool {
        match json {
            serde_json::Value::Object(map_fields) => map_fields.iter().any(|(key, value)| {
                let tag = value.as_str().unwrap_or_default();
                (key == "op" && RunaBin::RUNA_BIN_VERSION_6_OPS.contains(&tag))
                    || (key == "type" && tag == RunaBin::RUNA_BIN_TIMER_TYPE)
                    || RunaBin::holds_version_6(value)
            }),
            serde_json::Value::Array(list_items) => list_items.iter().any(RunaBin::holds_version_6),
            _ => false,
        }
    }

    /// Whether any rule or instruction of the program reads the run's prompt.
    pub fn reads_prompt(&self) -> bool {
        let is_in_rules =
            |list_rules: &[Rule]| list_rules.iter().any(|rule| rule.text.reads_prompt());
        is_in_rules(&self.list_rules)
            || self.list_functions.iter().any(|function| {
                is_in_rules(&function.list_rules)
                    || function
                        .list_instructions
                        .iter()
                        .any(|instruction| instruction.op.reads_prompt())
            })
    }

    /// Whether any file of the program references a skill.
    pub fn references_skills(&self) -> bool {
        self.list_sources
            .iter()
            .any(|source| !source.list_skills.is_empty())
    }

    /// The skill a file of the program keeps in a global of a name, if it declares one there.
    pub fn skill_of(&self, file: usize, alias: &str) -> Option<&SkillLink> {
        self.list_sources
            .get(file)?
            .list_skills
            .iter()
            .find(|skill| skill.alias == alias)
    }

    /// Write the runa-bin as indented JSON.
    ///
    /// # Errors
    ///
    /// [`RunaBinError::Json`] if a value cannot be written, which a runa-bin built by this crate's
    /// types never holds.
    pub fn to_json(&self) -> Result<String, RunaBinError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// The function with an id.
    pub fn function(&self, function_id: FunctionId) -> Option<&Function> {
        self.list_functions.get(function_id.0)
    }

    /// The top-level task, or the task inside tasks, with a path of names, in the first module that
    /// has one: the entry's, when it does.
    pub fn task_at_path(&self, list_path: &[&str]) -> Option<&Function> {
        self.list_functions.iter().find(|function| {
            function.kind == FunctionKind::Task && function.list_path.iter().eq(list_path.iter())
        })
    }

    /// The task with a path of names in a module, `""` for the entry.
    pub fn task_of_module(&self, module: &str, list_path: &[&str]) -> Option<&Function> {
        self.list_functions.iter().find(|function| {
            function.kind == FunctionKind::Task
                && function.module == module
                && function.list_path.iter().eq(list_path.iter())
        })
    }

    /// The statements that begin on a line of a file, in any function written in it: where a line
    /// breakpoint stops. When none begins on it, those whose span covers it.
    ///
    /// # Returns
    ///
    /// Each statement with the function it is in.
    pub fn statements_on_file_line(
        &self,
        file: usize,
        line: usize,
    ) -> Vec<(FunctionId, &StatementInfo)> {
        self.source_map
            .statements_on_line_where(line, |function_id| {
                self.function(function_id)
                    .is_some_and(|function| function.file == file)
            })
    }

    /// Check that the runa-bin holds together: every id it refers to exists, every jump lands in its
    /// function, every slot is in its frame, and every function and region ends where it must.
    ///
    /// # Errors
    ///
    /// [`RunaBinError::Invalid`], naming the first fault found.
    pub fn validate(&self) -> Result<(), RunaBinError> {
        if self.list_sources.is_empty() {
            return Err(RunaBinError::invalid("it has no source".to_string()));
        }
        let source_count = self.list_sources.len();
        let list_files = self
            .list_globals
            .iter()
            .map(|global| global.file)
            .chain(self.list_rules.iter().map(|rule| rule.file))
            .chain(self.list_handlers.iter().map(|handler| handler.file))
            .chain(self.list_functions.iter().flat_map(|function| {
                std::iter::once(function.file)
                    .chain(function.list_rules.iter().map(|rule| rule.file))
            }));
        for file in list_files {
            if file >= source_count {
                return Err(RunaBinError::invalid(format!(
                    "it names file {file} of {source_count} sources"
                )));
            }
        }
        for (index, function) in self.list_functions.iter().enumerate() {
            if function.id.0 != index {
                return Err(RunaBinError::invalid(format!(
                    "function {index} carries the id {}",
                    function.id.0
                )));
            }
            function.validate(self)?;
        }
        if let Some(start) = &self.start {
            self.expect_task(start.function, "the start")?;
            if self
                .function(start.function)
                .is_some_and(|function| !function.module.is_empty())
            {
                return Err(RunaBinError::invalid(
                    "the start names a task outside the entry module".to_string(),
                ));
            }
        }
        for handler in &self.list_handlers {
            let function = self.function(handler.function).ok_or_else(|| {
                RunaBinError::invalid(format!("a handler names function {}", handler.function.0))
            })?;
            if function.kind != FunctionKind::Handler {
                return Err(RunaBinError::invalid(format!(
                    "a handler names task {}",
                    function.name
                )));
            }
        }
        if self.source_map.list_functions.len() != self.list_functions.len() {
            return Err(RunaBinError::invalid(
                "the source map does not cover every function".to_string(),
            ));
        }
        for (function, function_map) in self
            .list_functions
            .iter()
            .zip(&self.source_map.list_functions)
        {
            function_map.validate(function)?;
        }
        Ok(())
    }

    fn expect_task(&self, function_id: FunctionId, what: &str) -> Result<(), RunaBinError> {
        match self.function(function_id) {
            Some(function) if function.kind == FunctionKind::Task => Ok(()),
            _ => Err(RunaBinError::invalid(format!(
                "{what} names function {}, which is not a task",
                function_id.0
            ))),
        }
    }
}

impl Function {
    /// A task with no name, rules, slots or instructions, to build a function from.
    pub const EMPTY: Function = Function {
        id: FunctionId(0),
        kind: FunctionKind::Task,
        name: String::new(),
        module: String::new(),
        file: 0,
        list_path: Vec::new(),
        parent: None,
        list_rules: Vec::new(),
        param_count: 0,
        list_params: Vec::new(),
        returns: None,
        doc: None,
        slot_count: 0,
        list_regions: Vec::new(),
        list_try_regions: Vec::new(),
        list_instructions: Vec::new(),
    };

    /// The instruction with an id.
    pub fn instruction(&self, instruction_id: InstructionId) -> Option<&Instruction> {
        self.list_instructions.get(instruction_id.0)
    }

    fn validate(&self, runa_bin: &RunaBin) -> Result<(), RunaBinError> {
        let count = self.list_instructions.len();
        if self.param_count > self.slot_count || self.param_count != self.list_params.len() {
            return Err(RunaBinError::invalid(format!(
                "{}: its parameters do not fit its slots",
                self.name
            )));
        }
        let fault = |message: String| RunaBinError::invalid(format!("{}: {message}", self.name));
        match self.list_instructions.last() {
            Some(last) if last.op.is_terminator() => {}
            _ => return Err(fault("the last instruction falls through".to_string())),
        }
        for (index, instruction) in self.list_instructions.iter().enumerate() {
            if instruction.id.0 != index {
                return Err(fault(format!(
                    "instruction {index} carries the id {}",
                    instruction.id.0
                )));
            }
            for target in instruction.op.targets() {
                if target.0 >= count {
                    return Err(fault(format!(
                        "instruction {index} goes on at {}",
                        target.0
                    )));
                }
            }
            for slot in instruction.op.slots() {
                if slot.0 >= self.slot_count {
                    return Err(fault(format!("instruction {index} uses slot {}", slot.0)));
                }
            }
            match &instruction.op {
                Op::Call {
                    function,
                    list_args,
                    ..
                }
                | Op::Spawn {
                    function,
                    list_args,
                    ..
                }
                | Op::Timer {
                    function,
                    list_args,
                    ..
                } => {
                    runa_bin
                        .expect_task(*function, &format!("{}: instruction {index}", self.name))?;
                    let param_count = runa_bin
                        .function(*function)
                        .map_or(0, |callee| callee.param_count);
                    if list_args.len() != param_count {
                        return Err(fault(format!(
                            "instruction {index} gives {} arguments to a task of {param_count} parameters",
                            list_args.len()
                        )));
                    }
                }
                Op::Defer { region, .. } if region.0 >= self.list_regions.len() => {
                    return Err(fault(format!(
                        "instruction {index} keeps region {}",
                        region.0
                    )));
                }
                _ => {}
            }
        }
        for (index, region) in self.list_try_regions.iter().enumerate() {
            let is_out = region.start.0 > region.end.0
                || region.end.0 > count
                || region.list_clauses.iter().any(|clause| {
                    clause.target.0 >= count
                        || clause.dest.is_some_and(|slot| slot.0 >= self.slot_count)
                });
            if is_out {
                return Err(fault(format!("try region {index} is out of place")));
            }
        }
        for region in &self.list_regions {
            let is_end = matches!(
                self.instruction(region.end)
                    .map(|instruction| &instruction.op),
                Some(Op::DeferEnd)
            );
            if region.entry.0 > region.end.0 || !is_end {
                return Err(fault(format!(
                    "region {} does not end at a defer_end",
                    region.id.0
                )));
            }
        }
        Ok(())
    }
}
