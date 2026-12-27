//! Lexer, AST and parser.
use crate::hints;

pub type Res<T> = Result<T, Error>;
#[derive(Debug, Clone)]
pub struct Error {
    pub line: u32,
    pub msg: String,
    /// The input ended too early, so the console should ask for more lines.
    pub incomplete: bool,
}
impl Error {
    /// `names` are those of the files of the program.
    pub fn show(&self, names: &[String]) -> String {
        lume_runtime::place(self.line as i64, &self.msg, names)
    }
}
/// Lines carry the number of their file in the highest bits.
pub const MAX_FILES: usize = 1 << (32 - lume_runtime::LINE_BITS);
pub fn file_of(line: u32) -> u32 {
    line >> lume_runtime::LINE_BITS
}
pub fn err<T>(line: u32, msg: impl Into<String>) -> Res<T> {
    Err(Error { line, msg: msg.into(), incomplete: false })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    Str(Vec<StrTok>),
    Ident(String),
    Const(String),
    Op(&'static str),
    Newline,
    Eof,
}
#[derive(Debug, Clone, PartialEq)]
pub enum StrTok {
    Lit(String),
    Code(Vec<Token>),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub line: u32,
    pub space: bool,
    /// Its characters in the source, for `lume fmt`.
    pub start: usize,
    pub end: usize,
}

const OPS: &[&str] = &[
    "...", "&&", "||=", "||", "=>", "==", "!=", "<=", ">=", "<<", "->", "+=", "-=", "*=", "/=", "%=", "..", "&.", "&", "+", "-", "*",
    "/", "%", "<", ">", "=", "(", ")", "[", "]", "{", "}", "|", ",", ".", ":", "!", ";", "?",
];

/// `x += 1` is `Assign(x, Bin("+=", nil, 1))`.
pub const UPDATES: [&str; 6] = ["||=", "+=", "-=", "*=", "/=", "%="];

/// Each level is a call inside of another, here and in all that comes after.
const DEEPEST: u32 = 1000;
fn too_deep<T>(line: u32) -> Res<T> {
    err(line, format!("this has more than {DEEPEST} levels, one inside of another"))
}

/// The position after the `}` of a `#{` whose code starts at `i`. The braces inside of its texts are not of it.
pub fn after_code(c: &[char], mut i: usize) -> Option<usize> {
    // What is open: the braces of the code of each text.
    let mut open = vec![1];
    let mut quoted = false;
    while !open.is_empty() {
        match (*c.get(i)?, quoted) {
            ('\\', true) => i += 1,
            ('#', true) if c.get(i + 1) == Some(&'{') => {
                open.push(1);
                quoted = false;
                i += 1;
            }
            ('"', _) => quoted = !quoted,
            ('{', false) => *open.last_mut()? += 1,
            ('}', false) => {
                *open.last_mut()? -= 1;
                if open.last() == Some(&0) {
                    open.pop();
                    quoted = true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Some(i)
}
/// Reads a string from `i` up to its closing quote, or up to the end.
fn text(c: &[char], mut i: usize, line: &mut u32, quoted: bool, depth: u32) -> Res<(Vec<StrTok>, usize)> {
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let mut parts = vec![];
    let mut lit = String::new();
    loop {
        if i >= c.len() {
            if quoted {
                return Err(Error { line: *line, msg: "unterminated string".into(), incomplete: true });
            }
            break;
        }
        match c[i] {
            '"' if quoted => break,
            '\\' => {
                i += 1;
                lit.push(match at(i) {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    '0' if i < c.len() => '\0',
                    'e' => '\x1b',
                    other if other.is_ascii_alphanumeric() => return err(*line, format!("\\{other} is not valid in a string; for a \\ write \\\\")),
                    other => other,
                });
                i += 1;
            }
            '#' if at(i + 1) == '{' => {
                let start = i + 2;
                let Some(end) = after_code(c, start) else { return err(*line, "unterminated #{...}") };
                i = end;
                let code: String = c[start..i - 1].iter().collect();
                parts.push(StrTok::Lit(std::mem::take(&mut lit)));
                parts.push(StrTok::Code(tokens(&code, *line, depth + 1)?));
                *line += code.matches('\n').count() as u32;
            }
            other => {
                if other == '\n' {
                    *line += 1;
                }
                lit.push(other);
                i += 1;
            }
        }
    }
    parts.push(StrTok::Lit(lit));
    Ok((parts, i))
}
/// Finds the lines of a `<<~NAME` text, which start at `from`. Returns them
/// without their common indentation, and the position after the closing name.
fn heredoc(c: &[char], from: usize, name: &str, line: u32) -> Res<(Vec<char>, usize)> {
    let rest: String = c[from.min(c.len())..].iter().collect();
    let mut lines: Vec<&str> = vec![];
    let mut end = from;
    for l in rest.split_inclusive('\n') {
        end += l.chars().count();
        if l.trim() == name {
            // The end of the last line still has to end the statement.
            end -= l.ends_with('\n') as usize;
            let margin = |l: &&str| l.len() - l.trim_start_matches(' ').len();
            let cut = lines.iter().filter(|l| !l.trim().is_empty()).map(margin).min().unwrap_or(0);
            let text: String = lines.iter().map(|l| if l.trim().is_empty() { "\n" } else { &l[cut..] }).collect();
            return Ok((text.chars().collect(), end));
        }
        lines.push(l);
    }
    Err(Error { line, msg: format!("this text needs a line with {name} at the end"), incomplete: true })
}

pub fn lex(src: &str, line: u32) -> Res<Vec<Token>> {
    tokens(src, line, 0)
}
/// `depth` is how many texts are around.
fn tokens(src: &str, mut line: u32, depth: u32) -> Res<Vec<Token>> {
    if depth > DEEPEST {
        return too_deep(line);
    }
    let c: Vec<char> = src.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let mut out: Vec<Token> = vec![];
    let mut i = 0;
    let mut space = true;
    // Where to go on after the line with a `<<~NAME`, and how many lines later.
    let mut after: Option<(usize, u32)> = None;
    'next: while i < c.len() {
        if let (true, Some((end, lines))) = (c[i] == '\n', after) {
            (i, after) = (end, None);
            line += lines;
            if i == c.len() {
                break;
            }
        }
        let ch = c[i];
        let from = i;
        let mut push = |tok, line, space, end| out.push(Token { tok, line, space, start: from, end });
        if ch == '\n' {
            // A line that starts with `.name` continues the previous one.
            let mut j = i;
            while at(j).is_whitespace() {
                j += 1;
            }
            if !(at(j) == '.' && at(j + 1) != '.') {
                push(Tok::Newline, line, space, i);
            }
            line += 1;
            i += 1;
            space = true;
        // Some editors start a file with an invisible character.
        } else if ch.is_whitespace() || i == 0 && ch == '\u{feff}' {
            i += 1;
            space = true;
        } else if ch == '#' {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '0' && matches!(at(i + 1), 'x' | 'b') {
            let start = i;
            while at(i).is_ascii_alphanumeric() || at(i) == '_' {
                i += 1;
            }
            let text: String = c[start..i].iter().collect();
            let digits: String = text[2..].replace('_', "");
            let base = if at(start + 1) == 'x' { 16 } else { 2 };
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(base)) {
                return err(line, format!("{text} is not a number"));
            }
            let n = i64::from_str_radix(&digits, base).or_else(|_| err(line, format!("{text} does not fit in Int")))?;
            push(Tok::Int(n), line, space, i);
            space = false;
        } else if ch.is_ascii_digit() {
            let start = i;
            while at(i).is_ascii_digit() || at(i) == '_' {
                i += 1;
            }
            let mut float = false;
            if at(i) == '.' && at(i + 1).is_ascii_digit() {
                float = true;
                i += 1;
                while at(i).is_ascii_digit() || at(i) == '_' {
                    i += 1;
                }
            }
            if at(i) == 'e' && (at(i + 1).is_ascii_digit() || (at(i + 1) == '-' && at(i + 2).is_ascii_digit())) {
                float = true;
                i += 2;
                while at(i).is_ascii_digit() {
                    i += 1;
                }
            }
            let text: String = c[start..i].iter().filter(|c| **c != '_').collect();
            let tok = if float {
                Tok::Float(text.parse().unwrap())
            } else {
                Tok::Int(text.parse().or_else(|_| err(line, format!("{text} does not fit in Int")))?)
            };
            push(tok, line, space, i);
            space = false;
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while at(i).is_alphanumeric() || at(i) == '_' {
                i += 1;
            }
            if (at(i) == '?' || at(i) == '!') && at(i + 1) != '=' {
                i += 1;
            }
            let text: String = c[start..i].iter().collect();
            push(if ch.is_uppercase() { Tok::Const(text) } else { Tok::Ident(text) }, line, space, i);
            space = false;
        } else if ch == '<' && at(i + 1) == '<' && at(i + 2) == '~' && at(i + 3).is_uppercase() {
            if after.is_some() {
                return err(line, "only one <<~ text can start on a line");
            }
            i += 3;
            let start = i;
            while at(i).is_alphanumeric() || at(i) == '_' {
                i += 1;
            }
            let name: String = c[start..i].iter().collect();
            let next = (i..c.len()).find(|i| c[*i] == '\n').map_or(c.len(), |i| i + 1);
            let (body, end) = heredoc(&c, next, &name, line)?;
            after = Some((end, c[next - 1..end].iter().filter(|c| **c == '\n').count() as u32));
            push(Tok::Str(text(&body, 0, &mut (line + 1), false, depth)?.0), line, space, i);
            space = false;
        } else if ch == '"' {
            let start_line = line;
            let (parts, end) = text(&c, i + 1, &mut line, true, depth)?;
            i = end + 1;
            push(Tok::Str(parts), start_line, space, i);
            space = false;
        } else {
            for op in OPS {
                if op.chars().enumerate().all(|(k, o)| at(i + k) == o) {
                    push(if *op == ";" { Tok::Newline } else { Tok::Op(op) }, line, space, i + op.len());
                    i += op.len();
                    space = false;
                    continue 'next;
                }
            }
            return err(line, format!("unexpected character '{ch}'{}", hints::character(ch)));
        }
    }
    out.push(Token { tok: Tok::Newline, line, space: true, start: i, end: i });
    out.push(Token { tok: Tok::Eof, line, space: true, start: i, end: i });
    Ok(out)
}

/// The name of the value of a `&.`, which nobody can write.
pub const MAYBE: &str = "(maybe)";

#[derive(Debug, Clone, PartialEq)]
pub enum TypeAst {
    Name(String),
    /// A struct or an enum with its types: `Page[Order]`.
    Of(String, Vec<TypeAst>),
    Array(Box<TypeAst>),
    Opt(Box<TypeAst>),
    Hash(Box<TypeAst>, Box<TypeAst>),
    Tuple(Vec<(Option<String>, TypeAst)>),
    /// What a block takes and gives.
    Block(Vec<TypeAst>, Box<TypeAst>),
    /// `(Int, Int -> Bool)`, a function that is a value.
    Fn(Vec<TypeAst>, Box<TypeAst>),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub line: u32,
    pub kind: Kind,
}
pub type Body = Vec<Expr>;
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub params: Vec<String>,
    pub body: Body,
}
#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    Code(Expr),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    Str(Vec<StrPart>),
    Name(String),
    Const(String),
    Array(Vec<Expr>),
    Tuple(Vec<(Option<String>, Expr)>),
    Hash(Vec<(Expr, Expr)>),
    Range(Box<Expr>, Box<Expr>, bool),
    Call { recv: Option<Box<Expr>>, name: String, args: Vec<(Option<String>, Expr)>, block: Option<Block> },
    Index(Box<Expr>, Box<Expr>),
    /// `order&.total`: a value, and a call on `MAYBE`, which is that value.
    Safe(Box<Expr>, Box<Expr>),
    /// `Page[Order]`, to call its functions.
    Generic(String, Vec<TypeAst>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    If(Box<Expr>, Body, Option<Body>),
    While(Box<Expr>, Body),
    Case(Box<Expr>, Vec<Arm>, Option<Body>),
    /// Body, name of the message and what to do after an error.
    Rescue(Body, String, Body),
    Assign(Box<Expr>, Box<Expr>),
    Declare(String, TypeAst, Box<Expr>),
    Destructure(Vec<String>, Box<Expr>),
    Return(Option<Box<Expr>>),
    /// Ends this turn of a loop, or a block, with a value.
    Next(Option<Box<Expr>>),
    Break,
    Spawn(Box<Expr>),
    Parallel(Body),
    /// `->(x: Int) { x + 1 }`. The types can come from where it goes.
    Lambda(Vec<(String, Option<TypeAst>)>, Body),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Arm {
    pub patterns: Vec<Pattern>,
    pub body: Body,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    /// `Card(last4)`. Without parentheses the fields are ignored.
    Variant { line: u32, name: String, fields: Option<Vec<String>> },
    /// `nil`, a range or a value to compare with.
    Value(Expr),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Def {
    pub line: u32,
    pub name: String,
    pub owner: Option<String>,
    /// Declared as `def self.name`, so it has no `self`.
    pub on_type: bool,
    pub params: Vec<(String, TypeAst)>,
    pub ret: Option<TypeAst>,
    /// The methods of an interface can have none.
    pub body: Option<Body>,
    /// The interface that it comes from, if its type includes one.
    pub from: Option<String>,
    /// The macro that it comes from.
    pub at: Option<At>,
    /// `memo def`: it runs once for each value of its struct.
    pub memo: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub struct At {
    /// Where the macro is used.
    pub line: u32,
    pub name: String,
    /// The first and the last line of the macro.
    pub lines: (u32, u32),
}
impl Def {
    /// Does it give the value of a parameter? See `default_key`.
    pub fn is_default(&self) -> bool {
        self.name.ends_with(')')
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct StructDef {
    pub line: u32,
    pub name: String,
    /// The types that each use decides, such as T.
    pub params: Vec<String>,
    pub fields: Vec<(String, TypeAst)>,
    /// Only enums have them.
    pub variants: Vec<(String, Vec<(String, TypeAst)>)>,
    pub includes: Vec<Include>,
    pub uses: Vec<Use>,
}
#[derive(Default)]
struct Members {
    fields: Vec<(String, TypeAst)>,
    includes: Vec<Include>,
    uses: Vec<Use>,
}
/// `has_many comments: Comment`
#[derive(Debug, Clone, PartialEq)]
pub struct Use {
    pub line: u32,
    pub name: String,
    pub word: String,
    /// Empty in `validates title`, which is only a name.
    pub ty: String,
    pub options: Vec<Opt>,
    /// How many fields are written before it.
    pub at: usize,
}
impl Use {
    /// As it is written, without its options.
    pub fn show(&self) -> String {
        if self.ty.is_empty() { format!("{} {}", self.name, self.word) } else { format!("{} {}: {}", self.name, self.word, self.ty) }
    }
}
/// `length: 3..80` after `validates title,`
#[derive(Debug, Clone, PartialEq)]
pub struct Opt {
    pub line: u32,
    pub name: String,
    pub value: Expr,
    toks: Written,
}
/// The tokens of `value`, which already says what they mean.
#[derive(Clone)]
struct Written(Vec<Token>);
impl PartialEq for Written {
    fn eq(&self, _: &Written) -> bool {
        true
    }
}
impl std::fmt::Debug for Written {
    fn fmt(&self, _: &mut std::fmt::Formatter) -> std::fmt::Result {
        Ok(())
    }
}
/// What `given?(option)` becomes. Nobody can write them.
pub const GIVEN: &str = "(given)";
pub const MISSING: &str = "(missing)";
/// Fields and methods for the structs that use it, with two words to fill in, and `Self`.
#[derive(Debug, Clone)]
pub struct Macro {
    /// The interface where it is, whose name stands for `Self` too.
    pub of: Option<String>,
    pub line: u32,
    last: u32,
    pub name: String,
    pub word: String,
    pub ty: String,
    /// The name of each option for who uses it, and in the code.
    pub options: Vec<(String, String)>,
    toks: Vec<Token>,
    /// Where each field starts and ends in `toks`, and each method without its body.
    signatures: Vec<(usize, usize)>,
    src: String,
    /// What it has, to compare it with another.
    pub members: String,
}
fn is_label(toks: &[Token], i: usize) -> bool {
    toks.get(i + 1).is_some_and(|n| n.tok == Tok::Op(":") && !n.space)
}
/// An option as it is in `user`, the source of who uses the macro.
fn written(o: Option<&Opt>, user: &[char]) -> String {
    let Some([first, .., last] | [first @ last]) = o.map(|o| &o.toks.0[..]) else { return "nil".into() };
    let text: String = user[first.start..last.end].iter().collect();
    if first.start == last.start { text } else { format!("({text})") }
}
/// Names that start with this are complete: the file where they are does not change them.
pub const WHOLE: char = ':';
impl Macro {
    /// `post`, and `post_id` or `add_post!` where the macro says `row_id` and `add_row!`.
    fn word(&self, text: &str, word: &str) -> Option<String> {
        let (name, mark) = text.split_at(text.trim_end_matches(['?', '!']).len());
        let whole = format!("_{name}_").replace(&format!("_{}_", self.word), &format!("_{word}_"));
        let new = format!("{}{mark}", &whole[1..whole.len() - 1]);
        (new != text).then_some(new)
    }
    /// What follows the name of its type in `text`: `Row`, or `Row?`.
    fn mark<'a>(&self, text: &'a str) -> Option<&'a str> {
        text.strip_prefix(&self.ty).filter(|_| !self.ty.is_empty()).filter(|rest| ["", "?"].contains(rest))
    }
    /// What follows `Self` in `text`, or the name of the interface.
    fn own<'a>(&self, text: &'a str) -> Option<&'a str> {
        let rest = |name| text.strip_prefix(name).filter(|rest| ["", "?"].contains(rest));
        rest("Self").or(self.of.as_deref().and_then(rest))
    }
    /// The fields and the methods that `u` adds to `owner`, whose types are in `params`.
    pub fn expand(&self, u: &Use, ty: &str, owner: &str, params: &[String]) -> Res<(Vec<(String, TypeAst)>, Vec<Def>)> {
        self.allows(u)?;
        let mut p = Parser::new(self.fill(&self.toks, u, ty, owner, params), "");
        let mut file = File::default();
        let members = p.members(owner, &mut file)?;
        file.defs.append(&mut p.defaults);
        let at = At { line: u.line, name: u.name.clone(), lines: (self.line, self.last) };
        file.defs.iter_mut().for_each(|d| d.at = Some(at.clone()));
        Ok((members.fields, file.defs))
    }
    fn allows(&self, u: &Use) -> Res<()> {
        if self.ty.is_empty() != u.ty.is_empty() {
            let (wants, example) = if self.ty.is_empty() { ("only takes a name", "") } else { ("needs the name of a struct", ": Comment") };
            return err(u.line, format!("{} {wants}, as in {} {}{example}", u.name, u.name, u.word));
        }
        for (i, o) in u.options.iter().enumerate() {
            if !self.options.iter().any(|(name, _)| *name == o.name) {
                let all: Vec<&str> = self.options.iter().map(|o| o.0.as_str()).collect();
                return err(o.line, format!("{} has no option '{}': {}", u.name, o.name, if all.is_empty() { "it has none".into() } else { format!("it has {}", all.join(", ")) }));
            }
            if u.options[..i].iter().any(|p| p.name == o.name) {
                return err(o.line, format!("the option '{}' is written twice", o.name));
            }
        }
        Ok(())
    }
    /// The option that `toks[i]` stands for, and what `u` gives to it. After a point, after `def`
    /// and before `:` it is another name.
    fn option<'a>(&self, toks: &[Token], i: usize, u: &'a Use) -> Option<Option<&'a Opt>> {
        let Tok::Ident(n) = &toks[i].tok else { return None };
        let (name, _) = self.options.iter().find(|o| o.1 == *n)?;
        let before = i.checked_sub(1).map(|p| &toks[p].tok);
        let other = matches!(before, Some(Tok::Op("." | "&."))) || before == Some(&Tok::Ident("def".into())) || is_label(toks, i);
        (!other).then(|| u.options.iter().find(|o| o.name == *name))
    }
    /// Whether `toks[i]` starts `given?(option)`, and what `u` says.
    fn given(&self, toks: &[Token], i: usize, u: &Use) -> Option<bool> {
        let [Tok::Ident(name), Tok::Op("("), _, Tok::Op(")")] = [0, 1, 2, 3].map(|n| toks.get(i + n).map_or(&Tok::Eof, |t| &t.tok)) else { return None };
        let given = self.option(toks, i + 2, u).filter(|_| name == "given?")?;
        Some(given.is_some_and(|o| !matches!(o.value.kind, Kind::Nil | Kind::Bool(false))))
    }
    /// Whether `toks[i]` starts `:field`, which is its name as a text.
    fn quoted(&self, toks: &[Token], i: usize) -> bool {
        let is_word = toks.get(i + 1).is_some_and(|n| !n.space && n.tok == Tok::Ident(self.word.clone()));
        toks[i].tok == Tok::Op(":") && is_word && (i == 0 || toks[i].space || matches!(toks[i - 1].tok, Tok::Op(_)))
    }
    fn fill(&self, toks: &[Token], u: &Use, ty: &str, owner: &str, params: &[String]) -> Vec<Token> {
        let word = &u.word;
        let mut out: Vec<Token> = vec![];
        let mut done = 0;
        for (i, t) in toks.iter().enumerate() {
            if i < done {
                continue;
            }
            if let Some(given) = self.given(toks, i, u) {
                done = i + 4;
                out.push(Token { tok: Tok::Ident(if given { GIVEN } else { MISSING }.into()), ..t.clone() });
                continue;
            }
            if self.quoted(toks, i) {
                done = i + 2;
                out.push(Token { tok: Tok::Str(vec![StrTok::Lit(word.clone())]), ..t.clone() });
                continue;
            }
            match self.option(toks, i, u) {
                Some(None) => {
                    out.push(Token { tok: Tok::Ident("nil".into()), ..t.clone() });
                    continue;
                }
                Some(Some(o)) => {
                    let mark = |tok, space| Token { tok, space, ..t.clone() };
                    out.push(mark(Tok::Op("("), t.space));
                    out.extend(o.toks.0.iter().cloned());
                    out.push(mark(Tok::Op(")"), false));
                    continue;
                }
                None => {}
            }
            let first = out.len();
            let mut add = |tok| out.push(Token { tok, space: t.space && out.len() == first, ..t.clone() });
            match &t.tok {
                Tok::Ident(n) => add(Tok::Ident(self.word(n, word).unwrap_or(n.clone()))),
                Tok::Const(n) if self.mark(n).is_some() => add(Tok::Const(format!("{WHOLE}{ty}{}", self.mark(n).unwrap()))),
                Tok::Const(n) if self.own(n).is_some() => {
                    let mark = self.own(n).unwrap();
                    add(Tok::Const(format!("{WHOLE}{owner}{}", if params.is_empty() { mark } else { "" })));
                    for (i, p) in params.iter().enumerate() {
                        add(Tok::Op(if i == 0 { "[" } else { "," }));
                        add(Tok::Const(p.clone()));
                    }
                    if !params.is_empty() {
                        add(Tok::Op("]"));
                        if !mark.is_empty() {
                            add(Tok::Op("?"));
                        }
                    }
                }
                Tok::Str(parts) => add(Tok::Str(parts.iter().map(|p| match p {
                    StrTok::Code(code) => StrTok::Code(self.fill(code, u, ty, owner, params)),
                    lit => lit.clone(),
                }).collect())),
                other => add(other.clone()),
            }
        }
        out
    }
    /// The source of what `u` adds to `owner`: only the first line of each part, or all of it.
    /// `full` writes the other names as the file that uses the macro would, whose source is `user`.
    pub fn show(&self, u: &Use, user: &str, owner: &str, whole: bool, full: &dyn Fn(&Tok, bool) -> Option<String>) -> Vec<String> {
        let c: Vec<char> = self.src.chars().collect();
        let user: Vec<char> = user.chars().collect();
        let piece = |from: usize, to: usize| {
            let (mut out, mut at) = (String::new(), self.toks[from].start);
            // The lines of a `<<~NAME` text come after the token.
            let mut lines = false;
            let mut done = from;
            for i in from..to {
                let t = &self.toks[i];
                if t.start < at || i < done {
                    continue;
                }
                let gap: String = c[at..t.start].iter().collect();
                let text: String = c[t.start..t.end].iter().collect();
                if lines && gap.contains('\n') {
                    out += &self.show_text(&gap, u, &user, owner);
                    lines = false;
                } else {
                    out += &gap;
                }
                lines |= text.starts_with("<<~");
                at = t.end;
                let instead = if let Some(given) = self.given(&self.toks, i, u) {
                    done = i + 4;
                    Some(given.to_string())
                } else if self.quoted(&self.toks, i) {
                    done = i + 2;
                    Some(format!("\"{}\"", u.word))
                } else {
                    self.option(&self.toks, i, u).map(|o| written(o, &user))
                };
                if let Some(text) = instead {
                    at = self.toks[done.max(i + 1) - 1].end;
                    out += &text;
                    continue;
                }
                // The name of a method, what follows a point and `name: value` are not those of the package.
                let own = i > 0 && (self.toks[i - 1].tok == Tok::Op(".") || self.toks[i - 1].tok == Tok::Ident("def".into()));
                let label = is_label(&self.toks, i);
                out += &match &t.tok {
                    Tok::Ident(n) => self.word(n, &u.word).or(full(&t.tok, own || label)).unwrap_or(text),
                    Tok::Const(n) if self.mark(n).is_some() => format!("{}{}", u.ty, self.mark(n).unwrap()),
                    Tok::Const(n) if self.own(n).is_some() => format!("{owner}{}", self.own(n).unwrap()),
                    Tok::Const(_) => full(&t.tok, own || label).unwrap_or(text),
                    Tok::Str(_) => self.show_text(&text, u, &user, owner),
                    _ => text,
                };
            }
            out
        };
        if !whole {
            let one = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
            return self.signatures.iter().map(|(a, b)| {
                let method = *a > 0 && self.toks[a - 1].tok == Tok::Ident("def".into());
                let memo = method && *a > 1 && self.toks[a - 2].tok == Tok::Ident("memo".into());
                one(piece(a - usize::from(method) - usize::from(memo), *b))
            }).collect();
        }
        let first = self.toks.iter().position(|t| t.tok != Tok::Newline).unwrap_or(0);
        // Without the `end` of the macro.
        let indent = if self.of.is_some() { "    " } else { "  " };
        piece(first, self.toks.len() - 1).trim_end().lines().map(|l| l.strip_prefix(indent).unwrap_or(l).to_string()).collect()
    }
    /// The words inside of the `#{}` of a text.
    fn show_text(&self, text: &str, u: &Use, user: &[char], owner: &str) -> String {
        let (mut out, mut word, mut depth) = (String::new(), String::new(), 0);
        let mut last = ' ';
        for c in text.chars().chain(['\0']) {
            if depth > 0 && (c.is_alphanumeric() || c == '_') {
                word.push(c);
                continue;
            }
            if !word.is_empty() {
                let option = self.options.iter().find(|o| o.1 == word).map(|(name, _)| u.options.iter().find(|o| o.name == *name));
                let same = if let Some(o) = option.filter(|_| last != '.') { Some(written(o, user)) } else if word == self.ty { Some(u.ty.clone()) } else if self.own(&word).is_some() { Some(owner.into()) } else { self.word(&word, &u.word) };
                out += &same.unwrap_or(std::mem::take(&mut word));
                word.clear();
            }
            depth += i32::from(c == '{' && (depth > 0 || last == '#')) - i32::from(c == '}' && depth > 0);
            last = c;
            out.push(c);
        }
        out.pop();
        out
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct Include {
    pub line: u32,
    pub name: String,
}
/// `MAX = 3` outside of the functions.
#[derive(Debug, Clone, PartialEq)]
pub struct Constant {
    pub line: u32,
    pub name: String,
    pub value: Expr,
}
#[derive(Debug, Default)]
pub struct File {
    pub constants: Vec<Constant>,
    pub structs: Vec<StructDef>,
    /// Their lines and names. Their methods are in `defs`.
    pub interfaces: Vec<(u32, String)>,
    /// The interfaces that include Record.
    pub records: Vec<String>,
    /// The other interfaces that each one includes.
    pub parents: Vec<(String, Vec<Include>)>,
    pub macros: Vec<Macro>,
    pub defs: Vec<Def>,
    pub main: Body,
    pub requires: Vec<(u32, String)>,
    /// The folders with texts in several languages, and the name of the type of each one.
    pub texts: Vec<(u32, String, String)>,
    pub imports: Vec<Import>,
    /// The files of its templates, without `.elume`.
    pub templates: Vec<(u32, String)>,
}
#[derive(Debug)]
pub struct Import {
    pub line: u32,
    pub name: String,
    pub alias: String,
}
/// What the names in a file refer to.
#[derive(Debug, Default, Clone)]
pub struct Scope {
    /// The package that the file belongs to, or nothing for the program itself.
    pub package: String,
    pub imports: std::collections::HashMap<String, String>,
    /// Its folder, where the paths of http.embed start from.
    pub dir: String,
}

pub const KEYWORDS: &[&str] = &[
    "def", "end", "struct", "if", "elsif", "else", "unless", "while", "do", "return", "true", "false", "spawn",
    "parallel", "and", "or", "not", "then", "nil", "enum", "case", "when", "begin", "rescue",
    "break", "next",
];

/// `MAX_SIZE`, and not `Order`.
pub fn is_constant(name: &str) -> bool {
    name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}
/// Checks that the value of a constant does not depend on when it runs, nor takes memory each time.
fn simple(e: &Expr) -> Res<()> {
    match &e.kind {
        Kind::Int(_) | Kind::Float(_) | Kind::Bool(_) => Ok(()),
        Kind::Const(n) if is_constant(n.rsplit('.').next().unwrap()) => Ok(()),
        Kind::Str(parts) if parts.iter().all(|p| matches!(p, StrPart::Lit(_))) => Ok(()),
        Kind::Neg(a) | Kind::Not(a) => simple(a),
        Kind::Bin(_, a, b) => simple(a).and_then(|_| simple(b)),
        _ => err(e.line, "a constant is a number, a text, true or false, or operations with them: for anything else write a function"),
    }
}
/// The name of the function that gives the value of a parameter without one.
pub fn default_key(of: &str, name: &str) -> String {
    format!("{of}({name})")
}
pub fn method_key(owner: Option<&str>, on_type: bool, name: &str) -> String {
    match owner {
        Some(o) => format!("{o}{}{name}", if on_type { "." } else { "#" }),
        None => name.into(),
    }
}

const ONLY_STRUCTS: &str = "only the methods of a struct, or of an interface for structs, can be memo";
/// Checks a method that keeps its result, if it is one.
fn can_keep(d: &Def) -> Res<()> {
    let why = match d {
        Def { memo: false, .. } => return Ok(()),
        Def { on_type: true, .. } => "cannot be a method of the type, because it keeps its result with each value",
        Def { params, .. } if !params.is_empty() => "cannot take parameters, because it keeps only one result",
        Def { ret: None, .. } => "needs the type that it returns, for example memo def total -> Int",
        d if d.name.ends_with('!') => "cannot change self, because it does not run every time",
        _ => return Ok(()),
    };
    err(d.line, format!("'{}' is memo, so it {why}", d.name))
}

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    /// The functions that give the values of parameters and fields without one.
    defaults: Vec<Def>,
    /// Where each field and method starts and ends, without its body, for macros.
    signatures: Vec<(usize, usize)>,
    /// In `test name do`, the block is for `test`.
    command: bool,
    /// The folder of the file, where its templates are looked for.
    dir: String,
    templates: Vec<(u32, String)>,
    /// That of the macro where it is, for `:field`.
    word: Option<String>,
    depth: u32,
}
/// The name of the function that a template becomes. Nobody can write it.
pub const RENDER: &str = "render ";

pub fn parse(src: &str, file: u32, dir: &str) -> Res<File> {
    parse_tokens(lex(src, file << lume_runtime::LINE_BITS | 1)?, src, dir)
}
/// `src` is where the tokens come from, for macros.
pub fn parse_tokens(toks: Vec<Token>, src: &str, dir: &str) -> Res<File> {
    let mut p = Parser::new(toks, dir);
    let mut file = File::default();
    loop {
        p.newlines();
        if p.peek() == &Tok::Eof {
            file.defs.append(&mut p.defaults);
            file.templates = p.templates;
            return Ok(file);
        }
        let line = p.line();
        if let (true, Tok::Str(parts)) = (p.is_kw("require"), p.peek2().clone()) {
            let [StrTok::Lit(path)] = parts.as_slice() else { return err(line, "the path of a require has to be plain text") };
            p.next();
            p.next();
            if p.kw("as") {
                let name = p.constant("a name for the type with the texts, as in require \"../locales\" as Texts")?;
                file.texts.push((line, path.clone(), name));
            } else {
                file.requires.push((line, path.clone()));
            }
        } else if let (true, Tok::Ident(name)) = (p.is_kw("import"), p.peek2().clone()) {
            p.next();
            p.next();
            let alias = if p.kw("as") { p.ident("another name for the package")? } else { name.clone() };
            file.imports.push(Import { line, name, alias });
        } else if p.kw("struct") {
            p.struct_def(&mut file)?;
        } else if p.kw("enum") {
            let e = p.enum_def(&mut file)?;
            file.structs.push(e);
        } else if p.is_kw("interface") && matches!(p.peek2(), Tok::Const(_)) {
            p.next();
            p.interface(&mut file, src)?;
        } else if p.starts_macro() {
            let m = p.macro_def(None, src)?;
            file.macros.push(m);
        } else if p.starts_memo() {
            return err(line, ONLY_STRUCTS);
        } else if p.kw("def") {
            let d = p.def(None)?;
            file.defs.push(d);
        } else if let (Tok::Const(name), Tok::Op("=")) = (p.peek().clone(), p.peek2()) {
            p.next();
            p.next();
            if !is_constant(&name) {
                return err(line, format!("a constant has its whole name in capitals, such as {}", name.to_uppercase()));
            }
            p.newlines();
            let value = p.expr()?;
            simple(&value)?;
            file.constants.push(Constant { line, name, value });
        } else {
            let s = p.statement()?;
            file.main.push(s);
        }
        p.end_of_statement()?;
    }
}

/// A path that starts from the folder `dir`, without the parts that go back.
pub fn join(dir: &str, path: &str) -> String {
    let mut parts: Vec<&str> = vec![];
    for p in dir.split('/').chain(path.split('/')).enumerate().filter(|(i, p)| *p != "." && (!p.is_empty() || *i == 0)).map(|p| p.1) {
        if p == ".." && parts.last().is_some_and(|l| *l != ".." && !l.is_empty()) {
            parts.pop();
        } else {
            parts.push(p);
        }
    }
    let first = parts.first().is_some_and(|p| p.is_empty()) && !dir.starts_with('/');
    parts[usize::from(first)..].join("/")
}

/// The function of a template, from its parameters with their parentheses and its
/// statements.
pub fn template(name: String, line: u32, params: Vec<Token>, mut body: Vec<Token>, yields: bool, dir: &str) -> Res<File> {
    let mut p = Parser::new(params, dir);
    let mut params = if p.op("(") { p.params(&name)? } else { vec![] };
    p.end_of_statement()?;
    if params.iter().any(|p| p.0.starts_with(['*', '&'])) {
        return err(line, "a template cannot take blocks or any number of values: the block of render is its yield");
    }
    if yields {
        params.push(("&content".into(), TypeAst::Block(vec![], Box::new(TypeAst::Name("String".into())))));
    }
    let last = body.last().map_or(line, |t| t.line);
    body.extend([Tok::Ident("end".into()), Tok::Newline, Tok::Eof].map(|tok| Token { tok, line: last, space: true, start: 0, end: 0 }));
    (p.toks, p.pos) = (body, 0);
    let body = Some(p.body(&["end"])?);
    let mut defs = p.defaults;
    defs.push(Def { line, name, owner: None, on_type: false, params, ret: Some(TypeAst::Name("String".into())), body, from: None, at: None, memo: false });
    Ok(File { defs, templates: p.templates, ..Default::default() })
}

impl Parser {
    fn new(toks: Vec<Token>, dir: &str) -> Parser {
        Parser { toks, pos: 0, defaults: vec![], signatures: vec![], command: false, dir: dir.into(), templates: vec![], word: None, depth: 0 }
    }
    /// One more level from here. Those of a chain such as a + b + c are inside of `deeper`, which goes back.
    fn level(&mut self) -> Res<()> {
        self.depth += 1;
        if self.depth > DEEPEST { too_deep(self.line()) } else { Ok(()) }
    }
    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let before = self.depth;
        let done = self.level().and_then(|_| read(self));
        self.depth = before;
        done
    }
    /// The name of the function that `render "show"` calls, which is that of a file.
    fn render(&mut self, line: u32, name: String, args: &mut Vec<(Option<String>, Expr)>) -> Res<String> {
        if name != "render" {
            return Ok(name);
        }
        let path = match args.first() {
            Some((None, Expr { kind: Kind::Str(parts), .. })) => match parts.as_slice() {
                [StrPart::Lit(path)] => path.clone(),
                _ => return err(line, "the name of a template has to be plain text, because it is compiled with the program"),
            },
            _ => return err(line, "render needs the name of a template, for example render(\"show\", title: \"Hello\")"),
        };
        args.remove(0);
        let file = join(&self.dir, &path) + ".html";
        self.templates.push((line, file.clone()));
        Ok(format!("{RENDER}{file}"))
    }
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek2(&self) -> &Tok {
        &self.toks[(self.pos + 1).min(self.toks.len() - 1)].tok
    }
    fn space(&self) -> bool {
        self.toks[self.pos].space
    }
    fn line(&self) -> u32 {
        self.toks[self.pos].line
    }
    fn next(&mut self) -> Tok {
        let t = self.toks[self.pos].tok.clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is_kw(&self, k: &str) -> bool {
        matches!(self.peek(), Tok::Ident(s) if s == k)
    }
    fn kw(&mut self, k: &str) -> bool {
        let yes = self.is_kw(k);
        if yes {
            self.next();
        }
        yes
    }
    fn is_op(&self, o: &str) -> bool {
        matches!(self.peek(), Tok::Op(s) if *s == o)
    }
    fn op(&mut self, o: &str) -> bool {
        let yes = self.is_op(o);
        if yes {
            self.next();
        }
        yes
    }
    fn unexpected<T>(&self, wanted: &str) -> Res<T> {
        let found = match self.peek() {
            Tok::Eof => "end of input".to_string(),
            Tok::Newline => "end of line".to_string(),
            Tok::Ident(s) | Tok::Const(s) => format!("'{s}'"),
            Tok::Op(o) => format!("'{o}'"),
            Tok::Int(n) => n.to_string(),
            Tok::Float(n) => n.to_string(),
            Tok::Str(_) => "a string".into(),
        };
        let rest_empty = self.toks[self.pos..].iter().all(|t| matches!(t.tok, Tok::Newline | Tok::Eof));
        let msg = format!("expected {wanted}, found {found}");
        let (line, msg) = match hints::syntax(&self.toks, self.pos, wanted) {
            Some((line, how)) if line == self.line() => (line, format!("{msg}: {how}")),
            Some(other) => other,
            None => (self.line(), msg),
        };
        Err(Error { line, msg, incomplete: rest_empty })
    }
    fn expect(&mut self, o: &str) -> Res<()> {
        if self.op(o) {
            Ok(())
        } else {
            self.unexpected(&format!("'{o}'"))
        }
    }
    fn newlines(&mut self) {
        while self.peek() == &Tok::Newline {
            self.next();
        }
    }
    fn end_of_statement(&mut self) -> Res<()> {
        if matches!(self.peek(), Tok::Newline | Tok::Eof) {
            Ok(())
        } else {
            self.unexpected("end of line")
        }
    }
    fn ident(&mut self, what: &str) -> Res<String> {
        match self.peek().clone() {
            Tok::Ident(s) if !KEYWORDS.contains(&s.as_str()) => {
                self.next();
                Ok(s)
            }
            _ => self.unexpected(what),
        }
    }
    fn constant(&mut self, what: &str) -> Res<String> {
        match self.peek().clone() {
            Tok::Const(n) if !n.ends_with(['?', '!']) => {
                self.next();
                Ok(n)
            }
            _ => self.unexpected(what),
        }
    }
    fn enum_def(&mut self, file: &mut File) -> Res<StructDef> {
        let line = self.line();
        let name = self.constant("a name for the enum")?;
        let params = self.type_params()?;
        self.end_of_statement()?;
        let (mut variants, mut includes): (Vec<(String, Vec<_>)>, _) = (vec![], vec![]);
        loop {
            self.newlines();
            if self.kw("end") {
                break;
            }
            if self.starts_memo() {
                return err(self.line(), ONLY_STRUCTS);
            }
            if self.kw("def") {
                let d = self.def(Some(name.clone()))?;
                file.defs.push(d);
                self.end_of_statement()?;
                continue;
            }
            if self.include(&mut includes)? {
                continue;
            }
            let v = self.constant("a variant, which starts with a capital letter,")?;
            if variants.iter().any(|(n, _)| *n == v) {
                return err(self.line(), format!("duplicate variant '{v}'"));
            }
            let fields = if self.op("(") { self.params(&format!("{name}.{v}"))? } else { vec![] };
            if fields.last().is_some_and(|f| f.0.starts_with(['*', '&'])) {
                return err(self.line(), "only functions can take blocks or any number of values");
            }
            for (i, (n, _)) in fields.iter().enumerate() {
                if fields[..i].iter().any(|(m, _)| m == n) {
                    return err(self.line(), format!("duplicate field '{n}'"));
                }
            }
            variants.push((v, fields));
            self.end_of_statement()?;
        }
        if variants.is_empty() {
            return err(line, format!("enum {name} needs at least one variant"));
        }
        Ok(StructDef { line, name, params, fields: vec![], variants, includes, uses: vec![] })
    }
    fn case(&mut self) -> Res<Kind> {
        let subject = self.expr()?;
        self.newlines();
        let mut arms = vec![];
        while self.kw("when") {
            let mut patterns = vec![];
            loop {
                patterns.push(self.pattern()?);
                if !self.op(",") {
                    break;
                }
                self.newlines();
            }
            if !self.kw("then") {
                self.end_of_statement()?;
            }
            arms.push(Arm { patterns, body: self.body(&["end", "when", "else"])? });
        }
        if arms.is_empty() {
            return self.unexpected("'when'");
        }
        let other = if self.kw("else") { Some(self.body(&["end"])?) } else { None };
        if !self.kw("end") {
            return self.unexpected("'end'");
        }
        Ok(Kind::Case(Box::new(subject), arms, other))
    }
    fn pattern(&mut self) -> Res<Pattern> {
        // `MIN..MAX` and `http.MAX` are values.
        let value = matches!((self.peek(), self.peek2()), (Tok::Const(n), Tok::Op(op)) if is_constant(n) && !["(", ","].contains(op));
        if value || !matches!(self.peek(), Tok::Const(_)) {
            return Ok(Pattern::Value(self.expr()?));
        }
        let line = self.line();
        let name = self.constant("a variant")?;
        let mut fields = None;
        if self.op("(") {
            let names = fields.insert(vec![]);
            while !self.op(")") {
                names.push(self.ident("a variable or _")?);
                if !self.is_op(")") {
                    self.expect(",")?;
                }
            }
        }
        Ok(Pattern::Variant { line, name, fields })
    }
    /// `[A, B]` after the name of a struct or an enum.
    fn type_params(&mut self) -> Res<Vec<String>> {
        let mut params = vec![];
        if self.op("[") {
            loop {
                let p = self.constant("a capital letter, such as T, or an interface")?;
                if params.contains(&p) {
                    return err(self.line(), format!("duplicate type '{p}'"));
                }
                params.push(p);
                if self.op("]") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(params)
    }
    /// `Order]` after `Page[`.
    fn type_args(&mut self) -> Res<Vec<TypeAst>> {
        let mut args = vec![];
        loop {
            args.push(self.type_ast()?);
            if self.op("]") {
                return Ok(args);
            }
            self.expect(",")?;
        }
    }
    fn struct_def(&mut self, file: &mut File) -> Res<()> {
        let line = self.line();
        let Tok::Const(name) = self.peek().clone() else { return self.unexpected("a struct name") };
        self.next();
        let params = self.type_params()?;
        let Members { fields, includes, uses } = self.members(&name, file)?;
        file.structs.push(StructDef { line, name, params, fields, variants: vec![], includes, uses });
        Ok(())
    }
    /// What a struct has, up to its end. The methods go to `file`.
    fn members(&mut self, name: &str, file: &mut File) -> Res<Members> {
        let mut out = Members::default();
        loop {
            self.newlines();
            if self.kw("end") {
                return Ok(out);
            }
            if self.include(&mut out.includes)? || !self.starts_memo() && self.use_macro(&mut out)? {
                continue;
            }
            let memo = self.memo();
            if self.kw("def") {
                let mut d = self.def(Some(name.into()))?;
                d.memo = memo;
                can_keep(&d)?;
                file.defs.push(d);
            } else {
                let start = self.pos;
                let field = self.ident("a field, a method or 'end'")?;
                self.expect(":")?;
                let ty = self.type_ast()?;
                self.default(name, &field, &ty)?;
                self.signatures.push((start, self.pos));
                if out.fields.iter().any(|(n, _)| *n == field) {
                    return err(self.line(), format!("duplicate field '{field}'"));
                }
                out.fields.push((field, ty));
            }
            self.end_of_statement()?;
        }
    }
    /// `has_many comments: Comment` in a struct.
    fn use_macro(&mut self, to: &mut Members) -> Res<bool> {
        let (Tok::Ident(first), Tok::Ident(_) | Tok::Op(".")) = (self.peek().clone(), self.peek2()) else { return Ok(false) };
        if KEYWORDS.contains(&first.as_str()) {
            return Ok(false);
        }
        let line = self.line();
        self.next();
        let name = if self.op(".") { format!("{first}.{}", self.ident("the name of a macro")?) } else { first };
        let word = self.ident("a name, as in has_many comments: Comment")?;
        let mut ty = String::new();
        if self.op(":") {
            let TypeAst::Name(name_of) = self.type_ast()? else { return err(line, format!("{name} needs the name of a struct, as in {name} {word}: Comment")) };
            ty = name_of;
        }
        let mut options = vec![];
        while self.op(",") {
            self.newlines();
            let line = self.line();
            let name = self.label()?;
            self.newlines();
            let start = self.pos;
            let value = self.expr()?;
            options.push(Opt { line, name, value, toks: Written(self.toks[start..self.pos].to_vec()) });
        }
        to.uses.push(Use { line, name, word, ty, options, at: to.fields.len() });
        self.end_of_statement()?;
        Ok(true)
    }
    /// `length:`. It can be a word of the language, as in `if:`.
    fn label(&mut self) -> Res<String> {
        let Tok::Ident(name) = self.peek().clone() else { return self.unexpected("the name of an option, as in length: 80") };
        self.next();
        self.expect(":")?;
        Ok(name)
    }
    fn starts_memo(&self) -> bool {
        self.is_kw("memo") && matches!(self.peek2(), Tok::Ident(n) if n == "def")
    }
    /// The word before a method that keeps its result.
    fn memo(&mut self) -> bool {
        let found = self.starts_memo();
        if found {
            self.next();
        }
        found
    }
    fn starts_macro(&self) -> bool {
        self.is_kw("macro") && matches!(self.peek2(), Tok::Ident(_))
    }
    /// `macro has_many(rows: Row)`, and what it adds to a struct.
    fn macro_def(&mut self, of: Option<String>, src: &str) -> Res<Macro> {
        self.next();
        let line = self.line();
        let name = self.ident("a name for the macro")?;
        self.expect("(")?;
        let word = self.ident("a word that stands for a name, as in macro has_many(rows: Row)")?;
        let ty = if self.op(":") { self.constant("a word that stands for a type, as in macro has_many(rows: Row)")? } else { String::new() };
        let mut options: Vec<(String, String)> = vec![];
        while self.op(",") {
            self.newlines();
            let label = if self.peek2() == &Tok::Op(":") { Some(self.label()?) } else { None };
            let own = self.ident("the name of an option")?;
            let label = label.unwrap_or(own.clone());
            if own == word || options.iter().any(|o| o.0 == label || o.1 == own) {
                return err(self.line(), format!("duplicate option '{own}'"));
            }
            options.push((label, own));
        }
        self.newlines();
        self.expect(")")?;
        self.end_of_statement()?;
        let (start, known) = (self.pos, (self.defaults.len(), self.signatures.len()));
        let mut inside = File::default();
        self.word = Some(word.clone());
        let members = self.members("Self", &mut inside);
        self.word = None;
        let members = members?;
        if let Some(line) = members.includes.first().map(|i| i.line).or(members.uses.first().map(|u| u.line)) {
            return err(line, "a macro only has fields and methods");
        }
        if self.templates.iter().any(|t| t.0 >= line) {
            return err(line, "a macro cannot use templates");
        }
        inside.defs.extend(self.defaults.drain(known.0..));
        let signatures = self.signatures.drain(known.1..).map(|(a, b)| (a - start, b - start)).collect();
        let toks = self.toks[start..self.pos].to_vec();
        let last = self.toks[self.pos - 1].line;
        Ok(Macro { of, line, last, name, word, ty, options, toks, signatures, src: src.into(), members: format!("{:?} {:?}", members.fields, inside.defs) })
    }
    /// `include Priced`. It can also be the name of a field.
    fn include(&mut self, to: &mut Vec<Include>) -> Res<bool> {
        if !self.is_kw("include") || self.peek2() == &Tok::Op(":") {
            return Ok(false);
        }
        let line = self.line();
        self.next();
        let TypeAst::Name(name) = self.type_ast()? else { return err(line, "include needs the name of an interface") };
        to.push(Include { line, name });
        self.end_of_statement()?;
        Ok(true)
    }
    /// `= 3` after a parameter or a field of `of`.
    fn default(&mut self, of: &str, name: &str, ty: &TypeAst) -> Res<()> {
        let line = self.line();
        if self.op("=") {
            self.newlines();
            let body = Some(vec![self.expr()?]);
            self.defaults.push(Def { line, name: default_key(of, name), owner: None, on_type: false, params: vec![], ret: Some(ty.clone()), body, from: None, at: None, memo: false });
        }
        Ok(())
    }
    fn params(&mut self, of: &str) -> Res<Vec<(String, TypeAst)>> {
        let line = self.line();
        let mut params = vec![];
        self.newlines();
        while !self.op(")") {
            if self.op("&") {
                let p = self.ident("a name for the block")?;
                if !self.op(":") {
                    return err(line, format!("the block needs a type, for example &{p}: Int -> String"));
                }
                let (takes, gives) = self.arrow()?;
                params.push((format!("&{p}"), TypeAst::Block(takes, gives)));
                self.newlines();
                self.expect(")")?;
                return Ok(params);
            }
            let all = self.op("*");
            let named = all && self.op("*");
            let p = self.ident("a parameter")?;
            if !self.op(":") {
                return err(line, format!("parameter '{p}' needs a type, for example {p}: Int"));
            }
            let ty = self.type_ast()?;
            self.newlines();
            // The mark stays in the name, so that calls and the console see it.
            if all {
                let (mark, ty) = match named {
                    true => ("**", TypeAst::Hash(Box::new(TypeAst::Name("String".into())), Box::new(ty))),
                    false => ("*", TypeAst::Array(Box::new(ty))),
                };
                params.push((format!("{mark}{p}"), ty));
                self.op(",");
                self.newlines();
                if named || !self.is_op("*") {
                    self.expect(")")?;
                    return Ok(params);
                }
                // After the values without a name, only those with one.
                if self.peek2() != &Tok::Op("*") {
                    return err(line, format!("*{p} already takes all the values without a name"));
                }
                continue;
            }
            self.default(of, &p, &ty)?;
            params.push((p, ty));
            if !self.is_op(")") {
                self.expect(",")?;
                self.newlines();
            }
        }
        Ok(params)
    }
    fn interface(&mut self, file: &mut File, src: &str) -> Res<()> {
        let line = self.line();
        let name = self.constant("a name for the interface")?;
        let before = (file.defs.len(), file.macros.len());
        self.end_of_statement()?;
        let mut includes = vec![];
        loop {
            self.newlines();
            if self.kw("end") {
                break;
            }
            if self.include(&mut includes)? {
                continue;
            }
            if self.starts_macro() {
                let m = self.macro_def(Some(name.clone()), src)?;
                if file.macros[before.1..].iter().any(|o| o.name == m.name) {
                    return err(m.line, format!("the macro '{}' is already defined", m.name));
                }
                file.macros.push(m);
                self.end_of_statement()?;
                continue;
            }
            let memo = self.memo();
            if !self.kw("def") {
                return self.unexpected("the first line of a method, a macro or 'end'");
            }
            let known = self.defaults.len();
            let mut d = self.signature(Some(name.clone()))?;
            d.memo = memo;
            can_keep(&d)?;
            self.end_of_statement()?;
            self.newlines();
            // Without a body, what comes next is another method, a macro or the end of the interface.
            if !self.is_kw("def") && !self.is_kw("end") && !self.starts_macro() && !self.starts_memo() {
                d.body = Some(self.body(&["end"])?);
                self.next();
                self.end_of_statement()?;
            } else if memo {
                return err(d.line, "a memo method needs a body, because without one each type says how it does it");
            } else if let Some(d) = self.defaults.get(known) {
                return err(d.line, "the methods of an interface without a body cannot have default values, because each type has its own");
            }
            file.defs.push(d);
        }
        if (file.defs.len(), file.macros.len()) == before && includes.is_empty() {
            return err(line, format!("interface {name} needs at least one method or macro"));
        }
        let (record, others): (Vec<_>, Vec<_>) = includes.into_iter().partition(|i| i.name == "Record");
        if !record.is_empty() {
            file.records.push(name.clone());
        }
        file.parents.push((name.clone(), others));
        file.interfaces.push((line, name));
        Ok(())
    }
    fn def(&mut self, owner: Option<String>) -> Res<Def> {
        let start = self.pos;
        let mut d = self.signature(owner)?;
        self.signatures.push((start, self.pos));
        self.end_of_statement()?;
        d.body = Some(self.body(&["end"])?);
        self.next();
        Ok(d)
    }
    fn signature(&mut self, owner: Option<String>) -> Res<Def> {
        let line = self.line();
        let on_type = owner.is_some() && self.is_kw("self") && self.peek2() == &Tok::Op(".");
        if on_type {
            self.next();
            self.next();
        }
        let name = self.ident("a function name")?;
        if owner.is_none() && name == "render" {
            return err(line, "render is for templates: choose another name");
        }
        let of = method_key(owner.as_deref(), on_type, &name);
        let params = if self.op("(") { self.params(&of)? } else { vec![] };
        let ret = if self.op("->") { Some(self.type_ast()?) } else { None };
        Ok(Def { line, name, owner, on_type, params, ret, body: None, from: None, at: None, memo: false })
    }
    /// `Int, String -> Bool`
    fn arrow(&mut self) -> Res<(Vec<TypeAst>, Box<TypeAst>)> {
        let mut takes = vec![];
        while !self.op("->") {
            takes.push(self.type_ast()?);
            if self.is_op(")") {
                return err(self.line(), "these parentheses are for the type of a function, such as (Int -> String). For one type or another, use an enum");
            }
            if !self.is_op("->") {
                self.expect(",")?;
            }
        }
        Ok((takes, Box::new(self.type_ast()?)))
    }
    fn type_ast(&mut self) -> Res<TypeAst> {
        let t = self.deeper(Self::plain_type)?;
        if self.is_op("|") && matches!(self.peek2(), Tok::Const(_)) {
            return err(self.line(), "a value has only one type: for one or another, use an enum");
        }
        Ok(if self.op("?") { TypeAst::Opt(Box::new(t)) } else { t })
    }
    fn plain_type(&mut self) -> Res<TypeAst> {
        if let (Tok::Ident(package), Tok::Op(".")) = (self.peek().clone(), self.peek2()) {
            self.next();
            self.next();
            let Tok::Const(n) = self.peek().clone() else { return self.unexpected("a type") };
            self.next();
            let name = format!("{package}.{}", n.trim_end_matches('?'));
            if !n.ends_with('?') && self.op("[") {
                return Ok(TypeAst::Of(name, self.type_args()?));
            }
            let name = TypeAst::Name(name);
            return Ok(if n.ends_with('?') { TypeAst::Opt(Box::new(name)) } else { name });
        }
        match self.peek().clone() {
            Tok::Const(n) => {
                self.next();
                // The lexer reads `Order?` as one word.
                Ok(match n.strip_suffix('?') {
                    Some(n) => TypeAst::Opt(Box::new(TypeAst::Name(n.into()))),
                    None if self.op("[") => TypeAst::Of(n, self.type_args()?),
                    None => TypeAst::Name(n),
                })
            }
            Tok::Op("(") => {
                self.next();
                let (takes, gives) = self.arrow()?;
                self.expect(")")?;
                Ok(TypeAst::Fn(takes, gives))
            }
            Tok::Op("[") => {
                self.next();
                let t = self.type_ast()?;
                self.expect("]")?;
                Ok(TypeAst::Array(Box::new(t)))
            }
            Tok::Op("{") => {
                self.next();
                let mut items = vec![];
                loop {
                    let name = match (self.peek().clone(), self.peek2()) {
                        (Tok::Ident(n), Tok::Op(":")) => {
                            self.next();
                            self.next();
                            Some(n)
                        }
                        _ => None,
                    };
                    let ty = self.type_ast()?;
                    if items.is_empty() && name.is_none() && self.op("=>") {
                        let value = self.type_ast()?;
                        self.expect("}")?;
                        return Ok(TypeAst::Hash(Box::new(ty), Box::new(value)));
                    }
                    items.push((name, ty));
                    if self.op("}") {
                        return Ok(TypeAst::Tuple(items));
                    }
                    self.expect(",")?;
                }
            }
            _ => self.unexpected("a type"),
        }
    }
    /// Parses statements up to (not including) one of the `stop` words.
    fn body(&mut self, stop: &[&str]) -> Res<Body> {
        let mut out = vec![];
        loop {
            self.newlines();
            if stop.iter().any(|s| if *s == "}" { self.is_op(s) } else { self.is_kw(s) }) {
                return Ok(out);
            }
            if self.peek() == &Tok::Eof {
                return self.unexpected(&format!("'{}'", stop[0]));
            }
            out.push(self.statement()?);
            let done = stop.iter().any(|s| if *s == "}" { self.is_op(s) } else { self.is_kw(s) });
            if !done {
                self.end_of_statement()?;
            }
        }
    }
    /// `:field` in a macro.
    fn names_field(&self, after: usize) -> bool {
        let [Some(a), Some(b)] = [0, 1].map(|n| self.toks.get(self.pos + after + n)) else { return false };
        a.tok == Tok::Op(":") && !b.space && matches!(&b.tok, Tok::Ident(n) if Some(n) == self.word.as_ref())
    }
    fn starts_expr(&self) -> bool {
        self.space()
            && match self.peek() {
                Tok::Int(_) | Tok::Float(_) | Tok::Str(_) | Tok::Const(_) => true,
                Tok::Ident(s) => !KEYWORDS.contains(&s.as_str()) || ["true", "false", "nil", "not", "parallel", "case", "begin"].contains(&s.as_str()),
                Tok::Op("[" | "(" | "!" | "->") => true,
                Tok::Op("-") => !self.toks[self.pos + 1].space,
                Tok::Op(":") => self.names_field(0),
                _ => false,
            }
    }
    fn statement(&mut self) -> Res<Expr> {
        self.deeper(Self::modified)
    }
    /// A statement with the conditions that go after it.
    fn modified(&mut self) -> Res<Expr> {
        let mut s = self.simple_statement()?;
        loop {
            let line = self.line();
            let kind = if self.kw("if") {
                Kind::If(Box::new(self.expr()?), vec![s], None)
            } else if self.kw("unless") {
                Kind::If(Box::new(not(self.expr()?)), vec![s], None)
            } else {
                return Ok(s);
            };
            s = Expr { line, kind };
            self.level()?;
        }
    }
    /// The value after a `return` or a `next`, if there is one.
    fn result(&mut self) -> Res<Option<Box<Expr>>> {
        let ends = ["if", "unless", "end", "else", "elsif", "when", "rescue"].iter().any(|k| self.is_kw(k));
        if ends || matches!(self.peek(), Tok::Newline | Tok::Eof | Tok::Op("}")) {
            return Ok(None);
        }
        Ok(Some(Box::new(self.expr()?)))
    }
    fn simple_statement(&mut self) -> Res<Expr> {
        let line = self.line();
        let e = |kind| Ok(Expr { line, kind });
        if self.kw("return") {
            return e(Kind::Return(self.result()?));
        }
        if self.kw("next") {
            return e(Kind::Next(self.result()?));
        }
        if self.kw("break") {
            return e(Kind::Break);
        }
        if let (Tok::Ident(name), next) = (self.peek().clone(), self.peek2().clone()) {
            if !KEYWORDS.contains(&name.as_str()) {
                if next == Tok::Op(":") && !(self.toks[self.pos + 1].space && self.names_field(1)) {
                    self.next();
                    self.next();
                    let ty = self.type_ast()?;
                    self.expect("=")?;
                    self.newlines();
                    return e(Kind::Declare(name, ty, Box::new(self.expr()?)));
                }
                if next == Tok::Op(",") {
                    let mut names = vec![name];
                    self.next();
                    while self.op(",") {
                        names.push(self.ident("a variable")?);
                    }
                    self.expect("=")?;
                    self.newlines();
                    return e(Kind::Destructure(names, Box::new(self.expr()?)));
                }
            }
        }
        // `puts -1` is a call, while `a -1` stays a subtraction.
        let puts_neg = matches!(self.peek(), Tok::Ident(s) if s == "puts") && {
            let save = self.pos;
            self.next();
            let yes = self.is_op("-") && self.starts_expr();
            self.pos = save;
            yes
        };
        let mut left = if puts_neg {
            self.next();
            Expr { line, kind: Kind::Name("puts".into()) }
        } else {
            self.expr()?
        };
        if self.starts_expr() {
            let (recv, name) = match left.kind {
                Kind::Name(name) => (None, name),
                Kind::Call { recv, name, args, block: None } if args.is_empty() => (recv, name),
                _ => return self.unexpected("end of line"),
            };
            let mut args = self.args(None)?;
            let block = self.block()?;
            let name = if recv.is_none() { self.render(line, name, &mut args)? } else { name };
            left = Expr { line, kind: Kind::Call { recv, name, args, block } };
        }
        if self.op("=") {
            self.newlines();
            let v = self.expr()?;
            return e(Kind::Assign(Box::new(left), Box::new(v)));
        }
        for op in UPDATES {
            if self.op(op) {
                self.newlines();
                let v = Expr { line, kind: Kind::Bin(op, Box::new(e(Kind::Nil)?), Box::new(self.expr()?)) };
                return e(Kind::Assign(Box::new(left), Box::new(v)));
            }
        }
        if self.op("<<") {
            let v = self.expr()?;
            return e(Kind::Call { recv: Some(Box::new(left)), name: "push!".into(), args: vec![(None, v)], block: None });
        }
        Ok(left)
    }
    pub fn expr(&mut self) -> Res<Expr> {
        self.deeper(|p| {
            let line = p.line();
            let cond = p.binary(0)?;
            if !p.op("?") {
                return Ok(cond);
            }
            p.newlines();
            let one = p.expr()?;
            if !p.op(":") {
                return p.unexpected("':' and the other value");
            }
            p.newlines();
            let other = p.expr()?;
            Ok(Expr { line, kind: Kind::If(Box::new(cond), vec![one], Some(vec![other])) })
        })
    }
    fn binary(&mut self, level: usize) -> Res<Expr> {
        const LEVELS: &[&[&str]] = &[
            &["||", "or"],
            &["&&", "and"],
            &["==", "!="],
            &["<", "<=", ">", ">="],
            &["..", "..."],
            &["+", "-"],
            &["*", "/", "%"],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        loop {
            let line = self.line();
            let Some(op) = LEVELS[level].iter().find(|o| self.is_op(o) || (o.starts_with(['o', 'a']) && self.is_kw(o)))
            else {
                return Ok(left);
            };
            self.next();
            self.newlines();
            self.level()?;
            let right = Box::new(self.binary(level + 1)?);
            let left_box = Box::new(left);
            let kind = match *op {
                ".." => Kind::Range(left_box, right, true),
                "..." => Kind::Range(left_box, right, false),
                "or" => Kind::Bin("||", left_box, right),
                "and" => Kind::Bin("&&", left_box, right),
                op => Kind::Bin(op, left_box, right),
            };
            left = Expr { line, kind };
        }
    }
    fn unary(&mut self) -> Res<Expr> {
        let line = self.line();
        if self.op("-") {
            let e = self.deeper(Self::unary)?;
            let kind = match e.kind {
                Kind::Int(n) => Kind::Int(-n),
                Kind::Float(n) => Kind::Float(-n),
                _ => Kind::Neg(Box::new(e)),
            };
            return Ok(Expr { line, kind });
        }
        if self.op("!") || self.kw("not") {
            return Ok(not(self.deeper(Self::unary)?));
        }
        if self.kw("spawn") {
            return Ok(Expr { line, kind: Kind::Spawn(Box::new(self.expr()?)) });
        }
        self.deeper(Self::postfix)
    }
    fn args(&mut self, close: Option<&str>) -> Res<Vec<(Option<String>, Expr)>> {
        let outside = std::mem::replace(&mut self.command, close.is_none());
        let args = self.args_until(close);
        self.command = outside;
        args
    }
    fn args_until(&mut self, close: Option<&str>) -> Res<Vec<(Option<String>, Expr)>> {
        let mut args = vec![];
        loop {
            if let Some(c) = close {
                self.newlines();
                if self.op(c) || c == ")" && self.is_op("&.") {
                    return Ok(args);
                }
            }
            let name = match (self.peek().clone(), self.peek2()) {
                (Tok::Ident(n), Tok::Op(":")) => {
                    self.next();
                    self.next();
                    Some(n)
                }
                (Tok::Op("*"), _) if close.is_some() => {
                    self.next();
                    Some(if self.op("*") { "**" } else { "*" }.into())
                }
                _ => None,
            };
            args.push((name, self.expr()?));
            if let Some(c) = close {
                self.newlines();
                if self.op(c) {
                    return Ok(args);
                }
                self.expect(",")?;
            } else if !self.op(",") {
                return Ok(args);
            } else {
                self.newlines();
            }
        }
    }
    /// The rest of a tuple or a hash.
    fn braces(&mut self, line: u32) -> Res<Kind> {
        let (mut items, mut pairs) = (vec![], vec![]);
        self.newlines();
        while !self.op("}") {
            let name = match (self.peek().clone(), self.peek2()) {
                (Tok::Ident(n), Tok::Op(":")) => {
                    self.next();
                    self.next();
                    Some(n)
                }
                _ => None,
            };
            let first = self.expr()?;
            if name.is_none() && self.op("=>") {
                self.newlines();
                pairs.push((first, self.expr()?));
            } else {
                items.push((name, first));
            }
            self.newlines();
            if !self.is_op("}") {
                self.expect(",")?;
                self.newlines();
            }
        }
        match (items.is_empty(), pairs.is_empty()) {
            (false, false) => err(line, "this mixes a tuple and a hash: every value needs a key"),
            (false, true) => Ok(Kind::Tuple(items)),
            _ => Ok(Kind::Hash(pairs)),
        }
    }
    fn block(&mut self) -> Res<Option<Block>> {
        let stop = if self.op("{") {
            "}"
        } else if self.kw("do") {
            "end"
        } else {
            return Ok(None);
        };
        let mut params = vec![];
        if self.op("|") {
            loop {
                params.push(self.ident("a block parameter")?);
                if self.op("|") {
                    break;
                }
                self.expect(",")?;
            }
        }
        let outside = std::mem::replace(&mut self.command, false);
        let body = self.body(&[stop])?;
        self.command = outside;
        self.next();
        Ok(Some(Block { params, body }))
    }
    fn postfix(&mut self) -> Res<Expr> {
        let mut e = self.primary()?;
        loop {
            let line = self.line();
            if let (Kind::Name(package), true, Tok::Const(n)) = (&e.kind, self.is_op("."), self.peek2().clone()) {
                // A type of a package: http.Response
                self.next();
                self.next();
                e = Expr { line, kind: Kind::Const(format!("{package}.{n}")) };
            } else if self.op(".") {
                let name = match self.peek().clone() {
                    // A variant: Payment.Card("4242")
                    Tok::Const(n) if matches!(e.kind, Kind::Const(_) | Kind::Generic(..)) => {
                        self.next();
                        n
                    }
                    _ => self.ident("a method name")?,
                };
                let (args, block) = self.call_rest()?;
                e = Expr { line, kind: Kind::Call { recv: Some(Box::new(e)), name, args, block } };
            } else if self.op("&.") {
                let name = self.ident("a method name")?;
                let (args, block) = self.call_rest()?;
                let it = Expr { line, kind: Kind::Name(MAYBE.into()) };
                let call = Expr { line, kind: Kind::Call { recv: Some(Box::new(it)), name, args, block } };
                e = Expr { line, kind: Kind::Safe(Box::new(e), Box::new(call)) };
            } else if self.is_op("[") && !self.space() {
                self.next();
                if let Kind::Const(n) = &e.kind {
                    e = Expr { line, kind: Kind::Generic(n.clone(), self.type_args()?) };
                    continue;
                }
                self.newlines();
                let i = self.expr()?;
                self.newlines();
                self.expect("]")?;
                e = Expr { line, kind: Kind::Index(Box::new(e), Box::new(i)) };
            } else {
                return Ok(e);
            }
            self.level()?;
        }
    }
    #[allow(clippy::type_complexity)]
    fn call_rest(&mut self) -> Res<(Vec<(Option<String>, Expr)>, Option<Block>)> {
        let mut args = vec![];
        if self.is_op("(") && !self.space() {
            self.next();
            args = self.args(Some(")"))?;
            // After the `)`, it is a call on the result.
            if self.toks[self.pos - 1].tok != Tok::Op(")") && self.op("&.") {
                // xs.map(&.total) is short for xs.map { |it| it.total }
                let line = self.line();
                let name = self.ident("a method name")?;
                self.expect(")")?;
                let it = Expr { line, kind: Kind::Name("it".into()) };
                let call = Kind::Call { recv: Some(Box::new(it)), name, args: vec![], block: None };
                return Ok((args, Some(Block { params: vec!["it".into()], body: vec![Expr { line, kind: call }] })));
            }
        }
        Ok((args, self.block()?))
    }
    fn primary(&mut self) -> Res<Expr> {
        let line = self.line();
        let e = |kind| Ok(Expr { line, kind });
        // `x = yield y` works without parentheses, as in Ruby.
        if self.peek() == &Tok::Ident("yield".into()) && self.peek2() != &Tok::Op("(") {
            self.next();
            let args = if self.starts_expr() { self.args(None)? } else { vec![] };
            return e(Kind::Call { recv: None, name: "yield".into(), args, block: None });
        }
        match self.peek().clone() {
            Tok::Int(n) => {
                self.next();
                e(Kind::Int(n))
            }
            Tok::Float(n) => {
                self.next();
                e(Kind::Float(n))
            }
            Tok::Str(parts) => {
                self.next();
                let mut out = vec![];
                for p in parts {
                    out.push(match p {
                        StrTok::Lit(s) => StrPart::Lit(s),
                        StrTok::Code(toks) => {
                            let mut p = Parser::new(toks, &self.dir);
                            p.word = self.word.clone();
                            p.depth = self.depth;
                            let e = p.expr()?;
                            p.end_of_statement()?;
                            self.templates.append(&mut p.templates);
                            StrPart::Code(e)
                        }
                    });
                }
                e(Kind::Str(out))
            }
            Tok::Const(n) => {
                self.next();
                e(Kind::Const(n))
            }
            Tok::Op("(") => {
                self.next();
                self.newlines();
                let inner = self.expr()?;
                self.newlines();
                self.expect(")")?;
                Ok(inner)
            }
            Tok::Op("[") => {
                self.next();
                let items = self.args(Some("]"))?;
                e(Kind::Array(items.into_iter().map(|(_, e)| e).collect()))
            }
            Tok::Op(":") if self.names_field(0) => {
                self.next();
                self.next();
                e(Kind::Str(vec![]))
            }
            Tok::Op("->") => {
                self.next();
                let mut params = vec![];
                if self.op("(") {
                    while !self.op(")") {
                        let name = self.ident("a parameter")?;
                        let ty = if self.op(":") { Some(self.type_ast()?) } else { None };
                        params.push((name, ty));
                        if !self.is_op(")") {
                            self.expect(",")?;
                        }
                    }
                }
                let Some(b) = self.block()? else { return self.unexpected("'{' or 'do'") };
                if !b.params.is_empty() {
                    return err(line, "the parameters go before the block: ->(x: Int) { x + 1 }");
                }
                e(Kind::Lambda(params, b.body))
            }
            Tok::Op("{") => {
                self.next();
                let kind = self.braces(line)?;
                e(kind)
            }
            Tok::Ident(w) => match w.as_str() {
                "true" | "false" => {
                    self.next();
                    e(Kind::Bool(w == "true"))
                }
                "nil" => {
                    self.next();
                    e(Kind::Nil)
                }
                "if" | "unless" => {
                    self.next();
                    let cond = if w == "unless" { not(self.expr()?) } else { self.condition()? };
                    self.end_of_condition()?;
                    self.if_rest(line, cond)
                }
                "case" => {
                    self.next();
                    let c = self.case()?;
                    e(c)
                }
                "begin" => {
                    self.next();
                    let body = self.body(&["rescue", "end"])?;
                    if !self.kw("rescue") {
                        return self.unexpected("'rescue'");
                    }
                    let name = if self.op("=>") { self.ident("a name for the message")? } else { "_".into() };
                    self.kw("then");
                    let other = self.body(&["end"])?;
                    self.next();
                    e(Kind::Rescue(body, name, other))
                }
                "while" => {
                    self.next();
                    let mut cond = self.condition()?;
                    let mut body = self.body(&["end"])?;
                    self.next();
                    if let Kind::Assign(name, _) = &cond.kind {
                        // It is stored in each turn, whose memory goes away at its end.
                        let none = Expr { line, kind: Kind::Bin("==", name.clone(), Box::new(Expr { line, kind: Kind::Nil })) };
                        let stop = Expr { line, kind: Kind::If(Box::new(none), vec![Expr { line, kind: Kind::Break }], None) };
                        let store = std::mem::replace(&mut cond, Expr { line, kind: Kind::Bool(true) });
                        body.splice(0..0, [store, stop]);
                    }
                    e(Kind::While(Box::new(cond), body))
                }
                "parallel" => {
                    self.next();
                    if !self.kw("do") {
                        return self.unexpected("'do'");
                    }
                    let body = self.body(&["end"])?;
                    self.next();
                    e(Kind::Parallel(body))
                }
                _ => {
                    let name = self.ident("an expression")?;
                    if self.is_op("(") && !self.space() || self.is_op("{") || self.is_kw("do") && !self.command {
                        let (mut args, block) = self.call_rest()?;
                        let name = self.render(line, name, &mut args)?;
                        return e(Kind::Call { recv: None, name, args, block });
                    }
                    e(Kind::Name(name))
                }
            },
            _ => self.unexpected("an expression"),
        }
    }
    /// What goes after an `if` or a `while`, which can be `x = value`.
    fn condition(&mut self) -> Res<Expr> {
        let line = self.line();
        let stores = matches!(self.peek(), Tok::Ident(n) if !KEYWORDS.contains(&n.as_str())) && self.peek2() == &Tok::Op("=");
        let e = self.expr()?;
        if !stores || !self.op("=") {
            return Ok(e);
        }
        let v = self.expr()?;
        Ok(Expr { line, kind: Kind::Assign(Box::new(e), Box::new(v)) })
    }
    fn end_of_condition(&mut self) -> Res<()> {
        if self.is_kw("then") {
            return err(self.line(), "an if has no then: write x ? a : b, or a if x");
        }
        self.end_of_statement()
    }
    fn if_rest(&mut self, line: u32, cond: Expr) -> Res<Expr> {
        let then = self.body(&["end", "else", "elsif"])?;
        let other = if self.kw("else") {
            let b = self.body(&["end"])?;
            self.next();
            Some(b)
        } else if self.is_kw("elsif") {
            let line = self.line();
            self.next();
            let c = self.condition()?;
            self.end_of_condition()?;
            Some(vec![self.deeper(|p| p.if_rest(line, c))?])
        } else {
            self.next();
            None
        };
        Ok(Expr { line, kind: Kind::If(Box::new(cond), then, other) })
    }
}

/// The variable at the start of `order.lines[2].total`.
pub fn root(e: &Expr) -> Option<&str> {
    match &e.kind {
        Kind::Name(n) => Some(n),
        Kind::Call { recv: Some(r), .. } | Kind::Index(r, _) => root(r),
        _ => None,
    }
}
/// Names of the variables that `e` assigns to, and with a dot those that it changes in part.
pub fn assigned(e: &Expr, out: &mut Vec<String>) {
    let mut all = |es: &[Expr]| es.iter().for_each(|e| assigned(e, out));
    match &e.kind {
        Kind::Assign(a, b) => {
            all(&[(**a).clone(), (**b).clone()]);
            if let Kind::Name(n) = &a.kind {
                out.push(n.clone());
            } else {
                out.extend(root(a).map(|n| format!(".{n}")));
            }
        }
        Kind::Destructure(names, v) => {
            assigned(v, out);
            out.extend(names.iter().cloned());
        }
        Kind::Str(parts) => parts.iter().for_each(|p| {
            if let StrPart::Code(e) = p {
                assigned(e, out)
            }
        }),
        Kind::Array(v) | Kind::Parallel(v) | Kind::Lambda(_, v) => all(v),
        Kind::Tuple(v) => v.iter().for_each(|(_, e)| assigned(e, out)),
        Kind::Hash(v) => v.iter().for_each(|(k, e)| {
            assigned(k, out);
            assigned(e, out);
        }),
        Kind::Range(a, b, _) | Kind::Index(a, b) | Kind::Safe(a, b) | Kind::Bin(_, a, b) => {
            assigned(a, out);
            assigned(b, out);
        }
        Kind::Neg(a) | Kind::Not(a) | Kind::Declare(_, _, a) | Kind::Spawn(a) | Kind::Return(Some(a)) | Kind::Next(Some(a)) => assigned(a, out),
        Kind::If(c, a, b) => {
            all(a);
            all(b.as_deref().unwrap_or(&[]));
            assigned(c, out);
        }
        Kind::Rescue(body, _, other) => {
            all(body);
            all(other);
        }
        Kind::While(c, body) => {
            all(body);
            assigned(c, out);
        }
        Kind::Case(c, arms, other) => {
            for arm in arms {
                all(&arm.body);
                arm.patterns.iter().for_each(|p| {
                    if let Pattern::Value(e) = p {
                        all(std::slice::from_ref(e))
                    }
                });
            }
            all(other.as_deref().unwrap_or(&[]));
            assigned(c, out);
        }
        Kind::Call { recv, name, args, block } => {
            if name.ends_with('!') {
                out.push(format!(".{}", recv.as_deref().map_or(Some("self"), root).unwrap_or_default()));
            }
            args.iter().for_each(|(_, e)| assigned(e, out));
            if let Some(b) = block {
                b.body.iter().for_each(|e| assigned(e, out));
            }
            if let Some(r) = recv {
                assigned(r, out);
            }
        }
        Kind::Name(n) if n.ends_with('!') => out.push(".self".into()),
        Kind::Int(_) | Kind::Float(_) | Kind::Bool(_) | Kind::Nil | Kind::Name(_) | Kind::Const(_) | Kind::Generic(..) | Kind::Return(None) | Kind::Next(None) | Kind::Break => {}
    }
}

fn not(e: Expr) -> Expr {
    Expr { line: e.line, kind: Kind::Not(Box::new(e)) }
}
