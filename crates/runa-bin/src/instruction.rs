use serde::{Deserialize, Serialize};

/// The index of a function in the program's `functions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FunctionId(pub usize);

/// The index of an instruction in its function's `instructions`, stable for a given source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstructionId(pub usize);

/// A storage cell of a function's frame, from 0 to the function's `slot_count`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Slot(pub usize);

/// The index of a defer region in its function's `regions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RegionId(pub usize);

/// The index of a global in the program's `globals`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GlobalId(pub usize);

/// The index of a statement in its function's source map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StatementId(pub usize);

/// One instruction of a function: its id and what it does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instruction {
    /// The instruction's id, equal to its index in the function.
    pub id: InstructionId,
    /// What the instruction does, tagged by `op`.
    #[serde(flatten)]
    pub op: Op,
}

/// What an instruction does. Every instruction but a jump, a branch or one that ends the frame
/// falls through to the next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Hand the agent its next step; the run yields until the agent ends its turn.
    Do {
        /// The step, filled in as the instruction runs.
        text: Template,
    },
    /// Ask the agent for a judgement; the run yields until it answers, then keeps the answer.
    Ask {
        /// What answer the question takes.
        form: AskForm,
        /// The question, filled in as the instruction runs.
        question: Template,
        /// Where the answer is kept.
        dest: Slot,
    },
    /// Run a command in the project, without the agent, and keep its result.
    Sh {
        /// The command, filled in as the instruction runs.
        command: Template,
        /// Where the command's result is kept.
        dest: Slot,
    },
    /// Keep a value in a slot.
    Let {
        /// The slot written.
        dest: Slot,
        /// The value kept.
        value: Operand,
    },
    /// Go on at another instruction.
    Jump {
        /// The instruction to go on at.
        target: InstructionId,
    },
    /// Go on at one of two instructions, by whether a test holds.
    Branch {
        /// The test.
        test: Test,
        /// Where to go on when it holds.
        then: InstructionId,
        /// Where to go on when it does not.
        #[serde(rename = "else")]
        otherwise: InstructionId,
    },
    /// Begin walking a list: keep a cursor over it. Fails the frame when the value is not a list.
    IterStart {
        /// The slot the cursor is kept in.
        dest: Slot,
        /// The list walked.
        list: Operand,
    },
    /// Take a walk's next item, or go on at `done` when there is none: a `for` loop's head.
    IterNext {
        /// The slot holding the cursor.
        iter: Slot,
        /// The slot the item is kept in.
        item: Slot,
        /// Where to go on when the list is walked.
        done: InstructionId,
    },
    /// Begin counting a `while` loop's rounds: keep zero in the counter.
    RoundStart {
        /// The slot the count is kept in.
        counter: Slot,
    },
    /// Count a `while` loop's next round, or go on at `done` once `max` rounds have begun: the
    /// loop's head, before its condition.
    Round {
        /// The slot holding the count.
        counter: Slot,
        /// The most rounds the loop runs.
        max: u32,
        /// Where to go on when the rounds are used up.
        done: InstructionId,
    },
    /// Run a task in a new frame, its parameters given the arguments, then come back to the next
    /// instruction with the frame's `error` set to the task's and, when `dest` is named, the value
    /// the task returned in it.
    Call {
        /// The task run.
        function: FunctionId,
        /// The arguments, one per parameter of the task, read before it starts.
        #[serde(rename = "args")]
        list_args: Vec<Operand>,
        /// Where the returned value is kept; `null` when the program does not take it.
        dest: Option<Slot>,
    },
    /// Start a task beside this one, as a job in a subagent, its parameters given the arguments, and
    /// go on at once.
    Spawn {
        /// The task started.
        function: FunctionId,
        /// The arguments, one per parameter of the task, read before it starts.
        #[serde(rename = "args")]
        list_args: Vec<Operand>,
        /// Where the job is kept, when the program names it.
        dest: Option<Slot>,
    },
    /// Yield until jobs are done.
    Wait {
        /// The slots holding the jobs; `null` for every job the frame started.
        jobs: Option<Vec<Slot>>,
    },
    /// End the frame as running out would, with a result a `wait` reads.
    Return {
        /// The result; `null` for none.
        value: Option<Operand>,
    },
    /// Record a warning in the trace and show it to the user; the run carries on, with no turn of
    /// the agent's.
    Warn {
        /// The warning, filled in as the instruction runs.
        text: Template,
    },
    /// End the frame as failed.
    Fail {
        /// Why, filled in as the instruction runs; it becomes the frame's `error`.
        reason: Template,
    },
    /// The end of a frame's body: end it as running out does.
    End,
    /// Keep a defer region to run as the frame ends, with the values of the slots it reads.
    Defer {
        /// The region kept.
        region: RegionId,
        /// The slots whose values are kept with it and put back as it runs.
        capture: Vec<Slot>,
    },
    /// The end of a defer region: go on with the frame's ending.
    DeferEnd,
    /// The end of a handler whose condition does not hold: leave the frame, with no trace of a run.
    Decline,
}

