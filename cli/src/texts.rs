//! Texts in several languages: a folder with a JSON file for each one, which becomes a type
//! with a method for each text. See `require "../locales" as Texts` in site/docs/web.md.
use crate::syntax::*;

/// The texts of a language.
pub struct Language {
    /// As its file is called, without `.json`.
    pub name: String,
    /// The number of its file.
    pub id: u32,
    pub src: String,
}
struct Entry {
    line: u32,
    key: String,
    value: Value,
}
enum Value {
    Text(String),
    Group(Vec<Entry>),
}
/// A text for each number of things: `one` and `other`.
const OTHER: &str = "other";
const PLURALS: &[&str] = &["one", OTHER];
/// The field with the language. A text can be called `language`, but not this.
const FIELD: &str = "_language";

/// The JSON of a file, where everything is a text or a group of them.
struct Reader {
    c: Vec<char>,
    i: usize,
    line: u32,
}
impl Reader {
    fn peek(&mut self) -> char {
        while let Some(c) = self.c.get(self.i).filter(|c| c.is_whitespace()) {
            self.line += (*c == '\n') as u32;
            self.i += 1;
        }
        self.c.get(self.i).copied().unwrap_or('\0')
    }
    fn expect(&mut self, wanted: char) -> Res<()> {
        let found = self.peek();
        if found != wanted {
            let found = if found == '\0' { "the end of the file".into() } else { format!("'{found}'") };
            return err(self.line, format!("expected '{wanted}', found {found}"));
        }
        self.i += 1;
        Ok(())
    }
    fn hex(&mut self) -> Res<u32> {
        let digits: String = self.c.iter().skip(self.i).take(4).collect();
        self.i += 4;
        let valid = digits.len() == 4 && digits.chars().all(|c| c.is_ascii_hexdigit());
        if valid { Ok(u32::from_str_radix(&digits, 16).unwrap()) } else { err(self.line, "\\u needs four hexadecimal digits") }
    }
    fn string(&mut self) -> Res<String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            let Some(c) = self.c.get(self.i).copied().filter(|c| *c != '\n') else { return err(self.line, "this text does not end") };
            self.i += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let escaped = self.c.get(self.i).copied().unwrap_or('\0');
                    self.i += 1;
                    out.push(match escaped {
                        '"' | '\\' | '/' => escaped,
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'b' => '\x08',
                        'f' => '\x0c',
                        'u' => {
                            let mut code = self.hex()?;
                            if (0xd800..0xdc00).contains(&code) && self.c[self.i.min(self.c.len())..].starts_with(&['\\', 'u']) {
                                self.i += 2;
                                code = 0x10000 + ((code - 0xd800) << 10) + (self.hex()? ^ 0xdc00);
                            }
                            char::from_u32(code).map_or_else(|| err(self.line, "\\u has half of a character"), Ok)?
                        }
                        _ => return err(self.line, "after \\ goes one of \" \\ / b f n r t u"),
                    });
                }
                _ => out.push(c),
            }
        }
    }
    fn group(&mut self) -> Res<Vec<Entry>> {
        let mut out: Vec<Entry> = vec![];
        self.expect('{')?;
        while self.peek() != '}' {
            if !out.is_empty() {
                self.expect(',')?;
                self.peek();
            }
            let (line, key) = (self.line, self.string()?);
            if out.iter().any(|e| e.key == key) {
                return err(line, format!("'{key}' is repeated"));
            }
            self.expect(':')?;
            let value = match self.peek() {
                '{' => Value::Group(self.group()?),
                '"' => Value::Text(self.string()?),
                _ => return err(self.line, format!("'{key}' has to be a text, or a group of them between braces")),
            };
            out.push(Entry { line, key, value });
        }
        self.i += 1;
        Ok(out)
    }
}

fn is_name(name: &str) -> bool {
    let letters = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(letters) && !KEYWORDS.contains(&name)
}

