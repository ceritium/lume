//! `lume fmt`: the only style. Keeps the line breaks of the author, as gofmt does,
//! and decides the rest: indentation, spaces, blank lines and how blocks are written.
use crate::check::Program;
use crate::load::Loader;
use crate::syntax::*;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pair {
    /// `(`, `[`, or the `{` of a tuple, a hash or a type.
    List,
    /// `{ |x| ... }` or `do |x| ... end`.
    Block,
    /// `if`, `while`, `def` and the others that finish with `end`.
    Body,
    Case,
    Interface,
}

#[derive(Clone, Debug)]
struct Item {
    text: String,
    tok: Tok,
    /// Lines that end before it. Two leave a blank line.
    breaks: usize,
    /// Whether the author left a space, where that changes the meaning.
    space: bool,
    comment: bool,
    /// The `?` or the `:` of `x ? a : b`.
    choice: bool,
    /// The lines of a `<<~NAME` text.
    body: Option<Vec<String>>,
    /// The other end of its pair.
    pair: Option<(usize, Pair)>,
}
impl Item {
    fn is(&self, word: &str) -> bool {
        matches!(&self.tok, Tok::Ident(w) if w == word) || matches!(self.tok, Tok::Op(o) if o == word)
    }
    fn any(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.is(w))
    }
    /// Ends a value, so what follows is an operator, a modifier or a block.
    fn ends_value(&self) -> bool {
        match &self.tok {
            Tok::Int(_) | Tok::Float(_) | Tok::Str(_) | Tok::Const(_) => true,
            Tok::Ident(w) => !KEYWORDS.contains(&w.as_str()) || ["true", "false", "nil", "end"].contains(&w.as_str()),
            Tok::Op(o) => [")", "]", "}"].contains(o),
            _ => false,
        }
    }
}

/// How the comments with what a macro adds start.
const ADDS: &str = "#=>";

/// The source in the only style, with what each macro adds to the structs of `file` in comments.
/// If they cannot be known, those comments stay as they are, and it says why.
pub fn file(src: &str, file: &Path) -> Res<(String, Option<String>)> {
    let out = format(src)?;
    let used = parse(&out, 0, "")?.structs.iter().any(|s| !s.uses.is_empty());
    if !used && !items(&out)?.iter().any(adds) {
        return Ok((out, None));
    }
    let added = match added(&out, file, false) {
        Ok(a) => a,
        Err(why) => return Ok((out, Some(why))),
    };
    // Lines move when the old comments go away, so it counts the macros instead.
    let plain = style(&out, true)?;
    let lines: Vec<u32> = parse(&plain, 0, "")?.structs.iter().flat_map(|s| s.uses.iter().map(|u| u.line)).collect();
    let mut text = String::new();
    for (i, line) in plain.lines().enumerate() {
        text += &format!("{line}\n");
        let indent = &line[..line.len() - line.trim_start().len()];
        for at in (0..lines.len()).filter(|at| lines[*at] == i as u32 + 1) {
            added[at].1.iter().for_each(|a| text += &format!("{indent}{ADDS} {a}\n"));
        }
    }
    Ok((text, None))
}
fn adds(item: &Item) -> bool {
    item.comment && item.text.starts_with(ADDS)
}
/// Each use of a macro in the source of `file`, and what it adds: the first line of each part,
/// or `whole`.
pub fn added(src: &str, file: &Path, whole: bool) -> Result<Vec<(String, Vec<String>)>, String> {
    let dir = file.parent().unwrap_or(Path::new(""));
    let mut loader = Loader::new(crate::package::packages_for(dir)?);
    loader.entry = Some(file.into());
    let mut prog = Program::default();
    loader.main(src, dir, &mut prog).map_err(|e| e.show(&loader.names))?;
    let parsed = parse(src, 0, "").map_err(|e| e.show(&[]))?;
    let mut out = vec![];
    for s in &parsed.structs {
        for u in &s.uses {
            let m = prog.used(s, u).map_err(|e| e.show(&loader.names))?;
            let package = &prog.files[&file_of(m.line)].package;
            let alias = prog.files[&0].imports.iter().find(|i| i.1 == package).map(|i| i.0);
            let full = |tok: &Tok, own: bool| {
                let (Tok::Ident(name) | Tok::Const(name)) = tok else { return None };
                let key = format!("{package}.{}", name.trim_end_matches('?'));
                // In a method, its fields and its other methods come first.
                let own = own || prog.structs[&s.name].fields.iter().any(|f| f.0 == *name) || prog.defs.contains_key(&format!("{}#{name}", s.name));
                let known = prog.structs.contains_key(&key) || prog.interfaces.contains_key(&key) || prog.constants.contains_key(&key) || prog.defs.contains_key(&key);
                alias.filter(|_| known && !own).map(|a| format!("{a}.{name}"))
            };
            let mut lines = m.show(u, src, &s.name, whole, &full);
            // What the struct has of its own is not added.
            let own = |name: &str| s.fields.iter().any(|f| f.0 == name) || parsed.defs.iter().any(|d| d.owner.as_ref() == Some(&s.name) && d.name == name);
            let name = |l: &String| {
                let l = l.trim_start_matches("memo ").trim_start_matches("def ").trim_start_matches("self.");
                l[..l.find(|c: char| !(c.is_alphanumeric() || "_?!".contains(c))).unwrap_or(l.len())].to_string()
            };
            if whole {
                let skipped: Vec<String> = m.show(u, src, &s.name, false, &full).iter().map(name).filter(|n| own(n)).collect();
                if !skipped.is_empty() {
                    lines.insert(0, format!("# {} has its own {}", s.name, skipped.join(", ")));
                }
            } else {
                // Nor what its interfaces have, which this only writes in another way.
                let chain = prog.chain(s.includes.iter().map(|i| prog.full(&i.name, i.line)).collect());
                let known = |name: &str| chain.iter().any(|i| prog.defs.contains_key(&format!("{i}#{name}")));
                lines.retain(|l| !own(&name(l)) && !known(&name(l)));
            }
            out.push((u.show(), lines));
        }
    }
    Ok(out)
}

