//! Templates, `show.html.elume`: HTML with Lume inside. Each one becomes an ordinary
//! function. Following the HTML says how to escape each value and finds tags that do
//! not match, also when they depend on an `if`.
use crate::fmt::shape;
use crate::syntax::*;

/// What a page can have: see `call` in check.rs.
pub const VALUE: &str = "html value";

/// They have no content and no closing tag.
const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
/// Their content is not HTML.
const RAW: &[&str] = &["script", "style", "textarea", "title"];
const LINKS: &[&str] = &["href", "src", "action", "formaction", "poster", "cite", "data", "xlink:href"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Text,
    Comment,
    /// `<!doctype ...>`
    Bang,
    /// After the name of a tag, where its attributes go.
    Tag,
    /// After the `=` of an attribute, and without quotes.
    Bare,
    /// Inside the quotes of an attribute.
    Value,
    Raw,
}
/// How much of an address there is before a value.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Link {
    /// Only values, which could be the start of a scheme, such as `java`. Before the others,
    /// because the shortest one is what is left after an `if`.
    Value,
    Start,
    /// The same, but written in the template.
    Word,
    Path,
    Query,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Js {
    /// The last character that is not a space says whether a `/` divides.
    Code(char),
    Text(char),
    Line,
    Block,
}

#[derive(Clone, Debug)]
struct State {
    /// Open tags and their lines.
    tags: Vec<(String, u32)>,
    mode: Mode,
    /// The tag that is being read, its line and the names of its attributes.
    tag: (String, u32),
    attrs: Vec<String>,
    attr: String,
    quote: char,
    link: Link,
    js: Js,
}
impl State {
    fn new() -> State {
        State { tags: vec![], mode: Mode::Text, tag: (String::new(), 0), attrs: vec![], attr: String::new(), quote: '"', link: Link::Start, js: Js::Code(';') }
    }
}

/// An `if`, a loop or the block of a `render` that is open.
struct Frame {
    word: String,
    line: u32,
    /// Where it started. Every way through it has to end in the same place.
    state: State,
    /// The attributes of every way through it so far, and the shortest address.
    attrs: Vec<String>,
    link: Link,
    /// Between a `case` and its first `when`.
    waiting: bool,
}
impl Frame {
    fn new(word: &str, line: u32, state: State) -> Frame {
        Frame { word: word.into(), line, attrs: state.attrs.clone(), link: state.link, waiting: word == "case", state }
    }
    /// Another way through it ends.
    fn way(&mut self, end: State) {
        self.link = self.link.min(end.link);
        self.attrs.extend(end.attrs);
    }
    fn place(&self) -> String {
        format!("the {} of line {}", if ["do", "{"].contains(&self.word.as_str()) { "block" } else { &self.word }, plain(self.line))
    }
    fn repeats(&self) -> bool {
        ["do", "{", "while"].contains(&self.word.as_str())
    }
}

enum Part {
    Text(String),
    /// `<% %>`, `<%= %>` and `<%== %>`, with as many `=`.
    Code(String, usize),
    Comment(String),
}

pub fn template(src: &str, file: u32, dir: &str, name: &str) -> Res<File> {
    let start = file << lume_runtime::LINE_BITS | 1;
    let mut c = Compiler { toks: vec![], text: String::new(), line: start, state: State::new(), open: vec![], depth: 1, yields: false };
    let (mut params, mut imports) = (lex("", start)?, vec![]);
    let mut first = true;
    c.buffer();
    for (part, line) in parts(src, start)? {
        c.line = line;
        match part {
            Part::Text(s) => {
                first &= s.trim().is_empty();
                c.html(&s)?;
            }
            Part::Comment(s) => {
                if let Some(s) = s.trim().strip_prefix("locals:") {
                    if !first {
                        return err(line, "the locals go before everything else");
                    }
                    params = lex(s.trim(), line)?;
                }
            }
            Part::Code(code, marks) => {
                let mut toks = lex(&code, line)?;
                toks.pop();
                while toks.last().is_some_and(|t| t.tok == Tok::Newline) {
                    toks.pop();
                }
                c.yields |= toks.iter().any(|t| t.tok == Tok::Ident("yield".into()));
                match toks.first().map(|t| &t.tok) {
                    None => return err(line, "this tag is empty"),
                    Some(Tok::Ident(w)) if w == "import" && marks == 0 => imports.append(&mut parse(&code, 0, "")?.imports.into_iter().map(|i| Import { line, ..i }).collect()),
                    _ if marks == 0 => c.run(&code, toks)?,
                    _ => c.show(&code, toks, marks == 2)?,
                }
                first = false;
            }
        }
    }
    if let Some(f) = c.open.last() {
        return err(f.line, format!("{} has no end", f.place()));
    }
    c.finished()?;
    c.result();
    let file = crate::syntax::template(format!("{RENDER}{name}"), start, params, c.toks, c.yields, dir)?;
    Ok(File { imports, ..file })
}

