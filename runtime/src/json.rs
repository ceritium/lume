//! Converts values to and from JSON, and rows of a database to values.
use crate::natives::Call;
use crate::shape::{variant, Shape, Shapes, DEEPEST};
use crate::{new_str, rt_array_new, hash_entry, rt_hash_new, str_ref, Array, Ctx};
use std::fmt::Write;
use std::sync::RwLock;

const TOO_DEEP: &str = "there are too many values inside of others";

// ---- writing ----

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            // `<` and the line separators, so that it can go inside of a page.
            '<' | '\u{2028}' | '\u{2029}' | '\0'..='\x1f' => _ = write!(out, "\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
}
unsafe fn write_list<T>(ends: [char; 2], items: impl Iterator<Item = T>, out: &mut String, mut one: impl FnMut(T, &mut String) -> Result<(), String>) -> Result<(), String> {
    out.push(ends[0]);
    for (i, item) in items.enumerate() {
        if i > 0 {
            out.push(',');
        }
        one(item, out)?;
    }
    out.push(ends[1]);
    Ok(())
}
/// The fields of a struct, without the braces.
/// Without the number of the methods that keep their results, which is the last one.
fn seen<'s, 'a>(fields: &'s [(&'a str, Shape<'a>)]) -> &'s [(&'a str, Shape<'a>)] {
    if let Some((_, Shape::Memo)) = fields.last() { &fields[..fields.len() - 1] } else { fields }
}
unsafe fn write_fields(all: &Shapes, depth: usize, fields: &[(&str, Shape)], mut v: *const u64, mut first: bool, out: &mut String) -> Result<(), String> {
    for (name, shape) in seen(fields) {
        if !std::mem::take(&mut first) {
            out.push(',');
        }
        quote(name, out);
        out.push(':');
        write_value(all, depth, shape, v, out)?;
        v = v.add(shape.slots());
    }
    Ok(())
}
/// `depth` counts the lists around the value.
unsafe fn write_value(all: &Shapes, depth: usize, shape: &Shape, v: *const u64, out: &mut String) -> Result<(), String> {
    if depth > DEEPEST {
        return Err(TOO_DEEP.into());
    }
    match all.get(shape) {
        Shape::Int => _ = write!(out, "{}", *v as i64),
        Shape::Float => {
            let x = f64::from_bits(*v);
            if !x.is_finite() {
                return Err(format!("{x} cannot be written as JSON"));
            }
            _ = write!(out, "{x:?}");
        }
        Shape::Bool => out.push_str(if *v != 0 { "true" } else { "false" }),
        Shape::Str => quote(str_ref(*v as *const usize), out),
        Shape::Opt(_) if *v == 0 => out.push_str("null"),
        Shape::Opt(t) => write_value(all, depth, t, v.add(1), out)?,
        Shape::Array(t) => {
            let (a, slots) = (&*(*v as *const Array), t.slots());
            write_list(['[', ']'], 0..a.len, out, |i, out| write_value(all, depth + 1, t, a.data.add(i * slots), out))?;
        }
        Shape::Hash(text, t) => {
            let (a, slots) = (&*(*v as *const Array), 1 + t.slots());
            write_list(['{', '}'], 0..a.len, out, |i, out| {
                let entry = a.data.add(i * slots);
                if *text {
                    quote(str_ref(*entry as *const usize), out);
                } else {
                    _ = write!(out, "\"{}\"", *entry as i64);
                }
                out.push(':');
                write_value(all, depth + 1, t, entry.add(1), out)
            })?;
        }
        Shape::Fields(_, fields) => {
            out.push('{');
            write_fields(all, depth, fields, v, true, out)?;
            out.push('}');
        }
        Shape::Tuple(items) => {
            let mut v = v;
            write_list(['[', ']'], items.iter(), out, |t, out| {
                let at = v;
                v = v.add(t.slots());
                write_value(all, depth, t, at, out)
            })?;
        }
        Shape::Enum(any, _, variants) => {
            let (name, fields, values) = variant(variants, v);
            match fields {
                [] if *any => out.push_str("null"),
                [(_, t)] if *any => write_value(all, depth, t, values.as_ptr(), out)?,
                [] => quote(name, out),
                _ => {
                    out.push_str("{\"type\":");
                    quote(name, out);
                    write_fields(all, depth, fields, values.as_ptr(), false, out)?;
                    out.push('}');
                }
            }
        }
        Shape::Range | Shape::Bytes | Shape::Fn(_) | Shape::Rec(..) | Shape::Memo => unreachable!(),
    }
    Ok(())
}

// ---- reading ----

struct Reader<'a> {
    ctx: &'a mut Ctx,
    all: &'a Shapes<'a>,
    text: &'a str,
    at: usize,
    /// How many lists are around the value.
    depth: usize,
}
type Read<T> = Result<T, String>;
/// Adds where it happened, from the inside out.
fn inside<T>(r: Read<T>, place: impl FnOnce() -> String) -> Read<T> {
    r.map_err(|e| if e == TOO_DEEP { e } else if e.starts_with(['.', '[']) { place() + &e } else { format!("{}: {e}", place()) })
}
impl<'a> Reader<'a> {
    fn space(&mut self) -> u8 {
        let b = self.text.as_bytes();
        while matches!(b.get(self.at), Some(b' ' | b'\n' | b'\t' | b'\r')) {
            self.at += 1;
        }
        b.get(self.at).copied().unwrap_or(0)
    }
    fn take(&mut self, c: u8) -> bool {
        let yes = self.space() == c;
        self.at += yes as usize;
        yes
    }
    fn word(&mut self, w: &str) -> bool {
        self.space();
        let yes = self.text[self.at..].starts_with(w);
        self.at += if yes { w.len() } else { 0 };
        yes
    }
    fn wrong<T>(&mut self, wanted: &str) -> Read<T> {
        let found = match self.space() {
            0 if self.at >= self.text.len() => "the end".into(),
            b'"' => "a string".into(),
            b'{' => "an object".into(),
            b'[' => "an array".into(),
            b'-' | b'0'..=b'9' => "a number".into(),
            b'n' if self.word("null") => "null".into(),
            c if c.is_ascii_alphabetic() => {
                let rest = &self.text[self.at..];
                format!("'{}'", &rest[..rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len()).min(20)])
            }
            _ => format!("'{}'", self.text[self.at..].chars().next().unwrap_or(' ')),
        };
        Err(format!("expected {wanted}, found {found}"))
    }
    fn need(&mut self, c: u8) -> Read<()> {
        if self.take(c) { Ok(()) } else { self.wrong(&format!("'{}'", c as char)) }
    }
    fn string(&mut self) -> Read<String> {
        if !self.take(b'"') {
            return self.wrong("a string");
        }
        let mut out = String::new();
        loop {
            let rest = &self.text[self.at..];
            let plain = rest.find(|c| c == '"' || c == '\\' || c < ' ').ok_or("a string does not end")?;
            out.push_str(&rest[..plain]);
            self.at += plain + 1;
            match rest.as_bytes()[plain] {
                b'"' => return Ok(out),
                b'\\' => {
                    let c = self.text[self.at..].chars().next().ok_or("a string does not end")?;
                    self.at += c.len_utf8();
                    out.push(match c {
                        '"' | '\\' | '/' => c,
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'b' => '\x08',
                        'f' => '\x0c',
                        'u' => self.unicode()?,
                        c => return Err(format!("\\{c} is not valid in a string")),
                    });
                }
                _ => return Err("a string cannot have line breaks or control characters".into()),
            }
        }
    }
    fn hex(&mut self) -> Read<u32> {
        let digits = self.text.get(self.at..self.at + 4).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        let n = u32::from_str_radix(digits.ok_or("\\u needs four hexadecimal digits")?, 16).unwrap_or(0);
        self.at += 4;
        Ok(n)
    }
    /// Characters beyond the first 65536 come in two halves.
    fn unicode(&mut self) -> Read<char> {
        let mut n = self.hex()?;
        if (0xd800..0xdc00).contains(&n) && self.text[self.at..].starts_with("\\u") {
            let back = self.at;
            self.at += 2;
            let low = self.hex()?;
            if (0xdc00..0xe000).contains(&low) {
                n = 0x10000 + ((n - 0xd800) << 10) + (low - 0xdc00);
            } else {
                self.at = back;
            }
        }
        Ok(char::from_u32(n).unwrap_or('\u{fffd}'))
    }
    fn number(&mut self) -> Read<&'a str> {
        self.space();
        let b = self.text.as_bytes();
        let start = self.at;
        let mut at = start + usize::from(b.get(start) == Some(&b'-'));
        let digits = |at: &mut usize| {
            let from = *at;
            while b.get(*at).is_some_and(u8::is_ascii_digit) {
                *at += 1;
            }
            *at - from
        };
        let first = at;
        let whole = digits(&mut at);
        let mut good = whole == 1 || whole > 1 && b[first] != b'0';
        if b.get(at) == Some(&b'.') {
            at += 1;
            good &= digits(&mut at) > 0;
        }
        if matches!(b.get(at), Some(b'e' | b'E')) {
            at += 1 + usize::from(matches!(b.get(at + 1), Some(b'+' | b'-')));
            good &= digits(&mut at) > 0;
        }
        if !good && at > first {
            return Err(format!("{} is not a valid number", &self.text[start..at]));
        }
        if !good {
            return self.wrong("a number");
        }
        self.at = at;
        Ok(&self.text[start..at])
    }
    /// The keys and values of an object, or the values of an array.
    fn items(&mut self, ends: [u8; 2], mut one: impl FnMut(&mut Self, usize) -> Read<()>) -> Read<()> {
        self.need(ends[0])?;
        if self.take(ends[1]) {
            return Ok(());
        }
        for i in 0.. {
            one(self, i)?;
            if self.take(ends[1]) {
                break;
            }
            self.need(b',')?;
        }
        Ok(())
    }
    /// A value that nobody wants.
    fn ignore(&mut self, depth: usize) -> Read<()> {
        if depth > DEEPEST {
            return Err(TOO_DEEP.into());
        }
        match self.space() {
            b'"' => self.string().map(|_| ()),
            b'[' => self.items([b'[', b']'], |r, _| r.ignore(depth + 1)),
            b'{' => self.items([b'{', b'}'], |r, _| {
                r.string()?;
                r.need(b':')?;
                r.ignore(depth + 1)
            }),
            _ if self.word("true") || self.word("false") || self.word("null") => Ok(()),
            _ => self.number().map(|_| ()),
        }
    }
    unsafe fn text(&mut self, s: &str) -> u64 {
        new_str(self.ctx, &[s]) as u64
    }
    unsafe fn array(&mut self, data: &[u64], slots: usize) -> u64 {
        let a = rt_array_new(self.ctx, data.len() / slots.max(1), slots);
        std::ptr::copy_nonoverlapping(data.as_ptr(), (*a).data, data.len());
        (*a).len = data.len() / slots.max(1);
        a as u64
    }
    /// Fields in any order. `tag` is where the variant of an enum can come.
    unsafe fn fields(&mut self, fields: &[(&str, Shape)], tag: bool, out: *mut u64) -> Read<()> {
        let mut seen = vec![false; fields.len()];
        self.items([b'{', b'}'], |r, _| {
            let name = r.string()?;
            r.need(b':')?;
            let Some(i) = fields.iter().position(|f| f.0 == name && !matches!(f.1, Shape::Memo)).filter(|_| !(tag && name == "type")) else {
                return r.ignore(0);
            };
            seen[i] = true;
            let before: usize = fields[..i].iter().map(|f| f.1.slots()).sum();
            inside(r.value(&fields[i].1, out.add(before)), || format!(".{name}"))
        })?;
        let mut at = out;
        for (i, (name, shape)) in fields.iter().enumerate() {
            match shape {
                _ if seen[i] => {}
                Shape::Opt(_) => std::ptr::write_bytes(at, 0, shape.slots()),
                Shape::Memo => *at = crate::rt_memo_id(self.ctx),
                _ => return Err(format!("'{name}' is missing")),
            }
            at = at.add(shape.slots());
        }
        Ok(())
    }
    /// The elements of an array or a hash.
    fn list(&mut self, ends: [u8; 2], one: impl FnMut(&mut Self, usize) -> Read<()>) -> Read<()> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(TOO_DEEP.into());
        }
        self.items(ends, one)?;
        self.depth -= 1;
        Ok(())
    }
    /// The variant of `json.Value` for what comes next.
    fn kind(&mut self) -> &'static str {
        match self.space() {
            b'"' => "Text",
            b'{' => "Object",
            b'[' => "List",
            b't' | b'f' => "Bool",
            b'n' if self.word("null") => "Null",
            _ => {
                let at = self.at;
                let whole = self.number().is_ok_and(|n| n.parse::<i64>().is_ok());
                self.at = at;
                if whole { "Int" } else { "Float" }
            }
        }
    }
    unsafe fn value(&mut self, shape: &Shape, out: *mut u64) -> Read<()> {
        let all = self.all;
        match all.get(shape) {
            Shape::Int => {
                let n = self.number()?;
                *out = n.parse::<i64>().map_err(|_| format!("{n} is not an Int"))? as u64;
            }
            Shape::Float => *out = self.number()?.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or("the number is too big")?.to_bits(),
            Shape::Bool => {
                let yes = self.word("true");
                if !yes && !self.word("false") {
                    return self.wrong("true or false");
                }
                *out = yes as u64;
            }
            Shape::Str => {
                let s = self.string()?;
                *out = self.text(&s);
            }
            Shape::Opt(t) => {
                std::ptr::write_bytes(out, 0, shape.slots());
                if !self.word("null") {
                    *out = 1;
                    self.value(t, out.add(1))?;
                }
            }
            Shape::Array(t) => {
                if self.space() != b'[' {
                    return self.wrong("an array");
                }
                let (mut data, mut one) = (vec![], vec![0; t.slots()]);
                self.list([b'[', b']'], |r, i| {
                    inside(r.value(t, one.as_mut_ptr()), || format!("[{i}]"))?;
                    data.extend(&one);
                    Ok(())
                })?;
                *out = self.array(&data, t.slots());
            }
            Shape::Hash(text, t) => {
                if self.space() != b'{' {
                    return self.wrong("an object");
                }
                let slots = 1 + t.slots();
                let hash = rt_hash_new(self.ctx, 0, slots as i64);
                self.list([b'{', b'}'], |r, _| {
                    let name = r.string()?;
                    r.need(b':')?;
                    let key = if *text { r.text(&name) } else { name.parse::<i64>().map_err(|_| format!("the key '{name}' is not an Int"))? as u64 };
                    let mut value = vec![0; t.slots()];
                    inside(r.value(t, value.as_mut_ptr()), || format!(".{name}"))?;
                    let entry = hash_entry(r.ctx, &mut *hash, key, *text as i64, slots as i64);
                    std::ptr::copy_nonoverlapping(value.as_ptr(), entry.add(1), value.len());
                    Ok(())
                })?;
                *out = hash as u64;
            }
            Shape::Fields(_, fields) => {
                if self.space() != b'{' {
                    return self.wrong("an object");
                }
                self.fields(fields, false, out)?;
            }
            Shape::Tuple(items) => {
                let mut at = out;
                self.items([b'[', b']'], |r, i| {
                    let t = items.get(i).ok_or(format!("expected {} values, found more", items.len()))?;
                    inside(r.value(t, at), || format!("[{i}]"))?;
                    at = at.add(t.slots());
                    Ok(())
                })?;
                if at != out.add(shape.slots()) {
                    return Err(format!("expected {} values, found fewer", items.len()));
                }
            }
            Shape::Enum(true, slots, variants) => {
                std::ptr::write_bytes(out, 0, *slots);
                let kind = self.kind();
                let tag = variants.iter().position(|v| v.0 == kind).unwrap();
                let (_, places, Shape::Fields(_, fields)) = &variants[tag] else { unreachable!() };
                *out = tag as u64;
                if let [(_, shape)] = &fields[..] {
                    let mut values = vec![0; places.len()];
                    self.value(shape, values.as_mut_ptr())?;
                    places.iter().zip(values).for_each(|(i, v)| *out.add(*i) = v);
                }
            }
            Shape::Range | Shape::Bytes | Shape::Fn(_) | Shape::Rec(..) | Shape::Memo => unreachable!(),
            Shape::Enum(_, slots, variants) => {
                std::ptr::write_bytes(out, 0, *slots);
                let start = self.at;
                let name = if self.space() == b'{' { self.tag()? } else { self.string()? };
                let Some(tag) = variants.iter().position(|v| v.0 == name) else {
                    let known: Vec<&str> = variants.iter().map(|v| v.0).collect();
                    return Err(format!("expected {}, found \"{name}\"", known.join(", ")));
                };
                let (_, places, fields) = &variants[tag];
                let Shape::Fields(_, fields) = fields else { unreachable!() };
                *out = tag as u64;
                let mut values = vec![0; places.len()];
                self.at = start;
                if self.space() == b'{' {
                    self.fields(fields, true, values.as_mut_ptr())?;
                } else {
                    self.string()?;
                    if !fields.is_empty() {
                        return Err(format!("{name} needs an object with its fields"));
                    }
                }
                places.iter().zip(values).for_each(|(i, v)| *out.add(*i) = v);
            }
        }
        Ok(())
    }
    /// The `type` of an object, which can come after other fields.
    fn tag(&mut self) -> Read<String> {
        let mut found = None;
        self.items([b'{', b'}'], |r, _| {
            let name = r.string()?;
            r.need(b':')?;
            if name == "type" {
                found = Some(inside(r.string(), || ".type".into())?);
                return Ok(());
            }
            r.ignore(0)
        })?;
        found.ok_or("'type' is missing".into())
    }
}

