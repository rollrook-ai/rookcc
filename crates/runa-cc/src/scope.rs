use serde::Serialize;
use std::collections::BTreeMap;

/// The names a statement can read: the variables of the blocks around it in its task or handler,
/// innermost last, each holding what the pass that keeps it needs to know of a variable.
#[derive(Debug, Clone)]
pub struct Scopes<B: Clone> {
    list_scopes: Vec<BTreeMap<String, B>>,
}

/// What a name read in a task or a handler is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution<B> {
    /// A variable of the task or handler.
    Variable(B),
    /// A global of the program, by its index.
    Global(usize),
    /// `error`, what a task ended with.
    Error,
    /// `agent`, the facts about the agent.
    Agent,
    /// `subject`, what set a handler off.
    Subject,
    /// `prompt`, the words the run was started with.
    Prompt,
}

/// A name every task and handler reads without declaring it, as the outline lists it for editors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BuiltinName {
    /// The name.
    pub name: &'static str,
    /// The fields it is read by, as `agent.model`; empty for a name read whole.
    #[serde(rename = "fields")]
    pub list_fields: &'static [&'static str],
    /// Whether only a handler reads it.
    #[serde(rename = "handler_only")]
    pub is_handler_only: bool,
    /// Whether a global, variable or parameter may take its name and hide it, with a warning;
    /// otherwise the name is refused.
    #[serde(rename = "shadowable")]
    pub is_shadowable: bool,
    /// What it holds, in a sentence.
    pub summary: &'static str,
}

impl<B: Clone> Scopes<B> {
    /// The name every task and handler reads as why a task it ran failed.
    pub const SCOPE_ERROR_NAME: &'static str = "error";
    /// The name every task and handler reads facts about the agent by.
    pub const SCOPE_AGENT_NAME: &'static str = "agent";
    /// The name a handler reads what set it off by.
    pub const SCOPE_SUBJECT_NAME: &'static str = "subject";
    /// The name every task and handler reads the run's prompt by.
    pub const SCOPE_PROMPT_NAME: &'static str = "prompt";
    /// The fields `agent` is read by.
    pub const SCOPE_AGENT_FIELDS: [&'static str; 2] = ["model", "harness"];
    /// Every built-in name, in the order the outline lists them.
    pub const SCOPE_BUILTINS: [BuiltinName; 4] = [
        BuiltinName {
            name: Self::SCOPE_PROMPT_NAME,
            list_fields: &[],
            is_handler_only: false,
            is_shadowable: true,
            summary: "The words the run was started with: the user's first prompt, the spawn's, or the one given at launch; empty when there were none.",
        },
        BuiltinName {
            name: Self::SCOPE_ERROR_NAME,
            list_fields: &[],
            is_handler_only: false,
            is_shadowable: false,
            summary: "Why the last task this one ran failed, empty when it did not; in a defer, why the task is ending.",
        },
        BuiltinName {
            name: Self::SCOPE_AGENT_NAME,
            list_fields: &Self::SCOPE_AGENT_FIELDS,
            is_handler_only: false,
            is_shadowable: false,
            summary: "The agent the program runs in: agent.model and agent.harness.",
        },
        BuiltinName {
            name: Self::SCOPE_SUBJECT_NAME,
            list_fields: &[],
            is_handler_only: true,
            is_shadowable: false,
            summary: "What set the handler off: the path edited, the command run, or the prompt.",
        },
    ];

    /// The names of a task or a handler as its body begins: none.
    pub fn new() -> Scopes<B> {
        Scopes {
            list_scopes: vec![BTreeMap::new()],
        }
    }

    /// Open a block.
    pub fn push(&mut self) {
        self.list_scopes.push(BTreeMap::new());
    }

    /// Close the innermost block, its variables with it.
    pub fn pop(&mut self) {
        self.list_scopes.pop();
    }

    /// Set a variable in the innermost block, for the rest of it and the blocks inside it.
    pub fn declare(&mut self, name: &str, binding: B) {
        if let Some(innermost) = self.list_scopes.last_mut() {
            innermost.insert(name.to_string(), binding);
        }
    }

    /// The variable of a name, innermost first.
    pub fn variable(&self, name: &str) -> Option<&B> {
        self.list_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
    }

    /// What a name is: a variable, else a global, else a built-in name.
    ///
    /// # Arguments
    ///
    /// * `map_globals` - the program's globals, by name, with their index
    pub fn resolve(
        &self,
        name: &str,
        map_globals: &BTreeMap<String, usize>,
    ) -> Option<Resolution<B>> {
        if let Some(binding) = self.variable(name) {
            return Some(Resolution::Variable(binding.clone()));
        }
        if let Some(index) = map_globals.get(name) {
            return Some(Resolution::Global(*index));
        }
        match name {
            Self::SCOPE_ERROR_NAME => Some(Resolution::Error),
            Self::SCOPE_AGENT_NAME => Some(Resolution::Agent),
            Self::SCOPE_SUBJECT_NAME => Some(Resolution::Subject),
            Self::SCOPE_PROMPT_NAME => Some(Resolution::Prompt),
            _ => None,
        }
    }

    /// Every variable name that can be read here.
    pub fn names(&self) -> Vec<String> {
        self.list_scopes
            .iter()
            .flat_map(|scope| scope.keys().cloned())
            .collect()
    }

    /// Every variable that can be read here, the innermost of each name.
    pub fn visible(&self) -> BTreeMap<String, B> {
        let mut map_visible = BTreeMap::new();
        for scope in &self.list_scopes {
            for (name, binding) in scope {
                map_visible.insert(name.clone(), binding.clone());
            }
        }
        map_visible
    }
}

impl<B: Clone> Default for Scopes<B> {
    fn default() -> Scopes<B> {
        Scopes::new()
    }
}
