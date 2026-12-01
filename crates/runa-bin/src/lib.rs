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
    AgentField, AskForm, Field, FunctionId, GlobalId, Instruction, InstructionId, Op, Operand,
    Part, RegionId, Slot, StatementId, Template, Test,
};
pub use program::{
    Event, Function, FunctionKind, Global, GlobalValue, Handler, Region, Rule, RunaBin, SkillLink,
    SourceInfo, Start,
};
pub use source_map::{
    FunctionSourceMap, InstructionSource, Local, RegionSource, SourceMap, StatementInfo,
    StatementKind, ValueKind,
};
pub use span::{Position, Span};