/// The zone of the times that come from a row, which is UTC if it is empty.
pub(crate) static ZONE: RwLock<String> = RwLock::new(String::new());
/// In a row it is its seconds since 1970.
const TIME: &str = "time.Time";

pub(crate) fn zone() -> String {
    let zone = ZONE.read().unwrap();
    if zone.is_empty() { "UTC".into() } else { zone.clone() }
}
/// A row is a hash of texts, where null columns are missing.
unsafe fn read_row(ctx: &mut Ctx, all: &Shapes, shape: &Shape, row: u64, out: *mut u64) -> Read<()> {
    let Shape::Fields(_, fields) = all.get(shape) else { return Err("a row can only become a struct".into()) };
    let row = &*(row as *const Array);
    let mut at = out;
    if let Some((_, Shape::Memo)) = fields.last() {
        *out.add(all.get(shape).slots() - 1) = crate::rt_memo_id(ctx);
    }
    for (name, shape) in seen(fields) {
        let value = (0..row.len).map(|i| row.data.add(i * 2)).find(|e| str_ref(**e as *const usize) == *name).map(|e| *e.add(1));
        let (kind, to) = if let Shape::Opt(t) = shape { (&**t, at.add(1)) } else { (shape, at) };
        std::ptr::write_bytes(at, 0, shape.slots());
        match value {
            None if matches!(shape, Shape::Opt(_)) => {}
            None => return Err(format!("'{name}' is missing or null in the row")),
            Some(v) => {
                let s = str_ref(v as *const usize);
                let parsed = match kind {
                    Shape::Str => Some(v),
                    Shape::Int => s.parse::<i64>().ok().map(|n| n as u64),
                    Shape::Float => s.parse::<f64>().ok().map(f64::to_bits),
                    // SQLite has 0 and 1, and PostgreSQL t and f.
                    Shape::Bool => ["0", "1", "f", "t"].iter().position(|x| *x == s).map(|i| (i % 2) as u64),
                    // Older programs wrote it as the rest of the structs.
                    Shape::Fields(TIME, _) if !s.starts_with('{') => {
                        *to.add(1) = new_str(ctx, &[&zone()]) as u64;
                        s.parse::<i64>().ok().map(|n| n as u64)
                    }
                    // Columns with JSON.
                    _ => {
                        let mut r = Reader { ctx, all, text: s, at: 0, depth: 0 };
                        inside(r.value(kind, to), || format!(".{name}"))?;
                        Some(*to)
                    }
                };
                *to = parsed.ok_or(format!("the value of '{name}' has another type: {s:?}"))?;
                if to != at {
                    *at = 1;
                }
            }
        }
        at = at.add(shape.slots());
    }
    Ok(())
}

