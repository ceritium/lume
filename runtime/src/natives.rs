//! Functions that programs call by name. The compiler has their types in its own
//! `natives.rs`. All take the slots of their arguments and write those of the
//! result, and return a non-zero status after an error.
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::tasks::waiting;
use crate::{files, new_str, rt_array_new, str_ref, Ctx, Failure};

pub type Native = unsafe extern "C" fn(&mut Ctx, *const u64, *mut u64, i64) -> i64;

pub struct Call<'a> {
    pub ctx: &'a mut Ctx,
    args: *const u64,
    out: *mut u64,
    line: i64,
}
impl<'a> Call<'a> {
    /// For functions with a signature of their own.
    pub fn new(ctx: &'a mut Ctx, line: i64) -> Self {
        Call { ctx, args: std::ptr::null(), out: std::ptr::null_mut(), line }
    }
    pub fn with(ctx: &'a mut Ctx, args: *const u64, out: *mut u64, line: i64) -> Self {
        Call { ctx, args, out, line }
    }
    pub unsafe fn int(&self, i: usize) -> i64 {
        *self.args.add(i) as i64
    }
    /// Strings do not move or change while the function runs.
    pub unsafe fn str<'s>(&self, i: usize) -> &'s str {
        str_ref(*self.args.add(i) as *const usize)
    }
    pub unsafe fn bytes<'s>(&self, i: usize) -> &'s [u8] {
        crate::bytes_ref(*self.args.add(i) as *const usize)
    }
    unsafe fn list<'s>(&self, i: usize) -> &'s [u64] {
        let a = &*(*self.args.add(i) as *const crate::Array);
        if a.len == 0 { &[] } else { std::slice::from_raw_parts(a.data, a.len) }
    }
    pub unsafe fn ret_bytes(&mut self, b: &[u8]) -> i64 {
        let b = crate::new_bytes(self.ctx, &[b]);
        self.set(0, b as u64)
    }
    pub unsafe fn new_bytes(&mut self, b: &[u8]) -> u64 {
        crate::new_bytes(self.ctx, &[b]) as u64
    }
    pub unsafe fn ret_opt_bytes(&mut self, b: Option<&[u8]>) -> i64 {
        let b = b.map(|b| crate::new_bytes(self.ctx, &[b]) as u64);
        self.ret_opt(b)
    }
    pub unsafe fn strs<'s>(&self, i: usize) -> Vec<&'s str> {
        let a = &*(*self.args.add(i) as *const crate::Array);
        (0..a.len).map(|i| str_ref(*a.data.add(i) as *const usize)).collect()
    }
    pub unsafe fn set(&mut self, slot: usize, v: u64) -> i64 {
        *self.out.add(slot) = v;
        0
    }
    unsafe fn ret_int(&mut self, r: Result<i64, String>) -> i64 {
        match r {
            Ok(n) => self.set(0, n as u64),
            Err(e) => self.fail(e),
        }
    }
    /// With the same limit as `to_i`.
    unsafe fn ret_whole(&mut self, v: f64) -> i64 {
        if v.abs() < 9.2e18 { self.set(0, v as i64 as u64) } else { self.fail(crate::BAD_FLOAT) }
    }
    pub unsafe fn ret_str(&mut self, s: &str) -> i64 {
        let s = new_str(self.ctx, &[s]);
        self.set(0, s as u64)
    }
    pub unsafe fn ret_strs<'s>(&mut self, items: impl Iterator<Item = &'s str>) -> i64 {
        let items: Vec<&str> = items.collect();
        let a = rt_array_new(self.ctx, items.len(), 1);
        for (i, s) in items.iter().enumerate() {
            *(*a).data.add(i) = new_str(self.ctx, &[s]) as u64;
        }
        (*a).len = items.len();
        self.set(0, a as u64)
    }
    pub unsafe fn ret_opt(&mut self, v: Option<u64>) -> i64 {
        self.set(0, v.is_some() as u64);
        self.set(1, v.unwrap_or(0))
    }
    pub unsafe fn ret_opt_str(&mut self, s: Option<&str>) -> i64 {
        let s = s.map(|s| new_str(self.ctx, &[s]) as u64);
        self.ret_opt(s)
    }
    fn io<T>(&mut self, path: &str, r: std::io::Result<T>) -> Result<T, i64> {
        r.map_err(|e| self.fail(format!("{path}: {}", why(&e))))
    }
    pub fn fail(&mut self, msg: impl Into<String>) -> i64 {
        self.ctx.error = Some(Failure { line: self.line, msg: msg.into() });
        1
    }
}

fn why(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => "not found".into(),
        PermissionDenied => "permission denied".into(),
        InvalidData => "is not UTF-8 text".into(),
        _ => e.to_string(),
    }
}
/// What `lume run` passes to the program. Binaries use their own.
pub static ARGUMENTS: OnceLock<Vec<String>> = OnceLock::new();

