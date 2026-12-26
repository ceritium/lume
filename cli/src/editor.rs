//! Colors and completion for the console.
use crate::check::{Cursor, Program, Ty};
use crate::natives::NATIVES;
use crate::syntax::KEYWORDS;
use crate::{check, fmt, Console};
use rustyline::completion::{Completer, FilenameCompleter, Pair};
use rustyline::highlight::{CmdKind, Highlighter};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;

const DIM: &str = "90";
const RED: &str = "31";
const TEXT: &str = "32";
const TYPE: &str = "33";
const KEYWORD: &str = "35";
const NUMBER: &str = "36";

pub const COMMANDS: &[&str] = &[":help", ":load", ":mem", ":quit", ":type"];

/// Code cut in pieces, also when it is not finished.
#[derive(Default)]
struct Scan {
    /// Where each piece with a color starts and ends.
    colors: Vec<(usize, usize, &'static str)>,
    /// The last `#{` without an end: where its string starts, and its code.
    open: Option<(usize, usize)>,
    /// Does it end inside of a string or a comment?
    text: bool,
}
fn scan(src: &str) -> Scan {
    let c: Vec<(usize, char)> = src.char_indices().collect();
    let at = |i: usize| c.get(i).map_or('\0', |c| c.1);
    let byte = |i: usize| c.get(i).map_or(src.len(), |c| c.0);
    let mut out = Scan::default();
    // Each `#{` around: where its string and its code start, and its open braces.
    let mut around: Vec<(usize, usize, usize)> = vec![];
    let mut string = None;
    let mut i = 0;
    while i < c.len() {
        let from = i;
        if let Some(start) = string {
            while i < c.len() && at(i) != '"' && !(at(i) == '#' && at(i + 1) == '{') {
                i += 1 + usize::from(at(i) == '\\');
            }
            if at(i) == '#' {
                i += 2;
                around.push((start, byte(i), 0));
                string = None;
            } else if at(i) == '"' {
                i += 1;
                string = None;
            }
            out.colors.push((byte(from), byte(i), TEXT));
            continue;
        }
        i += 1;
        let color = match c[from].1 {
            '"' => {
                string = Some(byte(from));
                TEXT
            }
            '#' => {
                while i < c.len() && at(i) != '\n' {
                    i += 1;
                }
                out.text = i == c.len();
                DIM
            }
            '{' => {
                around.last_mut().into_iter().for_each(|a| a.2 += 1);
                continue;
            }
            '}' => match around.last_mut() {
                Some((start, _, 0)) => {
                    string = Some(*start);
                    around.pop();
                    TEXT
                }
                Some(a) => {
                    a.2 -= 1;
                    continue;
                }
                None => continue,
            },
            '=' if at(i) == '>' => {
                i += 1;
                DIM
            }
            ch if ch.is_ascii_digit() => {
                while at(i).is_ascii_digit() || at(i) == '_' || at(i) == '.' && at(i + 1).is_ascii_digit() {
                    i += 1;
                }
                NUMBER
            }
            ch if ch.is_alphabetic() || ch == '_' => {
                while at(i).is_alphanumeric() || at(i) == '_' {
                    i += 1;
                }
                let method = from > 0 && at(from - 1) == '.' && !(from > 1 && at(from - 2) == '.');
                let name = at(i) == ':' && at(i + 1) == ' ';
                let word = &src[byte(from)..byte(i)];
                if ch.is_uppercase() {
                    TYPE
                } else if !method && !name && (KEYWORDS.contains(&word) || ["import", "require", "self", "yield"].contains(&word)) {
                    KEYWORD
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        out.colors.push((byte(from), byte(i), color));
    }
    out.text |= string.is_some();
    out.open = around.last().map(|a| (a.0, a.1));
    out
}

fn color(color: &str, text: &str) -> String {
    format!("\x1b[{color}m{text}\x1b[0m")
}
pub fn paint(src: &str) -> String {
    let mut out = String::new();
    let mut done = 0;
    for (start, end, c) in scan(src).colors {
        out.push_str(&src[done..start]);
        out.push_str(&color(c, &src[start..end]));
        done = end;
    }
    out + &src[done..]
}
pub fn paint_message(text: &str) -> String {
    match text.strip_prefix("error:") {
        Some(rest) => color(RED, "error:") + rest,
        None => paint(text),
    }
}

/// Cuts the code before the word at the end of `src`, and finishes it with a name
/// that the checker recognizes.
fn finished(src: &str) -> Option<String> {
    let mut code = format!("{src}{}", check::CURSOR);
    // The code of a `#{` is as good outside of its string.
    while let Some((string, start)) = scan(&code).open {
        code = format!("{}({}", &code[..string], &code[start..]);
    }
    for open in fmt::shape(&code).ok()?.opens.iter().rev() {
        code.push_str(match open.as_str() {
            "(" => ")",
            "[" => "]",
            "{" => "}",
            _ => "\nend",
        });
    }
    Some(code)
}

/// The names of `prog` that start with `before`, without those inside of others.
fn inside(prog: &Program, before: &str) -> BTreeSet<String> {
    let names = prog.defs.keys().chain(prog.structs.keys()).chain(prog.interfaces.keys()).chain(prog.constants.keys());
    let names = names.filter_map(|k| k.strip_prefix(before));
    names.filter(|n| !n.contains(['.', '#', '(', ' '])).map(String::from).collect()
}
fn natives(on: &str) -> impl Iterator<Item = String> + '_ {
    let named = |n: &str| n.starts_with(char::is_alphabetic) && !n.contains(' ');
    NATIVES.iter().filter(move |n| n.on == on && named(n.name)).map(|n| n.name.to_string())
}
fn methods(prog: &Program, ty: &Ty) -> BTreeSet<String> {
    if ty.no_value() || matches!(ty, Ty::Opt(_) | Ty::Null | Ty::Block(..)) {
        return BTreeSet::new();
    }
    let mut out: BTreeSet<String> = check::own_methods(ty).iter().map(|s| s.to_string()).collect();
    out.insert("to_s".into());
    if check::no_json(prog, ty, &mut vec![]).is_none() {
        out.insert("to_json".into());
    }
    out.extend(natives(&ty.to_string()));
    if let Some(on) = check::core(ty) {
        let name = format!("core.{on}_");
        out.extend(prog.defs.keys().filter_map(|k| k.strip_prefix(&name)).filter(|n| !n.contains(['(', ' '])).map(String::from));
    }
    if !matches!(ty.elem(), Some(Ty::Array(_))) {
        out.remove("flatten");
    }
    match ty {
        Ty::Struct(n, fields) => {
            if out.contains("to_json") {
                out.insert("to_row".into());
            }
            out.extend(check::own_fields(fields).iter().filter_map(|f| f.0.clone()));
            out.extend(inside(prog, &format!("{}#", n.base())));
        }
        Ty::Enum(n, _) => out.extend(inside(prog, &format!("{}#", n.base()))),
        Ty::Var(n) => out.extend(inside(prog, &format!("{n}#"))),
        Ty::Tuple(items) => out.extend(items.iter().filter_map(|i| i.0.clone())),
        _ => {}
    }
    out
}
fn on_type(prog: &Program, name: &str) -> BTreeSet<String> {
    let mut out = inside(prog, &format!("{name}."));
    match prog.structs.get(name) {
        Some(s) if s.variants.is_empty() => out.extend(["new", "from_json", "from_row", "fields", "name"].map(String::from)),
        Some(s) => out.extend(s.variants.iter().map(|v| v.0.clone()).chain(["name".into()])),
        // Those of a String are for its values.
        None if !["Runtime", "String", "Float"].contains(&name) => out.extend(natives(name)),
        None => {}
    }
    out
}

impl Console {
    /// The names that can go at the end of `src`, and where the last word starts.
    fn complete(&mut self, src: &str) -> (usize, BTreeSet<String>) {
        let start = src.rfind(|c: char| !c.is_alphanumeric() && c != '_').map_or(0, |i| i + src[i..].chars().next().unwrap().len_utf8());
        let (before, word) = src.split_at(start);
        let line = before.rsplit('\n').next().unwrap().trim_start();
        let member = before.ends_with('.') && !before.ends_with("..");
        let mut names = if line == "import " {
            self.files.importable()
        } else if scan(before).text || word.is_empty() && !member {
            BTreeSet::new()
        } else {
            match (finished(before).and_then(|code| self.cursor(&code)), member) {
                (Some(Cursor::Value(ty)), true) => methods(&self.prog, &ty),
                (Some(Cursor::Type(name)), true) => on_type(&self.prog, &name),
                (Some(Cursor::Package(name)), true) => inside(&self.prog, &format!("{name}.")),
                (_, true) => BTreeSet::new(),
                (at, false) => self.names(at),
            }
        };
        names.retain(|n| n.starts_with(word));
        (start, names)
    }
    fn names(&self, at: Option<Cursor>) -> BTreeSet<String> {
        let mut out = inside(&self.prog, "");
        out.extend(natives(""));
        out.extend(NATIVES.iter().map(|n| n.on).filter(|on| on.starts_with(char::is_uppercase) && *on != "Runtime").map(String::from));
        out.extend(KEYWORDS.iter().chain(&["import", "require", "yield", "puts", "clock", "assert", "raise", "exit", "abort", "Int", "Float", "Bool", "String"]).map(|s| s.to_string()));
        out.extend(self.prog.files.get(&0).into_iter().flat_map(|f| f.imports.keys().cloned()));
        out.extend(self.globals.keys().cloned());
        if let Some(Cursor::Name(visible, me)) = at {
            out.extend(visible.into_iter().filter(|n| n.starts_with(|c: char| c.is_alphabetic())));
            if let Some(Ty::Struct(n, fields)) = &me {
                out.extend(check::own_fields(fields).iter().filter_map(|f| f.0.clone()));
                out.extend(inside(&self.prog, &format!("{}#", n.base())));
            }
        }
        out
    }
}

/// What rustyline asks while a line is written.
pub struct Helper {
    pub console: RefCell<Console>,
    /// The lines before this one, when the code needs several.
    pub pending: String,
    pub color: bool,
}
impl Completer for Helper {
    type Candidate = Pair;
    fn complete(&self, line: &str, pos: usize, _: &rustyline::Context) -> rustyline::Result<(usize, Vec<Pair>)> {
        let line = &line[..pos];
        let pairs = |names: &mut dyn Iterator<Item = String>| names.map(|n| Pair { display: n.clone(), replacement: n }).collect();
        let mut skip = 0;
        if self.pending.is_empty() && line.starts_with(':') {
            match line.split_once(' ') {
                None => return Ok((0, pairs(&mut COMMANDS.iter().filter(|c| c.starts_with(line)).map(|c| c.to_string())))),
                Some((":load", _)) => return FilenameCompleter::new().complete_path(line, pos),
                Some((":type", _)) => skip = ":type ".len(),
                _ => return Ok((pos, vec![])),
            }
        }
        if line.trim_start().starts_with("require ") {
            return FilenameCompleter::new().complete_path(line, pos);
        }
        let src = format!("{}{}", self.pending, &line[skip..]);
        let (start, names) = self.console.borrow_mut().complete(&src);
        // A word never crosses lines, so it starts in this one.
        Ok((start + line.len() - src.len(), pairs(&mut names.into_iter())))
    }
}
impl Highlighter for Helper {
    fn highlight<'l>(&self, line: &'l str, _: usize) -> Cow<'l, str> {
        let command = line.split(' ').next().filter(|c| self.pending.is_empty() && c.starts_with(':'));
        match command {
            _ if !self.color => line.into(),
            Some(c) => (color(KEYWORD, c) + &paint(&line[c.len()..])).into(),
            None => paint(line).into(),
        }
    }
    fn highlight_prompt<'b, 's: 'b, 'p: 'b>(&'s self, prompt: &'p str, _: bool) -> Cow<'b, str> {
        if self.color { color(DIM, prompt).into() } else { prompt.into() }
    }
    fn highlight_char(&self, _: &str, _: usize, _: CmdKind) -> bool {
        self.color
    }
}
impl rustyline::hint::Hinter for Helper {
    type Hint = String;
}
impl rustyline::validate::Validator for Helper {}
impl rustyline::Helper for Helper {}

/// Colors only go to a terminal, and never with <https://no-color.org>.
pub fn has_color() -> bool {
    use std::io::IsTerminal;
    let set = |name: &str| std::env::var(name).unwrap_or_default();
    std::io::stdout().is_terminal() && set("NO_COLOR").is_empty() && set("TERM") != "dumb"
}