/// The source in the only style. Its meaning is compared with the original.
pub fn format(src: &str) -> Res<String> {
    style(src, false)
}
/// `bare` leaves out the comments with what macros add.
fn style(src: &str, bare: bool) -> Res<String> {
    let src = &src.replace("\r\n", "\n");
    let before = parse(src, 0, "")?;
    let mut items = items(src)?;
    if bare && items.iter().any(adds) {
        items.retain(|i| !adds(i));
        items.iter_mut().for_each(|i| i.pair = None);
        pairs(&mut items);
    }
    let same = |out: &str| parse(out, 0, "").is_ok_and(|f| meaning(&f) == meaning(&before));
    let blocks: Vec<usize> = (0..items.len()).filter(|i| matches!(items[*i].pair, Some((end, Pair::Block)) if end > *i)).collect();
    let out = write(&items, &blocks);
    if same(&out) {
        return Ok(out);
    }
    // The other way to write a block would give it to another call: leave that one.
    let mut safe = vec![];
    for b in blocks {
        safe.push(b);
        if !same(&write(&items, &safe)) {
            safe.pop();
        }
    }
    let out = write(&items, &safe);
    if same(&out) { Ok(out) } else { err(1, "lume fmt would change what this file does, which is a mistake in lume fmt: the file stays as it was") }
}