/// What answer a question takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskForm {
    /// Yes or no.
    Yes,
    /// A list of text.
    List,
    /// One text.
    Text,
}

/// A value an instruction reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operand {
    /// Text, filled in as it is read.
    Text {
        /// The text.
        text: Template,
    },
    /// A list of text, each item filled in as it is read.
    List {
        /// The items.
        #[serde(rename = "items")]
        list_items: Vec<Template>,
    },
    /// The value in a slot, or one of its fields.
    Slot {
        /// The slot.
        slot: Slot,
        /// The field read, if one is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<Field>,
    },
    /// A global of the program.
    Global {
        /// The global.
        global: GlobalId,
    },
    /// The frame's `error`: empty until a task it ran fails, or, in a defer, why the frame ended.
    Error,
    /// What set the handler off: the path edited, relative to the project, the command run, or the
    /// prompt; empty for `start` and `idle`. Read only in a handler's function.
    Subject,
    /// The run's prompt: the words it was started with, empty when it was started with none.
    /// Read anywhere; only a runa-bin of version 3 or later holds it.
    Prompt,
    /// A fact about the agent the program runs in.
    Agent {
        /// The fact.
        field: AgentField,
    },
}

/// A field of a command result or a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// A command result's: whether it exited 0.
    Ok,
    /// A command result's: what it printed.
    Out,
    /// A command result's: its exit status, as text.
    Code,
    /// A job's: the value its task returned, or the subagent's last reply when it returned none.
    Result,
    /// A job's: why it failed, empty when it did not.
    Error,
}

/// A fact about the agent, read by `agent.<field>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentField {
    /// The model the agent runs on, as its harness names it.
    Model,
    /// The harness the agent runs in: `claude` or `codex`.
    Harness,
}

/// Text with references filled in as it is read.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Template {
    /// The pieces, in order.
    pub list_parts: Vec<Part>,
}

/// A piece of a template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// Text kept as written.
    Text(String),
    /// A value, shown as text.
    Ref(Operand),
}

/// A test a branch makes, which never needs the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "test", rename_all = "snake_case")]
pub enum Test {
    /// The value is a yes, a command that exited 0, or text, a list or a job's result that is not empty.
    Truthy {
        /// The value tested.
        value: Operand,
    },
    /// The value is text or a list that is empty.
    Empty {
        /// The value tested.
        value: Operand,
    },
    /// The value's text is the text.
    Equals {
        /// The value tested.
        value: Operand,
        /// The text it is compared with.
        text: Template,
    },
    /// The value's text is not the text.
    NotEquals {
        /// The value tested.
        value: Operand,
        /// The text it is compared with.
        text: Template,
    },
    /// The value's text, or one of its items, contains the text.
    Contains {
        /// The value tested.
        value: Operand,
        /// The text looked for.
        text: Template,
    },
}

impl Op {
    /// The instructions this one may go on at, besides the next one.
    ///
    /// # Returns
    ///
    /// The targets of a jump, a branch or a loop head; empty for every other instruction.
    pub fn targets(&self) -> Vec<InstructionId> {
        match self {
            Op::Jump { target } => vec![*target],
            Op::Branch {
                then, otherwise, ..
            } => vec![*then, *otherwise],
            Op::IterNext { done, .. } | Op::Round { done, .. } => vec![*done],
            _ => Vec::new(),
        }
    }

    /// The instructions this one may go on at, to be rewritten, as a compiler placing labels does.
    pub fn targets_mut(&mut self) -> Vec<&mut InstructionId> {
        match self {
            Op::Jump { target } => vec![target],
            Op::Branch {
                then, otherwise, ..
            } => vec![then, otherwise],
            Op::IterNext { done, .. } | Op::Round { done, .. } => vec![done],
            _ => Vec::new(),
        }
    }

    /// Whether the run never falls through from this instruction to the next.
    pub fn is_terminator(&self) -> bool {
        matches!(
            self,
            Op::Jump { .. }
                | Op::Branch { .. }
                | Op::Return { .. }
                | Op::Fail { .. }
                | Op::End
                | Op::DeferEnd
                | Op::Decline
        )
    }

    /// Whether the run yields to the agent at this instruction: a step, a question or a wait.
    pub fn is_yield_point(&self) -> bool {
        matches!(self, Op::Do { .. } | Op::Ask { .. } | Op::Wait { .. })
    }

