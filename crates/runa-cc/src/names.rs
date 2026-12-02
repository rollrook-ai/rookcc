use crate::ast::{Expr, KeywordArg};
use runa_bin::RollRookCall;
use serde::Serialize;

/// A built-in name a module imports: of `runa`, an agent turn, a step outside the program, a
/// declaration, a decorator or a type; or of `rollrook`, a call to RollRook on the machine of the
/// run ([`RunaName::module`] says which).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum RunaName {
    /// `Do(text, on=…)`.
    Do,
    /// `Ask(question, on=…) -> bool`.
    Ask,
    /// `AskText(question, on=…) -> str`.
    AskText,
    /// `AskList(question, on=…) -> list[str]`.
    AskList,
    /// `AskChoice(question, options, on=…) -> Literal[…]`.
    AskChoice,
    /// `AskWindow(question, among=…, on=…) -> Window | None`.
    AskWindow,
    /// `AskWindows(question, among=…, on=…) -> list[Window]`.
    AskWindows,
    /// `Async(task, *args, **kwargs) -> Job[R]`.
    Async,
    /// `Wait(*jobs)`.
    Wait,
    /// `Sleep(seconds)`.
    Sleep,
    /// `After(seconds, task, *args, **kwargs) -> Timer`.
    After,
    /// `Every(seconds, task, *args, **kwargs) -> Timer`.
    Every,
    /// `Cancel(timer)`.
    Cancel,
    /// `Sh(command) -> ShResult`.
    Sh,
    /// `GetWindows(app) -> list[Window]`.
    GetWindows,
    /// `GetWindow(app, title=…) -> Window | None`.
    GetWindow,
    /// `StageWindows() -> list[Window]`.
    StageWindows,
    /// `Warn(text)`.
    Warn,
    /// `Fail(text)`, `raise Failure(text)`.
    Fail,
    /// `Failure`: the base of every failure, a type and its constructor.
    Failure,
    /// `Rule(text)`.
    Rule,
    /// `Skill(path)`, and the type of a skill.
    Skill,
    /// `Start(task)`.
    Start,
    /// `Defer(callable, *args)` and `@Defer`.
    Defer,
    /// `MaxRounds(n)`, the first operand of a `while` condition's `and`.
    MaxRounds,
    /// `@OnStart`.
    OnStart,
    /// `@OnEdit(glob)`.
    OnEdit,
    /// `@OnCommand(glob)`.
    OnCommand,
    /// `@OnPrompt`, `@OnPrompt(glob)`.
    OnPrompt,
    /// `@OnIdle`.
    OnIdle,
    /// The type of a window.
    Window,
    /// The type of a job, `Job[R]`.
    Job,
    /// The type of what `Sh` gives.
    ShResult,
    /// The type of a timer, what `After` and `Every` give.
    Timer,
    /// `rollrook`'s `Notify(title, body="", level="info")`.
    Notify,
    /// `rollrook`'s `AskUser(question, choices=None) -> str`.
    AskUser,
    /// `rollrook`'s `ListEvents(days=1) -> list[dict[str, str]]`.
    ListEvents,
    /// `rollrook`'s `ListMail(query=None, limit=20, unread=False) -> list[dict[str, str]]`.
    ListMail,
    /// `rollrook`'s `ReadMail(id) -> dict[str, str]`.
    ReadMail,
}

/// A name `typing` gives that Runa reads in annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum TypingName {
    /// `List[T]`.
    List,
    /// `Dict[K, V]`.
    Dict,
    /// `Tuple[…]`.
    Tuple,
    /// `Optional[T]`.
    Optional,
    /// `Union[A, B]`.
    Union,
    /// `Literal[…]`.
    Literal,
    /// `Any`.
    Any,
}

/// The value names every task and handler reads without importing them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ImplicitName {
    /// `prompt`: the words the run was started with.
    Prompt,
    /// `error`: in a block defer, why its task is ending.
    Error,
    /// `agent`: `agent.model`, `agent.harness`.
    Agent,
    /// `subject`: in a handler, what set it off.
    Subject,
}

