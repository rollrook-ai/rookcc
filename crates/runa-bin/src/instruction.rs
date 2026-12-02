use crate::expr::{Constant, Expr, Target};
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
/// falls through to the next. An expression is evaluated by runa-rt at once; a failure it raises is
/// raised at the instruction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Hand the agent its next step; the run yields until the agent ends its turn.
    Do {
        /// The step, a value shown as text.
        text: Expr,
        /// The windows the agent is given computer use on for the turn: a window or a list of
        /// windows; `null` for none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<Expr>,
    },
    /// Ask the agent; the run yields until it answers, then keeps the answer, typed by `form`.
    Ask {
        /// What answer the question takes.
        form: AskForm,
        /// The question, a value shown as text.
        question: Expr,
        /// For `choice`, the options, a list or tuple of `str`, one of which the answer is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<Expr>,
        /// For `window` and `windows`, the windows picked among, a list; `null` for every window
        /// on screen.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        among: Option<Expr>,
        /// The windows the agent is given computer use on for the turn; `null` for none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<Expr>,
        /// Where the answer is kept.
        dest: Slot,
    },
    /// Run a command in the project, without the agent, and keep its `ShResult`.
    Sh {
        /// The command, a value shown as text.
        command: Expr,
        /// Where the result is kept.
        dest: Slot,
    },
    /// Ask the window host for windows, without the agent, and keep them.
    Windows {
        /// Which windows.
        query: WindowQuery,
        /// For `app` and `window`, the app, a `str`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<Expr>,
        /// For `window`, text the title must contain, case-insensitive; `null` for any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<Expr>,
        /// Where the `list[Window]`, or the `Window | None`, is kept.
        dest: Slot,
    },
    /// Ask RollRook on the machine of the run, without the agent: post a notification, ask the
    /// user, or read mail and calendars; keep the answer.
    #[serde(rename = "rollrook")]
    RollRook {
        /// Which function of `rollrook`.
        call: RollRookCall,
        /// The arguments, one per parameter of the function, in order, defaults filled in by the
        /// compiler.
        #[serde(rename = "args")]
        list_args: Vec<Expr>,
        /// Where the answer is kept; `null` when the program does not take it.
        dest: Option<Slot>,
    },
    /// Evaluate a value and keep it in a target.
    Assign {
        /// Where the value goes.
        target: Target,
        /// The value, evaluated before the target's own expressions.
        value: Expr,
    },
    /// Evaluate a value for what it does, as `items.append(x)`, and drop it.
    Eval {
        /// The value.
        value: Expr,
    },
    /// Write a line to the run's trace and log: the values shown as Python's `str()` shows them,
    /// joined by the separator. Never sent to the agent.
    Print {
        /// The values, evaluated in order.
        #[serde(rename = "values")]
        list_values: Vec<Expr>,
        /// The separator, a `str` or `None`, evaluated after the values; `null` for `" "`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sep: Option<Expr>,
    },
    /// Go on at another instruction.
    Jump {
        /// The instruction to go on at.
        target: InstructionId,
    },
    /// Go on at one of two instructions, by the truth of a value.
    Branch {
        /// The value tested, by Python's truth.
        test: Expr,
        /// Where to go on when it is true.
        then: InstructionId,
        /// Where to go on when it is not.
        #[serde(rename = "else")]
        otherwise: InstructionId,
    },
    /// Begin walking an iterable: keep a cursor over it in a slot. A value that is not iterable
    /// raises `TypeError`.
    IterStart {
        /// The slot the cursor is kept in.
        dest: Slot,
        /// What is walked: a `list`, `tuple`, `str`, `dict` (its keys) or `range`.
        iterable: Expr,
    },
    /// Take a walk's next item into a target, or go on at `done` when there is none: a `for`
    /// loop's head.
    IterNext {
        /// The slot holding the cursor.
        iter: Slot,
        /// Where the item goes.
        item: Target,
        /// Where to go on when the walk is over.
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
    /// Run a task in a new frame, its parameters given copies of the arguments, then come back to
    /// the next instruction with a copy of the value it returned in `dest`. A task that ends failed
    /// raises its failure here.
    Call {
        /// The task run.
        function: FunctionId,
        /// The arguments, one per parameter of the task, in order, defaults filled in by the
        /// compiler.
        #[serde(rename = "args")]
        list_args: Vec<Expr>,
        /// Where the returned value is kept; `null` when the program does not take it.
        dest: Option<Slot>,
    },
    /// Start a task beside this one, as a job in a subagent, its parameters given copies of the
    /// arguments, and go on at once.
    Spawn {
        /// The task started.
        function: FunctionId,
        /// The arguments, one per parameter of the task, in order.
        #[serde(rename = "args")]
        list_args: Vec<Expr>,
        /// Where the `Job` is kept, when the program names it.
        dest: Option<Slot>,
    },
    /// Yield until jobs have ended.
    Wait {
        /// The jobs, each a value that is a `Job`; `null` for every job the frame started.
        jobs: Option<Vec<Expr>>,
    },
    /// Yield until a number of seconds have passed, with no turn of the agent's.
    Sleep {
        /// The seconds, an `int` or `float` of 0 or more.
        seconds: Expr,
    },
    /// Set a timer that runs a task in the run's own agent, between its turns: once, `seconds`
    /// from now, or, when `every`, every `seconds`, the first time `seconds` from now. Goes on at
    /// once.
    Timer {
        /// The task run.
        function: FunctionId,
        /// The arguments, one per parameter of the task, in order, evaluated now.
        #[serde(rename = "args")]
        list_args: Vec<Expr>,
        /// The seconds, an `int` or `float`: of 0 or more for a timer that runs once, of at least
        /// [`Op::TIMER_EVERY_MIN_SECONDS`] for one that repeats.
        seconds: Expr,
        /// Whether it runs every `seconds` until cancelled, rather than once.
        every: bool,
        /// Where the `Timer` is kept, when the program names it.
        dest: Option<Slot>,
    },
    /// Cancel a timer: it runs no more. A timer that has run out or was cancelled is left as it is.
    Cancel {
        /// The timer, a value that is a `Timer`.
        timer: Expr,
    },
    /// End the frame as running out would, with a result.
    Return {
        /// The result; `null` for `None`.
        value: Option<Expr>,
    },
    /// Record a warning in the trace and show it to the user; the run carries on, with no turn of
    /// the agent's.
    Warn {
        /// The warning, a value shown as text.
        text: Expr,
    },
    /// Raise a failure at this instruction: the frame's try regions are searched, then its caller's.
    Raise {
        /// The failure, a value that is a `Failure`; anything else raises `TypeError`.
        value: Expr,
        /// The failure it is raised from, kept as its cause; `null` for none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cause: Option<Expr>,
    },
    /// The end of a frame's body: end it as running out does.
    End,
    /// Keep a defer region to run as the frame ends, with copies of the values of the slots it
    /// captures.
    Defer {
        /// The region kept.
        region: RegionId,
        /// The slots whose values are copied now and put back as the region runs; empty for a
        /// block defer, which reads the frame's slots as they are when it runs.
        capture: Vec<Slot>,
    },
    /// The end of a defer region: go on with the frame's ending.
    DeferEnd,
    /// The end of a handler whose condition does not hold: leave the frame, with no trace of a run.
    Decline,
}