/// Splits the HTML and the code, each with its line.
fn parts(src: &str, mut line: u32) -> Res<Vec<(Part, u32)>> {
    let src = src.replace("\r\n", "\n");
    // Files end with a line, but what they give can go inside of one.
    let src = src.strip_suffix('\n').unwrap_or(&src);
    let mut out: Vec<(Part, u32)> = vec![];
    let mut rest = src;
    let mut text = String::new();
    let mut at = line;
    // Whether the text so far starts a line.
    let mut fresh = true;
    while let Some(start) = rest.find("<%") {
        text += &rest[..start];
        line += rest[..start].matches('\n').count() as u32;
        rest = &rest[start + 2..];
        let comment = rest.starts_with('#');
        let marks = rest.len() - rest.trim_start_matches('=').len();
        let Some(end) = end_of_code(rest, comment) else { return err(line, "this <% has no %>") };
        let code = &rest[usize::from(comment) + marks..end];
        rest = &rest[end + 2..];
        // A line with nothing but code leaves nothing in the page.
        let before = text.rsplit('\n').next().unwrap_or("");
        let alone = (fresh || text.contains('\n')) && before.trim().is_empty();
        let after = rest.trim_start_matches([' ', '\t']);
        fresh = false;
        let mut below = 0;
        if marks == 0 && alone && (after.is_empty() || after.starts_with('\n')) {
            text.truncate(text.len() - before.len());
            rest = after.strip_prefix('\n').unwrap_or(after);
            below = u32::from(!after.is_empty());
            fresh = true;
        }
        if !text.is_empty() {
            out.push((Part::Text(std::mem::take(&mut text)), at));
        }
        let part = if comment { Part::Comment(code.into()) } else { Part::Code(code.into(), marks) };
        out.push((part, line));
        line += code.matches('\n').count() as u32 + below;
        at = line;
    }
    text += rest;
    out.push((Part::Text(text), at));
    Ok(out)
}
/// The `%>` that ends the code, which is not one inside a string.
fn end_of_code(code: &str, comment: bool) -> Option<usize> {
    let mut quoted = false;
    let mut chars = code.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' if quoted => _ = chars.next(),
            '"' if !comment => quoted = !quoted,
            '%' if !quoted && code[i..].starts_with("%>") => return Some(i),
            _ => {}
        }
    }
    None
}

struct Compiler {
    /// The body of the function so far.
    toks: Vec<Token>,
    /// HTML that is not in it yet.
    text: String,
    line: u32,
    state: State,
    open: Vec<Frame>,
    /// How many texts are being written: the block of a `render` has its own.
    depth: usize,
    /// Whether it has a `yield`, so its `render` needs a block.
    yields: bool,
}