/// A name every program reads without declaring it, as the outline lists it for editors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BuiltinName {
    /// The name.
    pub name: &'static str,
    /// Where it comes from: `implicit` for a value read without an import, `runa` for a name
    /// imported from `runa`, `rollrook` for one imported from `rollrook`, `python` for a Python
    /// built-in, `typing` for a name from `typing`.
    pub origin: &'static str,
    /// The fields it is read by, as `agent.model`; empty for none.
    #[serde(rename = "fields")]
    pub list_fields: &'static [&'static str],
    /// Whether only a handler reads it.
    #[serde(rename = "handler_only")]
    pub is_handler_only: bool,
    /// Whether a global, variable or parameter may take its name and hide it, with a warning;
    /// otherwise binding it is refused.
    #[serde(rename = "shadowable")]
    pub is_shadowable: bool,
    /// Its signature, as an editor shows it, for a function; empty for a value or a type.
    pub signature: &'static str,
    /// What it is, in a sentence.
    pub summary: &'static str,
}

impl RunaName {
    /// Every name of `runa`, with its Python spelling.
    pub const RUNA_ALL: [(&'static str, RunaName); 34] = [
        ("Do", RunaName::Do),
        ("Ask", RunaName::Ask),
        ("AskText", RunaName::AskText),
        ("AskList", RunaName::AskList),
        ("AskChoice", RunaName::AskChoice),
        ("AskWindow", RunaName::AskWindow),
        ("AskWindows", RunaName::AskWindows),
        ("Async", RunaName::Async),
        ("Wait", RunaName::Wait),
        ("Sleep", RunaName::Sleep),
        ("After", RunaName::After),
        ("Every", RunaName::Every),
        ("Cancel", RunaName::Cancel),
        ("Sh", RunaName::Sh),
        ("GetWindows", RunaName::GetWindows),
        ("GetWindow", RunaName::GetWindow),
        ("StageWindows", RunaName::StageWindows),
        ("Warn", RunaName::Warn),
        ("Fail", RunaName::Fail),
        ("Failure", RunaName::Failure),
        ("Rule", RunaName::Rule),
        ("Skill", RunaName::Skill),
        ("Start", RunaName::Start),
        ("Defer", RunaName::Defer),
        ("MaxRounds", RunaName::MaxRounds),
        ("OnStart", RunaName::OnStart),
        ("OnEdit", RunaName::OnEdit),
        ("OnCommand", RunaName::OnCommand),
        ("OnPrompt", RunaName::OnPrompt),
        ("OnIdle", RunaName::OnIdle),
        ("Window", RunaName::Window),
        ("Job", RunaName::Job),
        ("ShResult", RunaName::ShResult),
        ("Timer", RunaName::Timer),
    ];

    /// Every name of `rollrook`, with its Python spelling.
    pub const ROLLROOK_ALL: [(&'static str, RunaName); 5] = [
        ("Notify", RunaName::Notify),
        ("AskUser", RunaName::AskUser),
        ("ListEvents", RunaName::ListEvents),
        ("ListMail", RunaName::ListMail),
        ("ReadMail", RunaName::ReadMail),
    ];
    /// The module `runa`.
    pub const MODULE_RUNA: &'static str = "runa";
    /// The module `rollrook`.
    pub const MODULE_ROLLROOK: &'static str = "rollrook";

    /// The name of `runa` a word spells, if it spells one.
    pub fn from_name(name: &str) -> Option<RunaName> {
        Self::RUNA_ALL
            .iter()
            .find(|(spelling, _)| *spelling == name)
            .map(|(_, runa_name)| *runa_name)
    }

    /// The name of `rollrook` a word spells, if it spells one.
    pub fn from_rollrook_name(name: &str) -> Option<RunaName> {
        Self::ROLLROOK_ALL
            .iter()
            .find(|(spelling, _)| *spelling == name)
            .map(|(_, runa_name)| *runa_name)
    }

    /// The name a word spells in a built-in module, `runa` or `rollrook`.
    pub fn from_module_name(module: &str, name: &str) -> Option<RunaName> {
        if module == Self::MODULE_ROLLROOK {
            Self::from_rollrook_name(name)
        } else {
            Self::from_name(name)
        }
    }

    /// The name's Python spelling.
    pub fn as_str(self) -> &'static str {
        Self::RUNA_ALL
            .iter()
            .chain(Self::ROLLROOK_ALL.iter())
            .find(|(_, runa_name)| *runa_name == self)
            .map_or("", |(spelling, _)| spelling)
    }

    /// The module the name is imported from: `runa` or `rollrook`.
    pub fn module(self) -> &'static str {
        if self.rollrook_call().is_some() {
            Self::MODULE_ROLLROOK
        } else {
            Self::MODULE_RUNA
        }
    }