/// A date and time in UTC, such as 2026-12-23T10:30:00Z.
pub(crate) fn iso(seconds: u64) -> String {
    let (year, month, day) = crate::time::date_of((seconds / 86400) as i64);
    let s = seconds % 86400;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

fn seconds_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The file of a folder that a stranger asks for. Hidden files, links that lead
/// out of the folder and anything else that is not inside do not exist.
pub(crate) fn within(folder: &str, path: &str) -> Option<String> {
    let mut file = std::path::PathBuf::from(folder);
    for part in path.split('/').filter(|p| !p.is_empty()) {
        if part.starts_with('.') || part.contains(['\\', '\0', ':']) {
            return None;
        }
        file.push(part);
    }
    if file.is_dir() {
        file.push("index.html");
    }
    let (file, folder) = (file.canonicalize().ok()?, std::path::Path::new(folder).canonicalize().ok()?);
    (file.starts_with(folder) && file.is_file()).then(|| file.to_str().map(String::from))?
}

#[macro_export]
macro_rules! natives {
    ($($name:ident($c:ident) $body:block)*) => {
        $(#[no_mangle]
        pub unsafe extern "C" fn $name(ctx: &mut $crate::Ctx, args: *const u64, out: *mut u64, line: i64) -> i64 {
            #[allow(unused_mut)]
            let mut $c = $crate::Call::with(ctx, args, out, line);
            $body
        })*
        pub const NATIVES: &[(&str, $crate::Native)] = &[$((stringify!($name), $name)),*];
    };
}

/// The bytes between two characters, given as positions that can be negative.
fn bytes(s: &str, from: i64, to: i64, inclusive: bool) -> std::ops::Range<usize> {
    let (from, to) = crate::cut(s.chars().count(), from, to, inclusive);
    let mut starts = s.char_indices().map(|c| c.0).chain([s.len()]);
    let start = starts.nth(from).unwrap_or(s.len());
    let end = if to > from { starts.nth(to - from - 1).unwrap_or(s.len()) } else { start };
    start..end
}
/// `plus` is for forms, where a space can be a `+`.
pub(crate) fn url_decode(s: &str, plus: bool) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(x), Some(y)) => {
                out.push((x * 16 + y) as u8);
                i += 2;
            }
            (b'+', ..) if plus => out.push(b' '),
            (c, ..) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The string or bytes of a file, without a copy of it on the way.
