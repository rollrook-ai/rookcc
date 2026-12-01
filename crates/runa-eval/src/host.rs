use crate::failure::Failure;
use runa_bin::{AgentField, Constant, GlobalId, ValueField};

/// What an expression reads from outside its frame: the program's globals and the run.
pub trait Host {
    /// A global of the program, `None` when it has no value (yet).
    fn global(&self, global: GlobalId) -> Option<Constant>;

    /// The run's prompt.
    ///
    /// # Errors
    ///
    /// A failure when the host has no run.
    fn prompt(&self) -> Result<String, Failure>;

    /// In a handler, what set it off.
    ///
    /// # Errors
    ///
    /// A failure when the host has no run, or this is no handler.
    fn subject(&self) -> Result<String, Failure>;

    /// In a defer region, why the frame is ending.
    ///
    /// # Errors
    ///
    /// A failure when the host has no run.
    fn error(&self) -> Result<String, Failure>;

    /// A fact about the agent.
    ///
    /// # Errors
    ///
    /// A failure when the host has no run.
    fn agent(&self, field: AgentField) -> Result<String, Failure>;

    /// A field of a job: `Result`, `Error` or `Done`.
    ///
    /// # Errors
    ///
    /// The job's failure, for the result of a failed job; a failure when the host has no run.
    fn job(&mut self, id: &str, field: ValueField) -> Result<Constant, Failure>;

    /// How a skill is named to the agent in text.
    fn skill_text(&self, name: &str, path: &str) -> String {
        let _ = path;
        format!("the skill {name}")
    }
}

/// The host of the compiler's constant evaluation: the globals evaluated so far, and no run.
#[derive(Debug, Clone, Default)]
pub struct ConstantHost<'a> {
    list_globals: &'a [Option<Constant>],
}

impl<'a> ConstantHost<'a> {
    /// A host of the globals evaluated so far, by index.
    pub fn new(list_globals: &'a [Option<Constant>]) -> ConstantHost<'a> {
        ConstantHost { list_globals }
    }

    fn needs_run(what: &str) -> Failure {
        Failure::base(format!("{what} needs the run, which a global cannot read"))
    }
}

impl Host for ConstantHost<'_> {
    fn global(&self, global: GlobalId) -> Option<Constant> {
        self.list_globals.get(global.0).cloned().flatten()
    }

    fn prompt(&self) -> Result<String, Failure> {
        Err(Self::needs_run("prompt"))
    }

    fn subject(&self) -> Result<String, Failure> {
        Err(Self::needs_run("subject"))
    }

    fn error(&self) -> Result<String, Failure> {
        Err(Self::needs_run("error"))
    }

    fn agent(&self, _field: AgentField) -> Result<String, Failure> {
        Err(Self::needs_run("agent"))
    }

    fn job(&mut self, _id: &str, _field: ValueField) -> Result<Constant, Failure> {
        Err(Self::needs_run("a job"))
    }
}
