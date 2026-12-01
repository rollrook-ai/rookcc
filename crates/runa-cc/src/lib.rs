//! runa-cc, the Runa compiler: it reads a cookbook's modules, or a lone program, links their
//! imports, checks that they hold together, reports every fault with a stable code, and compiles the
//! program to runa-bin, the control-flow graph runa-rt runs.

pub mod api;
pub mod ast;
pub mod checker;
pub mod compiler;
pub mod cookbook;
pub mod diagnostic;
pub mod lexer;
pub mod lower;
pub mod modules;
pub mod names;
pub mod outline;
pub mod parser;
pub mod skills;
pub mod source;
pub mod symbols;
pub mod tasks;
pub mod types;
