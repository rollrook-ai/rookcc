//! The runa-bin format: a Runa program compiled by runa-cc into a control-flow graph that runa-rt
//! runs and runa-gdb debugs. Each task and handler is a function of instructions with stable ids, so
//! a run's place is a function and an instruction. The format is described in `docs/runa-bin.md`.

mod error;
mod expr;
mod instruction;
mod program;
mod source_map;
mod span;

pub use error::RunaBinError;
pub use expr::{
    BinaryOp, Builtin, CompareOp, Comparison, Constant, Conversion, DictEntry, Expr, FailureKind,
    FormatField, FormatPart, Generator, Keyword, Target, TypeSpec, UnaryOp, ValueField,
};
pub use instruction::{
    AgentField, AskForm, FunctionId, GlobalId, Instruction, InstructionId, Op, RegionId,
    RollRookCall, Slot, StatementId, WindowQuery,
};
pub use program::{
    Clause, Event, Function, FunctionKind, Global, Handler, Param, Region, Rule, RunaBin,
    SkillLink, SourceInfo, Start, TryRegion,
};
pub use source_map::{
    FunctionSourceMap, InstructionSource, Local, RegionSource, SourceMap, StatementInfo,
    StatementKind,
};
pub use span::{Position, Span};
