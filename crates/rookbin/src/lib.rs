//! The rookbin format: a RookLang program compiled by rookcc into a control-flow graph that rookrt
//! runs and rook-gdb debugs. Each task and handler is a function of instructions with stable ids, so
//! a run's place is a function and an instruction. The format is described in `docs/rookbin.md`.

mod error;
mod instruction;
mod program;
mod source_map;
mod span;

pub use error::RookbinError;
pub use instruction::{
    AgentField, AskForm, ConstantId, Field, FunctionId, Instruction, InstructionId, Op, Operand,
    Part, RegionId, Slot, StatementId, Template, Test,
};
pub use program::{
    Constant, ConstantValue, Event, Function, FunctionKind, Handler, Region, Rookbin, Rule,
    SourceInfo, Start,
};
pub use source_map::{
    FunctionSourceMap, InstructionSource, Local, RegionSource, SourceMap, StatementInfo,
    StatementKind, ValueKind,
};
pub use span::{Position, Span};