impl Compiler {
    fn add(&mut self, tok: Tok) {
        self.toks.push(Token { tok, line: self.line, space: false, start: 0, end: 0 });
    }
    fn word(&mut self, w: &str) {
        self.add(Tok::Ident(w.into()));
    }
    fn ops(&mut self, ops: &[&'static str]) {
        ops.iter().for_each(|o| self.add(Tok::Op(o)));
    }
    /// `html 1: [String] = []`. The space keeps it away from other names.
    fn buffer(&mut self) {
        self.word(&format!("html {}", self.depth));
        self.ops(&[":", "["]);
        self.add(Tok::Const("String".into()));
        self.ops(&["]", "=", "[", "]"]);
        self.add(Tok::Newline);
    }
    /// `html 1.push!(`
    fn push(&mut self) {
        self.word(&format!("html {}", self.depth));
        self.ops(&["."]);
        self.word("push!");
        self.ops(&["("]);
    }
    fn result(&mut self) {
        self.flush();
        self.word(&format!("html {}", self.depth));
        self.ops(&["."]);
        self.word("join");
        self.ops(&["("]);
        self.add(Tok::Str(vec![StrTok::Lit(String::new())]));
        self.ops(&[")"]);
        self.add(Tok::Newline);
    }
    fn flush(&mut self) {
        if !self.text.is_empty() {
            let text = std::mem::take(&mut self.text);
            self.push();
            self.add(Tok::Str(vec![StrTok::Lit(text)]));
            self.ops(&[")"]);
            self.add(Tok::Newline);
        }
    }
    fn waiting(&self) -> bool {
        self.open.last().is_some_and(|f| f.waiting)
    }

    /// `<% %>`
    fn run(&mut self, code: &str, mut toks: Vec<Token>) -> Res<()> {
        let line = self.line;
        let s = shape(code)?;
        let first = match &toks[0].tok {
            Tok::Ident(w) => w.clone(),
            Tok::Op(o) => o.to_string(),
            _ => String::new(),
        };
        if ["def", "struct", "enum", "interface", "require", "begin"].contains(&first.as_str()) {
            return err(line, format!("{first} goes in a .lume file, not in a template"));
        }
        if s.opens.len() > 1 || s.ends > 1 || s.ends == 1 && toks.len() > 1 {
            return err(line, "each <% %> can open or end one thing: use several");
        }
        if let Some(j) = &s.jump {
            let Some(f) = self.open.iter().rev().find(|f| f.repeats() || f.word == "render").filter(|f| j != "return" && f.word != "render") else {
                return err(line, format!("a template cannot {j} here"));
            };
            if self.state.mode != f.state.mode || self.state.tags != f.state.tags {
                return err(line, format!("this {j} would leave a tag without its end: put it before the tag, or use if"));
            }
        }
        if self.waiting() && first != "when" && s.ends == 0 {
            return err(line, "a case needs a when first");
        }
        self.flush();
        if s.ends == 1 {
            let Some(f) = self.open.last() else { return err(line, format!("this {first} ends nothing")) };
            self.same(f)?;
            let mut f = self.open.pop().unwrap();
            if f.word == "render" {
                self.result();
                self.depth -= 1;
                self.toks.append(&mut toks);
                self.ops(&[")"]);
                self.state = f.state;
            } else {
                f.way(self.state.clone());
                (self.state.attrs, self.state.link) = (f.attrs, f.link);
                self.toks.append(&mut toks);
            }
            self.add(Tok::Newline);
            return Ok(());
        }
        if ["else", "elsif", "when", "rescue"].contains(&first.as_str()) {
            let Some(f) = self.open.last().filter(|f| f.word != "render" && !f.repeats()) else { return err(line, format!("this {first} is not inside an if or a case")) };
            self.same(f)?;
            let f = self.open.last_mut().unwrap();
            f.waiting = false;
            let next = f.state.clone();
            f.way(std::mem::replace(&mut self.state, next));
        } else if let Some(word) = s.opens.first() {
            let word = if ["do", "{"].contains(&word.as_str()) || word == &first { word.clone() } else { return err(line, format!("the {word} has to start its own <% %>")) };
            self.open.push(Frame::new(&word, line, self.state.clone()));
            if self.state.link < Link::Path && self.open.last().unwrap().repeats() {
                // The values of the last time are before.
                self.state.link = Link::Value;
            }
        }
        self.toks.append(&mut toks);
        self.add(Tok::Newline);
        Ok(())
    }
    /// Whether the HTML is where it was when `f` started.
    fn same(&self, f: &Frame) -> Res<()> {
        let s = &self.state;
        let floor = if f.word == "render" { 0 } else { f.state.tags.len() };
        if let Some((tag, line)) = s.tags.get(floor) {
            return err(*line, format!("<{tag}> has no </{tag}> before the end of {}", f.place()));
        }
        let mode = if f.word == "render" { Mode::Text } else { f.state.mode };
        let inside = |m: Mode| [Mode::Value, Mode::Tag, Mode::Bare].contains(&m);
        if s.mode != mode || inside(mode) && f.word != "render" && (s.tag != f.state.tag || mode == Mode::Value && s.attr != f.state.attr) || s.mode == Mode::Raw && !same_js(s.js, f.state.js) {
            return err(self.line, format!("the HTML has to be complete here, because it depends on {}", f.place()));
        }
        Ok(())
    }
    fn finished(&self) -> Res<()> {
        let s = &self.state;
        if let Some((tag, line)) = s.tags.last() {
            return err(*line, format!("<{tag}> has no </{tag}>"));
        }
        match s.mode {
            Mode::Text => Ok(()),
            Mode::Comment => err(self.line, "a <!-- has no -->"),
            Mode::Bang => err(self.line, "a <! has no >"),
            _ => err(s.tag.1, format!("<{} has no >", s.tag.0)),
        }
    }

    /// `<%= %>`, or `<%== %>` for a value that already is HTML.
    fn show(&mut self, code: &str, mut toks: Vec<Token>, ready: bool) -> Res<()> {
        let line = self.line;
        if self.waiting() {
            return err(line, "a case needs a when first");
        }
        let s = shape(code)?;
        let word = |t: &Token, w: &str| t.tok == Tok::Ident(w.into());
        let render = word(&toks[0], "render");
        let page = render || word(&toks[0], "yield") && toks.len() == 1;
        if s.ends > 0 || !s.opens.is_empty() && !(render && s.opens.len() == 1 && ["do", "{"].contains(&s.opens[0].as_str())) {
            return err(line, "a <%= %> is one value: only render can have a block that goes on after it");
        }
        self.flush();
        self.push();
        if render && toks.get(1).is_some_and(|t| t.tok != Tok::Op("(")) {
            // Its parentheses are optional here.
            let end = if s.opens.is_empty() { toks.len() } else { toks.iter().rposition(|t| t.tok == Tok::Op("{") || word(t, "do")).unwrap() };
            let paren = |o| Token { tok: Tok::Op(o), line, space: false, start: 0, end: 0 };
            toks.insert(end, paren(")"));
            toks.insert(1, paren("("));
        }
        if page {
            if self.state.mode != Mode::Text {
                return err(line, "a template can only go where there can be tags");
            }
            self.toks.append(&mut toks);
            if !s.opens.is_empty() {
                self.add(Tok::Newline);
                let state = std::mem::replace(&mut self.state, State::new());
                self.open.push(Frame::new("render", line, state));
                self.depth += 1;
                self.buffer();
                return Ok(());
            }
        } else {
            let how = if ready { &[][..] } else { self.escape()? };
            if how.first() == Some(&"to_json") {
                self.ops(&["("]);
            } else {
                self.word(VALUE);
                self.ops(&["("]);
            }
            self.toks.append(&mut toks);
            self.ops(&[")"]);
            for h in how {
                self.ops(&["."]);
                self.word(h);
            }
            if self.state.mode == Mode::Value {
                if self.state.link < Link::Path {
                    self.state.link = Link::Value;
                }
            }
            if let Js::Code(_) = self.state.js {
                self.state.js = Js::Code('x');
            }
        }
        self.ops(&[")"]);
        self.add(Tok::Newline);
        Ok(())
    }
    /// The methods that make a value safe where it is.
    fn escape(&self) -> Res<&'static [&'static str]> {
        let s = &self.state;
        Ok(match s.mode {
            Mode::Text | Mode::Comment => &["escape_html"],
            Mode::Bang => return err(self.line, "a value cannot go in a <! >"),
            Mode::Tag => return err(self.line, "a value can only go inside the quotes of an attribute: for one that may not be there, use <% if %>"),
            Mode::Bare => return err(self.line, format!("put the value of {} in quotes", s.attr)),
            Mode::Value if s.attr.starts_with("on") => return err(self.line, format!("a value in {} would be code: put it in a data- attribute, or in a <script>", s.attr)),
            Mode::Value if s.attr == "srcdoc" => return err(self.line, "a value cannot go in srcdoc, which is a page inside of an attribute"),
            Mode::Value if s.attr == "style" => &["html style"],
            Mode::Value if LINKS.contains(&s.attr.as_str()) => match s.link {
                Link::Start => &["html link"],
                Link::Value | Link::Word => &["html part"],
                Link::Path => &["html path"],
                Link::Query => &["url_encode"],
            },
            Mode::Value => &["escape_html"],
            Mode::Raw => match (s.tag.0.as_str(), s.js) {
                ("script", Js::Code(_)) => &["to_json", "html script"],
                ("script", _) => return err(self.line, "a value in a <script> brings its own quotes: write it outside of them"),
                ("style", _) => &["html style"],
                _ => &["escape_html"],
            },
        })
    }