/// The parsed file without its line numbers.
fn meaning(f: &File) -> String {
    let requires: Vec<_> = f.requires.iter().map(|r| &r.1).collect();
    let texts: Vec<_> = f.texts.iter().map(|t| (&t.1, &t.2)).collect();
    let interfaces: Vec<_> = f.interfaces.iter().map(|i| &i.1).collect();
    let macros: Vec<_> = f.macros.iter().map(|m| (&m.of, &m.name, &m.word, &m.ty, &m.options, &m.members)).collect();
    let all = format!("{:?} {:?} {:?} {:?} {:?} {requires:?} {texts:?} {interfaces:?} {macros:?} {:?} {:?}", f.constants, f.structs, f.defs, f.main, f.imports, f.records, f.parents);
    let mut parts = all.split("line: ");
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts {
        out += p.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out
}

fn items(src: &str) -> Res<Vec<Item>> {
    let c: Vec<char> = src.chars().collect();
    let mut out: Vec<Item> = vec![];
    let (mut at, mut breaks) = (0, 0);
    let mut heredoc: Option<(usize, String)> = None;
    for t in lex(src, 1)? {
        // Between two words there are only spaces, comments and the lines of a text.
        while at < t.start {
            if c[at] == '\n' {
                at += 1;
                breaks += 1;
                if let Some((i, name)) = heredoc.take() {
                    let mut lines = vec![];
                    loop {
                        let end = (at..c.len()).find(|i| c[*i] == '\n').unwrap_or(c.len());
                        let line: String = c[at..end].iter().collect();
                        at = end;
                        if line.trim() == name {
                            break;
                        }
                        lines.push(line);
                        at += 1;
                    }
                    let text = string(&lines.join("\n"));
                    out[i].body = Some(if lines.is_empty() { lines } else { text.split('\n').map(String::from).collect() });
                    // The end of its last line counts instead.
                    breaks -= 1;
                }
            } else if c[at] == '#' {
                let end = (at..c.len()).find(|i| c[*i] == '\n').unwrap_or(c.len());
                let text: String = c[at..end].iter().collect();
                let text = text.trim_end();
                let glued = text[1..].starts_with(|c: char| c.is_alphanumeric());
                let text = if glued { format!("# {}", &text[1..]) } else { text.into() };
                out.push(Item { text, tok: Tok::Newline, breaks, space: true, comment: true, choice: false, body: None, pair: None });
                (at, breaks) = (end, 0);
            } else {
                at += 1;
            }
        }
        if t.tok == Tok::Eof || t.tok == Tok::Newline && (t.start == c.len() || c[t.start] != ';') {
            continue;
        }
        let text: String = c[t.start..t.end].iter().collect();
        if let (Tok::Str(_), Some(name)) = (&t.tok, text.strip_prefix("<<~")) {
            heredoc = Some((out.len(), name.into()));
        }
        let text = if text.starts_with('"') { string(&text) } else { text };
        // `:field`, the name of a field in a macro, is one word.
        let own = |p: &Item, before: Option<&Item>| p.is(":") && (p.space || p.breaks > 0 || before.is_none_or(|b| b.any(&["(", "[", "{", ","])));
        if let ([.., p], Tok::Ident(_), false, 0) = (&out[..], &t.tok, t.space, breaks) {
            if own(p, out.len().checked_sub(2).map(|i| &out[i])) && !chooses(&out) {
                let p = out.last_mut().unwrap();
                p.text += &text;
                p.tok = Tok::Str(vec![]);
                (at, breaks) = (t.end, 0);
                continue;
            }
        }
        out.push(Item { text, tok: t.tok, breaks, space: t.space, comment: false, choice: false, body: None, pair: None });
        (at, breaks) = (t.end, 0);
    }
    pairs(&mut out);
    choices(&mut out);
    // Only a block in one line can have several statements in it.
    let mut open = vec![];
    for i in 0..out.len() {
        match out[i].pair {
            Some((end, kind)) if end > i => open.push(kind),
            Some(_) => {
                open.pop();
            }
            None if semicolon(&out[i]) && open.last() == Some(&Pair::Body) => {
                if let Some(next) = out.get_mut(i + 1) {
                    next.breaks = next.breaks.max(1);
                }
            }
            None => {}
        }
    }
    Ok(out)
}

/// Marks the `?` and the `:` of each `x ? a : b`. The other ones are of a type or after a name.
fn choices(items: &mut [Item]) {
    let mut open: Vec<usize> = vec![];
    for i in 0..items.len() {
        if items[i].any(&["(", "[", "{"]) {
            open.push(i);
        } else if items[i].any(&[")", "]", "}"]) {
            while open.pop().is_some_and(|o| items[o].is("?")) {}
        } else if items[i].is("?") {
            let next = (i + 1..items.len()).find(|n| !items[*n].comment);
            let after = next.filter(|n| !semicolon(&items[*n]) && !items[*n].any(&[",", ")", "]", "}", "=", "->", "|", "?"]));
            // `[Int]?` can end a line.
            let value = items[i].space || !previous(items, i).is_some_and(|p| items[p].any(&[")", "]", "}"]));
            items[i].choice = after.is_some_and(|n| value || items[i + 1..=n].iter().all(|n| n.breaks == 0));
            if items[i].choice {
                open.push(i);
            }
        } else if items[i].is(":") && open.last().is_some_and(|o| items[*o].is("?")) {
            items[i].choice = true;
            open.pop();
        }
    }
}
/// Whether the last word, a `:`, is that of an `x ? a : b`.
fn chooses(items: &[Item]) -> bool {
    let mut inside = 0;
    for item in items.iter().rev() {
        inside += i32::from(item.any(&[")", "]", "}"])) - i32::from(item.any(&["(", "[", "{"]));
        if inside < 0 || inside == 0 && item.is("?") || item.breaks > 0 {
            return inside == 0 && item.is("?");
        }
    }
    false
}

/// A string with the code inside it in the same style.
fn string(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' {
            out.extend(&c[i..(i + 2).min(c.len())]);
            i += 2;
        } else if c[i] == '#' && c.get(i + 1) == Some(&'{') {
            let start = i + 2;
            // It has been read already, so it has an end.
            i = after_code(&c, start).unwrap_or(c.len());
            let code: String = c[start..i - 1].iter().collect();
            let inside = if code.contains('\n') { None } else { items(&code).ok() };
            let code = inside.map_or(code, |items| write(&items, &[]).trim_end().to_string());
            out += &format!("#{{{code}}}");
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// The word before `i`, without comments.
fn previous(items: &[Item], i: usize) -> Option<usize> {
    (0..i).rev().find(|p| !items[*p].comment)
}
fn semicolon(item: &Item) -> bool {
    item.tok == Tok::Newline && !item.comment
}
/// Whether `i` starts a statement or a value, so its `if` is not a modifier.
fn starts(items: &[Item], i: usize) -> bool {
    let Some(p) = previous(items, i) else { return true };
    let p = &items[p];
    // Words after which nothing but a modifier can come.
    items[i].breaks > 0 || semicolon(p) || !p.ends_value() && !p.any(&["return", "next", "break"])
}

/// Whether the word before `i` is the name of a function that starts there.
fn named_by_def(items: &[Item], i: usize) -> bool {
    let def = |n: usize| i >= n && items[i - n].is("def");
    def(2) || def(4) && items[i - 3].is("self")
}

/// Returns the pairs without an end, and how many ends have no start.
fn pairs(items: &mut [Item]) -> (Vec<(usize, Pair)>, usize) {
    let mut open: Vec<(usize, Pair)> = vec![];
    let mut ends = 0;
    for i in 0..items.len() {
        let before = previous(items, i);
        let label = matches!(items[i].tok, Tok::Ident(_)) && items.get(i + 1).is_some_and(|n| n.is(":") && !n.space && n.breaks == 0);
        // `x.end` and `end: 3` are names.
        if items[i].comment || label || before.is_some_and(|p| items[p].is(".")) {
            continue;
        }
        let kind = match &items[i].tok {
            Tok::Op("(" | "[") => Pair::List,
            // `-> { 1 }`, and not `def f -> {Int, Int}`.
            Tok::Op("{") if before.is_some_and(|p| items[p].is("->") && previous(items, p).is_none_or(|q| items[p].breaks > 0 || !items[q].ends_value() && !(items[q].is(":") && q > 1 && items[q - 2].is("&")))) => Pair::Block,
            Tok::Op("{") if before.is_some_and(|p| items[p].ends_value()) && items[i].breaks == 0 => Pair::Block,
            Tok::Op("{") => Pair::List,
            Tok::Op(")" | "]" | "}") => {
                ends += usize::from(!close(items, &mut open, i));
                continue;
            }
            Tok::Ident(w) => match w.as_str() {
                "end" => {
                    ends += usize::from(!close(items, &mut open, i));
                    continue;
                }
                "def" if open.last().is_some_and(|o| o.1 == Pair::Interface) && !has_body(items, i) => continue,
                "do" if before.is_some_and(|p| items[p].is("parallel")) => Pair::Body,
                "do" => Pair::Block,
                "case" => Pair::Case,
                "def" | "struct" | "enum" | "while" | "begin" => Pair::Body,
                "if" | "unless" if starts(items, i) => Pair::Body,
                "interface" if starts(items, i) && matches!(items.get(i + 1).map(|n| &n.tok), Some(Tok::Const(_))) => Pair::Interface,
                "macro" if starts(items, i) && matches!(items.get(i + 1).map(|n| &n.tok), Some(Tok::Ident(_))) => Pair::Body,
                _ => continue,
            },
            _ => continue,
        };
        open.push((i, kind));
    }
    (open, ends)
}
/// Whether the method of an interface at `i` has a body: after its line there is something
/// other than the next method, a macro or the end.
fn has_body(items: &[Item], i: usize) -> bool {
    let mut depth = 0;
    let rest: Vec<&Item> = items[i + 1..].iter().filter(|i| !i.comment).collect();
    for (n, item) in rest.iter().enumerate() {
        if depth == 0 && item.breaks > 0 {
            let named = item.is("macro") && matches!(rest.get(n + 1).map(|i| &i.tok), Some(Tok::Ident(_)));
            let memo = item.is("memo") && rest.get(n + 1).is_some_and(|i| i.is("def"));
            return !item.any(&["def", "end"]) && !named && !memo;
        }
        depth += i32::from(item.any(&["(", "[", "{"])) - i32::from(item.any(&[")", "]", "}"]));
    }
    false
}
fn close(items: &mut [Item], open: &mut Vec<(usize, Pair)>, i: usize) -> bool {
    let start = open.pop();
    if let Some((start, kind)) = start {
        items[start].pair = Some((i, kind));
        items[i].pair = Some((start, kind));
    }
    start.is_some()
}

/// What a piece of code in a template opens, closes and jumps out of.
pub struct Shape {
    pub opens: Vec<String>,
    pub ends: usize,
    pub jump: Option<String>,
}
pub fn shape(code: &str) -> Res<Shape> {
    let mut items = items(code)?;
    let (open, ends) = pairs(&mut items);
    let opens = open.iter().map(|o| items[o.0].text.clone()).collect();
    let outside = |i: usize| !items[..i].iter().any(|o| matches!(o.pair, Some((end, _)) if end > i));
    let jump = (0..items.len()).find(|i| items[*i].any(&["next", "break", "return"]) && outside(*i) && previous(&items, *i).is_none_or(|p| !items[p].is(".")));
    Ok(Shape { opens, ends, jump: jump.map(|i| items[i].text.clone()) })
}

/// Decides where lines end and how to write the blocks in `change`.
fn arrange(items: &[Item], change: &[usize]) -> Vec<Item> {
    let mut out = items.to_vec();
    let long = |a: usize, b: usize| items[a + 1..=b].iter().any(|i| i.breaks > 0 || i.comment);
    let mut open: Vec<(usize, Pair, bool)> = vec![];
    let mut drop = vec![false; items.len()];
    let split = |out: &mut Vec<Item>, i: usize| {
        if let Some(next) = out.get_mut(i).filter(|n| !n.comment) {
            next.breaks = next.breaks.max(1);
        }
    };
    for i in 0..items.len() {
        let inside = open.last().copied();
        match items[i].pair {
            Some((end, kind)) if end > i => {
                let long = long(i, end);
                open.push((i, kind, long));
                if kind == Pair::Block && change.contains(&i) {
                    let (a, b) = if long { ("do", "end") } else { ("{", "}") };
                    (out[i].text, out[end].text) = (a.into(), b.into());
                }
                if long && (kind == Pair::Block || items[i].any(&["do", "begin"]) && kind == Pair::Body) {
                    let mut first = i + 1;
                    if items[first].is("|") {
                        first = (first + 1..end).find(|j| items[*j].is("|")).map_or(first, |j| j + 1);
                    }
                    split(&mut out, first);
                }
                continue;
            }
            Some(_) => {
                open.pop();
                if inside.is_some_and(|o| o.2 && o.1 != Pair::List) {
                    split(&mut out, i);
                }
                continue;
            }
            None => {}
        }
        let Some((_, kind, long)) = inside else {
            if semicolon(&items[i]) {
                drop[i] = true;
                split(&mut out, i + 1);
            }
            continue;
        };
        if !long {
            continue;
        }
        if semicolon(&items[i]) && kind != Pair::Case {
            drop[i] = true;
            split(&mut out, i + 1);
        } else if items[i].any(&["else", "elsif", "when", "rescue"]) {
            split(&mut out, i);
            if kind != Pair::Case && items[i].is("else") {
                split(&mut out, i + 1);
            }
        } else if items[i].is("then") && (kind != Pair::Case || items[i + 1].breaks > 0 || items[i + 1].comment) {
            drop[i] = true;
            split(&mut out, i + 1);
        }
    }
    // A statement in its own line does not need its semicolon, nor `def name()` its `()`.
    for i in 0..items.len() {
        if items[i].is("(") && items[i].pair.is_some_and(|p| p.0 == i + 1) && named_by_def(items, i) {
            (drop[i], drop[i + 1]) = (true, true);
        }
        if semicolon(&items[i]) && out.get(i + 1).is_none_or(|n| n.breaks > 0) {
            drop[i] = true;
        }
        if drop[i] && items[i].breaks > 0 && i + 1 < out.len() {
            out[i + 1].breaks = out[i + 1].breaks.max(items[i].breaks);
        }
    }
    let places: Vec<usize> = drop.iter().scan(0, |n, d| { *n += usize::from(!d); Some(*n - usize::from(!d)) }).collect();
    let mut kept: Vec<Item> = out.into_iter().zip(&drop).filter(|(_, d)| !**d).map(|(i, _)| i).collect();
    kept.iter_mut().for_each(|i| i.pair = i.pair.map(|(p, k)| (places[p], k)));
    separate(&mut kept);
    after_returns(&mut kept);
    kept
}

/// Leaves a blank line after a `return`, or after the last one of several together.
fn after_returns(items: &mut [Item]) {
    for i in 0..items.len() {
        if !items[i].is("return") || i > 0 && items[i].breaks == 0 {
            continue;
        }
        let mut next = i + 1;
        while let Some(item) = items.get(next) {
            match item.pair {
                Some((end, _)) if end < next => break,
                _ if item.breaks > 0 && !carries_on(items, next, previous(items, next)) => break,
                Some((end, _)) => next = end + 1,
                None => next += 1,
            }
        }
        let Some(code) = (next..items.len()).find(|n| !items[*n].comment) else { continue };
        let closes = items[code].pair.is_some_and(|p| p.0 < code) || items[code].any(&["else", "elsif", "when", "rescue"]);
        if !closes && !items[code].is("return") {
            items[next].breaks = items[next].breaks.max(2);
        }
    }
}

/// Leaves a blank line around each definition of several lines.
fn separate(items: &mut [Item]) {
    for i in 0..items.len() {
        let Some((end, _)) = items[i].pair.filter(|p| p.0 > i) else { continue };
        if !items[i].any(&["def", "struct", "enum", "interface", "macro"]) || items[i + 1..=end].iter().all(|n| n.breaks == 0) {
            continue;
        }
        // The comments right above it go with it.
        let mut first = if i > 0 && items[i].is("def") && items[i].breaks == 0 && items[i - 1].is("memo") { i - 1 } else { i };
        while first > 0 && items[first].breaks == 1 && items[first - 1].comment && (first == 1 || items[first - 1].breaks > 0) {
            first -= 1;
        }
        let next = (end + 1..items.len()).find(|n| items[*n].breaks > 0);
        for n in std::iter::once(first).chain(next) {
            if items[n].breaks > 0 {
                items[n].breaks = items[n].breaks.max(2);
            }
        }
    }
}

/// Whether there is a space between `a` and `b`, words of the same line.
/// `first` is the one before `a`.
fn spaced(first: Option<&Item>, a: &Item, b: &Item) -> bool {
    let block = |i: &Item| matches!(i.pair, Some((_, Pair::Block)));
    let prefix = |i: &Item, before: Option<&Item>| match i.tok {
        Tok::Op("!" | "&.") => true,
        Tok::Op("&" | "*") => before.is_none_or(|p| !p.ends_value()),
        // `puts -1` is a call.
        Tok::Op("-") => before.is_none_or(|p| !p.ends_value() || p.any(&["puts", "yield"]) && i.space && !b.space),
        _ => i.is("not"),
    };
    if a.choice || b.choice {
        return true;
    }
    if semicolon(b) || b.any(&[",", ")", "]", ":", ".", "..", "...", "?"]) || a.any(&["(", "[", ".", "..", "..."]) || prefix(a, first) {
        return false;
    }
    if b.is("}") || block(b) && !block_start(b) {
        return block(b) && !block_start(a);
    }
    if a.is("{") {
        return block(a);
    }
    // `->(x)` starts a function, and `-> (Int -> Int)` says what one gives.
    if a.is("->") && b.is("(") && (a.breaks > 0 || first.is_none_or(|f| !f.ends_value())) {
        return false;
    }
    // `order&.total`, but `map(&.total)` and `reduce(0, &.total)`.
    if b.is("&.") && a.ends_value() {
        return false;
    }
    if b.any(&["(", "["]) && a.ends_value() {
        let name = matches!(a.tok, Tok::Const(_)) || b.is("(") && first.is_some_and(|f| f.any(&["def", "."]));
        return b.space && !name;
    }
    if a.is("|") {
        // The one after `{` or `do` opens the parameters.
        return !first.is_some_and(block_start);
    }
    !b.is("|") || block_start(a)
}
fn block_start(i: &Item) -> bool {
    i.pair.is_some_and(|p| p.1 == Pair::Block) && i.any(&["{", "do"])
}

struct Line {
    indent: usize,
    code: String,
    comment: String,
    /// Lines of a text, already in place.
    after: Vec<String>,
}

fn write(items: &[Item], change: &[usize]) -> String {
    let items = arrange(items, change);
    let mut lines: Vec<Line> = vec![];
    // Where each open pair starts and the indentation of that line.
    let mut open: Vec<(usize, usize)> = vec![];
    let mut texts: Vec<usize> = vec![];
    for i in 0..items.len() {
        let item = &items[i];
        let code = previous(&items, i);
        if i == 0 || item.breaks > 0 {
            let edge = i == 0 || items[i].pair.is_some_and(|p| p.0 < i) || open.last().is_some_and(|o| lines.len() == o.1) || item.any(&["else", "elsif", "rescue"]) || code.is_some_and(|p| p + 1 == i && items[p].is("else"));
            finish(&items, &mut lines, &mut texts);
            if item.breaks > 1 && !edge {
                lines.push(Line { indent: 0, code: String::new(), comment: String::new(), after: vec![] });
            }
            let indent = indent(&items, i, code, &open, &lines);
            lines.push(Line { indent, code: String::new(), comment: String::new(), after: vec![] });
        }
        let number = lines.len();
        let line = lines.last_mut().unwrap();
        if item.comment {
            line.comment = item.text.clone();
        } else {
            let first = code.and_then(|p| previous(&items, p)).map(|p| &items[p]);
            if !line.code.is_empty() && spaced(first, &items[code.unwrap()], item) {
                line.code.push(' ');
            }
            line.code += match item.text.as_str() {
                "and" => "&&",
                "or" => "||",
                "not" => "!",
                text => text,
            };
        }
        match item.pair {
            Some((end, _)) if end > i => open.push((i, number)),
            Some(_) => {
                open.pop();
            }
            None => {}
        }
        if item.body.is_some() {
            texts.push(i);
        }
    }
    finish(&items, &mut lines, &mut texts);
    align(&mut lines);
    let mut out = String::new();
    for l in &lines {
        let gap = if l.code.is_empty() || l.comment.is_empty() { "" } else { " " };
        out += format!("{}{}{gap}{}", " ".repeat(l.indent), l.code, l.comment).trim_end();
        out.push('\n');
        for l in &l.after {
            out += l;
            out.push('\n');
        }
    }
    out
}

fn indent(items: &[Item], i: usize, before: Option<usize>, open: &[(usize, usize)], lines: &[Line]) -> usize {
    let Some(&(start, line)) = open.last() else { return if carries_on(items, i, before) { 2 } else { 0 } };
    let outside = lines[line - 1].indent;
    let kind = items[start].pair.unwrap().1;
    let next = (i..items.len()).find(|n| !items[*n].comment);
    if items[i].pair.is_some_and(|p| p.0 == start) || items[i].any(&["else", "elsif", "when", "rescue"]) {
        return outside;
    }
    if kind == Pair::Case {
        // A comment goes with the `when` below it.
        let above = next.is_some_and(|n| items[n].is("when"));
        return if above { outside } else { outside + 2 + 2 * usize::from(carries_on(items, i, before)) };
    }
    outside + 2 + 2 * usize::from(carries_on(items, i, before))
}

/// Whether the line that starts at `i` belongs to the statement of the previous one.
fn carries_on(items: &[Item], i: usize, before: Option<usize>) -> bool {
    let Some(b) = before else { return false };
    if items[i].is(".") {
        return true;
    }
    let p = &items[b];
    if p.choice {
        return true;
    }
    let list = |i: usize| (0..i).rev().find(|o| matches!(items[*o].pair, Some((end, _)) if end >= i)).is_some_and(|o| items[o].pair.unwrap().1 == Pair::List);
    match p.tok {
        Tok::Op(",") => !list(b),
        Tok::Op("|" | "(" | "[" | "{" | ")" | "]" | "}" | "?") => false,
        Tok::Op(_) => true,
        Tok::Ident(_) => p.any(&["and", "or", "not"]),
        _ => false,
    }
}

/// Puts the texts that start on the last line after it.
fn finish(items: &[Item], lines: &mut [Line], texts: &mut Vec<usize>) {
    let Some(line) = lines.last_mut() else { return };
    for i in texts.drain(..) {
        let body = items[i].body.as_ref().unwrap();
        let margin = |l: &&String| l.len() - l.trim_start_matches(' ').len();
        let cut = body.iter().filter(|l| !l.trim().is_empty()).map(|l| margin(&l)).min().unwrap_or(0);
        for l in body {
            line.after.push(if l.trim().is_empty() { String::new() } else { format!("{}{}", " ".repeat(line.indent + 2), &l[cut..]) });
        }
        line.after.push(format!("{}{}", " ".repeat(line.indent), items[i].text.trim_start_matches("<<~")));
    }
}

/// Puts the comments of consecutive lines in the same column.
fn align(lines: &mut [Line]) {
    let mut start = 0;
    while start < lines.len() {
        let commented = |l: &&Line| !l.code.is_empty() && !l.comment.is_empty();
        let count = lines[start..].iter().take_while(commented).count();
        let group = &mut lines[start..start + count];
        let width = |l: &Line| l.indent + l.code.chars().count();
        let widest = group.iter().map(width).max().unwrap_or(0);
        for l in group {
            l.code += &" ".repeat(widest - width(l));
        }
        start += count.max(1);
    }
}

/// The Lume files at `path`. In folders, not those of hidden ones.
pub fn find(path: &std::path::Path, out: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
    if !std::fs::metadata(path)?.is_dir() {
        out.push(path.into());
        return Ok(());
    }
    let mut inside = std::fs::read_dir(path)?.map(|e| Ok(e?.path())).collect::<std::io::Result<Vec<_>>>()?;
    inside.sort();
    for p in inside {
        let hidden = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if !hidden && !p.is_symlink() && (p.is_dir() || p.extension().is_some_and(|e| e == "lume")) {
            find(&p, out)?;
        }
    }
    Ok(())
}
