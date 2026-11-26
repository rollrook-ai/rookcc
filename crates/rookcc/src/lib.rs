//! rookcc, the RookLang compiler: it parses a program, checks that it holds together, reports every
//! fault with a stable code, and compiles it to rookbin, the control-flow graph rookrt runs.

pub mod api;
pub mod ast;
pub mod checker;
pub mod compiler;
mod cursor;
pub mod diagnostic;
pub mod lexer;
pub mod lower;
pub mod outline;
pub mod parser;
pub mod scope;
pub mod source;
pub mod tasks;