#[no_mangle]
pub unsafe extern "C" fn rt_to_json(ctx: &mut Ctx, shape: *const usize, value: *const u64, line: i64, out: *mut u64) -> i64 {
    let mut text = String::new();
    let all = Shapes::new(shape);
    match write_value(&all, 0, &all.main, value, &mut text) {
        Ok(()) => {
            *out = new_str(ctx, &[&text]) as u64;
            0
        }
        Err(e) => Call::new(ctx, line).fail(format!("json: {e}")),
    }
}
/// The inverse of `read_row`: what is nil is missing.
unsafe fn write_row(ctx: &mut Ctx, all: &Shapes, mut v: *const u64) -> Result<u64, String> {
    let Shape::Fields(_, fields) = all.get(&all.main) else { return Err("only a struct can become a row".into()) };
    let row = rt_hash_new(ctx, fields.len(), 2);
    for (name, shape) in seen(fields) {
        let (kind, at) = if let Shape::Opt(t) = shape { (&**t, v.add(1)) } else { (shape, v) };
        if !matches!(shape, Shape::Opt(_)) || *v != 0 {
            let value = match kind {
                Shape::Str => *at,
                _ => {
                    let mut text = String::new();
                    match kind {
                        Shape::Float => _ = write!(text, "{:?}", f64::from_bits(*at)),
                        Shape::Bool => _ = write!(text, "{}", *at),
                        Shape::Fields(TIME, _) => _ = write!(text, "{}", *at as i64),
                        _ => write_value(all, 0, kind, at, &mut text)?,
                    }
                    new_str(ctx, &[&text]) as u64
                }
            };
            let key = new_str(ctx, &[name]) as u64;
            *hash_entry(ctx, &mut *row, key, 1, 2).add(1) = value;
        }
        v = v.add(shape.slots());
    }
    Ok(row as u64)
}
#[no_mangle]
pub unsafe extern "C" fn rt_to_row(ctx: &mut Ctx, shape: *const usize, value: *const u64, line: i64, out: *mut u64) -> i64 {
    let all = Shapes::new(shape);
    match write_row(ctx, &all, value) {
        Ok(row) => {
            *out = row;
            0
        }
        Err(e) => Call::new(ctx, line).fail(format!("row: {e}")),
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_from_json(ctx: &mut Ctx, shape: *const usize, text: *const usize, line: i64, out: *mut u64) -> i64 {
    let all = Shapes::new(shape);
    let mut r = Reader { ctx, all: &all, text: str_ref(text), at: 0, depth: 0 };
    let done = r.value(&all.main, out).and_then(|_| {
        r.space();
        if r.at == r.text.len() { Ok(()) } else { r.wrong("the end") }
    });
    match done {
        Ok(()) => 0,
        Err(e) => Call::new(ctx, line).fail(format!("json: {}", e.trim_start_matches('.'))),
    }
}
/// `rows` is an array of rows if the type is an array, and one row otherwise.
#[no_mangle]
pub unsafe extern "C" fn rt_from_rows(ctx: &mut Ctx, shape: *const usize, rows: u64, line: i64, out: *mut u64) -> i64 {
    let all = Shapes::new(shape);
    let done = if let Shape::Array(t) = &all.main {
        let rows = &*(rows as *const Array);
        let a = rt_array_new(ctx, rows.len, t.slots());
        *out = a as u64;
        (*a).len = rows.len;
        (0..rows.len).try_for_each(|i| read_row(ctx, &all, t, *rows.data.add(i), (*a).data.add(i * t.slots())))
    } else {
        read_row(ctx, &all, &all.main, rows, out)
    };
    match done {
        Ok(()) => 0,
        Err(e) => Call::new(ctx, line).fail(format!("sql: {}", e.trim_start_matches('.'))),
    }
}