/// The names between `%{` and `}`.
fn holes(text: &str, line: u32) -> Res<Vec<&str>> {
    text.split("%{").skip(1).map(|rest| {
        let name = rest.split('}').next().filter(|n| n.len() < rest.len() && is_name(n));
        name.map_or_else(|| err(line, "%{ needs a name in lower case and a }, as in %{name}"), Ok)
    }).collect()
}

/// A text as Lume code.
fn quoted(text: &str) -> String {
    let safe = |t: &str| t.replace('\\', "\\\\").replace('"', "\\\"").replace("#{", "\\#{");
    let mut parts = text.split("%{");
    let mut out = safe(parts.next().unwrap_or(""));
    for (hole, rest) in parts.filter_map(|p| p.split_once('}')) {
        out += &format!("#{{{hole}}}{}", safe(rest));
    }
    format!("\"{out}\"")
}

struct Writer<'a> {
    languages: &'a [Language],
    /// Pieces of Lume and the line of the JSON that each one comes from.
    code: Vec<(u32, String)>,
}
impl Writer<'_> {
    fn file(&self, i: usize) -> String {
        format!("{}.json", self.languages[i].name)
    }
    /// The struct `name` for a group, which every language has. `path` is where it is, as `posts.`.
    fn group(&mut self, name: &str, path: &str, line: u32, groups: &[&Vec<Entry>]) -> Res<()> {
        for (i, g) in groups.iter().enumerate() {
            for e in g.iter() {
                if let Some(other) = groups.iter().position(|o| !o.iter().any(|x| x.key == e.key)) {
                    return err(e.line, format!("{path}{} is in {} and not in {}", e.key, self.file(i), self.file(other)));
                }
                if !is_name(&e.key) {
                    return err(e.line, format!("'{}' cannot be the name of a text: use lower case letters, digits and _, and no words of the language", e.key));
                }
            }
        }
        let mut methods = vec![];
        let mut inside = vec![];
        for first in groups[0] {
            let same: Vec<&Entry> = groups.iter().map(|g| g.iter().find(|e| e.key == first.key).unwrap()).collect();
            let full = format!("{path}{}", first.key);
            let deeper: Vec<&Vec<Entry>> = same.iter().filter_map(|e| if let Value::Group(g) = &e.value { Some(g) } else { None }).collect();
            let plural = |g: &&Vec<Entry>| g.iter().any(|e| e.key == OTHER && matches!(e.value, Value::Text(_)));
            let plurals = deeper.iter().filter(|g| plural(g)).count();
            if deeper.len() == same.len() && plurals == 0 {
                let mut upper = first.key.clone();
                upper[..1].make_ascii_uppercase();
                let inner = format!("{name}_{upper}");
                methods.push((first.line, format!("def {} -> {inner}\n{inner}.new(self.{FIELD})\nend\n", first.key)));
                inside.push((inner, format!("{full}."), first.line, deeper));
            } else if deeper.is_empty() || plurals == same.len() {
                methods.push((first.line, self.text(&full, &same)?));
            } else {
                let kind = |e: &Entry| match &e.value {
                    Value::Text(_) => "a text",
                    Value::Group(g) if plural(&g) => "a text for each number",
                    Value::Group(_) => "a group",
                };
                let other = same.iter().position(|e| kind(e) != kind(first)).unwrap();
                return err(same[other].line, format!("{full} is {} in {} and {} in {}", kind(first), self.file(0), kind(same[other]), self.file(other)));
            }
        }
        self.code.push((line, format!("struct {name}\n{FIELD}: String\n")));
        if path.is_empty() {
            let names: Vec<String> = self.languages.iter().map(|l| format!("\"{}\"", l.name)).collect();
            self.code.push((line, format!("def self.languages -> [String]\n[{}]\nend\n", names.join(", "))));
        }
        self.code.append(&mut methods);
        self.code.push((line, "end\n".into()));
        inside.into_iter().try_for_each(|(name, path, line, groups)| self.group(&name, &path, line, &groups))
    }
    /// The method of a text, with a value for each `%{name}`.
    fn text(&self, path: &str, same: &[&Entry]) -> Res<String> {
        let mut wanted: Vec<&str> = vec![];
        let mut arms = String::new();
        let mut plural = false;
        for (i, e) in same.iter().enumerate() {
            let (mut found, value) = match &e.value {
                Value::Text(t) => (holes(t, e.line)?, quoted(t)),
                Value::Group(forms) => {
                    plural = true;
                    let mut found = vec![];
                    let (mut one, mut other) = (None, String::new());
                    for f in forms {
                        let (Value::Text(t), true) = (&f.value, PLURALS.contains(&f.key.as_str())) else {
                            return err(f.line, format!("{path} has a text for each number of things, so it only has: {}", PLURALS.join(", ")));
                        };
                        found.append(&mut holes(t, f.line)?);
                        if f.key == OTHER { other = quoted(t) } else { one = Some(quoted(t)) }
                    }
                    found.retain(|h| *h != "count");
                    (found, one.map_or(other.clone(), |one| format!("if count == 1 then {one} else {other} end")))
                }
            };
            found.sort();
            found.dedup();
            if i == 0 {
                wanted = found.clone();
            }
            let odd = |has: &[&str], lacks: &[&str]| has.iter().find(|h| !lacks.contains(h)).map(|h| h.to_string());
            if let Some(hole) = odd(&found, &wanted) {
                return err(e.line, format!("{path} has %{{{hole}}} in {} and not in {}", self.file(i), self.file(0)));
            }
            if let Some(hole) = odd(&wanted, &found) {
                return err(e.line, format!("{path} has %{{{hole}}} in {} and not in {}", self.file(0), self.file(i)));
            }
            arms += &format!("when \"{}\" then {value}\n", self.languages[i].name);
        }
        let count = plural.then(|| "count: Int".to_string());
        let params: Vec<String> = count.into_iter().chain(wanted.iter().map(|w| format!("{w}: String"))).collect();
        let name = path.rsplit('.').next().unwrap();
        let params = if params.is_empty() { String::new() } else { format!("({})", params.join(", ")) };
        Ok(format!("def {name}{params} -> String\ncase self.{FIELD}\n{arms}else raise(\"there are no texts in '#{{self.{FIELD}}}'\")\nend\nend\n"))
    }
}

