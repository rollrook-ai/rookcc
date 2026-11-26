use crate::error::RookbinError;
use crate::instruction::{FunctionId, Instruction, InstructionId, Op, RegionId, Template};
use crate::source_map::SourceMap;
use crate::span::Span;
use serde::{Deserialize, Serialize};

/// A compiled RookLang program: what rookrt runs and rook-gdb debugs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rookbin {
    /// Always `rookbin`.
    pub format: String,
    /// The format's version; this crate reads and writes [`Rookbin::ROOKBIN_VERSION`].
    pub version: u32,
    /// The compiler that wrote it, as `rookcc <version>`.
    pub compiler: String,
    /// The source the program was compiled from.
    pub source: SourceInfo,
    /// The program's globals, set by `let` at the top level.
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

/// The source a program was compiled from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    /// The name the source was given, as a file name; `null` for source from a string.
    pub name: Option<String>,
    /// `sha256:` and the SHA-256 of the source's UTF-8 bytes, in lower-case hex.
    pub hash: String,
    /// The source's length in bytes.
    pub length: usize,
    /// The source itself, for a debugger to show.
    pub text: String,
}

/// A global of the program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Global {
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: GlobalValue,
    /// Where it is written.
    pub span: Span,
}

/// The value of a global: fixed text, or a fixed list of text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GlobalValue {
    /// Text.
    Text {
        /// The text.
        text: String,
    },
    /// A list of text.
    List {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<String>,
    },
}

/// A standing rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// The rule, filled in from the program's globals as it is told.
    pub text: Template,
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
    /// The event.
    pub event: Event,
    /// The glob a path or a command must match, for `edit` and `command`; the text a prompt must
    /// contain, for `prompt`; `null` for none.
    pub pattern: Option<String>,
    /// The handler's function, whose prologue tests the handler's condition.
    pub function: FunctionId,
    /// Where `on` is written.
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
    /// The task's name with the names of the tasks around it, joined by `.`; for a handler, `on`,
    /// its event and its pattern.
    pub name: String,
    /// The task's names from the top level down; empty for a handler.
    #[serde(rename = "path")]
    pub list_path: Vec<String>,
    /// The task this one is written in; `null` at the top level and for a handler.
    pub parent: Option<FunctionId>,
    /// The task's own rules, in force while it runs.
    #[serde(rename = "rules")]
    pub list_rules: Vec<Rule>,
    /// How many parameters the task takes; a call puts its arguments in the first slots, in order.
    pub param_count: usize,
    /// How many slots its frame holds.
    pub slot_count: usize,
    /// Its defer regions; a [`RegionId`] is an index into it.
    #[serde(rename = "regions")]
    pub list_regions: Vec<Region>,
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

impl Rookbin {
    /// The value of `format`.
    pub const ROOKBIN_FORMAT: &'static str = "rookbin";
    /// The version of the format this crate reads and writes.
    pub const ROOKBIN_VERSION: u32 = 1;

    /// Read a rookbin from its JSON, checking its format, its version and that it holds together.
    ///
    /// # Errors
    ///
    /// [`RookbinError::Json`] when the text is not a rookbin's JSON, [`RookbinError::Format`] or
    /// [`RookbinError::Version`] when it is another format or version, and
    /// [`RookbinError::Invalid`] when it refers to what it does not hold.
    pub fn from_json(text: &str) -> Result<Rookbin, RookbinError> {
        let header: serde_json::Value = serde_json::from_str(text)?;
        let format = header.get("format").and_then(serde_json::Value::as_str);
        if format != Some(Rookbin::ROOKBIN_FORMAT) {
            return Err(RookbinError::Format {
                found: format.unwrap_or_default().to_string(),
            });
        }
        let version = header.get("version").and_then(serde_json::Value::as_u64);
        if version != Some(u64::from(Rookbin::ROOKBIN_VERSION)) {
            return Err(RookbinError::Version {
                found: version.unwrap_or_default(),
                supported: Rookbin::ROOKBIN_VERSION,
            });
        }
        let rookbin: Rookbin = serde_json::from_value(header)?;
        rookbin.validate()?;
        Ok(rookbin)
    }

    /// Write the rookbin as indented JSON.
    ///
    /// # Errors
    ///
    /// [`RookbinError::Json`] if a value cannot be written, which a rookbin built by this crate's
    /// types never holds.
    pub fn to_json(&self) -> Result<String, RookbinError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// The function with an id.
    pub fn function(&self, function_id: FunctionId) -> Option<&Function> {
        self.list_functions.get(function_id.0)
    }

    /// The top-level task, or the task inside tasks, with a path of names.
    pub fn task_at_path(&self, list_path: &[&str]) -> Option<&Function> {
        self.list_functions.iter().find(|function| {
            function.kind == FunctionKind::Task && function.list_path.iter().eq(list_path.iter())
        })
    }

    /// Check that the rookbin holds together: every id it refers to exists, every jump lands in its
    /// function, every slot is in its frame, and every function and region ends where it must.
    ///
    /// # Errors
    ///
    /// [`RookbinError::Invalid`], naming the first fault found.
    pub fn validate(&self) -> Result<(), RookbinError> {
        for (index, function) in self.list_functions.iter().enumerate() {
            if function.id.0 != index {
                return Err(RookbinError::invalid(format!(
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
                .is_some_and(|task| task.param_count > 0)
            {
                return Err(RookbinError::invalid(
                    "the start names a task that takes parameters".to_string(),
                ));
            }
        }
        for handler in &self.list_handlers {
            let function = self.function(handler.function).ok_or_else(|| {
                RookbinError::invalid(format!("a handler names function {}", handler.function.0))
            })?;
            if function.kind != FunctionKind::Handler {
                return Err(RookbinError::invalid(format!(
                    "a handler names task {}",
                    function.name
                )));
            }
        }
        if self.source_map.list_functions.len() != self.list_functions.len() {
            return Err(RookbinError::invalid(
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

    fn expect_task(&self, function_id: FunctionId, what: &str) -> Result<(), RookbinError> {
        match self.function(function_id) {
            Some(function) if function.kind == FunctionKind::Task => Ok(()),
            _ => Err(RookbinError::invalid(format!(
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
        list_path: Vec::new(),
        parent: None,
        list_rules: Vec::new(),
        param_count: 0,
        slot_count: 0,
        list_regions: Vec::new(),
        list_instructions: Vec::new(),
    };

    /// The instruction with an id.
    pub fn instruction(&self, instruction_id: InstructionId) -> Option<&Instruction> {
        self.list_instructions.get(instruction_id.0)
    }

    fn validate(&self, rookbin: &Rookbin) -> Result<(), RookbinError> {
        let count = self.list_instructions.len();
        if self.param_count > self.slot_count {
            return Err(RookbinError::invalid(format!(
                "{}: its parameters do not fit its slots",
                self.name
            )));
        }
        let fault = |message: String| RookbinError::invalid(format!("{}: {message}", self.name));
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
                } => {
                    rookbin
                        .expect_task(*function, &format!("{}: instruction {index}", self.name))?;
                    let param_count = rookbin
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
