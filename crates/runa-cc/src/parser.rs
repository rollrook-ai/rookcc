use crate::ast::{
    BinOp, Block, Branch, CmpOp, Comprehension, Def, ExceptClause, Expr, ExprKind, FPart, Global,
    Handler, HandlerEvent, Ident, Import, ImportName, Item, KeywordArg, Param, Program, Rule,
    Start, Stmt, StmtKind, UnOp,
};
use crate::diagnostic::{Code, Diagnostic};
use crate::lexer::{Lexer, RawPart, StrToken, Token, TokenKind};
use crate::source::SourceFile;
use runa_bin::Span;

/// Parses a module's tokens into its syntax tree: Python's grammar, the parts outside Runa's subset
/// refused by name as they are met, every fault reported and the next statement parsed.
pub struct Parser<'a> {
    source: &'a SourceFile,
    list_tokens: Vec<Token>,
    index: usize,
    content_end: usize,
    list_diagnostics: &'a mut Vec<Diagnostic>,
}

/// A statement that failed to parse, already reported.
struct Fault;

impl<'a> Parser<'a> {
    /// Python's keywords, and the built-in values a program never binds.
    pub const PARSER_KEYWORDS: [&'static str; 35] = [
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
        "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return",
        "try", "while", "with", "yield",
    ];
    /// The module names a cookbook's module may not have: Runa's, RollRook's and Python's typing,
    /// which every module imports by these names.
    pub const PARSER_RESERVED_MODULES: [&'static str; 3] = ["runa", "typing", "rollrook"];
    /// The decorators that make a `def` a handler, each with its event.
    pub const PARSER_HANDLER_DECORATORS: [(&'static str, HandlerEvent); 5] = [
        ("OnStart", HandlerEvent::Start),
        ("OnEdit", HandlerEvent::Edit),
        ("OnCommand", HandlerEvent::Command),
        ("OnPrompt", HandlerEvent::Prompt),
        ("OnIdle", HandlerEvent::Idle),
    ];
    const PARSER_AUGMENTED: [(&'static str, Option<BinOp>); 13] = [
        ("+=", Some(BinOp::Add)),
        ("-=", Some(BinOp::Sub)),
        ("*=", Some(BinOp::Mul)),
        ("/=", Some(BinOp::Div)),
        ("//=", Some(BinOp::FloorDiv)),
        ("%=", Some(BinOp::Mod)),
        ("**=", Some(BinOp::Pow)),
        ("@=", None),
        ("&=", None),
        ("|=", None),
        ("^=", None),
        ("<<=", None),
        (">>=", None),
    ];

    /// A parser of a module's tokens.
    pub fn new(
        source: &'a SourceFile,
        list_tokens: Vec<Token>,
        list_diagnostics: &'a mut Vec<Diagnostic>,
    ) -> Parser<'a> {
        Parser {
            source,
            list_tokens,
            index: 0,
            content_end: 0,
            list_diagnostics,
        }
    }

    /// Whether a word is a keyword.
    pub fn is_keyword(word: &str) -> bool {
        Self::PARSER_KEYWORDS.contains(&word)
    }

    /// Whether a word can name a module or a package: letters, digits and `_`, not starting with a
    /// digit, not a keyword, and not `runa`, `rollrook` or `typing`.
    pub fn is_module_name(word: &str) -> bool {
        let mut list_chars = word.chars();
        list_chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && list_chars.all(|character| character.is_ascii_alphanumeric() || character == '_')
            && !Self::is_keyword(word)
            && !Self::PARSER_RESERVED_MODULES.contains(&word)
    }

    /// The event of a decorator's name, if it makes a handler.
    pub fn handler_event(name: &str) -> Option<HandlerEvent> {
        Self::PARSER_HANDLER_DECORATORS
            .iter()
            .find(|(decorator, _)| *decorator == name)
            .map(|(_, event)| *event)
    }

    /// The last name of a callee or decorator: `Rule` of `Rule` and of `R.Rule`.
    pub fn last_name(expr: &Expr) -> Option<&str> {
        match &expr.kind {
            ExprKind::Name { name } => Some(name),
            ExprKind::Attribute { attribute, .. } => Some(&attribute.name),
            _ => None,
        }
    }

    /// Parse the module.
    pub fn parse(mut self) -> Program {
        let mut list_statements = Vec::new();
        while !self.at_end() {
            if self.eat_kind(&TokenKind::Newline) {
                continue;
            }
            if self.check_kind(&TokenKind::Indent) {
                let span = self.span_here();
                self.report(
                    Diagnostic::new(
                        Code::IndentedTopLevel,
                        span,
                        "a top-level statement starts at the left margin",
                    )
                    .with_note("unindent it, or put it under the def it belongs to"),
                );
                self.advance();
                continue;
            }
            if self.eat_kind(&TokenKind::Dedent) {
                continue;
            }
            self.statement(&mut list_statements);
        }
        self.module(list_statements)
    }

    fn module(&mut self, list_statements: Vec<Stmt>) -> Program {
        let mut program = Program::default();
        for (position, statement) in list_statements.into_iter().enumerate() {
            let span = statement.span;
            match statement.kind {
                StmtKind::Import(import) => program.list_items.push(Item::Import(import)),
                StmtKind::Def(def) => self.top_level_def(*def, &mut program),
                StmtKind::Assign {
                    target,
                    annotation,
                    value,
                } => match &target.kind {
                    ExprKind::Name { name } => program.list_items.push(Item::Global(Global {
                        name: Ident {
                            name: name.clone(),
                            span: target.span,
                        },
                        annotation,
                        value,
                        span,
                    })),
                    _ => self.report(
                        Diagnostic::new(
                            Code::NotTopLevelStatement,
                            target.span,
                            "a global is one name",
                        )
                        .with_note("assign each global on its own line: NAME = value"),
                    ),
                },
                StmtKind::Expr { value } => {
                    if let ExprKind::Str { value: text, .. } = &value.kind {
                        if position == 0 {
                            program.docstring = Some(text.clone());
                        } else {
                            self.text_does_nothing(value.span);
                        }
                        continue;
                    }
                    self.top_level_call(value, span, &mut program);
                }
                StmtKind::If { list_branches, .. }
                    if list_branches
                        .first()
                        .is_some_and(|branch| Self::is_main_guard(&branch.condition)) =>
                {
                    self.report(
                        Diagnostic::new(
                            Code::MainGuard,
                            span,
                            "a Runa module runs nothing as it loads",
                        )
                        .with_note("write Start(main) at the top level of the entry module"),
                    );
                }
                StmtKind::Declare { .. } => self.report(
                    Diagnostic::new(
                        Code::NotTopLevelStatement,
                        span,
                        "a global is given its value where it is declared",
                    )
                    .with_note("write NAME: T = value"),
                ),
                _ => self.report(
                    Diagnostic::new(
                        Code::NotTopLevelStatement,
                        span,
                        "this does not belong at the top level of a module",
                    )
                    .with_note("a module declares imports, globals, rules, tasks, handlers and Start; steps go in a def"),
                ),
            }
        }
        program
    }

    fn text_does_nothing(&mut self, span: Span) {
        self.report(
            Diagnostic::new(Code::TextDoesNothing, span, "this text does nothing").with_note(
                "did you mean Do(\"…\")? Only the text opening a module or a def is its docstring",
            ),
        );
    }

    fn top_level_call(&mut self, value: Expr, span: Span, program: &mut Program) {
        if let ExprKind::Call {
            function,
            list_args,
            list_keywords,
        } = &value.kind
        {
            match Self::last_name(function) {
                Some("Rule") if list_args.len() == 1 && list_keywords.is_empty() => {
                    program.list_items.push(Item::Rule(Rule {
                        text: list_args[0].clone(),
                        span,
                    }));
                    return;
                }
                Some("Start") if list_keywords.is_empty() => {
                    match list_args.as_slice() {
                        [
                            Expr {
                                kind: ExprKind::Name { name },
                                span: name_span,
                            },
                        ] => program.list_items.push(Item::Start(Start {
                            task: Ident {
                                name: name.clone(),
                                span: *name_span,
                            },
                            span,
                        })),
                        _ => self.report(
                            Diagnostic::new(
                                Code::UnknownStartTask,
                                value.span,
                                "Start names one top-level task of this module",
                            )
                            .with_note("write Start(main)"),
                        ),
                    }
                    return;
                }
                Some("Rule") => {
                    self.report(
                        Diagnostic::new(Code::ArityMismatch, value.span, "Rule takes one text")
                            .with_note("write Rule(\"…\")"),
                    );
                    return;
                }
                _ => {}
            }
        }
        self.report(
            Diagnostic::new(
                Code::NotTopLevelStatement,
                span,
                "a module runs nothing as it loads",
            )
            .with_note("put the steps in a def, and name the entry's task with Start(main)"),
        );
    }

    fn top_level_def(&mut self, mut def: Def, program: &mut Program) {
        let Some(decorator) = def.list_decorators.first().cloned() else {
            program.list_items.push(Item::Task(Box::new(def)));
            return;
        };
        let (callee, list_args, list_keywords) = match &decorator.kind {
            ExprKind::Call {
                function,
                list_args,
                list_keywords,
            } => (function.as_ref(), list_args.clone(), list_keywords.clone()),
            _ => (&decorator, Vec::new(), Vec::new()),
        };
        let event = Self::last_name(callee).and_then(Self::handler_event);
        let Some(event) = event else {
            let name = Self::last_name(callee).unwrap_or("this");
            let note = if name == "Defer" {
                "a @Defer block belongs inside a task"
            } else {
                "a def at the top level is a task, or a handler decorated @OnStart, @OnEdit, @OnCommand, @OnPrompt or @OnIdle"
            };
            self.report(
                Diagnostic::new(
                    Code::NotInRuna,
                    decorator.span,
                    format!("{name} is not a decorator Runa knows here"),
                )
                .with_note(note),
            );
            return;
        };
        if def.list_decorators.len() > 1 {
            self.report(
                Diagnostic::new(
                    Code::NotInRuna,
                    def.list_decorators[1].span,
                    "a handler has one decorator",
                )
                .with_note("write one handler per event"),
            );
        }
        let mut pattern = None;
        let mut list_rest = list_args.into_iter();
        if let Some(first) = list_rest.next() {
            pattern = Some(first);
        }
        for extra in list_rest {
            self.report(Diagnostic::new(
                Code::ArityMismatch,
                extra.span,
                "a handler's decorator takes one pattern",
            ));
        }
        let mut condition = None;
        for keyword in list_keywords {
            if keyword.name.name == "when" {
                condition = Some(keyword.value);
            } else {
                self.report(
                    Diagnostic::new(
                        Code::ArityMismatch,
                        keyword.name.span,
                        format!("a handler's decorator takes no {}=", keyword.name.name),
                    )
                    .with_note("it takes its pattern and when="),
                );
            }
        }
        let decorator_span = decorator.span;
        def.list_decorators.clear();
        program.list_items.push(Item::Handler(Box::new(Handler {
            event,
            pattern,
            condition,
            decorator_span,
            def,
        })));
    }

    fn is_main_guard(condition: &Expr) -> bool {
        let mut is_main = false;
        condition.visit(&mut |expr| {
            if expr.as_name() == Some("__name__") {
                is_main = true;
            }
        });
        is_main
    }

    fn peek(&self) -> &TokenKind {
        self.list_tokens
            .get(self.index)
            .map_or(&TokenKind::End, |token| &token.kind)
    }

    fn peek_at(&self, offset: usize) -> &TokenKind {
        self.list_tokens
            .get(self.index + offset)
            .map_or(&TokenKind::End, |token| &token.kind)
    }

    fn at_end(&self) -> bool {
        matches!(self.peek(), TokenKind::End)
    }

    fn advance(&mut self) -> Option<Token> {
        let token = self.list_tokens.get(self.index).cloned();
        if let Some(token) = &token {
            if !self.at_end() {
                self.index += 1;
            }
            let is_layout = matches!(
                token.kind,
                TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent | TokenKind::End
            );
            if !is_layout {
                self.content_end = token.end;
            }
        }
        token
    }

    fn start(&self) -> usize {
        self.list_tokens
            .get(self.index)
            .map_or(self.source.text().len(), |token| token.start)
    }

    fn previous_end(&self) -> usize {
        self.index
            .checked_sub(1)
            .and_then(|index| self.list_tokens.get(index))
            .map_or(0, |token| token.end)
    }

    fn span(&self, start: usize, end: usize) -> Span {
        self.source.span(start..end.max(start))
    }

    fn span_from(&self, start: usize) -> Span {
        self.span(start, self.previous_end())
    }

    fn span_here(&self) -> Span {
        let token = self.list_tokens.get(self.index);
        match token {
            Some(token) => self.span(token.start, token.end),
            None => self.span(self.source.text().len(), self.source.text().len()),
        }
    }

    fn report(&mut self, diagnostic: Diagnostic) {
        self.list_diagnostics.push(diagnostic);
    }

    fn check_op(&self, operator: &str) -> bool {
        matches!(self.peek(), TokenKind::Op(found) if *found == operator)
    }

    fn check_word(&self, word: &str) -> bool {
        matches!(self.peek(), TokenKind::Name(found) if found == word)
    }

    fn check_kind(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(self.peek()) == std::mem::discriminant(kind)
    }

    fn eat_op(&mut self, operator: &str) -> bool {
        let is_there = self.check_op(operator);
        if is_there {
            self.advance();
        }
        is_there
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let is_there = self.check_word(word);
        if is_there {
            self.advance();
        }
        is_there
    }

    fn eat_kind(&mut self, kind: &TokenKind) -> bool {
        let is_there = self.check_kind(kind);
        if is_there {
            self.advance();
        }
        is_there
    }

    fn describe(kind: &TokenKind) -> String {
        match kind {
            TokenKind::Name(name) => name.clone(),
            TokenKind::Int(_) | TokenKind::Float(_) => "a number".to_string(),
            TokenKind::Str(_) => "a text".to_string(),
            TokenKind::Op(operator) => (*operator).to_string(),
            TokenKind::Newline => "the end of the line".to_string(),
            TokenKind::Indent => "an indented line".to_string(),
            TokenKind::Dedent => "the end of the block".to_string(),
            TokenKind::End => "the end of the file".to_string(),
        }
    }

    fn expect_op(&mut self, operator: &str) -> Result<(), Fault> {
        if self.eat_op(operator) {
            return Ok(());
        }
        let found = Self::describe(self.peek());
        let span = self.span_here();
        self.report(Diagnostic::new(
            Code::ExpectedToken,
            span,
            format!("expected {operator} here, found {found}"),
        ));
        Err(Fault)
    }

    fn expect_name(&mut self, what: &str) -> Result<Ident, Fault> {
        if let TokenKind::Name(name) = self.peek().clone() {
            if !Self::is_keyword(&name) {
                let span = self.span_here();
                self.advance();
                return Ok(Ident { name, span });
            }
        }
        let found = Self::describe(self.peek());
        let span = self.span_here();
        self.report(Diagnostic::new(
            Code::ExpectedToken,
            span,
            format!("expected {what} here, found {found}"),
        ));
        Err(Fault)
    }

    /// Skip the rest of a logical line, and a block under it.
    fn synchronize(&mut self) {
        while !self.at_end() && !self.check_kind(&TokenKind::Newline) {
            self.advance();
        }
        self.eat_kind(&TokenKind::Newline);
        if self.check_kind(&TokenKind::Indent) {
            self.skip_block();
        }
    }

    fn skip_block(&mut self) {
        if !self.eat_kind(&TokenKind::Indent) {
            return;
        }
        let mut depth = 1;
        while depth > 0 && !self.at_end() {
            match self.peek() {
                TokenKind::Indent => depth += 1,
                TokenKind::Dedent => depth -= 1,
                _ => {}
            }
            self.advance();
        }
    }

    fn end_of_line(&mut self) {
        if self.eat_kind(&TokenKind::Newline) || self.at_end() {
            return;
        }
        if self.check_kind(&TokenKind::Dedent) || self.check_kind(&TokenKind::Indent) {
            return;
        }
        let span = self.span_here();
        self.report(
            Diagnostic::new(
                Code::TrailingToken,
                span,
                "the statement has ended, but the line goes on",
            )
            .with_label("unexpected here"),
        );
        self.synchronize();
    }

    /// Parse one statement, or the simple statements of one line, into a list.
    fn statement(&mut self, list_statements: &mut Vec<Stmt>) {
        let start = self.start();
        let result = match self.peek().clone() {
            TokenKind::Op("@") => self.decorated(start).map(|statement| vec![statement]),
            TokenKind::Name(word) => match word.as_str() {
                "if" => self.if_statement(start).map(|statement| vec![statement]),
                "while" => self.while_statement(start).map(|statement| vec![statement]),
                "for" => self.for_statement(start).map(|statement| vec![statement]),
                "try" => self.try_statement(start).map(|statement| vec![statement]),
                "def" => self
                    .def(start, Vec::new())
                    .map(|def| vec![self.def_statement(def)]),
                "class" => self.refuse_block(
                    start,
                    Code::NotSupported,
                    "Runa has no classes",
                    "use a dict, or a tuple",
                ),
                "with" => self.refuse_block(
                    start,
                    Code::NotSupported,
                    "Runa has no with",
                    "use try … finally, or Defer",
                ),
                "async" => self.refuse_block(
                    start,
                    Code::AsyncSyntax,
                    "Runa has no async def, async for or async with",
                    "a job is a separate agent: Async(task, …), then Wait(job)",
                ),
                "elif" | "else" | "except" | "finally" => {
                    let span = self.span_here();
                    let opener = if word == "elif" || word == "else" {
                        "if"
                    } else {
                        "try"
                    };
                    self.report(
                        Diagnostic::new(
                            Code::OrphanBranch,
                            span,
                            format!("{word} with no {opener} before it"),
                        )
                        .with_note(format!(
                            "{word} follows the body of an {opener} at the same indentation"
                        )),
                    );
                    self.synchronize();
                    Err(Fault)
                }
                "match" if self.is_match_statement() => self.refuse_block(
                    start,
                    Code::NotSupported,
                    "Runa has no match",
                    "write if … elif … else",
                ),
                _ => self.simple_statements(),
            },
            _ => self.simple_statements(),
        };
        if let Ok(list_parsed) = result {
            list_statements.extend(list_parsed);
        }
    }

    fn def_statement(&self, def: Def) -> Stmt {
        let span = def.span;
        Stmt {
            kind: StmtKind::Def(Box::new(def)),
            span,
        }
    }

    fn is_match_statement(&self) -> bool {
        let is_operand = !matches!(
            self.peek_at(1),
            TokenKind::Op(
                "=" | "."
                    | "("
                    | "["
                    | ","
                    | ")"
                    | ":"
                    | "+="
                    | "-="
                    | "*="
                    | "/="
                    | "+"
                    | "-"
                    | "*"
                    | "/"
                    | "=="
                    | "!="
            ) | TokenKind::Newline
                | TokenKind::End
        );
        if !is_operand {
            return false;
        }
        let mut offset = 1;
        loop {
            match self.peek_at(offset) {
                TokenKind::Newline | TokenKind::End => {
                    return matches!(self.peek_at(offset - 1), TokenKind::Op(":"));
                }
                _ => offset += 1,
            }
        }
    }

    fn refuse_block(
        &mut self,
        start: usize,
        code: Code,
        message: &str,
        note: &str,
    ) -> Result<Vec<Stmt>, Fault> {
        while !self.at_end() && !self.check_kind(&TokenKind::Newline) {
            self.advance();
        }
        let span = self.span_from(start);
        self.report(Diagnostic::new(code, span, message).with_note(note));
        self.synchronize();
        Err(Fault)
    }

    fn decorated(&mut self, start: usize) -> Result<Stmt, Fault> {
        let mut list_decorators = Vec::new();
        while self.eat_op("@") {
            let decorator = self.expression();
            list_decorators.push(decorator);
            if !self.eat_kind(&TokenKind::Newline) {
                let span = self.span_here();
                self.report(Diagnostic::new(
                    Code::ExpectedToken,
                    span,
                    "a decorator stands on its own line",
                ));
                self.synchronize();
                return Err(Fault);
            }
        }
        if self.check_word("def") {
            let def = self.def(start, list_decorators)?;
            return Ok(self.def_statement(def));
        }
        if self.check_word("class") {
            self.refuse_block(
                start,
                Code::NotSupported,
                "Runa has no classes",
                "use a dict, or a tuple",
            )?;
        }
        if self.check_word("async") {
            self.refuse_block(
                start,
                Code::AsyncSyntax,
                "Runa has no async def",
                "a job is a separate agent: Async(task, …), then Wait(job)",
            )?;
        }
        let span = self.span_here();
        self.report(Diagnostic::new(
            Code::ExpectedToken,
            span,
            "a decorator is followed by a def",
        ));
        self.synchronize();
        Err(Fault)
    }

    fn def(&mut self, start: usize, list_decorators: Vec<Expr>) -> Result<Def, Fault> {
        let def_start = self.start();
        self.advance();
        let name = match self.expect_name("the task's name") {
            Ok(name) => name,
            Err(fault) => {
                self.synchronize();
                return Err(fault);
            }
        };
        if self.expect_op("(").is_err() {
            self.synchronize();
            return Err(Fault);
        }
        let list_params = self.params();
        let returns = if self.eat_op("->") {
            Some(self.expression())
        } else {
            None
        };
        if self.expect_op(":").is_err() {
            self.synchronize();
            return Err(Fault);
        }
        let span = self.span_from(def_start);
        let mut list_body = self.block();
        let docstring = Self::take_docstring(&mut list_body);
        let full_span = self.span(start, self.content_end);
        Ok(Def {
            name,
            list_decorators,
            list_params,
            returns,
            docstring,
            list_body,
            span,
            full_span,
        })
    }

    fn take_docstring(list_body: &mut Vec<Stmt>) -> Option<String> {
        let first = list_body.first()?;
        let StmtKind::Expr { value } = &first.kind else {
            return None;
        };
        let text = value.as_str()?.to_string();
        list_body.remove(0);
        Some(text)
    }

    fn params(&mut self) -> Vec<Param> {
        let mut list_params = Vec::new();
        while !self.check_op(")") && !self.at_end() && !self.check_kind(&TokenKind::Newline) {
            let start = self.start();
            if self.check_op("*") || self.check_op("**") || self.check_op("/") {
                let marker = Self::describe(self.peek());
                self.advance();
                if matches!(self.peek(), TokenKind::Name(_)) {
                    self.advance();
                }
                if self.eat_op(":") {
                    self.expression();
                }
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(
                        Code::ParameterForm,
                        span,
                        format!("Runa has no {marker} parameters"),
                    )
                    .with_note("a task takes named parameters, each with an optional default"),
                );
            } else {
                let Ok(name) = self.expect_name("a parameter's name") else {
                    while !self.check_op(")") && !self.check_op(",") && !self.at_end() {
                        if self.check_kind(&TokenKind::Newline) {
                            break;
                        }
                        self.advance();
                    }
                    if !self.eat_op(",") {
                        break;
                    }
                    continue;
                };
                let annotation = if self.eat_op(":") {
                    Some(self.expression())
                } else {
                    None
                };
                let default = if self.eat_op("=") {
                    Some(self.expression())
                } else {
                    None
                };
                list_params.push(Param {
                    name,
                    annotation,
                    default,
                });
            }
            if !self.eat_op(",") {
                break;
            }
        }
        if self.expect_op(")").is_err() {
            while !self.check_op(":") && !self.at_end() && !self.check_kind(&TokenKind::Newline) {
                self.advance();
            }
        }
        list_params
    }

    /// A block after a `:`: the simple statements on the same line, or the indented lines under it.
    fn block(&mut self) -> Vec<Stmt> {
        let mut list_body = Vec::new();
        if !self.check_kind(&TokenKind::Newline) {
            if let Ok(list_parsed) = self.simple_statements() {
                list_body.extend(list_parsed);
            }
            return list_body;
        }
        let newline_at = self.start();
        self.advance();
        if !self.eat_kind(&TokenKind::Indent) {
            let span = self.span(newline_at, newline_at);
            self.report(
                Diagnostic::new(
                    Code::MissingBody,
                    span,
                    "a block is opened here but has no body",
                )
                .with_note("indent its body under it; write pass for an empty one"),
            );
            return list_body;
        }
        while !self.at_end() && !self.check_kind(&TokenKind::Dedent) {
            if self.eat_kind(&TokenKind::Newline) {
                continue;
            }
            if self.check_kind(&TokenKind::Indent) {
                let span = self.span_here();
                self.report(
                    Diagnostic::new(
                        Code::UnexpectedBody,
                        span,
                        "this line is indented as if under a block, but nothing above opens one",
                    )
                    .with_note("indent it as the lines before it"),
                );
                self.advance();
                continue;
            }
            self.statement(&mut list_body);
        }
        self.eat_kind(&TokenKind::Dedent);
        list_body
    }

    fn simple_statements(&mut self) -> Result<Vec<Stmt>, Fault> {
        let mut list_statements = Vec::new();
        loop {
            let start = self.start();
            match self.simple_statement(start) {
                Ok(Some(statement)) => list_statements.push(statement),
                Ok(None) => {}
                Err(fault) => {
                    self.synchronize();
                    return if list_statements.is_empty() {
                        Err(fault)
                    } else {
                        Ok(list_statements)
                    };
                }
            }
            if self.check_op(";") {
                let span = self.span_here();
                self.report(
                    Diagnostic::new(Code::NotInRuna, span, "one statement a line")
                        .with_note("put the next statement on a line of its own"),
                );
                self.advance();
                if self.check_kind(&TokenKind::Newline) || self.at_end() {
                    break;
                }
                continue;
            }
            break;
        }
        self.end_of_line();
        Ok(list_statements)
    }

    fn simple_statement(&mut self, start: usize) -> Result<Option<Stmt>, Fault> {
        let word = match self.peek() {
            TokenKind::Name(word) => word.clone(),
            _ => String::new(),
        };
        let kind = match word.as_str() {
            "pass" => {
                self.advance();
                StmtKind::Pass
            }
            "break" => {
                self.advance();
                StmtKind::Break
            }
            "continue" => {
                self.advance();
                StmtKind::Continue
            }
            "return" => {
                self.advance();
                let value = if self.is_expression_start() {
                    Some(self.tuple_expression())
                } else {
                    None
                };
                StmtKind::Return { value }
            }
            "raise" => {
                self.advance();
                let mut value = None;
                let mut cause = None;
                if self.is_expression_start() {
                    value = Some(self.expression());
                    if self.eat_word("from") {
                        cause = Some(self.expression());
                    }
                }
                StmtKind::Raise { value, cause }
            }
            "import" | "from" => StmtKind::Import(self.import(start)?),
            "global" | "nonlocal" => {
                self.skip_line();
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(Code::NotSupported, span, format!("Runa has no {word}"))
                        .with_note(
                            "globals are constants; pass values to tasks and return results",
                        ),
                );
                return Ok(None);
            }
            "del" => {
                self.skip_line();
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(Code::NotSupported, span, "Runa has no del")
                        .with_note("take a key out of a dict with d.pop(key), an item of a list with items.pop(index)"),
                );
                return Ok(None);
            }
            "assert" => {
                self.skip_line();
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(Code::NotSupported, span, "Runa has no assert")
                        .with_note("write if not …: Fail(\"…\")"),
                );
                return Ok(None);
            }
            _ => return self.expression_statement(start).map(Some),
        };
        Ok(Some(Stmt {
            kind,
            span: self.span_from(start),
        }))
    }

    fn skip_line(&mut self) {
        while !self.at_end() && !self.check_kind(&TokenKind::Newline) && !self.check_op(";") {
            self.advance();
        }
    }

    fn is_expression_start(&self) -> bool {
        !matches!(
            self.peek(),
            TokenKind::Newline
                | TokenKind::End
                | TokenKind::Dedent
                | TokenKind::Indent
                | TokenKind::Op(";" | ")" | "]" | "}" | "=" | ":")
        )
    }

    fn expression_statement(&mut self, start: usize) -> Result<Stmt, Fault> {
        if !self.is_expression_start() {
            let found = Self::describe(self.peek());
            let span = self.span_here();
            self.report(Diagnostic::new(
                Code::NotValue,
                span,
                format!("expected a statement here, found {found}"),
            ));
            return Err(Fault);
        }
        let first = self.tuple_expression();
        if self.check_op(":") {
            self.advance();
            let annotation = self.expression();
            if self.eat_op("=") {
                let value = self.tuple_expression();
                return Ok(Stmt {
                    kind: StmtKind::Assign {
                        target: first,
                        annotation: Some(annotation),
                        value,
                    },
                    span: self.span_from(start),
                });
            }
            return Ok(Stmt {
                kind: StmtKind::Declare {
                    target: first,
                    annotation,
                },
                span: self.span_from(start),
            });
        }
        if self.check_op("=") {
            let mut list_targets = vec![first];
            let mut value = None;
            while self.eat_op("=") {
                let next = self.tuple_expression();
                if let Some(previous) = value.replace(next) {
                    list_targets.push(previous);
                }
            }
            let value = value.unwrap_or(Expr {
                kind: ExprKind::Error,
                span: self.span_here(),
            });
            if list_targets.len() > 1 {
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(Code::AssignmentForm, span, "Runa has no chained assignment")
                        .with_note("assign each name on its own line"),
                );
            }
            let target = list_targets.remove(0);
            return Ok(Stmt {
                kind: StmtKind::Assign {
                    target,
                    annotation: None,
                    value,
                },
                span: self.span_from(start),
            });
        }
        for (operator, op) in Self::PARSER_AUGMENTED {
            if self.check_op(operator) {
                let operator_span = self.span_here();
                self.advance();
                let value = self.tuple_expression();
                let Some(op) = op else {
                    self.report(
                        Diagnostic::new(
                            Code::NotYetSupported,
                            operator_span,
                            format!("Runa has no {operator}"),
                        )
                        .with_note("Runa has no bitwise operators yet"),
                    );
                    return Err(Fault);
                };
                return Ok(Stmt {
                    kind: StmtKind::AugAssign {
                        target: first,
                        op,
                        value,
                    },
                    span: self.span_from(start),
                });
            }
        }
        Ok(Stmt {
            kind: StmtKind::Expr { value: first },
            span: self.span_from(start),
        })
    }

    fn import(&mut self, start: usize) -> Result<Import, Fault> {
        let is_from = self.check_word("from");
        self.advance();
        let module_start = self.start();
        let mut level = 0;
        while self.check_op(".") || self.check_op("...") {
            level += if self.check_op("...") { 3 } else { 1 };
            self.advance();
        }
        let mut list_path = Vec::new();
        if !(is_from && level > 0 && self.check_word("import")) {
            list_path.push(self.module_name()?);
            while self.eat_op(".") {
                list_path.push(self.module_name()?);
            }
        }
        let module_span = self.span_from(module_start);
        if !is_from {
            let alias = if self.eat_word("as") {
                Some(self.expect_name("a name")?)
            } else {
                None
            };
            if self.check_op(",") {
                let span = self.span_here();
                self.report(
                    Diagnostic::new(Code::NotInRuna, span, "one module an import")
                        .with_note("import each module on its own line"),
                );
                return Err(Fault);
            }
            return Ok(Import {
                level,
                list_path,
                module_span,
                alias,
                list_names: None,
                span: self.span_from(start),
            });
        }
        if !self.eat_word("import") {
            let span = self.span_here();
            self.report(Diagnostic::new(
                Code::ExpectedToken,
                span,
                "expected import after the module's name",
            ));
            return Err(Fault);
        }
        let is_parenthesised = self.eat_op("(");
        let mut list_names = Vec::new();
        if self.check_op("*") {
            let span = self.span_here();
            self.advance();
            self.report(
                Diagnostic::new(Code::NotInRuna, span, "Runa has no import *")
                    .with_note("name what you use: from runa import Do, Ask"),
            );
        } else {
            loop {
                let name = self.expect_name("a name to import")?;
                let alias = if self.eat_word("as") {
                    Some(self.expect_name("a name")?)
                } else {
                    None
                };
                list_names.push(ImportName { name, alias });
                if !self.eat_op(",") {
                    break;
                }
                if is_parenthesised && self.check_op(")") {
                    break;
                }
            }
        }
        if is_parenthesised {
            self.expect_op(")")?;
        }
        Ok(Import {
            level,
            list_path,
            module_span,
            alias: None,
            list_names: Some(list_names),
            span: self.span_from(start),
        })
    }

    fn module_name(&mut self) -> Result<Ident, Fault> {
        if let TokenKind::Name(name) = self.peek().clone() {
            let span = self.span_here();
            self.advance();
            if !Self::is_module_name(&name) {
                let note = if Self::PARSER_RESERVED_MODULES.contains(&name.as_str()) {
                    format!("{name} is Runa's own; import it whole, not from a package")
                } else {
                    "a module's name is letters, digits and _, not a keyword".to_string()
                };
                if !Self::PARSER_RESERVED_MODULES.contains(&name.as_str()) {
                    self.report(
                        Diagnostic::new(
                            Code::NotModuleName,
                            span,
                            format!("{name} cannot name a module"),
                        )
                        .with_note(note),
                    );
                }
            }
            return Ok(Ident { name, span });
        }
        self.expect_name("a module's name")
    }

    fn if_statement(&mut self, start: usize) -> Result<Stmt, Fault> {
        self.advance();
        let condition = self.named_expression();
        self.expect_colon()?;
        let span = self.span_from(start);
        let list_body = self.block();
        let mut list_branches = vec![Branch {
            condition,
            list_body,
            span,
        }];
        let mut otherwise = None;
        loop {
            let branch_start = self.start();
            if self.eat_word("elif") {
                let condition = self.named_expression();
                self.expect_colon()?;
                let span = self.span_from(branch_start);
                let list_body = self.block();
                list_branches.push(Branch {
                    condition,
                    list_body,
                    span,
                });
                continue;
            }
            if self.eat_word("else") {
                self.expect_colon()?;
                let span = self.span_from(branch_start);
                let list_body = self.block();
                otherwise = Some(Block { list_body, span });
            }
            break;
        }
        Ok(Stmt {
            kind: StmtKind::If {
                list_branches,
                otherwise,
            },
            span,
        })
    }

    fn expect_colon(&mut self) -> Result<(), Fault> {
        if self.expect_op(":").is_err() {
            self.synchronize();
            return Err(Fault);
        }
        Ok(())
    }

    fn loop_else(&mut self) {
        let start = self.start();
        if self.eat_word("else") {
            if self.expect_colon().is_err() {
                return;
            }
            let span = self.span_from(start);
            self.block();
            self.report(
                Diagnostic::new(Code::LoopElse, span, "Runa has no else on a loop")
                    .with_note("keep a flag, or test after the loop"),
            );
        }
    }

    fn while_statement(&mut self, start: usize) -> Result<Stmt, Fault> {
        self.advance();
        let condition = self.named_expression();
        self.expect_colon()?;
        let span = self.span_from(start);
        let list_body = self.block();
        self.loop_else();
        Ok(Stmt {
            kind: StmtKind::While {
                condition,
                list_body,
            },
            span,
        })
    }

    fn for_statement(&mut self, start: usize) -> Result<Stmt, Fault> {
        self.advance();
        let target = self.target_list();
        if !self.eat_word("in") {
            let span = self.span_here();
            self.report(Diagnostic::new(
                Code::ExpectedToken,
                span,
                "expected in after the for loop's target",
            ));
            self.synchronize();
            return Err(Fault);
        }
        let iterable = self.tuple_expression();
        self.expect_colon()?;
        let span = self.span_from(start);
        let list_body = self.block();
        self.loop_else();
        Ok(Stmt {
            kind: StmtKind::For {
                target,
                iterable,
                list_body,
            },
            span,
        })
    }

    /// The targets of a `for`, before its `in`: names, items and tuples of them.
    fn target_list(&mut self) -> Expr {
        let start = self.start();
        let first = self.bitwise_or();
        if !self.check_op(",") {
            return first;
        }
        let mut list_items = vec![first];
        while self.eat_op(",") {
            if self.check_word("in") {
                break;
            }
            list_items.push(self.bitwise_or());
        }
        Expr {
            kind: ExprKind::Tuple { list_items },
            span: self.span_from(start),
        }
    }

    fn try_statement(&mut self, start: usize) -> Result<Stmt, Fault> {
        self.advance();
        self.expect_colon()?;
        let span = self.span_from(start);
        let list_body = self.block();
        let mut list_handlers = Vec::new();
        let mut otherwise = None;
        let mut finally = None;
        loop {
            let clause_start = self.start();
            if !self.eat_word("except") {
                break;
            }
            if self.check_op("*") {
                let star = self.span_here();
                self.advance();
                self.report(
                    Diagnostic::new(Code::NotSupported, star, "Runa has no except*")
                        .with_note("catch Failure, or the kind you expect"),
                );
            }
            let mut kinds = None;
            let mut name = None;
            if !self.check_op(":") {
                kinds = Some(self.expression());
                if self.eat_word("as") {
                    name = self.expect_name("a name").ok();
                }
            }
            self.expect_colon()?;
            let span = self.span_from(clause_start);
            let list_clause = self.block();
            list_handlers.push(ExceptClause {
                kinds,
                name,
                list_body: list_clause,
                span,
            });
        }
        let else_start = self.start();
        if self.eat_word("else") {
            self.expect_colon()?;
            let span = self.span_from(else_start);
            otherwise = Some(Block {
                list_body: self.block(),
                span,
            });
        }
        let finally_start = self.start();
        if self.eat_word("finally") {
            self.expect_colon()?;
            let span = self.span_from(finally_start);
            finally = Some(Block {
                list_body: self.block(),
                span,
            });
        }
        if list_handlers.is_empty() && finally.is_none() {
            self.report(
                Diagnostic::new(
                    Code::ExpectedToken,
                    span,
                    "a try needs an except or a finally",
                )
                .with_note("add except Failure as failure: or finally:"),
            );
        }
        Ok(Stmt {
            kind: StmtKind::Try {
                list_body,
                list_handlers,
                otherwise,
                finally,
            },
            span,
        })
    }

    /// An expression list: one expression, or a tuple of several without parentheses.
    fn tuple_expression(&mut self) -> Expr {
        let start = self.start();
        let first = self.star_or_expression();
        if !self.check_op(",") {
            return first;
        }
        let mut list_items = vec![first];
        while self.eat_op(",") {
            if !self.is_expression_start() {
                break;
            }
            list_items.push(self.star_or_expression());
        }
        Expr {
            kind: ExprKind::Tuple { list_items },
            span: self.span_from(start),
        }
    }

    fn star_or_expression(&mut self) -> Expr {
        if self.check_op("*") {
            let start = self.start();
            self.advance();
            self.bitwise_or();
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(Code::AssignmentForm, span, "Runa has no starred values")
                    .with_note("index or slice the sequence: first, rest = items[0], items[1:]"),
            );
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        self.named_expression()
    }

    /// An expression where `:=` could stand, which Runa refuses.
    fn named_expression(&mut self) -> Expr {
        let start = self.start();
        let expr = self.expression();
        if self.check_op(":=") {
            self.advance();
            self.expression();
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(Code::AssignmentForm, span, "Runa has no :=")
                    .with_note("assign the value on the line before"),
            );
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        expr
    }

    /// An expression: a conditional expression, or a `lambda`, refused.
    pub fn expression(&mut self) -> Expr {
        let start = self.start();
        if self.check_word("lambda") {
            self.advance();
            while !self.check_op(":") && !self.at_end() && !self.check_kind(&TokenKind::Newline) {
                self.advance();
            }
            self.eat_op(":");
            self.expression();
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(Code::NotSupported, span, "Runa has no lambda")
                    .with_note("Runa has no function values; sort tuples, or write a loop"),
            );
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        if self.check_word("yield") {
            self.advance();
            if self.is_expression_start() {
                self.tuple_expression();
            }
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(Code::NotSupported, span, "Runa has no generators")
                    .with_note("return a list; use a comprehension"),
            );
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        let then = self.disjunction();
        if self.check_word("if") {
            self.advance();
            let test = self.disjunction();
            if !self.eat_word("else") {
                let span = self.span_here();
                self.report(Diagnostic::new(
                    Code::ExpectedToken,
                    span,
                    "expected else in the conditional expression",
                ));
                return Expr {
                    kind: ExprKind::Error,
                    span: self.span_from(start),
                };
            }
            let otherwise = self.expression();
            return Expr {
                kind: ExprKind::IfExp {
                    test: Box::new(test),
                    then: Box::new(then),
                    otherwise: Box::new(otherwise),
                },
                span: self.span_from(start),
            };
        }
        then
    }

    fn disjunction(&mut self) -> Expr {
        let start = self.start();
        let first = self.conjunction();
        if !self.check_word("or") {
            return first;
        }
        let mut list_operands = vec![first];
        while self.eat_word("or") {
            list_operands.push(self.conjunction());
        }
        Expr {
            kind: ExprKind::BoolOp {
                is_and: false,
                list_operands,
            },
            span: self.span_from(start),
        }
    }

    fn conjunction(&mut self) -> Expr {
        let start = self.start();
        let first = self.inversion();
        if !self.check_word("and") {
            return first;
        }
        let mut list_operands = vec![first];
        while self.eat_word("and") {
            list_operands.push(self.inversion());
        }
        Expr {
            kind: ExprKind::BoolOp {
                is_and: true,
                list_operands,
            },
            span: self.span_from(start),
        }
    }

    fn inversion(&mut self) -> Expr {
        let start = self.start();
        if self.eat_word("not") {
            let operand = self.inversion();
            return Expr {
                kind: ExprKind::Unary {
                    op: UnOp::Not,
                    operand: Box::new(operand),
                },
                span: self.span_from(start),
            };
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Expr {
        let start = self.start();
        let left = self.bitwise_or();
        let mut list_comparisons = Vec::new();
        loop {
            let op = match self.peek() {
                TokenKind::Op("==") => CmpOp::Eq,
                TokenKind::Op("!=") => CmpOp::Ne,
                TokenKind::Op("<") => CmpOp::Lt,
                TokenKind::Op("<=") => CmpOp::Le,
                TokenKind::Op(">") => CmpOp::Gt,
                TokenKind::Op(">=") => CmpOp::Ge,
                TokenKind::Name(word) if word == "in" => CmpOp::In,
                TokenKind::Name(word) if word == "is" => {
                    if matches!(self.peek_at(1), TokenKind::Name(next) if next == "not") {
                        self.advance();
                        CmpOp::IsNot
                    } else {
                        CmpOp::Is
                    }
                }
                TokenKind::Name(word)
                    if word == "not"
                        && matches!(self.peek_at(1), TokenKind::Name(next) if next == "in") =>
                {
                    self.advance();
                    CmpOp::NotIn
                }
                _ => break,
            };
            self.advance();
            let right = self.bitwise_or();
            list_comparisons.push((op, right));
        }
        if list_comparisons.is_empty() {
            return left;
        }
        Expr {
            kind: ExprKind::Compare {
                left: Box::new(left),
                list_comparisons,
            },
            span: self.span_from(start),
        }
    }

    /// `a | b`: kept as a union for annotations; refused as a value by the checker.
    fn bitwise_or(&mut self) -> Expr {
        let start = self.start();
        let mut left = self.bitwise_other();
        while self.check_op("|") {
            self.advance();
            let right = self.bitwise_other();
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinOp::BitOr,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span: self.span_from(start),
            };
        }
        left
    }

    fn bitwise_other(&mut self) -> Expr {
        let start = self.start();
        let mut left = self.arithmetic();
        while let TokenKind::Op(operator @ ("^" | "&" | "<<" | ">>")) = self.peek().clone() {
            self.advance();
            self.arithmetic();
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(
                    Code::NotYetSupported,
                    span,
                    format!("Runa has no {operator}"),
                )
                .with_note("Runa has no bitwise operators yet"),
            );
            left = Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        left
    }

    fn arithmetic(&mut self) -> Expr {
        let start = self.start();
        let mut left = self.term();
        loop {
            let op = match self.peek() {
                TokenKind::Op("+") => BinOp::Add,
                TokenKind::Op("-") => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.term();
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span: self.span_from(start),
            };
        }
        left
    }

    fn term(&mut self) -> Expr {
        let start = self.start();
        let mut left = self.factor();
        loop {
            let op = match self.peek() {
                TokenKind::Op("*") => BinOp::Mul,
                TokenKind::Op("/") => BinOp::Div,
                TokenKind::Op("//") => BinOp::FloorDiv,
                TokenKind::Op("%") => BinOp::Mod,
                TokenKind::Op("@") => {
                    let span = self.span_here();
                    self.report(
                        Diagnostic::new(Code::NotYetSupported, span, "Runa has no @ operator")
                            .with_note("Runa has no matrices"),
                    );
                    BinOp::Mul
                }
                _ => break,
            };
            self.advance();
            let right = self.factor();
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span: self.span_from(start),
            };
        }
        left
    }

    fn factor(&mut self) -> Expr {
        let start = self.start();
        let op = match self.peek() {
            TokenKind::Op("-") => Some(UnOp::Neg),
            TokenKind::Op("+") => Some(UnOp::Pos),
            TokenKind::Op("~") => {
                self.advance();
                self.factor();
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(Code::NotYetSupported, span, "Runa has no ~")
                        .with_note("Runa has no bitwise operators yet"),
                );
                return Expr {
                    kind: ExprKind::Error,
                    span,
                };
            }
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            let operand = self.factor();
            if let (UnOp::Neg, ExprKind::Int { value }) = (op, &operand.kind) {
                return Expr {
                    kind: ExprKind::Int {
                        value: value.wrapping_neg(),
                    },
                    span: self.span_from(start),
                };
            }
            return Expr {
                kind: ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                span: self.span_from(start),
            };
        }
        self.power()
    }

    fn power(&mut self) -> Expr {
        let start = self.start();
        let base = self.await_primary();
        if self.eat_op("**") {
            let exponent = self.factor();
            return Expr {
                kind: ExprKind::Binary {
                    op: BinOp::Pow,
                    left: Box::new(base),
                    right: Box::new(exponent),
                },
                span: self.span_from(start),
            };
        }
        base
    }

    fn await_primary(&mut self) -> Expr {
        let start = self.start();
        if self.eat_word("await") {
            self.primary();
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(Code::AsyncSyntax, span, "Runa has no await")
                    .with_note("a job is a separate agent: Async(task, …), then Wait(job)"),
            );
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        self.primary()
    }

    fn primary(&mut self) -> Expr {
        let start = self.start();
        let mut value = self.atom();
        loop {
            if self.eat_op(".") {
                let Ok(attribute) = self.expect_name("a name after .") else {
                    return Expr {
                        kind: ExprKind::Error,
                        span: self.span_from(start),
                    };
                };
                value = Expr {
                    kind: ExprKind::Attribute {
                        value: Box::new(value),
                        attribute,
                    },
                    span: self.span_from(start),
                };
            } else if self.eat_op("(") {
                let (list_args, list_keywords) = self.arguments();
                value = Expr {
                    kind: ExprKind::Call {
                        function: Box::new(value),
                        list_args,
                        list_keywords,
                    },
                    span: self.span_from(start),
                };
            } else if self.eat_op("[") {
                let index = self.subscript();
                if self.expect_op("]").is_err() {
                    return Expr {
                        kind: ExprKind::Error,
                        span: self.span_from(start),
                    };
                }
                value = Expr {
                    kind: ExprKind::Subscript {
                        value: Box::new(value),
                        index: Box::new(index),
                    },
                    span: self.span_from(start),
                };
            } else {
                break;
            }
        }
        value
    }

    fn arguments(&mut self) -> (Vec<Expr>, Vec<KeywordArg>) {
        let mut list_args = Vec::new();
        let mut list_keywords: Vec<KeywordArg> = Vec::new();
        while !self.check_op(")") && !self.at_end() {
            let start = self.start();
            if self.check_op("*") || self.check_op("**") {
                let marker = Self::describe(self.peek());
                self.advance();
                self.expression();
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(
                        Code::AssignmentForm,
                        span,
                        format!("Runa has no {marker} in a call"),
                    )
                    .with_note("pass each argument by itself"),
                );
            } else if matches!(self.peek(), TokenKind::Name(_))
                && matches!(self.peek_at(1), TokenKind::Op("="))
            {
                let Ok(name) = self.expect_name("a keyword") else {
                    break;
                };
                self.advance();
                let value = self.expression();
                list_keywords.push(KeywordArg { name, value });
            } else {
                let value = self.named_expression();
                if self.check_word("for") {
                    let list_generators = self.comprehension_clauses();
                    list_args.push(Expr {
                        kind: ExprKind::Generator {
                            element: Box::new(value),
                            list_generators,
                        },
                        span: self.span_from(start),
                    });
                } else {
                    if !list_keywords.is_empty() {
                        self.report(Diagnostic::new(
                            Code::ExpectedToken,
                            value.span,
                            "a positional argument comes before the keyword arguments",
                        ));
                    }
                    list_args.push(value);
                }
            }
            if !self.eat_op(",") {
                break;
            }
        }
        if self.expect_op(")").is_err() {
            while !self.check_op(")") && !self.at_end() && !self.check_kind(&TokenKind::Newline) {
                self.advance();
            }
            self.eat_op(")");
        }
        (list_args, list_keywords)
    }

    fn subscript(&mut self) -> Expr {
        let start = self.start();
        let first = self.slice_item();
        if !self.check_op(",") {
            return first;
        }
        let mut list_items = vec![first];
        while self.eat_op(",") {
            if self.check_op("]") {
                break;
            }
            list_items.push(self.slice_item());
        }
        Expr {
            kind: ExprKind::Tuple { list_items },
            span: self.span_from(start),
        }
    }

    fn slice_item(&mut self) -> Expr {
        let start = self.start();
        let lower = if self.check_op(":") {
            None
        } else {
            let value = self.expression();
            if !self.check_op(":") {
                return value;
            }
            Some(Box::new(value))
        };
        self.advance();
        let upper = if self.check_op(":") || self.check_op("]") || self.check_op(",") {
            None
        } else {
            Some(Box::new(self.expression()))
        };
        let step = if self.eat_op(":") {
            if self.check_op("]") || self.check_op(",") {
                None
            } else {
                Some(Box::new(self.expression()))
            }
        } else {
            None
        };
        Expr {
            kind: ExprKind::Slice { lower, upper, step },
            span: self.span_from(start),
        }
    }

    fn comprehension_clauses(&mut self) -> Vec<Comprehension> {
        let mut list_generators = Vec::new();
        while self.check_word("for") || self.check_word("async") {
            let start = self.start();
            if self.eat_word("async") {
                let span = self.span_from(start);
                self.report(
                    Diagnostic::new(Code::AsyncSyntax, span, "Runa has no async for")
                        .with_note("a job is a separate agent: Async(task, …), then Wait(job)"),
                );
            }
            self.advance();
            let target = self.target_list();
            if !self.eat_word("in") {
                let span = self.span_here();
                self.report(Diagnostic::new(
                    Code::ExpectedToken,
                    span,
                    "expected in after the comprehension's target",
                ));
                break;
            }
            let iterable = self.disjunction();
            let mut list_conditions = Vec::new();
            while self.eat_word("if") {
                list_conditions.push(self.disjunction());
            }
            list_generators.push(Comprehension {
                target,
                iterable,
                list_conditions,
            });
        }
        list_generators
    }

    fn atom(&mut self) -> Expr {
        let start = self.start();
        let token = self.peek().clone();
        let kind = match token {
            TokenKind::Name(name) => match name.as_str() {
                "None" => {
                    self.advance();
                    ExprKind::None
                }
                "True" | "False" => {
                    self.advance();
                    ExprKind::Bool {
                        value: name == "True",
                    }
                }
                _ if Self::is_keyword(&name) => {
                    let span = self.span_here();
                    self.report(Diagnostic::new(
                        Code::NotValue,
                        span,
                        format!("{name} is a keyword, not a value"),
                    ));
                    if !matches!(name.as_str(), "else" | "in" | "for" | "if") {
                        self.advance();
                    }
                    ExprKind::Error
                }
                _ => {
                    self.advance();
                    ExprKind::Name { name }
                }
            },
            TokenKind::Int(value) => {
                self.advance();
                ExprKind::Int { value }
            }
            TokenKind::Float(value) => {
                self.advance();
                ExprKind::Float { value }
            }
            TokenKind::Str(_) => return self.strings(),
            TokenKind::Op("...") => {
                self.advance();
                ExprKind::Ellipsis
            }
            TokenKind::Op("(") => return self.parenthesised(),
            TokenKind::Op("[") => return self.list_display(),
            TokenKind::Op("{") => return self.brace_display(),
            other => {
                let found = Self::describe(&other);
                let span = self.span_here();
                self.report(Diagnostic::new(
                    Code::NotValue,
                    span,
                    format!("expected a value here, found {found}"),
                ));
                if !matches!(
                    other,
                    TokenKind::Newline | TokenKind::End | TokenKind::Dedent | TokenKind::Indent
                ) && !matches!(other, TokenKind::Op(")" | "]" | "}" | ":" | ","))
                {
                    self.advance();
                }
                ExprKind::Error
            }
        };
        Expr {
            kind,
            span: self.span_from(start),
        }
    }

    fn parenthesised(&mut self) -> Expr {
        let start = self.start();
        self.advance();
        if self.eat_op(")") {
            return Expr {
                kind: ExprKind::Tuple {
                    list_items: Vec::new(),
                },
                span: self.span_from(start),
            };
        }
        let first = self.star_or_expression();
        if self.check_word("for") {
            let list_generators = self.comprehension_clauses();
            self.expect_op(")").ok();
            return Expr {
                kind: ExprKind::Generator {
                    element: Box::new(first),
                    list_generators,
                },
                span: self.span_from(start),
            };
        }
        if self.eat_op(")") {
            return Expr {
                kind: first.kind,
                span: self.span_from(start),
            };
        }
        let mut list_items = vec![first];
        while self.eat_op(",") {
            if self.check_op(")") {
                break;
            }
            list_items.push(self.star_or_expression());
        }
        if self.expect_op(")").is_err() {
            return Expr {
                kind: ExprKind::Error,
                span: self.span_from(start),
            };
        }
        Expr {
            kind: ExprKind::Tuple { list_items },
            span: self.span_from(start),
        }
    }

    fn list_display(&mut self) -> Expr {
        let start = self.start();
        self.advance();
        let mut list_items = Vec::new();
        if !self.check_op("]") {
            let first = self.star_or_expression();
            if self.check_word("for") {
                let list_generators = self.comprehension_clauses();
                self.expect_op("]").ok();
                return Expr {
                    kind: ExprKind::ListComp {
                        element: Box::new(first),
                        list_generators,
                    },
                    span: self.span_from(start),
                };
            }
            list_items.push(first);
            while self.eat_op(",") {
                if self.check_op("]") {
                    break;
                }
                list_items.push(self.star_or_expression());
            }
        }
        if self.expect_op("]").is_err() {
            return Expr {
                kind: ExprKind::Error,
                span: self.span_from(start),
            };
        }
        Expr {
            kind: ExprKind::List { list_items },
            span: self.span_from(start),
        }
    }

    fn brace_display(&mut self) -> Expr {
        let start = self.start();
        self.advance();
        if self.eat_op("}") {
            return Expr {
                kind: ExprKind::Dict {
                    list_entries: Vec::new(),
                },
                span: self.span_from(start),
            };
        }
        if self.check_op("**") {
            self.advance();
            self.expression();
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(Code::AssignmentForm, span, "Runa has no ** in a dict")
                    .with_note("copy the dict and update it: merged = dict(a); merged.update(b)"),
            );
            self.skip_to_close("}");
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        let first = self.expression();
        if !self.check_op(":") {
            if self.check_word("for") {
                self.comprehension_clauses();
            }
            self.skip_to_close("}");
            let span = self.span_from(start);
            self.report(
                Diagnostic::new(Code::NotYetSupported, span, "Runa has no sets yet")
                    .with_note("use a dict's keys or a list"),
            );
            return Expr {
                kind: ExprKind::Error,
                span,
            };
        }
        self.advance();
        let first_value = self.expression();
        if self.check_word("for") {
            let list_generators = self.comprehension_clauses();
            self.expect_op("}").ok();
            return Expr {
                kind: ExprKind::DictComp {
                    key: Box::new(first),
                    value: Box::new(first_value),
                    list_generators,
                },
                span: self.span_from(start),
            };
        }
        let mut list_entries = vec![(first, first_value)];
        while self.eat_op(",") {
            if self.check_op("}") {
                break;
            }
            let key = self.expression();
            if self.expect_op(":").is_err() {
                self.skip_to_close("}");
                return Expr {
                    kind: ExprKind::Error,
                    span: self.span_from(start),
                };
            }
            let value = self.expression();
            list_entries.push((key, value));
        }
        if self.expect_op("}").is_err() {
            return Expr {
                kind: ExprKind::Error,
                span: self.span_from(start),
            };
        }
        Expr {
            kind: ExprKind::Dict { list_entries },
            span: self.span_from(start),
        }
    }

    fn skip_to_close(&mut self, close: &str) {
        let mut depth = 0usize;
        while !self.at_end() {
            match self.peek() {
                TokenKind::Op("(" | "[" | "{") => depth += 1,
                TokenKind::Op(found @ (")" | "]" | "}")) => {
                    if depth == 0 {
                        if *found == close {
                            self.advance();
                        }
                        return;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            self.advance();
        }
    }

    /// Adjacent string literals, joined into one string or f-string.
    fn strings(&mut self) -> Expr {
        let start = self.start();
        let mut list_tokens: Vec<StrToken> = Vec::new();
        while let TokenKind::Str(token) = self.peek().clone() {
            list_tokens.push(token);
            self.advance();
        }
        let span = self.span_from(start);
        let is_fstring = list_tokens.iter().any(|token| token.is_fstring);
        let is_triple = list_tokens.iter().any(|token| token.is_triple);
        if !is_fstring {
            let mut value = String::new();
            for token in &list_tokens {
                for part in &token.list_parts {
                    if let RawPart::Text(text) = part {
                        value.push_str(text);
                    }
                }
            }
            return Expr {
                kind: ExprKind::Str { value, is_triple },
                span,
            };
        }
        let mut list_parts: Vec<FPart> = Vec::new();
        for token in &list_tokens {
            for part in self.fparts(&token.list_parts) {
                match (list_parts.last_mut(), part) {
                    (Some(FPart::Text { text: previous }), FPart::Text { text }) => {
                        previous.push_str(&text);
                    }
                    (_, part) => list_parts.push(part),
                }
            }
        }
        Expr {
            kind: ExprKind::FString { list_parts },
            span,
        }
    }

    fn fparts(&mut self, list_raw: &[RawPart]) -> Vec<FPart> {
        let mut list_parts = Vec::new();
        for raw in list_raw {
            match raw {
                RawPart::Text(text) => list_parts.push(FPart::Text { text: text.clone() }),
                RawPart::Field(field) => {
                    let list_tokens = Lexer::for_expression(
                        self.source,
                        field.expr_start,
                        field.expr_end,
                        self.list_diagnostics,
                    )
                    .lex();
                    let mut inner = Parser::new(self.source, list_tokens, self.list_diagnostics);
                    let value = inner.tuple_expression();
                    if !inner.at_end() {
                        let span = inner.span_here();
                        inner.report(Diagnostic::new(
                            Code::TrailingToken,
                            span,
                            "the f-string field's expression has ended, but it goes on",
                        ));
                    }
                    let span = self.span(field.start, field.end);
                    let conversion = match field.conversion {
                        None | Some('r') | Some('s') => field.conversion,
                        Some('a') => {
                            self.report(
                                Diagnostic::new(Code::NotBuiltin, span, "Runa has no !a")
                                    .with_note("use !r"),
                            );
                            None
                        }
                        Some(other) => {
                            self.report(
                                Diagnostic::new(
                                    Code::ExpectedToken,
                                    span,
                                    format!("!{other} is not a conversion"),
                                )
                                .with_note("write !r or !s"),
                            );
                            None
                        }
                    };
                    let spec = field.spec.as_ref().map(|list_spec| self.fparts(list_spec));
                    list_parts.push(FPart::Field {
                        value,
                        conversion,
                        spec,
                        span,
                    });
                }
            }
        }
        list_parts
    }
}
