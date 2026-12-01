//! Runa's deterministic evaluator: Python's semantics for the expressions of a runa-bin, shared by
//! runa-cc, which evaluates a program's globals with it, and runa-rt, which runs programs with it.
//! Lists and dicts live in the heap of the frame that holds them; values cross frames as
//! `Constant`s, copied.

mod budget;
mod builtins;
mod evaluator;
mod failure;
mod format;
mod heap;
mod host;
mod methods;
mod types;
mod value;

pub use budget::Budget;
pub use evaluator::Evaluator;
pub use failure::Failure;
pub use format::{FormatSpec, NumberFormat};
pub use heap::{Dict, DictKey, Frame, Heap, Object};
pub use host::{ConstantHost, Host};
pub use value::{CursorSource, Number, ObjectId, Value};
