//! Colors and completion for the console.
use crate::check::{Cursor, Ty};
use crate::hints::{inside, methods, natives, on_type};
use crate::natives::NATIVES;
use crate::syntax::KEYWORDS;
use crate::{check, fmt, Console};
use lume_runtime::dev::libc;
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
/// How the console shows a value in a terminal.
pub fn show(text: &str) -> String {
    let text = fold(text, width());
    if has_color() { paint(&text) } else { text }
}
fn width() -> usize {
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) };
    if size.ws_col == 0 { 80 } else { size.ws_col.into() }
}
/// Gives a line to each item of the lists, structs and so on that do not fit in one.
fn fold(text: &str, width: usize) -> String {
    let mut out = String::new();
    fold_at(text, 0, width, &mut out);
    out
}
fn fold_at(text: &str, indent: usize, width: usize, out: &mut String) {
    let last = if indent > 0 { "," } else { "" };
    let fits = |text: &str| indent + text.chars().count() + last.len() <= width;
    let Some((start, items)) = (if fits(text) { None } else { items(text) }) else { return *out += text };
    *out += &text[..start];
    let inner = indent + 2;
    let plain = !items.iter().any(|i| i.contains(['"', '(', '[', '{', ':']));
    let mut at = usize::MAX;
    for item in &items {
        let size = item.chars().count() + 1;
        // Numbers share their line.
        if plain && at.saturating_add(size + 1) <= width {
            out.push(' ');
            at += size + 1;
        } else {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', inner));
            at = inner + size;
        }
        fold_at(item, inner, width, out);
        // This one says how many there are in all.
        if !item.starts_with("... ") {
            out.push(',');
        }
    }
    out.push('\n');
    out.extend(std::iter::repeat_n(' ', indent));
    *out += &text[text.len() - 1..];
}
/// What is inside of the list, struct and so on that `text` ends with, and where it starts.
fn items(text: &str) -> Option<(usize, Vec<&str>)> {
    let (mut depth, mut start, mut from, mut items) = (0, 0, 0, vec![]);
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => loop {
                match chars.next()?.1 {
                    '"' => break,
                    '\\' => _ = chars.next(),
                    _ => {}
                }
            },
            '(' | '[' | '{' => {
                depth += 1;
                if depth == 1 {
                    (start, from) = (i + 1, i + 1);
                }
            }
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    items.push(&text[from..i]);
                    return (i + 1 == text.len() && i > start).then_some((start, items));
                }
            }
            ',' if depth == 1 => {
                items.push(&text[from..i]);
                from = i + 2;
            }
            _ => {}
        }
    }
    None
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

pub fn is_terminal() -> bool {
    std::io::IsTerminal::is_terminal(&std::io::stdout())
}
/// Colors only go to a terminal, and never with <https://no-color.org>.
pub fn has_color() -> bool {
    let set = |name: &str| std::env::var(name).unwrap_or_default();
    is_terminal() && set("NO_COLOR").is_empty() && set("TERM") != "dumb"
}

#[cfg(test)]
mod tests {
    #[test]
    fn fold() {
        for same in ["=> [1, 2, 3]", "=> \"a text that is longer\"", "=> (Int, String) -> Int", "=> [\"without an end, (", "=> 123456789012345678901"] {
            assert_eq!(super::fold(same, 20), same);
        }
        for (text, want) in [
            ("=> [1000, 2000, 3000, 4000, 5000]", "=> [\n  1000, 2000, 3000,\n  4000, 5000,\n]"),
            ("=> [A(b: \"], \\\", (\"), A(b: \"ñ\")]", "=> [\n  A(b: \"], \\\", (\"),\n  A(b: \"ñ\"),\n]"),
            ("=> {\"a\" => [100, 200, 300], \"b\" => []}", "=> {\n  \"a\" => [\n    100, 200, 300,\n  ],\n  \"b\" => [],\n}"),
            ("=> [\"one\", \"two\", ... 5000 items]", "=> [\n  \"one\",\n  \"two\",\n  ... 5000 items\n]"),
        ] {
            assert_eq!(super::fold(text, 20), want);
        }
    }
}