/// What answer a question takes, and so the type of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskForm {
    /// Yes or no, a `bool`, the reason kept in the trace.
    Yes,
    /// A `list[str]`.
    List,
    /// A `str`.
    Text,
    /// One of the options, a `str`; an answer that is none of them is asked again.
    Choice,
    /// A `Window | None`: the window the agent picks, `None` when none fits.
    Window,
    /// A `list[Window]`: the windows the agent picks.
    Windows,
}

/// Which windows a `windows` instruction asks the window host for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowQuery {
    /// `GetWindows(app)`: the app's windows, front to back, a `list[Window]`.
    App,
    /// `GetWindow(app, title=…)`: the frontmost window of the app whose title contains the text,
    /// a `Window | None`.
    Window,
    /// `StageWindows()`: the windows RollRook's stage manages, in stage order, a `list[Window]`.
    Stage,
}

/// Which function of `rollrook` a `rollrook` instruction calls. Each takes its parameters in the
/// order [`RollRookCall::params`] gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollRookCall {
    /// `Notify(title, body="", level="info")`: post a notification in RollRook; gives `None`.
    Notify,
    /// `AskUser(question, choices=None)`: ask the user in RollRook and wait for the answer, a
    /// `str`, one of `choices` when they are given.
    AskUser,
    /// `ListEvents(days=1)`: the events of the calendars RollRook may read, from the start of
    /// today for `days` days, a `list[dict[str, str]]`.
    ListEvents,
    /// `ListMail(query=None, limit=20, unread=False)`: the messages RollRook may read, newest
    /// first, a `list[dict[str, str]]`.
    ListMail,
    /// `ReadMail(id)`: one message whole, a `dict[str, str]`.
    ReadMail,
}

impl RollRookCall {
    /// Every function of `rollrook`, with its Python spelling.
    pub const ROLLROOK_ALL: [(&'static str, RollRookCall); 5] = [
        ("Notify", RollRookCall::Notify),
        ("AskUser", RollRookCall::AskUser),
        ("ListEvents", RollRookCall::ListEvents),
        ("ListMail", RollRookCall::ListMail),
        ("ReadMail", RollRookCall::ReadMail),
    ];
    /// The levels a notification is posted at, `Notify`'s `level`.
    pub const ROLLROOK_NOTIFY_LEVELS: [&'static str; 3] = ["info", "warning", "error"];

    /// The function's Python spelling.
    pub fn as_str(self) -> &'static str {
        Self::ROLLROOK_ALL
            .iter()
            .find(|(_, call)| *call == self)
            .map_or("", |(spelling, _)| spelling)
    }

    /// The function's parameters, in order: each name, and its default, `None` for a parameter
    /// that must be given.
    pub fn params(self) -> Vec<(&'static str, Option<Constant>)> {
        match self {
            RollRookCall::Notify => vec![
                ("title", None),
                ("body", Some(Constant::str(""))),
                ("level", Some(Constant::str("info"))),
            ],
            RollRookCall::AskUser => vec![("question", None), ("choices", Some(Constant::None))],
            RollRookCall::ListEvents => vec![("days", Some(Constant::Int { value: 1 }))],
            RollRookCall::ListMail => vec![
                ("query", Some(Constant::None)),
                ("limit", Some(Constant::Int { value: 20 })),
                ("unread", Some(Constant::Bool { value: false })),
            ],
            RollRookCall::ReadMail => vec![("id", None)],
        }
    }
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

impl Op {
    /// The shortest interval a repeating timer takes, in seconds; the compiler refuses a constant
    /// below it, and the runtime raises `ValueError` for a value below it.
    pub const TIMER_EVERY_MIN_SECONDS: f64 = 1.0;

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
                | Op::Raise { .. }
                | Op::End
                | Op::DeferEnd
                | Op::Decline
        )
    }

