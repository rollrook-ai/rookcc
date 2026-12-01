use runa_bin::FailureKind;
use serde::{Deserialize, Serialize};

/// A failure the evaluator raises, or a program raises: its kind, its message and the failure it
/// was raised from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct Failure {
    /// Its kind.
    pub kind: FailureKind,
    /// Its message, what `str(failure)` gives.
    pub message: String,
    /// The failure it was raised from, by `raise … from …`.
    pub cause: Option<Box<Failure>>,
}

impl Failure {
    /// The message of a failure past the step budget.
    pub const FAILURE_STEPS: &'static str = "the program computed too long without a step";

    /// A failure of a kind.
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Failure {
        Failure {
            kind,
            message: message.into(),
            cause: None,
        }
    }

    /// A failure of the base kind, `Failure`.
    pub fn base(message: impl Into<String>) -> Failure {
        Failure::new(FailureKind::Failure, message)
    }

    /// A `ValueError`.
    pub fn value_error(message: impl Into<String>) -> Failure {
        Failure::new(FailureKind::ValueError, message)
    }

    /// A `TypeError`.
    pub fn type_error(message: impl Into<String>) -> Failure {
        Failure::new(FailureKind::TypeError, message)
    }

    /// A `KeyError`; its message is the key's `repr()`, as Python's `str(KeyError(key))`.
    pub fn key_error(message: impl Into<String>) -> Failure {
        Failure::new(FailureKind::KeyError, message)
    }

    /// An `IndexError`.
    pub fn index_error(message: impl Into<String>) -> Failure {
        Failure::new(FailureKind::IndexError, message)
    }

    /// A `ZeroDivisionError`.
    pub fn zero_division(message: impl Into<String>) -> Failure {
        Failure::new(FailureKind::ZeroDivisionError, message)
    }

    /// The `ValueError` of an integer past 64 bits.
    pub fn overflow() -> Failure {
        Failure::value_error("integer overflow")
    }

    /// The failure with a cause.
    pub fn with_cause(mut self, cause: Failure) -> Failure {
        self.cause = Some(Box::new(cause));
        self
    }
}