/// The type `name`, with the texts of all the languages, as if it were a file of Lume.
pub fn file(name: &str, languages: &[Language]) -> Res<File> {
    let mut groups = vec![];
    for l in languages {
        let mut r = Reader { c: l.src.chars().collect(), i: 0, line: l.id << lume_runtime::LINE_BITS | 1 };
        groups.push(r.group()?);
        if r.peek() != '\0' {
            return err(r.line, "there is something after the last }");
        }
    }
    let mut w = Writer { languages, code: vec![] };
    let line = languages[0].id << lume_runtime::LINE_BITS | 1;
    w.group(name, "", line, &groups.iter().collect::<Vec<_>>())?;
    let mut all = vec![];
    for (line, code) in &w.code {
        let toks = lex(code, *line)?;
        all.extend(toks.into_iter().filter(|t| t.tok != Tok::Eof).map(|t| at(t, *line)));
    }
    all.push(Token { tok: Tok::Eof, line, space: true, start: 0, end: 0 });
    parse_tokens(all, "", "")
}
/// Every word of a text is in the line of the JSON that has it.
fn at(mut t: Token, line: u32) -> Token {
    t.line = line;
    if let Tok::Str(parts) = &mut t.tok {
        for p in parts {
            if let StrTok::Code(toks) = p {
                *toks = std::mem::take(toks).into_iter().map(|t| at(t, line)).collect();
            }
        }
    }
    t
}