    /// The function of `rollrook` the name calls, if it is one.
    pub fn rollrook_call(self) -> Option<RollRookCall> {
        match self {
            RunaName::Notify => Some(RollRookCall::Notify),
            RunaName::AskUser => Some(RollRookCall::AskUser),
            RunaName::ListEvents => Some(RollRookCall::ListEvents),
            RunaName::ListMail => Some(RollRookCall::ListMail),
            RunaName::ReadMail => Some(RollRookCall::ReadMail),
            _ => None,
        }
    }

    /// The arguments a call of a function of `rollrook` gives each of its parameters, in the order
    /// of [`RollRookCall::params`]: by position, then by keyword; `None` for a parameter left to
    /// its default. Arguments past its parameters, and keywords it does not take, are left out.
    pub fn bound_arguments<'e>(
        call: RollRookCall,
        list_args: &'e [Expr],
        list_keywords: &'e [KeywordArg],
    ) -> Vec<Option<&'e Expr>> {
        call.params()
            .iter()
            .enumerate()
            .map(|(position, (param, _))| {
                list_args.get(position).or_else(|| {
                    list_keywords
                        .iter()
                        .find(|keyword| keyword.name.name == *param)
                        .map(|keyword| &keyword.value)
                })
            })
            .collect()
    }

    /// Whether a call of it is one turn of this agent: `Do` and the asks.
    pub fn is_turn(self) -> bool {
        matches!(
            self,
            RunaName::Do
                | RunaName::Ask
                | RunaName::AskText
                | RunaName::AskList
                | RunaName::AskChoice
                | RunaName::AskWindow
                | RunaName::AskWindows
        )
    }

    /// Whether a call of it is an ask, whose answer is a value.
    pub fn is_ask(self) -> bool {
        self.is_turn() && self != RunaName::Do
    }

    /// Whether a call of it is work outside the program, with no turn: `Sh`, the window queries
    /// and the calls to RollRook.
    pub fn is_outside(self) -> bool {
        matches!(
            self,
            RunaName::Sh | RunaName::GetWindows | RunaName::GetWindow | RunaName::StageWindows
        ) || self.rollrook_call().is_some()
    }

    /// Whether a call of it may stand only as a statement: it gives `None` and acts.
    pub fn is_statement_only(self) -> bool {
        matches!(
            self,
            RunaName::Do
                | RunaName::Wait
                | RunaName::Sleep
                | RunaName::Cancel
                | RunaName::Warn
                | RunaName::Fail
                | RunaName::Rule
                | RunaName::Start
                | RunaName::Defer
                | RunaName::Notify
        )
    }

    /// Whether a call of it sets a timer: `After` and `Every`.
    pub fn is_timer(self) -> bool {
        matches!(self, RunaName::After | RunaName::Every)
    }

    /// Whether it is a type, read in annotations.
    pub fn is_type(self) -> bool {
        matches!(
            self,
            RunaName::Window
                | RunaName::Job
                | RunaName::ShResult
                | RunaName::Timer
                | RunaName::Skill
                | RunaName::Failure
        )
    }
}

