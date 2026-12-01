# Grammar

The grammar runa-cc parses: Python 3.12's, as far as Runa's subset goes. Every module is valid Python; what Python has and Runa refuses is still parsed, so it is refused by name with its code ([diagnostics.md](diagnostics.md)) rather than as a syntax error. [python-syntax.md](python-syntax.md) says what each construct means.

## Tokens

The tokenizer is Python's:

- **Lines.** A logical line ends at a line break outside brackets. Inside `(`, `[` and `{` line breaks join; a `\` at the end of a line joins it to the next. Blank lines and lines holding only a comment are skipped. `#` begins a comment to the end of the line.
- **Indentation.** A line's indentation is its leading spaces. A deeper line than the one before begins a block (`INDENT`); a shallower one closes blocks back to the one it matches (`DEDENT`), and one matching none is RL0008. A tab in the indentation is RL0002 and counts as eight columns, so it reaches the next level instead of setting off more faults. Any consistent width works; four is usual.
- **Names.** A letter (of any script) or `_`, then letters, digits and `_`. Python's 35 keywords are reserved; `match` is read as a statement only where Python reads it so.
- **Numbers.** Decimal integers with `_` between digits (`1_000`), `0x`, `0o`, `0b`; floats (`0.5`, `.5`, `1.`, `1e3`, `2.5e-7`). An integer that does not fit in 64 bits is RL0006, a decimal with a leading zero is RL0006, and an imaginary number (`3j`) is RL0048.
- **Strings.** `'…'`, `"…"`, `'''…'''`, `"""…"""`, with the prefixes `r`, `f`, `rf` (in either case and order); `u` is accepted and means nothing; `b` is RL0048. Escapes are Python's (`\n`, `\t`, `\\`, `\'`, `\"`, `\xhh`, `\uhhhh`, `\Uhhhhhhhh`, octal, `\a` `\b` `\f` `\v` `\r`, and a backslash before a line break joining lines); an unknown escape is RL0004 (write `\\`, or a raw string). Adjacent strings join, `"a" "b"`; if any of them is an f-string, the whole is one. An unterminated string is RL0003.
- **Triple-quoted text is dedented**, as Runa always did: the text after the opening quotes is trimmed, the later lines lose the indentation they share (counted in spaces) and their trailing spaces, and blank lines at either end are dropped. The dedent is of the source characters, before escapes are read, so `\n` written in the text is a line break it keeps.
- **f-strings.** `{expression}`, `{expression!r}` / `{expression!s}`, `{expression:spec}` with replacement fields nested in the spec (`{ratio:.{digits}%}`); `{{` and `}}` are braces. A field's expression is read as an expression inside brackets, so it may span lines in a triple-quoted f-string. A `}` closing no field, a `{` never closed and an empty field are RL0005; `!a` is RL0049; `{x=}` is RL0047. As before Python 3.12, a field's expression cannot hold the quote character that encloses the f-string; use the other quote (`f"{', '.join(items)}"`).
- **Operators.** Python's: `+ - * / // % ** == != < <= > >= = += -= *= /= //= %= **= ( ) [ ] { } , : . ; -> ...`, and the bitwise operators and `@`, which are parsed and refused (RL0048) except `|` between types in an annotation.

## Modules

```
module      = [docstring] { statement }
statement   = compound | simple_line
simple_line = simple { ";" simple } NEWLINE        (";" is RL0050)
```

At the top level of a module, a statement must be one of: an import, a `def` (a task), a decorated `def` (a handler), a global (`NAME = expression`, `NAME: annotation = expression`), `Rule(text)`, `Start(task)`, or the docstring. Anything else is RL0013 (or RL0034 for a stray string, RL0035 for `if __name__ == "__main__":`).

```
import      = "import" dotted ["as" NAME]
            | "from" {"."} [dotted] "import" ( names | "(" names [","] ")" | "*" )   ("*" is RL0050)
names       = NAME ["as" NAME] { "," NAME ["as" NAME] }
dotted      = NAME { "." NAME }

def         = { "@" expression NEWLINE } "def" NAME "(" [params] ")" ["->" expression] ":" block
params      = param { "," param } [","]
param       = NAME [":" expression] ["=" expression]
            | "*" [NAME] | "**" NAME | "/"                       (RL0033)
block       = simple_line | NEWLINE INDENT { statement } DEDENT
```

