use crate::error::RunaBinError;
use crate::instruction::{FunctionId, InstructionId, RegionId, Slot, StatementId};
use crate::program::Function;
use crate::span::Span;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where each instruction of a program came from, and the names of its slots: what a debugger reads
/// to map a run back to the source. A runtime that only runs the program needs none of it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SourceMap {
    /// One entry per function, in the order of the program's `functions`.
    #[serde(rename = "functions")]
    pub list_functions: Vec<FunctionSourceMap>,
}

/// Where a function's instructions came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionSourceMap {
    /// The function.
    pub function: FunctionId,
    /// The task or handler as written, from its first line to the end of its body.
    pub span: Span,
    /// The statements of the function, in the order written.
    #[serde(rename = "statements")]
    pub list_statements: Vec<StatementInfo>,
    /// One entry per instruction, in the order of the function's `instructions`.
    #[serde(rename = "instructions")]
    pub list_instructions: Vec<InstructionSource>,
    /// The named slots, with where in the function each name can be read.
    #[serde(rename = "locals")]
    pub list_locals: Vec<Local>,
    /// Where each defer region is written: the `defer` statement it came from.
    #[serde(rename = "regions")]
    pub list_regions: Vec<RegionSource>,
}

/// A statement as the debugger sees it: a place a run can stop before.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatementInfo {
    /// The statement's id, equal to its index in the function's source map.
    pub id: StatementId,
    /// What statement it is, by its keyword.
    pub kind: StatementKind,
    /// The statement as written; for one that opens a block, its first line only.
    pub span: Span,
    /// The instructions at which the statement begins: its first, and for a loop its head too, which
    /// the run comes back to at each round.
    #[serde(rename = "entries")]
    pub list_entries: Vec<InstructionId>,
}

/// What statement a [`StatementInfo`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementKind {
    /// `Do(…)`.
    Do,
    /// An assignment: plain, augmented, unpacking or to an item.
    Assign,
    /// `if`.
    If,
    /// `elif`, tested when the branches before it do not hold.
    Elif,
    /// `for`.
    For,
    /// `while`.
    While,
    /// A task called as a statement.
    Call,
    /// `Async(…)` as a statement.
    Async,
    /// `Wait(…)`.
    Wait,
    /// `break`.
    Break,
    /// `continue`.
    Continue,
    /// `Warn(…)`.
    Warn,
    /// `Fail(…)`.
    Fail,
    /// `return`.
    Return,
    /// `Defer(…)` or a `@Defer` block.
    Defer,
    /// A handler's `when=`, tested before its body runs.
    Condition,
    /// The end of a body: a task's or a handler's when it runs out, or a defer region's.
    End,
    /// `print(…)`.
    Print,
    /// `raise`.
    Raise,
    /// `Sh(…)` as a statement.
    Sh,
    /// Any other expression as a statement, as `items.append(x)`.
    Expr,
    /// `try`.
    Try,
    /// An `except` clause, entered when it catches a failure.
    Except,
    /// A `try`'s `else`, entered when its body raised nothing.
    Else,
    /// A `try`'s `finally`.
    Finally,
    /// `Sleep(…)`.
    Sleep,
    /// `After(…)` or `Every(…)` as a statement.
    Timer,
    /// `Cancel(…)`.
    Cancel,
    /// A function of `rollrook` called as a statement, as `Notify(…)`.
    #[serde(rename = "rollrook")]
    RollRook,
}

/// Where one instruction came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstructionSource {
    /// The source it was compiled from: for an `ask` or a `sh` its own text, else its statement.
    pub span: Span,
    /// The statement it belongs to.
    pub statement: StatementId,
}

/// A named slot, and the stretch of instructions where its name reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Local {
    /// The name, as written.
    pub name: String,
    /// The slot.
    pub slot: Slot,
    /// The type the compiler knows it by, as an annotation spells it, as `list[str]`; `Any` when
    /// it does not know.
    #[serde(rename = "type")]
    pub type_name: String,
    /// The first instruction at which the name reads the slot.
    pub from: InstructionId,
    /// The instruction just past the last at which it does.
    pub to: InstructionId,
}

/// Where a defer region is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionSource {
    /// The region.
    pub region: RegionId,
    /// The `defer` statement it came from.
    pub span: Span,
}

impl SourceMap {
    /// The source map of a function.
    pub fn function(&self, function_id: FunctionId) -> Option<&FunctionSourceMap> {
        self.list_functions.get(function_id.0)
    }