    /// Follows the tags of a piece of HTML.
    fn html(&mut self, text: &str) -> Res<()> {
        if self.waiting() {
            return if text.trim().is_empty() { Ok(()) } else { err(self.line, "nothing can go between a case and its first when") };
        }
        self.text += text;
        let mut rest = text;
        while !rest.is_empty() {
            let used = self.step(rest)?;
            self.line += rest[..used].matches('\n').count() as u32;
            rest = &rest[used..];
        }
        Ok(())
    }
    /// Reads the next piece of `s`, and returns its size.
    fn step(&mut self, s: &str) -> Res<usize> {
        let line = self.line;
        let until = |end: &str| s.find(end).map(|i| i + end.len());
        Ok(match self.state.mode {
            Mode::Text => {
                let Some(i) = s.find('<') else { return Ok(s.len()) };
                if i > 0 {
                    return Ok(i);
                }
                let named = |s: &str| s.find(|c: char| !c.is_ascii_alphanumeric() && !"-:_".contains(c)).unwrap_or(s.len());
                if s.starts_with("<!--") {
                    self.state.mode = Mode::Comment;
                    4
                } else if s.starts_with("<!") {
                    self.state.mode = Mode::Bang;
                    2
                } else if let Some(name) = s.strip_prefix("</") {
                    let n = named(name);
                    self.close(&name[..n])?;
                    let space = name[n..].len() - name[n..].trim_start().len();
                    if !name[n + space..].starts_with('>') {
                        return err(line, format!("</{} has no >", &name[..n]));
                    }
                    2 + n + space + 1
                } else if s[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
                    let n = named(&s[1..]);
                    self.state.tag = (name_of(&s[1..1 + n], &self.state), line);
                    self.state.attrs.clear();
                    self.state.mode = Mode::Tag;
                    1 + n
                } else {
                    return err(line, "a < that does not start a tag is written &lt;");
                }
            }
            Mode::Comment => until("-->").inspect(|_| self.state.mode = Mode::Text).unwrap_or(s.len()),
            Mode::Bang => until(">").inspect(|_| self.state.mode = Mode::Text).unwrap_or(s.len()),
            Mode::Value => {
                let end = s.find(self.state.quote);
                let part = &s[..end.unwrap_or(s.len())];
                let link = self.state.link;
                if link == Link::Value && LINKS.contains(&self.state.attr.as_str()) && part.find([':', '/', '?', '#']).is_some_and(|i| part[i..].starts_with(':')) {
                    return err(line, "a value cannot be what an address has before its ':'");
                }
                if part.contains(['?', '#']) {
                    self.state.link = Link::Query;
                } else if part.contains([':', '/']) {
                    self.state.link = link.max(Link::Path);
                } else if link == Link::Start && !part.trim().is_empty() {
                    self.state.link = Link::Word;
                }
                if end.is_some() {
                    self.state.mode = Mode::Tag;
                }
                part.len() + usize::from(end.is_some())
            }
            Mode::Bare => {
                // Starts right after the `=`.
                let n = s.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(s.len());
                if n < s.len() {
                    self.state.mode = Mode::Tag;
                }
                n
            }
            Mode::Tag => self.attribute(s)?,
            Mode::Raw => {
                let tag = &self.state.tag.0;
                let end = s.to_ascii_lowercase().find(&format!("</{tag}"));
                let part = &s[..end.unwrap_or(s.len())];
                if tag == "script" {
                    self.state.js = script(self.state.js, part);
                }
                if end.is_some() {
                    self.state.mode = Mode::Text;
                }
                part.len()
            }
        })
    }
    fn attribute(&mut self, s: &str) -> Res<usize> {
        let line = self.line;
        let state = &mut self.state;
        let space = s.len() - s.trim_start().len();
        if space > 0 {
            return Ok(space);
        }
        let tag = state.tag.0.clone();
        let void = VOID.contains(&tag.as_str());
        if s.starts_with("/>") {
            let foreign = ["svg", "math"].iter().any(|f| tag == *f || state.tags.iter().any(|t| t.0 == *f));
            if !void && !foreign {
                return err(line, format!("<{tag}/> does not close it in HTML: write <{tag}></{tag}>"));
            }
            state.mode = Mode::Text;
            return Ok(2);
        }
        if s.starts_with('>') {
            state.mode = Mode::Text;
            if !void {
                state.tags.push(state.tag.clone());
                if RAW.contains(&tag.as_str()) && !state.tags.iter().any(|t| t.0 == "svg") {
                    (state.mode, state.js) = (Mode::Raw, Js::Code(';'));
                }
            }
            return Ok(1);
        }
        let n = s.find(|c: char| c.is_whitespace() || "=>\"'<".contains(c) || c == '/').unwrap_or(s.len());
        if n == 0 {
            return err(line, format!("unexpected '{}' in <{tag}>", &s[..s.chars().next().unwrap().len_utf8()]));
        }
        let name = s[..n].to_ascii_lowercase();
        if state.attrs.contains(&name) {
            return err(line, format!("<{tag}> has {name} twice"));
        }
        state.attrs.push(name.clone());
        (state.attr, state.link) = (name, Link::Start);
        let Some(value) = s[n..].trim_start().strip_prefix('=') else { return Ok(n) };
        let value = value.trim_start();
        let used = s.len() - value.len();
        if let Some(q) = value.chars().next().filter(|c| "\"'".contains(*c)) {
            (state.mode, state.quote) = (Mode::Value, q);
            return Ok(used + 1);
        }
        state.mode = Mode::Bare;
        Ok(used)
    }
    fn close(&mut self, name: &str) -> Res<()> {
        let name = name_of(name, &self.state);
        if VOID.contains(&name.as_str()) {
            return err(self.line, format!("<{name}> has no content, so it has no </{name}>"));
        }
        let floor = self.open.last().map_or(0, |f| if f.word == "render" { 0 } else { f.state.tags.len() });
        match self.state.tags.last() {
            Some((tag, line)) if *tag != name => err(self.line, format!("</{name}> does not close the <{tag}> of line {}", plain(*line))),
            Some((_, line)) if self.state.tags.len() <= floor => {
                let f = self.open.last().unwrap();
                err(self.line, format!("</{name}> is inside {}, and its <{name}> of line {} is not", f.place(), plain(*line)))
            }
            Some(_) => {
                self.state.tags.pop();
                Ok(())
            }
            None => err(self.line, format!("</{name}> closes nothing")),
        }
    }
}