    /// The slots this instruction reads or writes.
    pub fn slots(&self) -> Vec<Slot> {
        let mut list_slots = Vec::new();
        match self {
            Op::Do { text } => text.collect_slots(&mut list_slots),
            Op::Ask { question, dest, .. } => {
                question.collect_slots(&mut list_slots);
                list_slots.push(*dest);
            }
            Op::Sh { command, dest } => {
                command.collect_slots(&mut list_slots);
                list_slots.push(*dest);
            }
            Op::Let { dest, value } => {
                value.collect_slots(&mut list_slots);
                list_slots.push(*dest);
            }
            Op::Branch { test, .. } => test.collect_slots(&mut list_slots),
            Op::IterStart { dest, list } => {
                list.collect_slots(&mut list_slots);
                list_slots.push(*dest);
            }
            Op::IterNext { iter, item, .. } => list_slots.extend([*iter, *item]),
            Op::RoundStart { counter } | Op::Round { counter, .. } => list_slots.push(*counter),
            Op::Call {
                list_args, dest, ..
            }
            | Op::Spawn {
                list_args, dest, ..
            } => {
                for arg in list_args {
                    arg.collect_slots(&mut list_slots);
                }
                list_slots.extend(dest.iter().copied());
            }
            Op::Wait { jobs } => list_slots.extend(jobs.iter().flatten().copied()),
            Op::Return { value } => {
                if let Some(value) = value {
                    value.collect_slots(&mut list_slots);
                }
            }
            Op::Fail { reason } => reason.collect_slots(&mut list_slots),
            Op::Defer { capture, .. } => list_slots.extend(capture.iter().copied()),
            Op::Warn { text } => text.collect_slots(&mut list_slots),
            Op::Jump { .. } | Op::End | Op::DeferEnd | Op::Decline => {}
        }
        list_slots
    }

    /// Whether this instruction reads the run's prompt.
    pub fn reads_prompt(&self) -> bool {
        match self {
            Op::Do { text } | Op::Warn { text } | Op::Fail { reason: text } => text.reads_prompt(),
            Op::Ask { question, .. } => question.reads_prompt(),
            Op::Sh { command, .. } => command.reads_prompt(),
            Op::Let { value, .. } | Op::IterStart { list: value, .. } => value.reads_prompt(),
            Op::Branch { test, .. } => test.reads_prompt(),
            Op::Call { list_args, .. } | Op::Spawn { list_args, .. } => {
                list_args.iter().any(Operand::reads_prompt)
            }
            Op::Return { value } => value.as_ref().is_some_and(Operand::reads_prompt),
            _ => false,
        }
    }
}

impl Operand {
    /// Whether this operand reads the run's prompt, itself or in a template it fills.
    pub fn reads_prompt(&self) -> bool {
        match self {
            Operand::Prompt => true,
            Operand::Text { text } => text.reads_prompt(),
            Operand::List { list_items } => list_items.iter().any(Template::reads_prompt),
            _ => false,
        }
    }

    /// Add the slots this operand reads to a list.
    pub fn collect_slots(&self, list_slots: &mut Vec<Slot>) {
        match self {
            Operand::Text { text } => text.collect_slots(list_slots),
            Operand::List { list_items } => {
                for item in list_items {
                    item.collect_slots(list_slots);
                }
            }
            Operand::Slot { slot, .. } => list_slots.push(*slot),
            Operand::Global { .. }
            | Operand::Error
            | Operand::Subject
            | Operand::Prompt
            | Operand::Agent { .. } => {}
        }
    }

    /// The globals this operand reads.
    pub fn collect_globals(&self, list_globals: &mut Vec<GlobalId>) {
        match self {
            Operand::Text { text } => text.collect_globals(list_globals),
            Operand::List { list_items } => {
                for item in list_items {
                    item.collect_globals(list_globals);
                }
            }
            Operand::Global { global } => list_globals.push(*global),
            Operand::Slot { .. }
            | Operand::Error
            | Operand::Subject
            | Operand::Prompt
            | Operand::Agent { .. } => {}
        }
    }
}

impl Template {
    /// Whether one of the template's references reads the run's prompt.
    pub fn reads_prompt(&self) -> bool {
        self.list_parts
            .iter()
            .any(|part| matches!(part, Part::Ref(operand) if operand.reads_prompt()))
    }

    /// A template of plain text, with no references.
    pub fn plain(text: &str) -> Template {
        Template {
            list_parts: vec![Part::Text(text.to_string())],
        }
    }

    /// Add the slots the template's references read to a list.
    pub fn collect_slots(&self, list_slots: &mut Vec<Slot>) {
        for part in &self.list_parts {
            if let Part::Ref(operand) = part {
                operand.collect_slots(list_slots);
            }
        }
    }

    /// Add the globals the template's references read to a list.
    pub fn collect_globals(&self, list_globals: &mut Vec<GlobalId>) {
        for part in &self.list_parts {
            if let Part::Ref(operand) = part {
                operand.collect_globals(list_globals);
            }
        }
    }
}

impl Test {
    /// Whether the test reads the run's prompt.
    pub fn reads_prompt(&self) -> bool {
        match self {
            Test::Truthy { value } | Test::Empty { value } => value.reads_prompt(),
            Test::Equals { value, text }
            | Test::NotEquals { value, text }
            | Test::Contains { value, text } => value.reads_prompt() || text.reads_prompt(),
        }
    }

    /// Add the slots the test reads to a list.
    pub fn collect_slots(&self, list_slots: &mut Vec<Slot>) {
        match self {
            Test::Truthy { value } | Test::Empty { value } => value.collect_slots(list_slots),
            Test::Equals { value, text }
            | Test::NotEquals { value, text }
            | Test::Contains { value, text } => {
                value.collect_slots(list_slots);
                text.collect_slots(list_slots);
            }
        }
    }
}