    /// The statements that begin on a line, in any function of any file: where a line breakpoint
    /// stops in a program of one file. The end of a body counts only when no other statement
    /// begins on the line; when none begins on it, those whose span covers it, as a line inside a
    /// multi-line text. `RunaBin::statements_on_file_line` keeps to one file.
    ///
    /// # Returns
    ///
    /// Each statement with the function it is in.
    pub fn statements_on_line(&self, line: usize) -> Vec<(FunctionId, &StatementInfo)> {
        self.statements_on_line_where(line, |_| true)
    }

    /// The statements that begin on a line, or else cover it, in the functions a test admits.
    pub(crate) fn statements_on_line_where(
        &self,
        line: usize,
        is_admitted: impl Fn(FunctionId) -> bool,
    ) -> Vec<(FunctionId, &StatementInfo)> {
        let list_admitted: Vec<&FunctionSourceMap> = self
            .list_functions
            .iter()
            .filter(|function_map| is_admitted(function_map.function))
            .collect();
        let list_beginning: Vec<(FunctionId, &StatementInfo)> = list_admitted
            .iter()
            .flat_map(|function_map| {
                function_map
                    .list_statements
                    .iter()
                    .filter(move |statement| statement.span.start.line == line)
                    .map(move |statement| (function_map.function, statement))
            })
            .collect();
        let has_step = list_beginning
            .iter()
            .any(|(_, statement)| statement.kind != StatementKind::End);
        if has_step {
            return list_beginning
                .into_iter()
                .filter(|(_, statement)| statement.kind != StatementKind::End)
                .collect();
        }
        if !list_beginning.is_empty() {
            return list_beginning;
        }
        list_admitted
            .iter()
            .flat_map(|function_map| {
                function_map
                    .list_statements
                    .iter()
                    .filter(move |statement| statement.span.covers_line(line))
                    .map(move |statement| (function_map.function, statement))
            })
            .collect()
    }
}

impl FunctionSourceMap {
    /// The statement an instruction belongs to.
    pub fn statement_of(&self, instruction_id: InstructionId) -> Option<&StatementInfo> {
        let source = self.list_instructions.get(instruction_id.0)?;
        self.list_statements.get(source.statement.0)
    }

    /// Whether a statement begins at an instruction: where `step` and `next` stop.
    pub fn is_statement_entry(&self, instruction_id: InstructionId) -> bool {
        self.statement_of(instruction_id)
            .is_some_and(|statement| statement.list_entries.contains(&instruction_id))
    }

    /// The span an instruction was compiled from.
    pub fn span_of(&self, instruction_id: InstructionId) -> Option<Span> {
        self.list_instructions
            .get(instruction_id.0)
            .map(|source| source.span)
    }

    /// The names that can be read at an instruction, each with the slot it reads there.
    ///
    /// # Returns
    ///
    /// The locals by name; where one name is set twice, the one set later wins.
    pub fn locals_at(&self, instruction_id: InstructionId) -> BTreeMap<&str, &Local> {
        let mut map_locals: BTreeMap<&str, &Local> = BTreeMap::new();
        for local in &self.list_locals {
            if local.from <= instruction_id && instruction_id < local.to {
                let is_later = map_locals
                    .get(local.name.as_str())
                    .is_none_or(|earlier| earlier.from <= local.from);
                if is_later {
                    map_locals.insert(local.name.as_str(), local);
                }
            }
        }
        map_locals
    }

    pub(crate) fn validate(&self, function: &Function) -> Result<(), RunaBinError> {
        let fault = |message: String| {
            RunaBinError::invalid(format!("source map of {}: {message}", function.name))
        };
        if self.function != function.id {
            return Err(fault(format!("it names function {}", self.function.0)));
        }
        if self.list_instructions.len() != function.list_instructions.len() {
            return Err(fault("it does not cover every instruction".to_string()));
        }
        let instruction_count = function.list_instructions.len();
        for (index, statement) in self.list_statements.iter().enumerate() {
            if statement.id.0 != index
                || statement
                    .list_entries
                    .iter()
                    .any(|entry| entry.0 >= instruction_count)
            {
                return Err(fault(format!("statement {index} is out of place")));
            }
        }
        if self
            .list_instructions
            .iter()
            .any(|source| source.statement.0 >= self.list_statements.len())
        {
            return Err(fault("an instruction names no statement".to_string()));
        }
        if self.list_locals.iter().any(|local| {
            local.slot.0 >= function.slot_count
                || local.from > local.to
                || local.to.0 > instruction_count
        }) {
            return Err(fault("a local is out of place".to_string()));
        }
        Ok(())
    }
}