impl TypingName {
    /// Every name of `typing` Runa reads, with its spelling.
    pub const TYPING_ALL: [(&'static str, TypingName); 7] = [
        ("List", TypingName::List),
        ("Dict", TypingName::Dict),
        ("Tuple", TypingName::Tuple),
        ("Optional", TypingName::Optional),
        ("Union", TypingName::Union),
        ("Literal", TypingName::Literal),
        ("Any", TypingName::Any),
    ];

    /// The name of `typing` a word spells, if Runa reads it.
    pub fn from_name(name: &str) -> Option<TypingName> {
        Self::TYPING_ALL
            .iter()
            .find(|(spelling, _)| *spelling == name)
            .map(|(_, typing_name)| *typing_name)
    }
}

impl ImplicitName {
    /// The implicit names, by spelling.
    pub const IMPLICIT_ALL: [(&'static str, ImplicitName); 4] = [
        ("prompt", ImplicitName::Prompt),
        ("error", ImplicitName::Error),
        ("agent", ImplicitName::Agent),
        ("subject", ImplicitName::Subject),
    ];
    /// The fields `agent` is read by.
    pub const IMPLICIT_AGENT_FIELDS: [&'static str; 2] = ["model", "harness"];

    /// The implicit name a word spells, if it spells one.
    pub fn from_name(name: &str) -> Option<ImplicitName> {
        Self::IMPLICIT_ALL
            .iter()
            .find(|(spelling, _)| *spelling == name)
            .map(|(_, implicit)| *implicit)
    }
}

impl BuiltinName {
    /// Every name a program reads without declaring it, or imports from `runa`, `rollrook` or
    /// `typing`, in the order the outline lists them.
    pub const BUILTIN_NAMES: [BuiltinName; 78] = [
        Self::implicit(
            "prompt",
            &[],
            false,
            true,
            "The words the run was started with: the user's first prompt, the spawn's, or the one given at launch; empty when there were none.",
        ),
        Self::implicit(
            "error",
            &[],
            false,
            false,
            "In a block defer, why its task is ending: a str, empty when it ran out or returned.",
        ),
        Self::implicit(
            "agent",
            &ImplicitName::IMPLICIT_AGENT_FIELDS,
            false,
            false,
            "The agent the program runs in: agent.model and agent.harness.",
        ),
        Self::implicit(
            "subject",
            &[],
            true,
            false,
            "In a handler, what set it off: the path edited, the command run, or the prompt.",
        ),
        Self::runa(
            "Do",
            "Do(text, on=None) -> None",
            "One turn of the agent: hand it a step.",
        ),
        Self::runa(
            "Ask",
            "Ask(question, on=None) -> bool",
            "One turn of the agent: a yes or no question; the reason stays in the trace.",
        ),
        Self::runa(
            "AskText",
            "AskText(question, on=None) -> str",
            "One turn of the agent: a question answered in text.",
        ),
        Self::runa(
            "AskList",
            "AskList(question, on=None) -> list[str]",
            "One turn of the agent: a question answered with a list.",
        ),
        Self::runa(
            "AskChoice",
            "AskChoice(question, options, on=None) -> Literal[...]",
            "One turn of the agent: a question answered with one of the options, asked again otherwise.",
        ),
        Self::runa(
            "AskWindow",
            "AskWindow(question, among=None, on=None) -> Window | None",
            "One turn of the agent: pick a window, None when none fits.",
        ),
        Self::runa(
            "AskWindows",
            "AskWindows(question, among=None, on=None) -> list[Window]",
            "One turn of the agent: pick windows.",
        ),
        Self::runa(
            "Async",
            "Async(task, *args, **kwargs) -> Job[R]",
            "Start a task in a subagent, beside this one.",
        ),
        Self::runa(
            "Wait",
            "Wait(*jobs) -> None",
            "Yield until the jobs end; with none, every job this task started.",
        ),
        Self::runa(
            "Sleep",
            "Sleep(seconds) -> None",
            "Wait at least the seconds, with no turn of the agent; timers due meanwhile still run.",
        ),
        Self::runa(
            "After",
            "After(seconds, task, *args, **kwargs) -> Timer",
            "Run a task once, the seconds from now, in this agent between its turns.",
        ),
        Self::runa(
            "Every",
            "Every(seconds, task, *args, **kwargs) -> Timer",
            "Run a task each time the seconds pass, the first time the seconds from now, until cancelled.",
        ),
        Self::runa(
            "Cancel",
            "Cancel(timer) -> None",
            "Stop a timer; one that has run out or was cancelled is left as it is.",
        ),
        Self::runa(
            "Sh",
            "Sh(command) -> ShResult",
            "Run a command in the project, without the agent, for ten minutes at most.",
        ),
        Self::runa(
            "GetWindows",
            "GetWindows(app) -> list[Window]",
            "The app's windows, front to back.",
        ),
        Self::runa(
            "GetWindow",
            "GetWindow(app, title=None) -> Window | None",
            "The app's frontmost window whose title contains title.",
        ),
        Self::runa(
            "StageWindows",
            "StageWindows() -> list[Window]",
            "The windows RollRook's stage manages, in stage order.",
        ),
        Self::runa(
            "Warn",
            "Warn(text) -> None",
            "Note a warning shown to the user; the run carries on.",
        ),
        Self::runa("Fail", "Fail(text) -> NoReturn", "Raise Failure(text)."),
        Self::runa(
            "Failure",
            "Failure(message)",
            "The base of every failure; caught by except Failure.",
        ),
        Self::runa(
            "Rule",
            "Rule(text) -> None",
            "A rule the agent keeps: session-wide at the top level, while the task runs in a task.",
        ),
        Self::runa(
            "Skill",
            "Skill(path) -> Skill",
            "A skill of the cookbook, by its folder relative to this file; a global's value only.",
        ),
        Self::runa(
            "Start",
            "Start(task) -> None",
            "The entry's task the run starts with.",
        ),
        Self::runa(
            "Defer",
            "Defer(callable, *args) / @Defer",
            "Keep a call, or a block, to run as the task ends, the last kept first.",
        ),
        Self::runa(
            "MaxRounds",
            "MaxRounds(n)",
            "The most rounds a while loop runs, as the first operand of its condition's and.",
        ),
        Self::runa(
            "OnStart",
            "@OnStart(when=None)",
            "A handler run as the program is loaded.",
        ),
        Self::runa(
            "OnEdit",
            "@OnEdit(glob, when=None)",
            "A handler run when the agent edits a file matching the glob.",
        ),
        Self::runa(
            "OnCommand",
            "@OnCommand(glob, when=None)",
            "A handler run when the agent runs a command matching the glob.",
        ),
        Self::runa(
            "OnPrompt",
            "@OnPrompt(glob=None, when=None)",
            "A handler run when the user's prompt arrives.",
        ),
        Self::runa(
            "OnIdle",
            "@OnIdle(when=None)",
            "A handler run when the agent ends a turn with no step waiting.",
        ),
        Self::runa("Window", "", "A window, with .app and .title."),
        Self::runa("Job", "", "A job, Job[R], with .result, .error and .done."),
        Self::runa(
            "ShResult",
            "",
            "What Sh gives, with .ok, .out and .code; true when ok.",
        ),
        Self::runa(
            "Timer",
            "",
            "A timer After or Every set, which Cancel stops.",
        ),
        Self::rollrook(
            "Notify",
            "Notify(title, body=\"\", level=\"info\") -> None",
            "Post a notification in RollRook; level is info, warning or error.",
        ),
        Self::rollrook(
            "AskUser",
            "AskUser(question, choices=None) -> str",
            "Ask the user in RollRook and wait for the answer, one of choices when given.",
        ),
        Self::rollrook(
            "ListEvents",
            "ListEvents(days=1) -> list[dict[str, str]]",
            "The calendars' events from the start of today for days days: id, title, start, end, location, calendar, notes.",
        ),
        Self::rollrook(
            "ListMail",
            "ListMail(query=None, limit=20, unread=False) -> list[dict[str, str]]",
            "The mail, newest first: id, account, from, subject, date, snippet.",
        ),
        Self::rollrook(
            "ReadMail",
            "ReadMail(id) -> dict[str, str]",
            "One message whole: id, account, from, to, cc, subject, date, body.",
        ),
        Self::python("range", "range(stop) / range(start, stop, step=1)"),
        Self::python("len", "len(x) -> int"),
        Self::python("str", "str(x) -> str"),
        Self::python("int", "int(x, base=10) -> int"),
        Self::python("float", "float(x) -> float"),
        Self::python("bool", "bool(x) -> bool"),
        Self::python("list", "list(iterable) -> list"),
        Self::python("dict", "dict(pairs, **kwargs) -> dict"),
        Self::python("tuple", "tuple(iterable) -> tuple"),
        Self::python("enumerate", "enumerate(iterable, start=0)"),
        Self::python("zip", "zip(*iterables, strict=False)"),
        Self::python("min", "min(iterable, default=…) / min(a, b, …)"),
        Self::python("max", "max(iterable, default=…) / max(a, b, …)"),
        Self::python("sum", "sum(iterable, start=0)"),
        Self::python("sorted", "sorted(iterable, reverse=False) -> list"),
        Self::python("reversed", "reversed(sequence)"),
        Self::python("any", "any(iterable) -> bool"),
        Self::python("all", "all(iterable) -> bool"),
        Self::python("abs", "abs(x)"),
        Self::python("round", "round(x, ndigits=None)"),
        Self::python("print", "print(*values, sep=' ') -> None"),
        Self::python("isinstance", "isinstance(x, type) -> bool"),
        Self::python("repr", "repr(x) -> str"),
        Self::python("ValueError", "ValueError(message)"),
        Self::python("TypeError", "TypeError(message)"),
        Self::python("KeyError", "KeyError(key)"),
        Self::python("IndexError", "IndexError(message)"),
        Self::python("ZeroDivisionError", "ZeroDivisionError(message)"),
        Self::typing("List"),
        Self::typing("Dict"),
        Self::typing("Tuple"),
        Self::typing("Optional"),
        Self::typing("Union"),
        Self::typing("Literal"),
        Self::typing("Any"),
    ];

    const fn implicit(
        name: &'static str,
        list_fields: &'static [&'static str],
        is_handler_only: bool,
        is_shadowable: bool,
        summary: &'static str,
    ) -> BuiltinName {
        BuiltinName {
            name,
            origin: "implicit",
            list_fields,
            is_handler_only,
            is_shadowable,
            signature: "",
            summary,
        }
    }

    const fn runa(
        name: &'static str,
        signature: &'static str,
        summary: &'static str,
    ) -> BuiltinName {
        BuiltinName {
            name,
            origin: "runa",
            list_fields: &[],
            is_handler_only: false,
            is_shadowable: false,
            signature,
            summary,
        }
    }

    const fn rollrook(
        name: &'static str,
        signature: &'static str,
        summary: &'static str,
    ) -> BuiltinName {
        BuiltinName {
            origin: "rollrook",
            ..Self::runa(name, signature, summary)
        }
    }

    const fn python(name: &'static str, signature: &'static str) -> BuiltinName {
        BuiltinName {
            name,
            origin: "python",
            list_fields: &[],
            is_handler_only: false,
            is_shadowable: false,
            signature,
            summary: "",
        }
    }

    const fn typing(name: &'static str) -> BuiltinName {
        BuiltinName {
            name,
            origin: "typing",
            list_fields: &[],
            is_handler_only: false,
            is_shadowable: false,
            signature: "",
            summary: "",
        }
    }
}