A `def`'s body opens with its docstring, if any. A handler's decorator is `@OnStart`, `@OnEdit("glob")`, `@OnCommand("glob")`, `@OnPrompt` or `@OnPrompt("glob")`, `@OnIdle`, each optionally with `when=expression`, through a name `from runa import …` binds or `runa`'s alias (`@R.OnIdle`). Inside a task, a `def` is an inner task, or, decorated `@Defer`, a block defer.

## Statements

```
compound    = if | while | for | try | def
            | "class" … | "with" … | "async" … | "match" …          (refused by name, block skipped)
if          = "if" expression ":" block { "elif" expression ":" block } ["else" ":" block]
while       = "while" expression ":" block ["else" ":" block]       ("else" is RL0041)
for         = "for" targets "in" expressions ":" block ["else" ":" block]
try         = "try" ":" block { "except" [expression ["as" NAME]] ":" block }
              ["else" ":" block] ["finally" ":" block]

simple      = "pass" | "break" | "continue"
            | "return" [expressions]
            | "raise" [expression ["from" expression]]
            | import                                                (RL0025 inside a task)
            | "global" … | "nonlocal" … | "del" … | "assert" …       (RL0047)
            | expressions                                           (an expression statement)
            | expressions "=" expressions { "=" expressions }       (chained "=" is RL0037)
            | expressions ":" expression ["=" expressions]
            | expressions augop expressions
augop       = "+=" | "-=" | "*=" | "/=" | "//=" | "%=" | "**="      (the bitwise ones are RL0048)
```

## Expressions

From the loosest to the tightest binding:

```
expressions = expression { "," expression } [","]                  (a tuple when there is a comma)
expression  = disjunction ["if" disjunction "else" expression]
            | "lambda" … ":" expression                             (RL0047)
            | "yield" …                                             (RL0047)
disjunction = conjunction { "or" conjunction }
conjunction = inversion { "and" inversion }
inversion   = "not" inversion | comparison
comparison  = bitor { compop bitor }
compop      = "==" | "!=" | "<" | "<=" | ">" | ">=" | "in" | "not" "in" | "is" | "is" "not"
bitor       = sum { "|" sum }                                       (a type union in annotations; RL0048 as a value)
sum         = term { ("+" | "-") term }
term        = factor { ("*" | "/" | "//" | "%") factor }
factor      = ("-" | "+") factor | power
power       = primary ["**" factor]
primary     = atom { "." NAME | "(" [arguments] ")" | "[" subscript "]" }
            | "await" primary                                       (RL0046)
arguments   = argument { "," argument } [","]
argument    = expression | NAME "=" expression
            | expression comprehension                              (a generator expression, as the sole argument)
            | "*" expression | "**" expression                      (RL0037)
subscript   = slice { "," slice }
slice       = expression | [expression] ":" [expression] [":" [expression]]
atom        = NAME | NUMBER | strings | "None" | "True" | "False" | "..."
            | "(" [expressions] ")" | "(" expression comprehension ")"
            | "[" [expressions] "]" | "[" expression comprehension "]"
            | "{" [entry { "," entry } [","]] "}" | "{" entry comprehension "}"
            | "{" expression … "}"                                  (a set: RL0048)
entry       = expression ":" expression
comprehension = { "for" targets "in" disjunction { "if" disjunction } }
targets     = target { "," target } [","]
target      = NAME | primary | "(" targets ")" | "[" targets "]" | "*" target   ("*" is RL0037)
```

`:=` anywhere is RL0037. `-` before an integer literal folds into it, so `-9223372036854775808` reads.

## Annotations

An annotation is an expression the checker reads as a type: `str`, `int`, `float`, `bool`, `None`, `list[T]`, `dict[K, V]`, `tuple[A, B]`, `tuple[T, ...]`, `tuple[()]`, `A | B`, and from `typing` `List`, `Dict`, `Tuple`, `Optional`, `Union`, `Literal`, `Any`, and from `runa` `Window`, `Job[T]`, `ShResult`, `Skill`, `Failure` and the failure kinds. A string annotation is RL0053; another `typing` name is RL0052; `set`, `frozenset`, `bytes` and `complex` are RL0048.
