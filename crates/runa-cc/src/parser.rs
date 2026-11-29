use crate::ast::{
    Block, Branch, Call, CompareOp, Condition, ElseBranch, Global, Handler, Ident, Import,
    ImportName, Item, LoopLimit, Program, Reference, Rule, StartItem, Statement, StatementKind,
    Task, Value,
};
use crate::cursor::Cursor;
use crate::diagnostic::{Code, Diagnostic};
use crate::lexer::{LogicalLine, Symbol};
use runa_bin::{AskForm, Event, Span};
use std::ops::Range;

/// Parses the statement lines of a program into its syntax tree, reporting every line that does not
/// parse and going on with the next.
pub struct Parser<'a> {
    list_lines: Vec<LogicalLine>,
    list_diagnostics: &'a mut Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    /// The words Runa keeps for itself, which no task, variable or global may be named.
    pub const PARSER_KEYWORDS: [&'static str; 35] = [
        "rule", "on", "task", "start", "let", "do", "ask", "list", "text", "sh", "if", "elif",
        "else", "for", "in", "while", "max", "break", "continue", "run", "stop", "fail", "return",
        "defer", "async", "wait", "not", "and", "or", "is", "empty", "contains", "true", "false",
        "warn",
    ];
    /// The most rounds a `while` may be given.
    pub const PARSER_WHILE_LIMIT: u64 = 10_000;
    /// The events `on` knows, as written.
    pub const PARSER_EVENTS: [(&'static str, Event); 5] = [
        ("start", Event::Start),
        ("edit", Event::Edit),
        ("command", Event::Command),
        ("prompt", Event::Prompt),
        ("idle", Event::Idle),
    ];
    const PARSER_STATEMENTS_NOTE: &'static str = "statements begin with do, let, if, for, while, run, async, wait, break, continue, return, warn, fail or defer";
    const PARSER_TOP_LEVEL_NOTE: &'static str =
        "the top level holds rule, on, task, start, let, import and from";

    /// A parser over a program's statement lines, reporting into a list of diagnostics.
    pub fn new(
        list_lines: Vec<LogicalLine>,
        list_diagnostics: &'a mut Vec<Diagnostic>,
    ) -> Parser<'a> {
        Parser {
            list_lines,
            list_diagnostics,
        }
    }

    /// Whether a word is a keyword.
    pub fn is_keyword(word: &str) -> bool {
        Self::PARSER_KEYWORDS.contains(&word)
    }

    /// Whether a word can name a module or a package: letters, digits and `_`, not starting with a
    /// digit, and not a keyword.
    pub fn is_module_name(word: &str) -> bool {
        let mut list_chars = word.chars();
        list_chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && list_chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
            && !Self::is_keyword(word)
    }

    /// Parse the program.
    pub fn parse(mut self) -> Program {
        let mut list_items = Vec::new();
        let mut index = 0;
        while index < self.list_lines.len() {
            let body_end = self.body_end(index, self.list_lines.len());
            let line = self.list_lines[index].clone();
            if line.indent != 0 {
                self.report(
                    Diagnostic::new(
                        Code::IndentedTopLevel,
                        line.span,
                        "a top-level statement starts at the left margin",
                    )
                    .with_label("indented"),
                );
            }
            let mut cursor = Cursor::new(&line, index + 1..body_end);
            if let Some(item) = self.top_level(&mut cursor) {
                list_items.push(item);
            }
            index = body_end;
        }
        Program { list_items }
    }

    fn top_level(&mut self, cursor: &mut Cursor) -> Option<Item> {
        let keyword = match cursor.word("a statement") {
            Ok(keyword) => keyword,
            Err(diagnostic) => {
                self.report(
                    Diagnostic::new(
                        Code::NotTopLevelStatement,
                        diagnostic.span,
                        "a top-level statement begins with a word",
                    )
                    .with_note(Self::PARSER_TOP_LEVEL_NOTE),
                );
                return None;
            }
        };
        let result = match keyword.name.as_str() {
            "rule" => self.rule_item(cursor).map(Item::Rule),
            "on" => self
                .handler(cursor)
                .map(|handler| Item::Handler(Box::new(handler))),
            "task" => self.task(cursor).map(|task| Item::Task(Box::new(task))),
            "start" => self.start_item(cursor).map(Item::Start),
            "let" => self.global(cursor).map(Item::Global),
            "import" => self.import(cursor, false).map(Item::Import),
            "from" => self.import(cursor, true).map(Item::Import),
            other => Err(Diagnostic::new(
                Code::NotTopLevelStatement,
                keyword.span,
                format!("not a top-level statement: {other}"),
            )
            .with_note(Self::top_level_note(other))),
        };
        match result {
            Ok(item) => Some(item),
            Err(diagnostic) => {
                self.report(diagnostic);
                None
            }
        }
    }

    fn top_level_note(keyword: &str) -> String {
        if Self::is_keyword(keyword) {
            format!("{keyword} goes in the body of a task or a handler")
        } else {
            Self::PARSER_TOP_LEVEL_NOTE.to_string()
        }
    }

    fn rule_item(&mut self, cursor: &mut Cursor) -> Result<Rule, Diagnostic> {
        let text = cursor.text("a quoted text")?;
        cursor.end()?;
        self.no_body(cursor.body());
        Ok(Rule {
            text,
            span: cursor.line_span(),
        })
    }

    fn start_item(&mut self, cursor: &mut Cursor) -> Result<StartItem, Diagnostic> {
        let task = cursor.word("a task's name")?;
        cursor.end()?;
        self.no_body(cursor.body());
        Ok(StartItem {
            task,
            span: cursor.line_span(),
        })
    }

    fn global(&mut self, cursor: &mut Cursor) -> Result<Global, Diagnostic> {
        let name = cursor.word("a name")?;
        cursor.symbol(Symbol::Equals)?;
        let value = if cursor.is_at_symbol(Symbol::OpenBracket) {
            self.list_value(cursor)?
        } else if cursor.is_at_text() {
            Value::Text(cursor.text("a quoted text")?)
        } else {
            let diagnostic = match cursor.peek() {
                Some(token) => Diagnostic::new(
                    Code::ExpectedToken,
                    token.span,
                    format!(
                        "expected a quoted text or a list, found {}",
                        Cursor::describe(token)
                    ),
                ),
                None => cursor.missing("a quoted text or a list"),
            };
            return Err(diagnostic.with_note(
                "a global at the top level is a text or a list; set other values inside a task",
            ));
        };
        cursor.end()?;
        self.no_body(cursor.body());
        Ok(Global {
            name,
            value,
            span: cursor.line_span(),
        })
    }

    /// `import <module> [as <name>]`, or, after `from`, `<module> import <name> [as <name>], ...`.
    fn import(&mut self, cursor: &mut Cursor, is_from: bool) -> Result<Import, Diagnostic> {
        let mut level = 0;
        let mut module_start = None;
        if is_from {
            while let Some(span) = cursor.take_symbol(Symbol::Dot) {
                level += 1;
                module_start.get_or_insert(span);
            }
        }
        let mut list_path = Vec::new();
        if level == 0 || cursor.peek_word().is_some_and(|word| word != "import") {
            loop {
                let name = cursor.word("a module's name")?;
                Self::module_name(&name)?;
                module_start.get_or_insert(name.span);
                list_path.push(name);
                if cursor.take_symbol(Symbol::Dot).is_none() {
                    break;
                }
            }
        }
        let module_span = module_start.map_or(cursor.line_span(), |start| cursor.span_from(start));
        let mut list_names = None;
        let mut alias = None;
        if is_from {
            cursor.expect_word("import")?;
            let mut list_bound = Vec::new();
            loop {
                let name = cursor.word("a name to import")?;
                let alias = Self::alias(cursor)?;
                list_bound.push(ImportName { name, alias });
                if cursor.take_symbol(Symbol::Comma).is_none() {
                    break;
                }
            }
            list_names = Some(list_bound);
        } else {
            alias = Self::alias(cursor)?;
        }
        cursor.end()?;
        self.no_body(cursor.body());
        Ok(Import {
            level,
            list_path,
            list_names,
            alias,
            module_span,
            span: cursor.line_span(),
        })
    }

    /// `as <name>` after what an import binds, if it is there.
    fn alias(cursor: &mut Cursor) -> Result<Option<Ident>, Diagnostic> {
        if cursor.take_word("as").is_none() {
            return Ok(None);
        }
        cursor.word("the name to bind it by").map(Some)
    }

    /// Check that a name in an import's module can name a module.
    fn module_name(name: &Ident) -> Result<(), Diagnostic> {
        if Self::is_module_name(&name.name) {
            return Ok(());
        }
        let diagnostic = Diagnostic::new(
            Code::NotModuleName,
            name.span,
            format!("{} cannot name a module", name.name),
        );
        Err(if Self::is_keyword(&name.name) {
            diagnostic.with_note(format!("{} is a keyword", name.name))
        } else if name.name.contains('-') {
            diagnostic.with_note(format!(
                "a module's name is letters, digits and _; a dependency named with - is imported with _, as {}",
                name.name.replace('-', "_")
            ))
        } else {
            diagnostic.with_note("a module's name is letters, digits and _")
        })
    }

    fn handler(&mut self, cursor: &mut Cursor) -> Result<Handler, Diagnostic> {
        let event_word = cursor.word("an event")?;
        let Some(event) = Self::PARSER_EVENTS
            .iter()
            .find(|(name, _)| *name == event_word.name)
            .map(|(_, event)| *event)
        else {
            self.parse_orphan_body(cursor.body());
            return Err(Diagnostic::new(
                Code::UnknownEvent,
                event_word.span,
                format!("no such event: {}", event_word.name),
            )
            .with_note("the events are start, edit, command, prompt and idle"));
        };
        let pattern = match event {
            Event::Edit | Event::Command => Some(cursor.text("a quoted pattern")?),
            Event::Prompt if cursor.is_at_text() => Some(cursor.text("a quoted text")?),
            Event::Start | Event::Idle if cursor.is_at_text() => {
                let text = cursor.text("a quoted text")?;
                return Err(Diagnostic::new(
                    Code::PatternNotTaken,
                    text.span,
                    format!("on {} takes no pattern", event_word.name),
                ));
            }
            _ => None,
        };
        let condition = if cursor.take_word("if").is_some() {
            Some(self.condition(cursor)?)
        } else {
            None
        };
        cursor.end()?;
        let body = self.required_block(cursor);
        Ok(Handler {
            event,
            event_span: event_word.span,
            pattern,
            condition,
            body,
            span: cursor.line_span(),
            full_span: self.full_span(cursor),
        })
    }

    fn task(&mut self, cursor: &mut Cursor) -> Result<Task, Diagnostic> {
        let header = cursor.word("a task's name").and_then(|name| {
            let list_params = Self::params(cursor)?;
            cursor.end().map(|()| (name, list_params))
        });
        let (name, list_params) = match header {
            Ok(header) => header,
            Err(diagnostic) => {
                self.parse_orphan_body(cursor.body());
                return Err(diagnostic);
            }
        };
        if cursor.body().is_empty() {
            return Err(Self::missing_body(cursor.line_span()));
        }
        let mut task = Task {
            name,
            list_params,
            list_rules: Vec::new(),
            list_tasks: Vec::new(),
            body: Block {
                list_statements: Vec::new(),
            },
            span: cursor.line_span(),
            full_span: self.full_span(cursor),
        };
        task.body = self.block(cursor.body(), Some(&mut task));
        let has_statement_lines = self.level_lines(cursor.body()).any(|index| {
            let word = self.list_lines[index].list_tokens.first().map(|token| &token.kind);
            !matches!(word, Some(crate::lexer::TokenKind::Word(word)) if word == "rule" || word == "task")
        });
        if !has_statement_lines {
            self.report(
                Diagnostic::new(
                    Code::EmptyTask,
                    task.name.span,
                    format!(
                        "task {} has rules and tasks but nothing to do",
                        task.name.name
                    ),
                )
                .with_note("a task needs at least one statement besides its rules and tasks"),
            );
        }
        Ok(task)
    }

    /// The lines at the first level of a body.
    fn level_lines(&self, body: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        let end = body.end;
        let mut index = body.start;
        std::iter::from_fn(move || {
            if index >= end {
                return None;
            }
            let current = index;
            index = self.body_end(current, end);
            Some(current)
        })
    }

    /// The statements of a block, the lines of a body; at the first level of a task, the rules and
    /// tasks among them go to the task.
    fn block(&mut self, body: Range<usize>, mut task: Option<&mut Task>) -> Block {
        let mut list_statements: Vec<Statement> = Vec::new();
        let Some(first) = self.list_lines.get(body.start) else {
            return Block { list_statements };
        };
        let indent = first.indent;
        let list_level: Vec<usize> = self.level_lines(body.clone()).collect();
        for index in list_level {
            let body_end = self.body_end(index, body.end);
            let line = self.list_lines[index].clone();
            if line.indent != indent {
                self.report(
                    Diagnostic::new(
                        Code::InconsistentIndent,
                        line.span,
                        "this line is not indented as the ones before it",
                    )
                    .with_note(format!(
                        "the block's first line is indented by {indent} spaces, this one by {}",
                        line.indent
                    )),
                );
            }
            let mut cursor = Cursor::new(&line, index + 1..body_end);
            let keyword = cursor.peek_word().unwrap_or_default().to_string();
            match (keyword.as_str(), task.as_deref_mut()) {
                ("rule", Some(task)) => {
                    let _ = cursor.word("rule");
                    match self.rule_item(&mut cursor) {
                        Ok(rule) => task.list_rules.push(rule),
                        Err(diagnostic) => self.report(diagnostic),
                    }
                }
                ("task", Some(task)) => {
                    let _ = cursor.word("task");
                    match self.task(&mut cursor) {
                        Ok(inner) => task.list_tasks.push(inner),
                        Err(diagnostic) => self.report(diagnostic),
                    }
                }
                ("elif" | "else", _) => self.branch(&mut list_statements, &mut cursor),
                _ => {
                    if let Some(statement) = self.statement(&mut cursor) {
                        list_statements.push(statement);
                    }
                }
            }
        }
        Block { list_statements }
    }

    /// The body of a block opener, which must not be empty.
    fn required_block(&mut self, cursor: &Cursor) -> Block {
        if cursor.body().is_empty() {
            self.report(Self::missing_body(cursor.line_span()));
        }
        self.block(cursor.body(), None)
    }

    /// Parse a body whose opener did not parse, for the faults inside it, and drop it.
    fn parse_orphan_body(&mut self, body: Range<usize>) {
        if !body.is_empty() {
            let _ = self.block(body, None);
        }
    }

    fn missing_body(opener: Span) -> Diagnostic {
        Diagnostic::new(
            Code::MissingBody,
            opener,
            "this statement needs a body indented under it",
        )
    }

    fn branch(&mut self, list_statements: &mut [Statement], cursor: &mut Cursor) {
        let keyword = match cursor.word("elif or else") {
            Ok(keyword) => keyword,
            Err(diagnostic) => return self.report(diagnostic),
        };
        let is_else = keyword.name == "else";
        let condition = if is_else {
            if let Err(diagnostic) = cursor.end() {
                self.report(diagnostic);
            }
            None
        } else {
            Some(self.header_condition(cursor))
        };
        let body = self.required_block(cursor);
        let open_if = list_statements
            .last_mut()
            .and_then(|statement| match &mut statement.kind {
                StatementKind::If {
                    list_branches,
                    otherwise: otherwise @ None,
                } => Some((list_branches, otherwise)),
                _ => None,
            });
        let Some((list_branches, otherwise)) = open_if else {
            return self.report(
                Diagnostic::new(
                    Code::OrphanBranch,
                    keyword.span,
                    format!("{} follows an if", keyword.name),
                )
                .with_note("an elif or an else goes right after the body of an if or an elif, at its indentation"),
            );
        };
        let span = cursor.line_span();
        match condition {
            Some(condition) => list_branches.push(Branch {
                condition,
                body,
                span,
            }),
            None => *otherwise = Some(ElseBranch { body, span }),
        }
    }

    fn statement(&mut self, cursor: &mut Cursor) -> Option<Statement> {
        let keyword = match cursor.word("a statement") {
            Ok(keyword) => keyword,
            Err(diagnostic) => {
                self.report(
                    Diagnostic::new(
                        Code::NotStatement,
                        diagnostic.span,
                        "a statement begins with a word",
                    )
                    .with_note(Self::PARSER_STATEMENTS_NOTE),
                );
                return None;
            }
        };
        let is_block_opener = matches!(keyword.name.as_str(), "if" | "for" | "while")
            || (keyword.name == "defer" && cursor.is_at_end());
        match self.statement_kind(&keyword, cursor) {
            Ok(kind) => {
                if !is_block_opener {
                    self.no_body(cursor.body());
                }
                Some(Statement {
                    kind,
                    span: cursor.line_span(),
                })
            }
            Err(diagnostic) => {
                self.report(diagnostic);
                if is_block_opener {
                    self.parse_orphan_body(cursor.body());
                }
                None
            }
        }
    }

    fn statement_kind(
        &mut self,
        keyword: &Ident,
        cursor: &mut Cursor,
    ) -> Result<StatementKind, Diagnostic> {
        match keyword.name.as_str() {
            "do" => {
                let text = cursor.text("a quoted text")?;
                cursor.end()?;
                Ok(StatementKind::Do { text })
            }
            "let" => {
                let name = cursor.word("a name")?;
                cursor.symbol(Symbol::Equals)?;
                let value = match self
                    .value(cursor, true)
                    .and_then(|value| cursor.end().map(|()| value))
                {
                    Ok(value) => Some(value),
                    Err(diagnostic) => {
                        self.report(diagnostic);
                        None
                    }
                };
                Ok(StatementKind::Let { name, value })
            }
            "if" => {
                let condition = self.header_condition(cursor);
                let body = self.required_block(cursor);
                Ok(StatementKind::If {
                    list_branches: vec![Branch {
                        condition,
                        body,
                        span: cursor.line_span(),
                    }],
                    otherwise: None,
                })
            }
            "for" => {
                let name = cursor.word("a name")?;
                cursor.expect_word("in")?;
                let iterable = self.value(cursor, false)?;
                cursor.end()?;
                let body = self.required_block(cursor);
                Ok(StatementKind::For {
                    name,
                    iterable,
                    body,
                })
            }
            "while" => {
                let header = self.condition(cursor).and_then(|condition| {
                    let max = if cursor.take_word("max").is_some() {
                        Some(Self::loop_limit(cursor)?)
                    } else {
                        None
                    };
                    cursor.end().map(|()| (condition, max))
                });
                let (condition, max) = match header {
                    Ok(header) => header,
                    Err(diagnostic) => {
                        self.report(diagnostic);
                        (Self::placeholder_condition(cursor), None)
                    }
                };
                let body = self.required_block(cursor);
                Ok(StatementKind::While {
                    condition,
                    max,
                    body,
                })
            }
            "run" => {
                let call = self.call(cursor)?;
                cursor.end()?;
                Ok(StatementKind::Run(call))
            }
            "async" => {
                cursor.expect_word("run")?;
                let call = self.call(cursor)?;
                cursor.end()?;
                Ok(StatementKind::Async(call))
            }
            "wait" => {
                let mut list_names = Vec::new();
                while !cursor.is_at_end() {
                    list_names.push(cursor.word("a name")?);
                }
                Ok(StatementKind::Wait { list_names })
            }
            "break" | "continue" => {
                cursor.end()?;
                Ok(if keyword.name == "break" {
                    StatementKind::Break
                } else {
                    StatementKind::Continue
                })
            }
            "stop" => Err(Diagnostic::new(
                Code::StopRemoved,
                keyword.span,
                "stop is gone: end a task or a handler with return",
            )
            .with_note(
                "return ends the task or handler as it stands; return <value> also gives a value",
            )),
            "warn" => {
                let text = cursor.text("a quoted text")?;
                cursor.end()?;
                Ok(StatementKind::Warn { text })
            }
            "fail" => {
                let reason = cursor.text("a quoted text")?;
                cursor.end()?;
                Ok(StatementKind::Fail { reason })
            }
            "return" => {
                let value = if cursor.is_at_end() {
                    None
                } else {
                    Some(self.value(cursor, false)?)
                };
                cursor.end()?;
                Ok(StatementKind::Return { value })
            }
            "defer" => self.defer(cursor),
            "import" | "from" => Err(Diagnostic::new(
                Code::ImportNotTopLevel,
                keyword.span,
                format!("{} goes at the top level", keyword.name),
            )
            .with_note("a module imports at its top level, for every task and handler in it")),
            "rule" | "task" => Err(Diagnostic::new(
                Code::MisplacedRuleOrTask,
                keyword.span,
                format!(
                    "a {} goes at the top level or at the first level of a task",
                    keyword.name
                ),
            )),
            other => Err(Diagnostic::new(
                Code::NotStatement,
                keyword.span,
                format!("not a statement: {other}"),
            )
            .with_note(Self::statement_note(other))),
        }
    }

    /// The condition of an `if` or `elif` line; when it does not parse, the fault is reported and a
    /// condition that always holds stands in for it, so the body is still checked.
    fn header_condition(&mut self, cursor: &mut Cursor) -> Condition {
        match self
            .condition(cursor)
            .and_then(|condition| cursor.end().map(|()| condition))
        {
            Ok(condition) => condition,
            Err(diagnostic) => {
                self.report(diagnostic);
                Self::placeholder_condition(cursor)
            }
        }
    }

    fn placeholder_condition(cursor: &Cursor) -> Condition {
        Condition::Literal {
            truth: true,
            span: cursor.line_span(),
        }
    }

    fn loop_limit(cursor: &mut Cursor) -> Result<LoopLimit, Diagnostic> {
        let (count, span) = cursor.number("a number")?;
        let limit = u32::try_from(count)
            .ok()
            .filter(|count| (1..=Self::PARSER_WHILE_LIMIT).contains(&u64::from(*count)));
        match limit {
            Some(count) => Ok(LoopLimit { count, span }),
            None => Err(Diagnostic::new(
                Code::LoopLimitOutOfRange,
                span,
                format!(
                    "a loop runs at least once and at most {} times",
                    Self::PARSER_WHILE_LIMIT
                ),
            )),
        }
    }

    fn statement_note(word: &str) -> String {
        match word {
            "on" | "start" => format!("{word} goes at the top level"),
            _ => Self::PARSER_STATEMENTS_NOTE.to_string(),
        }
    }

    fn defer(&mut self, cursor: &mut Cursor) -> Result<StatementKind, Diagnostic> {
        if cursor.is_at_end() {
            let body = self.required_block(cursor);
            return Ok(StatementKind::Defer {
                body,
                is_inline: false,
            });
        }
        let inner = cursor.word("do or run")?;
        if inner.name != "do" && inner.name != "run" {
            return Err(Diagnostic::new(
                Code::DeferOneLiner,
                inner.span,
                "defer runs a do or a run on its line, or the block under it",
            ));
        }
        let kind = self.statement_kind(&inner, cursor)?;
        Ok(StatementKind::Defer {
            body: Block {
                list_statements: vec![Statement {
                    kind,
                    span: inner.span.to(cursor.line_span()),
                }],
            },
            is_inline: true,
        })
    }

    /// A task's parameters: `(<name>, ...)` after its name, or none when there are no parentheses.
    fn params(cursor: &mut Cursor) -> Result<Vec<Ident>, Diagnostic> {
        let mut list_params = Vec::new();
        if cursor.take_symbol(Symbol::OpenParen).is_none() {
            return Ok(list_params);
        }
        if cursor.take_symbol(Symbol::CloseParen).is_some() {
            return Ok(list_params);
        }
        loop {
            list_params.push(cursor.word("a parameter's name")?);
            if cursor.take_symbol(Symbol::CloseParen).is_some() {
                return Ok(list_params);
            }
            cursor.symbol(Symbol::Comma)?;
        }
    }

    /// A call: a task's name, after its module's names when it has them, and `(<value>, ...)` when
    /// it is given arguments.
    fn call(&mut self, cursor: &mut Cursor) -> Result<Call, Diagnostic> {
        let mut list_qualifier = Vec::new();
        let mut task = cursor.word("a task's name")?;
        while cursor.take_symbol(Symbol::Dot).is_some() {
            list_qualifier.push(task);
            task = cursor.word("a task's name")?;
        }
        let start = list_qualifier.first().map_or(task.span, |first| first.span);
        let mut list_args = Vec::new();
        if cursor.take_symbol(Symbol::OpenParen).is_some()
            && cursor.take_symbol(Symbol::CloseParen).is_none()
        {
            loop {
                list_args.push(self.value(cursor, false)?);
                if cursor.take_symbol(Symbol::CloseParen).is_some() {
                    break;
                }
                cursor.symbol(Symbol::Comma)?;
            }
        }
        let span = cursor.span_from(start);
        Ok(Call {
            list_qualifier,
            task,
            list_args,
            span,
        })
    }

    /// A value; `run` and `async run` are one only where `allow_call` says so, as the value of a
    /// `let`.
    fn value(&mut self, cursor: &mut Cursor, allow_call: bool) -> Result<Value, Diagnostic> {
        if cursor.is_at_text() {
            return Ok(Value::Text(cursor.text("a quoted text")?));
        }
        if cursor.is_at_symbol(Symbol::OpenBracket) {
            return self.list_value(cursor);
        }
        let Some(token) = cursor.peek() else {
            return Err(cursor.missing("a value"));
        };
        let Some(word) = cursor.peek_word() else {
            return Err(Diagnostic::new(
                Code::NotValue,
                token.span,
                format!("not a value: {}", Cursor::describe(token)),
            ));
        };
        let start = token.span;
        match word {
            "ask" => {
                cursor.word("ask")?;
                let form = if cursor.take_word("list").is_some() {
                    AskForm::List
                } else if cursor.take_word("text").is_some() {
                    AskForm::Text
                } else {
                    AskForm::Yes
                };
                let question = cursor.text("a quoted question")?;
                Ok(Value::Ask {
                    form,
                    question,
                    span: cursor.span_from(start),
                })
            }
            "sh" => {
                cursor.word("sh")?;
                let command = cursor.text("a quoted command")?;
                Ok(Value::Sh {
                    command,
                    span: cursor.span_from(start),
                })
            }
            "run" | "async" => {
                let is_async = word == "async";
                cursor.word(word)?;
                if is_async {
                    cursor.expect_word("run")?;
                }
                let call = self.call(cursor)?;
                if !allow_call {
                    return Err(Diagnostic::new(
                        Code::CallNotValue,
                        cursor.span_from(start),
                        "run and async run give a value only as the whole of a let",
                    )
                    .with_note("let result = run task(...), then use result"));
                }
                Ok(if is_async {
                    Value::Async(call)
                } else {
                    Value::Run(call)
                })
            }
            other if Self::is_keyword(other) => Err(Diagnostic::new(
                Code::NotValue,
                start,
                format!("not a value: {other}"),
            )),
            _ => {
                let mut list_names = vec![cursor.word("a name")?];
                while cursor.take_symbol(Symbol::Dot).is_some() {
                    list_names.push(cursor.word("a field's name")?);
                }
                let span = cursor.span_from(start);
                Reference::from_names(list_names, span)
                    .map(Value::Ref)
                    .ok_or_else(|| cursor.missing("a name"))
            }
        }
    }

    fn list_value(&mut self, cursor: &mut Cursor) -> Result<Value, Diagnostic> {
        let start = cursor.symbol(Symbol::OpenBracket)?;
        let mut list_items = Vec::new();
        if cursor.take_symbol(Symbol::CloseBracket).is_none() {
            loop {
                list_items.push(cursor.text("a quoted text")?);
                if cursor.take_symbol(Symbol::CloseBracket).is_some() {
                    break;
                }
                cursor.symbol(Symbol::Comma)?;
            }
        }
        Ok(Value::List {
            list_items,
            span: cursor.span_from(start),
        })
    }

    fn condition(&mut self, cursor: &mut Cursor) -> Result<Condition, Diagnostic> {
        let mut list_operands = vec![self.and_condition(cursor)?];
        while cursor.take_word("or").is_some() {
            list_operands.push(self.and_condition(cursor)?);
        }
        Ok(Self::joined(list_operands, true))
    }

    fn and_condition(&mut self, cursor: &mut Cursor) -> Result<Condition, Diagnostic> {
        let mut list_operands = vec![self.not_condition(cursor)?];
        while cursor.take_word("and").is_some() {
            list_operands.push(self.not_condition(cursor)?);
        }
        Ok(Self::joined(list_operands, false))
    }

    fn joined(mut list_operands: Vec<Condition>, is_or: bool) -> Condition {
        if list_operands.len() == 1 {
            if let Some(only) = list_operands.pop() {
                return only;
            }
        }
        let span = list_operands[0]
            .span()
            .to(list_operands[list_operands.len() - 1].span());
        if is_or {
            Condition::Or {
                list_operands,
                span,
            }
        } else {
            Condition::And {
                list_operands,
                span,
            }
        }
    }

    fn not_condition(&mut self, cursor: &mut Cursor) -> Result<Condition, Diagnostic> {
        if let Some(start) = cursor.take_word("not") {
            let operand = self.not_condition(cursor)?;
            let span = start.to(operand.span());
            return Ok(Condition::Not {
                operand: Box::new(operand),
                span,
            });
        }
        self.atom(cursor)
    }

    fn atom(&mut self, cursor: &mut Cursor) -> Result<Condition, Diagnostic> {
        if cursor.take_symbol(Symbol::OpenParen).is_some() {
            let condition = self.condition(cursor)?;
            cursor.symbol(Symbol::CloseParen)?;
            return Ok(condition);
        }
        for (word, truth) in [("true", true), ("false", false)] {
            if let Some(span) = cursor.take_word(word) {
                return Ok(Condition::Literal { truth, span });
            }
        }
        let value = self.value(cursor, false)?;
        if let Value::Ask {
            form: form @ (AskForm::List | AskForm::Text),
            span,
            ..
        } = &value
        {
            let form_word = if *form == AskForm::List {
                "list"
            } else {
                "text"
            };
            return Err(Diagnostic::new(
                Code::AskFormInCondition,
                *span,
                format!("ask {form_word} gives no yes or no; set it with let first"),
            )
            .with_note(format!(
                "let answer = ask {form_word} \"...\", then test the answer"
            )));
        }
        let start = value.span();
        if cursor.take_word("is").is_some() {
            cursor.expect_word("empty")?;
            return Ok(Condition::Empty {
                value,
                span: cursor.span_from(start),
            });
        }
        let op = if cursor.take_symbol(Symbol::EqualsEquals).is_some() {
            Some(CompareOp::Equals)
        } else if cursor.take_symbol(Symbol::NotEquals).is_some() {
            Some(CompareOp::NotEquals)
        } else if cursor.take_word("contains").is_some() {
            Some(CompareOp::Contains)
        } else {
            None
        };
        match op {
            Some(op) => {
                let text = cursor.text("a quoted text")?;
                Ok(Condition::Compare {
                    op,
                    value,
                    text,
                    span: cursor.span_from(start),
                })
            }
            None => Ok(Condition::Value { value }),
        }
    }

    /// Report a body under a statement that takes none.
    fn no_body(&mut self, body: Range<usize>) {
        if let Some(first) = self.list_lines.get(body.start).filter(|_| !body.is_empty()) {
            let span = first.span;
            self.report(
                Diagnostic::new(
                    Code::UnexpectedBody,
                    span,
                    "this line is indented under a statement that takes no body",
                )
                .with_label("indented too far"),
            );
        }
    }

    /// The line after the body of the line at `index`: the first one indented as far as it or less.
    fn body_end(&self, index: usize, end: usize) -> usize {
        let indent = self.list_lines[index].indent;
        let mut body_end = index + 1;
        while body_end < end && self.list_lines[body_end].indent > indent {
            body_end += 1;
        }
        body_end
    }

    /// The statement of a cursor as written, its body included.
    fn full_span(&self, cursor: &Cursor) -> Span {
        let opener = cursor.line_span();
        cursor
            .body()
            .last()
            .and_then(|last| self.list_lines.get(last))
            .map_or(opener, |last| opener.to(last.span))
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        self.list_diagnostics.push(diagnostic);
    }
}