fn plain(line: u32) -> u32 {
    line & ((1 << lume_runtime::LINE_BITS) - 1)
}
/// In HTML capital letters do not matter, but in SVG they do.
fn name_of(name: &str, state: &State) -> String {
    if state.tags.iter().any(|t| t.0 == "svg") { name.into() } else { name.to_ascii_lowercase() }
}
fn same_js(a: Js, b: Js) -> bool {
    a == b || matches!((a, b), (Js::Code(_), Js::Code(_)))
}
/// Where a script is after `text`.
fn script(mut js: Js, text: &str) -> Js {
    let c: Vec<char> = text.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\n');
    let mut i = 0;
    while i < c.len() {
        let two = (c[i], at(i + 1));
        let mut size = 1;
        js = match js {
            Js::Code(_) if two == ('/', '/') => Js::Line,
            Js::Code(_) if two == ('/', '*') => {
                size = 2;
                Js::Block
            }
            Js::Code(before) if c[i] == '/' && !before.is_alphanumeric() && !"_$)]}".contains(before) => {
                // A pattern, which can have quotes.
                let mut class = false;
                while !(at(i + size) == '\n' || at(i + size) == '/' && !class) {
                    class = at(i + size) == '[' || class && at(i + size) != ']';
                    size += if at(i + size) == '\\' { 2 } else { 1 };
                }
                size += 1;
                Js::Code('x')
            }
            Js::Code(_) if "\"'`".contains(c[i]) => Js::Text(c[i]),
            Js::Code(before) => Js::Code(if c[i].is_whitespace() { before } else { c[i] }),
            Js::Text(_) if c[i] == '\\' => {
                size = 2;
                js
            }
            Js::Text(q) if c[i] == q => Js::Code('x'),
            Js::Text(q) if c[i] == '\n' && q != '`' => Js::Code(';'),
            Js::Line if c[i] == '\n' => Js::Code(';'),
            Js::Block if two == ('*', '/') => {
                size = 2;
                Js::Code(';')
            }
            js => js,
        };
        i += size;
    }
    js
}