unsafe fn read_file(ctx: &mut Ctx, path: &str) -> std::io::Result<*mut usize> {
    let mut file = std::fs::File::open(path)?;
    // Some do not say their size, or grow. A huge one gives an error when it does not fit.
    let size = file.metadata()?.len().min(1 << 30) as usize;
    if !ctx.room(16 + size) {
        return Err(std::io::ErrorKind::OutOfMemory.into());
    }
    let s = ctx.alloc(8 + size);
    std::ptr::write_bytes(s, 0, 8 + size);
    let data = std::slice::from_raw_parts_mut(s.add(8), size);
    let mut len = 0;
    while len < size {
        match file.read(&mut data[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    *(s as *mut u64) = len as u64;
    let mut rest = vec![];
    file.read_to_end(&mut rest)?;
    if rest.is_empty() { Ok(s as *mut usize) } else { Ok(crate::new_bytes(ctx, &[&data[..len], &rest])) }
}
/// A single write, so that tasks can append to the same file.
fn append(path: &str, data: &[u8]) -> std::io::Result<()> {
    std::fs::OpenOptions::new().append(true).create(true).open(path)?.write_all(data)
}
fn digits(size: i64) -> Result<usize, String> {
    if (1..=8).contains(&size) { Ok(size as usize) } else { Err(format!("a number has from 1 to 8 bytes, not {size}")) }
}
/// The bytes of a number, at the end of the 8.
fn number(b: &[u8], at: i64, size: i64) -> Result<[u8; 8], String> {
    let size = digits(size)?;
    let from = usize::try_from(at).ok().and_then(|at| b.get(at..at.checked_add(size)?));
    let from = from.ok_or_else(|| format!("there are not {size} bytes at {at}: there are {}", b.len()))?;
    let mut out = [0; 8];
    out[8 - size..].copy_from_slice(from);
    Ok(out)
}
/// The letters of the languages of Europe, without their marks.
fn unaccent(c: char) -> char {
    const GROUPS: [&str; 19] = [
        "aàáâãäåāăą", "cçćĉċč", "dďđ", "eèéêëēĕėęě", "gĝğġģ", "hĥħ", "iìíîïĩīĭįı", "jĵ", "kķ", "lĺļľŀł", "nñńņňŉ",
        "oòóôõöøōŏő", "rŕŗř", "sśŝşšș", "tţťŧț", "uùúûüũūŭůűų", "wŵ", "yýÿŷ", "zźżž",
    ];
    let small = c.to_lowercase().next().unwrap_or(c);
    let Some(group) = GROUPS.iter().find(|g| !c.is_ascii() && g.contains(small)) else { return c };
    let plain = group.as_bytes()[0] as char;
    if small == c { plain } else { plain.to_ascii_uppercase() }
}

static PASSED: AtomicUsize = AtomicUsize::new(0);
static FAILED: AtomicUsize = AtomicUsize::new(0);
struct Counters {
    values: HashMap<String, (i64, Instant)>,
    /// How many there can be before looking for those that ended.
    room: usize,
}
static COUNTERS: Mutex<Option<Counters>> = Mutex::new(None);
/// As the memory cache of Rails: the first one decides when it starts again.
fn increment(key: &str, by: i64, lasts: Duration, now: Instant) -> Option<i64> {
    let mut counters = COUNTERS.lock().unwrap();
    let c = counters.get_or_insert_with(|| Counters { values: HashMap::new(), room: 1024 });
    if c.values.len() >= c.room {
        c.values.retain(|_, v| v.1 > now);
        c.room = (c.values.len() * 2).max(1024);
    }
    let until = now.checked_add(lasts)?;
    let entry = c.values.entry(key.into()).or_insert((0, until));
    if entry.1 <= now {
        *entry = (0, until);
    }
    entry.0 = entry.0.saturating_add(by);
    Some(entry.0)
}

/// With `lume test`, where the end of the program would hide the tests that are left.
pub static TESTING: AtomicBool = AtomicBool::new(false);
/// The status that a program with tests ends with.
pub(crate) fn test_summary() -> i32 {
    let (passed, failed) = (PASSED.load(Ordering::Relaxed), FAILED.load(Ordering::Relaxed));
    if failed > 0 {
        println!("  {passed} passed, {failed} failed");
    } else if passed > 0 {
        println!("  {passed} passed");
    }
    i32::from(failed > 0)
}

natives! {
    rt_n_test_passed(_c) {
        PASSED.fetch_add(1, Ordering::Relaxed);
        0
    }
    rt_n_test_failed(c) {
        FAILED.fetch_add(1, Ordering::Relaxed);
        let why = crate::place(c.ctx.rescued, c.str(1), &crate::FILES.lock().unwrap());
        println!("  FAIL  {}\n        {}", c.str(0), why.replace('\n', "\n        "));
        0
    }
    rt_n_words(c) { let s = c.str(0); c.ret_strs(s.split_whitespace()) }
    rt_n_unaccent(c) { let s: String = c.str(0).chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).map(unaccent).collect(); c.ret_str(&s) }
    rt_n_round(c) { let v = f64::from_bits(c.int(0) as u64).round(); c.ret_whole(v) }
    rt_n_floor(c) { let v = f64::from_bits(c.int(0) as u64).floor(); c.ret_whole(v) }
    rt_n_ceil(c) { let v = f64::from_bits(c.int(0) as u64).ceil(); c.ret_whole(v) }
    rt_n_pow(c) { let v = f64::from_bits(c.int(0) as u64).powf(f64::from_bits(c.int(1) as u64)); c.set(0, v.to_bits()) }
    rt_n_fixed(c) {
        let (v, digits) = (f64::from_bits(c.int(0) as u64), c.int(1));
        if !(0..=100).contains(&digits) {
            return c.fail(format!("a number cannot have {digits} decimals"));
        }
        let s = format!("{v:.*}", digits as usize);
        c.ret_str(&s)
    }
    rt_n_file_mkdir(c) { let path = c.str(0); c.io(path, std::fs::create_dir_all(path)).err().unwrap_or(0) }
    rt_n_file_rename(c) { let from = c.str(0); let r = std::fs::rename(from, c.str(1)); c.io(from, r).err().unwrap_or(0) }
    rt_n_empty(c) { let v = c.str(0).is_empty(); c.set(0, v as u64) }
    rt_n_upcase(c) { let s = c.str(0).to_uppercase(); c.ret_str(&s) }
    rt_n_downcase(c) { let s = c.str(0).to_lowercase(); c.ret_str(&s) }
    rt_n_capitalize(c) {
        let mut chars = c.str(0).chars();
        let first: String = chars.next().into_iter().flat_map(char::to_uppercase).collect();
        let s = first + &chars.as_str().to_lowercase();
        c.ret_str(&s)
    }
    rt_n_strip(c) { let s = c.str(0).trim(); c.ret_str(s) }
    rt_n_reverse(c) { let s: String = c.str(0).chars().rev().collect(); c.ret_str(&s) }
    rt_n_lines(c) { let s = c.str(0); c.ret_strs(s.lines()) }
    rt_n_chars(c) { let s = c.str(0); c.ret_strs(s.char_indices().map(|(i, ch)| &s[i..i + ch.len_utf8()])) }
    rt_n_split(c) {
        let (s, sep) = (c.str(0), c.str(1));
        if sep.is_empty() {
            return c.fail("split needs a separator, use chars instead");
        }
        // Like Ruby, there is nothing in an empty string.
        c.ret_strs(s.split(sep).filter(|_| !s.is_empty()))
    }
    rt_n_starts_with(c) { let v = c.str(0).starts_with(c.str(1)); c.set(0, v as u64) }
    rt_n_ends_with(c) { let v = c.str(0).ends_with(c.str(1)); c.set(0, v as u64) }
    rt_n_include(c) { let v = c.str(0).contains(c.str(1)); c.set(0, v as u64) }
    rt_n_index(c) {
        let s = c.str(0);
        let at = s.find(c.str(1)).map(|b| s[..b].chars().count() as u64);
        c.ret_opt(at)
    }
    rt_n_replace(c) {
        let (s, from, to) = (c.str(0), c.str(1), c.str(2));
        let s = if from.is_empty() { s.to_string() } else { s.replace(from, to) };
        c.ret_str(&s)
    }
    rt_n_to_i(c) { let v = c.str(0).trim().parse::<i64>().ok().map(|n| n as u64); c.ret_opt(v) }
    rt_n_to_f(c) {
        // Rust also reads words such as "inf" and "nan".
        let s = c.str(0).trim();
        let v = s.parse::<f64>().ok().filter(|n| n.is_finite() && !s.is_empty()).map(f64::to_bits);
        c.ret_opt(v)
    }
    rt_n_escape_html(c) {
        let mut out = String::new();
        for ch in c.str(0).chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                ch => out.push(ch),
            }
        }
        c.ret_str(&out)
    }
    rt_n_unescape_html(c) { c.ret_str(&crate::entities::unescape(c.str(0))) }
    // An address that starts with the value. One that runs code goes nowhere.
    rt_n_html_link(c) {
        let s = c.str(0).trim();
        let scheme = s.split(['/', '?', '#']).next().unwrap_or("").split_once(':').map(|p| p.0.to_ascii_lowercase());
        let safe = scheme.is_none_or(|s| ["http", "https", "mailto", "tel"].contains(&s.as_str()));
        let s = if safe { html_path(s) } else { "#".into() };
        c.ret_str(&s)
    }
    rt_n_html_path(c) { let s = html_path(c.str(0)); c.ret_str(&s) }
    // After something that could be the start of a scheme, such as `java`.
    rt_n_html_part(c) { let s = html_path(c.str(0)).replace(':', "%3A"); c.ret_str(&s) }
    // Colours, sizes and words. Anything that could end the value is left out whole.
    rt_n_html_style(c) {
        let s = c.str(0);
        let safe = s.chars().all(|c| c.is_alphanumeric() || " #.,%+-_".contains(c));
        c.ret_str(if safe { s } else { "" })
    }
    // JSON inside of a <script>, which the first </script> would end.
    rt_n_html_script(c) {
        let mut out = String::new();
        for ch in c.str(0).chars() {
            match ch {
                '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", ch as u32)),
                ch => out.push(ch),
            }
        }
        c.ret_str(&out)
    }
    rt_n_url_encode(c) {
        let mut out = String::new();
        for b in c.str(0).bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        c.ret_str(&out)
    }
    rt_n_url_decode(c) { let s = url_decode(c.str(0), true); c.ret_str(&s) }
    rt_n_repeat(c) {
        let (s, n) = (c.str(0), c.int(1));
        let size = usize::try_from(n).ok().and_then(|n| s.len().checked_mul(n)).filter(|n| *n < isize::MAX as usize - 16);
        let Some(size) = size.filter(|n| c.ctx.room(n + 16)) else {
            return c.fail(format!("cannot repeat a string {n} times"));
        };
        let out = c.ctx.alloc(8 + size);
        *(out as *mut u64) = size as u64;
        for at in (0..size).step_by(s.len().max(1)) {
            std::ptr::copy_nonoverlapping(s.as_ptr(), out.add(8 + at), s.len());
        }
        c.set(0, out as u64)
    }
    rt_n_char_at(c) {
        let (s, i) = (c.str(0), c.int(1));
        let size = s.chars().count() as i64;
        let at = if i < 0 { i + size } else { i };
        if at < 0 || at >= size {
            return c.fail(format!("index {i} out of bounds for string of size {size}"));
        }
        let ch = &s[bytes(s, at, at, true)];
        c.ret_str(ch)
    }
    rt_n_slice(c) {
        let s = c.str(0);
        let part = &s[bytes(s, c.int(1), c.int(2), c.int(3) != 0)];
        c.ret_str(part)
    }
    rt_n_bytes(c) { let s = c.str(0); c.ret_bytes(s.as_bytes()) }
    rt_n_from_hex(c) { let b = crate::crypto::unhex(c.str(0)); c.ret_opt_bytes(b.as_deref()) }
    rt_n_bytes_slice(c) {
        let b = c.bytes(0);
        let (from, to) = crate::cut(b.len(), c.int(1), c.int(2), c.int(3) != 0);
        c.ret_bytes(&b[from..to])
    }
    rt_n_bytes_text(c) { let s = std::str::from_utf8(c.bytes(0)).ok(); c.ret_opt_str(s) }
    rt_n_bytes_hex(c) { let s = crate::crypto::hex(c.bytes(0)); c.ret_str(&s) }
    rt_n_bytes_list(c) {
        let b = c.bytes(0);
        let a = rt_array_new(c.ctx, b.len(), 1);
        for (i, b) in b.iter().enumerate() {
            *(*a).data.add(i) = *b as u64;
        }
        (*a).len = b.len();
        c.set(0, a as u64)
    }
    rt_n_bytes_index(c) {
        let (b, part) = (c.bytes(0), c.bytes(1));
        let at = if part.is_empty() { Some(0) } else { b.windows(part.len()).position(|w| w == part) };
        c.ret_opt(at.map(|n| n as u64))
    }
    rt_n_bytes_starts_with(c) { let v = c.bytes(0).starts_with(c.bytes(1)); c.set(0, v as u64) }
    rt_n_bytes_big(c) { match number(c.bytes(0), c.int(1), c.int(2)) { Ok(b) => c.set(0, u64::from_be_bytes(b)), Err(e) => c.fail(e) } }
    rt_n_bytes_little(c) {
        let n = number(c.bytes(0), c.int(1), c.int(2)).map(|b| u64::from_le_bytes(b) >> (64 - 8 * c.int(2)));
        match n { Ok(n) => c.set(0, n), Err(e) => c.fail(e) }
    }
    rt_n_int_big(c) {
        let n = c.int(0).to_be_bytes();
        match digits(c.int(1)) { Ok(size) => c.ret_bytes(&n[8 - size..]), Err(e) => c.fail(e) }
    }
    rt_n_int_little(c) {
        let n = c.int(0).to_le_bytes();
        match digits(c.int(1)) { Ok(size) => c.ret_bytes(&n[..size]), Err(e) => c.fail(e) }
    }
    rt_n_to_bytes(c) {
        let mut out = vec![];
        for n in c.list(0) {
            let Ok(b) = u8::try_from(*n as i64) else { return c.fail(format!("{} is not a byte: they go from 0 to 255", *n as i64)) };
            out.push(b);
        }
        c.ret_bytes(&out)
    }
    rt_n_bytes_join(c) {
        let parts: Vec<&[u8]> = c.list(0).iter().map(|p| crate::bytes_ref(*p as *const usize)).collect();
        let all = crate::new_bytes(c.ctx, &parts);
        c.set(0, all as u64)
    }
    rt_n_file_read_bytes(c) { let path = c.str(0); let r = read_file(c.ctx, path); match c.io(path, r) { Ok(b) => c.set(0, b as u64), Err(e) => e } }
    rt_n_file_write_bytes(c) { let path = c.str(0); let r = std::fs::write(path, c.bytes(1)); c.io(path, r).err().unwrap_or(0) }
    rt_n_file_append_bytes(c) { let path = c.str(0); let r = append(path, c.bytes(1)); c.io(path, r).err().unwrap_or(0) }
    rt_n_base64_encode_bytes(c) { let s = crate::crypto::base64(c.bytes(0), false); c.ret_str(&s) }
    rt_n_base64_decode_bytes(c) { let b = crate::crypto::unbase64(c.str(0)); c.ret_opt_bytes(b.as_deref()) }
    rt_n_file_read(c) {
        let path = c.str(0);
        let r = read_file(c.ctx, path).and_then(|s| match std::str::from_utf8(crate::bytes_ref(s)) {
            Ok(_) => Ok(s),
            Err(_) => Err(std::io::ErrorKind::InvalidData.into()),
        });
        match c.io(path, r) { Ok(s) => c.set(0, s as u64), Err(e) => e }
    }
    rt_n_file_hex(c) {
        let (path, size) = (c.str(0), c.int(1).max(0) as u64);
        let mut start = vec![];
        let read = std::fs::File::open(path).and_then(|f| f.take(size).read_to_end(&mut start));
        match c.io(path, read) { Ok(_) => c.ret_str(&crate::crypto::hex(&start)), Err(e) => e }
    }
    rt_n_file_write(c) { let path = c.str(0); let r = std::fs::write(path, c.str(1)); c.io(path, r).err().unwrap_or(0) }
    rt_n_file_append(c) {
        let path = c.str(0);
        let r = append(path, c.str(1).as_bytes());
        c.io(path, r).err().unwrap_or(0)
    }
    rt_n_file_copy(c) { let from = c.str(0); let r = crate::multipart::copy(from, c.str(1)); c.io(from, r).err().unwrap_or(0) }
    rt_n_file_delete(c) { let path = c.str(0); c.io(path, std::fs::remove_file(path)).err().unwrap_or(0) }
    rt_n_file_exists(c) { let v = std::path::Path::new(c.str(0)).exists(); c.set(0, v as u64) }
    rt_n_crypto_hash_password(c) {
        match crate::crypto::hash_password(c.str(0)) { Ok(s) => c.ret_str(&s), Err(e) => c.fail(e) }
    }
    rt_n_crypto_check_password(c) { let v = crate::crypto::check_password(c.str(0), c.str(1)); c.set(0, v as u64) }
    rt_n_crypto_token(c) {
        match crate::crypto::random::<32>() { Ok(b) => c.ret_str(&crate::crypto::hex(&b)), Err(e) => c.fail(e) }
    }
    rt_n_crypto_sha256(c) { let h = crate::crypto::sha256(c.str(0).as_bytes()); c.ret_str(&crate::crypto::hex(&h)) }
    rt_n_crypto_hmac(c) {
        let h = crate::crypto::hmac(c.str(1).as_bytes(), c.str(0).as_bytes());
        c.ret_str(&crate::crypto::hex(&h))
    }
    rt_n_crypto_hmac_hex(c) {
        let [Some(data), Some(key)] = [0, 1].map(|i| crate::crypto::unhex(c.str(i))) else { return c.fail("this is not hexadecimal") };
        let h = crate::crypto::hmac(&key, &data);
        c.ret_str(&crate::crypto::hex(&h))
    }
    rt_n_crypto_to_hex(c) { let s = crate::crypto::hex(c.str(0).as_bytes()); c.ret_str(&s) }
    rt_n_crypto_md5(c) { let h = crate::crypto::md5(c.str(0).as_bytes()); c.ret_str(&crate::crypto::hex(&h)) }
    rt_n_crypto_file(c) {
        let path = c.str(0);
        match c.io(path, std::fs::read(path)) {
            Ok(b) if c.int(1) != 0 => c.ret_str(&crate::crypto::hex(&crate::crypto::sha256(&b))),
            Ok(b) => c.ret_str(&crate::crypto::hex(&crate::crypto::md5(&b))),
            Err(e) => e,
        }
    }
    rt_n_base64_encode(c) { let s = crate::crypto::base64(c.str(0).as_bytes(), c.int(1) != 0); c.ret_str(&s) }
    rt_n_base64_from_hex(c) {
        let Some(bytes) = crate::crypto::unhex(c.str(0)) else { return c.fail("this text is not hexadecimal") };
        let s = crate::crypto::base64(&bytes, c.int(1) != 0);
        c.ret_str(&s)
    }
    rt_n_base64_decode(c) {
        let s = crate::crypto::unbase64(c.str(0)).and_then(|b| String::from_utf8(b).ok());
        c.ret_opt_str(s.as_deref())
    }
    rt_n_zlib_compress(c) {
        let data = c.bytes(0);
        let out = match c.str(1) {
            "gzip" => crate::deflate::gzip(data),
            "zlib" => crate::deflate::zlib(data),
            _ => crate::deflate::deflate(data),
        };
        c.ret_bytes(&out)
    }
    rt_n_zlib_decompress(c) {
        let (data, max) = (c.bytes(0), c.int(2).max(0) as usize);
        let out = match c.str(1) {
            "gzip" => crate::deflate::gunzip(data, max),
            "zlib" => crate::deflate::unzlib(data, max),
            _ => crate::deflate::inflate(data, max).map(|r| r.0),
        };
        match out { Ok(out) => c.ret_bytes(&out), Err(e) => c.fail(e) }
    }
    rt_n_zlib_crc32(c) { let n = crate::deflate::crc32(c.bytes(0)); c.set(0, n as u64) }
    rt_n_png_write(c) {
        let pixels = &*(*c.args.add(2) as *const crate::Array);
        let pixels = if pixels.len == 0 { &[] } else { std::slice::from_raw_parts(pixels.data, pixels.len) };
        let path = c.str(0);
        match crate::png::encode(c.int(1), pixels) {
            Ok(image) => { let r = std::fs::write(path, image); c.io(path, r).err().unwrap_or(0) }
            Err(e) => c.fail(e),
        }
    }
    rt_n_process_stopping(c) { c.set(0, crate::stopping() as u64) }
    rt_n_process_run(c) {
        let command = c.strs(0);
        match waiting(|| crate::process::run(&command, c.str(1), c.str(2), f64::from_bits(c.int(3) as u64))) {
            Ok(d) => { let status = d.status.to_string(); c.ret_strs([status.as_str(), &d.output, &d.errors].into_iter()) }
            Err(e) => c.fail(e),
        }
    }
    rt_n_file_size(c) { let path = c.str(0); match c.io(path, std::fs::metadata(path)) { Ok(m) => c.set(0, m.len()), Err(e) => e } }
    rt_n_crypto_same(c) { let v = crate::crypto::same(c.str(0), c.str(1)); c.set(0, v as u64) }
    rt_n_sql_open(c) {
        let id = crate::sql::open(c.str(0));
        match crate::sql::answer(&mut c, id) { Ok(id) => c.set(0, id), Err(e) => e }
    }
    rt_n_sql_pin(c) {
        let id = crate::sql::pin(c.int(0));
        match crate::sql::answer(&mut c, id) { Ok(id) => c.set(0, id), Err(e) => e }
    }
    rt_n_sql_close(c) { crate::sql::close(c.int(0)); 0 }
    rt_n_sql_shared(c) {
        let id = crate::sql::shared(c.str(0));
        match crate::sql::answer(&mut c, id) { Ok(id) => c.set(0, id), Err(e) => e }
    }
    rt_n_sql_zone(c) {
        if !c.str(0).is_empty() {
            *crate::json::ZONE.write().unwrap() = c.str(0).into();
        }
        c.ret_str(&crate::json::zone())
    }
    rt_n_sql_main(c) { let id = crate::sql::main(c.int(0)); c.set(0, id) }
    rt_n_sql_enter(c) { let (pool, pinned) = (c.int(0), c.int(1)); crate::sql::enter(c.ctx, pool, pinned); 0 }
    rt_n_sql_leave(c) { crate::sql::leave(c.ctx); 0 }
    rt_n_sql_inside(c) {
        let id = crate::sql::inside(c.ctx, c.int(0));
        match crate::sql::answer(&mut c, id) { Ok(id) => c.set(0, id), Err(e) => e }
    }
    rt_n_sql_script(c) {
        let done = crate::sql::script(c.ctx, c.int(0), c.str(1));
        match crate::sql::answer(&mut c, done) { Ok(()) => 0, Err(e) => e }
    }
    rt_n_sql_query(c) {
        let (id, sql, values) = (c.int(0), c.str(1), c.strs(2));
        let done = crate::sql::run(c.ctx, id, sql, &values);
        match crate::sql::answer(&mut c, done) { Ok((rows, _)) => c.set(0, rows), Err(e) => e }
    }
    rt_n_sql_exec(c) {
        let (id, sql, values) = (c.int(0), c.str(1), c.strs(2));
        let done = crate::sql::run(c.ctx, id, sql, &values);
        match crate::sql::answer(&mut c, done) { Ok((_, changed)) => c.set(0, changed as u64), Err(e) => e }
    }
    rt_n_file_open(c) { let path = c.str(0); let r = waiting(|| files::open(path, c.int(1) != 0)); match c.io(path, r) { Ok(id) => c.set(0, id as u64), Err(e) => e } }
    rt_n_file_close(c) { files::close(c.int(0)); 0 }
    rt_n_file_read_at(c) { let r = files::read(c.ctx, c.int(0), c.int(2), c.int(3)); match c.io(c.str(1), r) { Ok(b) => c.set(0, b as u64), Err(e) => e } }
    rt_n_file_write_at(c) { let r = files::write(c.int(0), c.int(2), c.bytes(3)); c.io(c.str(1), r).err().unwrap_or(0) }
    rt_n_file_length(c) { match c.io(c.str(1), files::size(c.int(0))) { Ok(n) => c.set(0, n), Err(e) => e } }
    rt_n_file_truncate(c) { let r = files::truncate(c.int(0), c.int(2)); c.io(c.str(1), r).err().unwrap_or(0) }
    rt_n_file_fsync(c) { let r = waiting(|| files::fsync(c.int(0), c.str(1))); c.io(c.str(1), r).err().unwrap_or(0) }
    rt_n_file_lock(c) { let r = waiting(|| files::lock(c.int(0), c.int(2) != 0, f64::from_bits(c.int(3) as u64))); c.io(c.str(1), r).err().unwrap_or(0) }
    rt_n_file_unlock(c) { let r = files::unlock(c.int(0)); c.io(c.str(1), r).err().unwrap_or(0) }
    rt_n_file_within(c) {
        let (folder, path) = (c.str(0), c.str(1));
        let file = within(folder, path);
        c.ret_opt_str(file.as_deref())
    }
    rt_n_http_find(c) {
        let file = crate::embed::find(c.str(0), c.str(1));
        c.ret_opt_str(file.as_deref())
    }
    // For a log: the path of a request can have new lines, and orders for the terminal.
    rt_n_http_printable(c) {
        let s: String = c.str(0).chars().map(|c| if c.is_control() { c.escape_default().to_string() } else { c.into() }).collect();
        c.ret_str(&s)
    }
    rt_n_http_digest(c) {
        let file = c.str(0);
        match c.io(file, crate::embed::digest(file)) { Ok(s) => c.ret_str(&s), Err(e) => e }
    }
    rt_n_http_read(c) {
        let file = c.str(0);
        match c.io(file, crate::embed::text(file)) { Ok(s) => c.ret_str(&s), Err(e) => e }
    }
    rt_n_file_list(c) {
        let path = c.str(0);
        let names = std::fs::read_dir(path).and_then(|d| {
            d.map(|e| Ok(e?.file_name().to_string_lossy().into_owned())).collect::<std::io::Result<Vec<_>>>()
        });
        match c.io(path, names) {
            Ok(mut names) => {
                names.sort();
                c.ret_strs(names.iter().map(|s| s.as_str()))
            }
            Err(e) => e,
        }
    }
    rt_n_gets(c) {
        let mut line = String::new();
        match std::io::stdin().read_line(&mut line) {
            Ok(0) => c.ret_opt(None),
            Ok(_) => c.ret_opt_str(Some(line.trim_end_matches(['\n', '\r']))),
            Err(e) => c.fail(format!("standard input: {}", why(&e))),
        }
    }
    rt_n_env(c) {
        let name = c.str(0);
        // The standard library panics on names that cannot exist.
        let valid = !name.is_empty() && !name.contains(['=', '\0']);
        let v = if valid { std::env::var(name).ok() } else { None };
        c.ret_opt_str(v.as_deref())
    }
    rt_n_arguments(c) {
        let own = ARGUMENTS.get_or_init(|| std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect());
        c.ret_strs(own.iter().map(|s| s.as_str()))
    }
    rt_n_sleep(c) {
        match std::time::Duration::try_from_secs_f64(f64::from_bits(c.int(0) as u64)) {
            Ok(d) => waiting(|| std::thread::sleep(d)),
            Err(_) => return c.fail("cannot sleep for that long"),
        }
        0
    }
    rt_n_exit(c) {
        let code = c.int(0);
        if !(0..=255).contains(&code) {
            return c.fail(format!("exit needs a number from 0 to 255, not {code}"));
        }
        if TESTING.load(Ordering::Relaxed) {
            return c.fail(format!("exit {code}"));
        }
        std::process::exit(code as i32)
    }
    rt_n_abort(c) {
        if TESTING.load(Ordering::Relaxed) {
            return c.fail(c.str(0));
        }
        eprintln!("{}", c.str(0));
        std::process::exit(1)
    }
    rt_n_cache_increment(c) {
        let lasts = Duration::try_from_secs_f64(f64::from_bits(c.int(2) as u64)).ok();
        match lasts.and_then(|d| increment(c.str(0), c.int(1), d, Instant::now())) {
            Some(n) => c.set(0, n as u64),
            None => c.fail("expires_in has to be a positive number of seconds"),
        }
    }
    rt_n_random(c) {
        let n = c.int(0);
        if n <= 0 {
            return c.fail(format!("random needs a positive number, not {n}"));
        }
        let mut bytes = [0u8; 16];
        if libc::getentropy(bytes.as_mut_ptr() as *mut _, 16) != 0 {
            return c.fail("the system has no random numbers");
        }
        c.set(0, (u128::from_le_bytes(bytes) % n as u128) as u64)
    }
    rt_n_now(c) {
        let s = seconds_now();
        c.ret_str(&iso(s))
    }
    rt_n_time_now(c) { c.set(0, seconds_now()) }
    rt_n_time_part(c) { let r = crate::time::part(c.int(0), c.str(1), c.int(2)); c.ret_int(r) }
    rt_n_time_make(c) { let r = crate::time::make([0, 1, 2, 3, 4, 5].map(|i| c.int(i)), c.str(6)); c.ret_int(r) }
    rt_n_time_add(c) { let r = crate::time::add(c.int(0), c.str(1), c.int(2), c.int(3), c.int(4)); c.ret_int(r) }
    rt_n_time_format(c) {
        match crate::time::format(c.int(0), c.str(1), c.str(2)) { Ok(s) => c.ret_str(&s), Err(e) => c.fail(e) }
    }
    rt_n_time_parse(c) {
        match crate::time::parse(c.str(0), c.str(1), c.str(2)) { Ok(v) => c.ret_opt(v.map(|n| n as u64)), Err(e) => c.fail(e) }
    }
    rt_n_time_parse_iso(c) {
        match crate::time::iso(c.str(0), c.str(1)) { Ok(v) => c.ret_opt(v.map(|n| n as u64)), Err(e) => c.fail(e) }
    }
    rt_n_join(c) { let s = c.strs(0).join(c.str(1)); c.ret_str(&s) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        for (s, want) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1798017645, "2026-12-23T09:20:45Z"),
            (4_102_444_799, "2099-12-31T23:59:59Z"),
        ] {
            assert_eq!(super::iso(s), want);
        }
    }
}
/// A part of an address in an attribute. What it already has encoded stays.
fn html_path(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'&' => out.push_str("&amp;"),
            b if b.is_ascii_alphanumeric() || b"-_.~/?#%=:@!$+,;*[]".contains(&b) => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