    /// Whether the run yields at this instruction: a step, a question, a wait or a sleep.
    pub fn is_yield_point(&self) -> bool {
        matches!(
            self,
            Op::Do { .. } | Op::Ask { .. } | Op::Wait { .. } | Op::Sleep { .. }
        )
    }

    /// Whether the instruction is one runa-bin 6 added, which a version 5 reader does not know: a
    /// timer's or a call to RollRook.
    pub fn is_version_6(&self) -> bool {
        matches!(
            self,
            Op::Sleep { .. } | Op::Timer { .. } | Op::Cancel { .. } | Op::RollRook { .. }
        )
    }

    /// The expressions this instruction evaluates, in the order it evaluates them.
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            Op::Do { text, on } => std::iter::once(text).chain(on.iter()).collect(),
            Op::Ask {
                question,
                options,
                among,
                on,
                ..
            } => std::iter::once(question)
                .chain(options.iter())
                .chain(among.iter())
                .chain(on.iter())
                .collect(),
            Op::Sh { command, .. } => vec![command],
            Op::RollRook { list_args, .. } => list_args.iter().collect(),
            Op::Windows { app, title, .. } => app.iter().chain(title.iter()).collect(),
            Op::Assign { value, .. } | Op::Eval { value } | Op::Branch { test: value, .. } => {
                vec![value]
            }
            Op::Print { list_values, sep } => list_values.iter().chain(sep.iter()).collect(),
            Op::IterStart { iterable, .. } => vec![iterable],
            Op::Call { list_args, .. } | Op::Spawn { list_args, .. } => list_args.iter().collect(),
            Op::Sleep { seconds } => vec![seconds],
            Op::Timer {
                list_args, seconds, ..
            } => list_args.iter().chain(std::iter::once(seconds)).collect(),
            Op::Cancel { timer } => vec![timer],
            Op::Wait { jobs } => jobs.iter().flatten().collect(),
            Op::Return { value } => value.iter().collect(),
            Op::Warn { text } => vec![text],
            Op::Raise { value, cause } => std::iter::once(value).chain(cause.iter()).collect(),
            Op::Jump { .. }
            | Op::IterNext { .. }
            | Op::RoundStart { .. }
            | Op::Round { .. }
            | Op::End
            | Op::Defer { .. }
            | Op::DeferEnd
            | Op::Decline => Vec::new(),
        }
    }

    /// The targets this instruction writes through, besides its `dest`.
    fn written_targets(&self) -> Vec<&Target> {
        match self {
            Op::Assign { target, .. } => vec![target],
            Op::IterNext { item, .. } => vec![item],
            _ => Vec::new(),
        }
    }

    /// The slots this instruction reads or writes.
    pub fn slots(&self) -> Vec<Slot> {
        let mut list_slots = Vec::new();
        for expr in self.exprs() {
            expr.collect_slots(&mut list_slots);
        }
        for target in self.written_targets() {
            target.collect_slots(&mut list_slots);
        }
        match self {
            Op::Ask { dest, .. }
            | Op::Sh { dest, .. }
            | Op::Windows { dest, .. }
            | Op::IterStart { dest, .. } => list_slots.push(*dest),
            Op::IterNext { iter, .. } => list_slots.push(*iter),
            Op::RoundStart { counter } | Op::Round { counter, .. } => list_slots.push(*counter),
            Op::Call { dest, .. }
            | Op::Spawn { dest, .. }
            | Op::Timer { dest, .. }
            | Op::RollRook { dest, .. } => {
                list_slots.extend(dest.iter().copied());
            }
            Op::Defer { capture, .. } => list_slots.extend(capture.iter().copied()),
            _ => {}
        }
        list_slots
    }

    /// Whether this instruction reads the run's prompt.
    pub fn reads_prompt(&self) -> bool {
        self.exprs().into_iter().any(Expr::reads_prompt)
            || self.written_targets().into_iter().any(Target::reads_prompt)
    }

    /// The globals this instruction reads.
    pub fn collect_globals(&self, list_globals: &mut Vec<GlobalId>) {
        for expr in self.exprs() {
            expr.collect_globals(list_globals);
        }
        for target in self.written_targets() {
            target.visit_exprs(&mut |expr| expr.collect_globals(list_globals));
        }
    }
}
