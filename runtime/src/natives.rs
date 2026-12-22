//! Functions that programs call by name. The compiler has their types in its own
//! `natives.rs`. All take the slots of their arguments and write those of the
//! result, and return a non-zero status after an error.
use crate::{new_str, rt_array_new, str_ref, Ctx, Failure};

pub type Native = unsafe extern "C" fn(&mut Ctx, *const u64, *mut u64, i64) -> i64;

pub(crate) struct Call<'a> {
    pub ctx: &'a mut Ctx,
    args: *const u64,
    out: *mut u64,
    line: i64,
}
impl Call<'_> {
    pub unsafe fn int(&self, i: usize) -> i64 {
        *self.args.add(i) as i64
    }
    /// Strings do not move or change while the function runs.
    pub unsafe fn str<'s>(&self, i: usize) -> &'s str {
        str_ref(*self.args.add(i) as *const usize)
    }
    unsafe fn strs<'s>(&self, i: usize) -> Vec<&'s str> {
        let a = &*(*self.args.add(i) as *const crate::Array);
        (0..a.len).map(|i| str_ref(*a.data.add(i) as *const usize)).collect()
    }
    pub unsafe fn set(&mut self, slot: usize, v: u64) -> i64 {
        *self.out.add(slot) = v;
        0
    }
    pub unsafe fn ret_str(&mut self, s: &str) -> i64 {
        let s = new_str(self.ctx, &[s]);
        self.set(0, s as u64)
    }
    unsafe fn ret_strs<'s>(&mut self, items: impl Iterator<Item = &'s str>) -> i64 {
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
    pub fn fail(&mut self, msg: impl Into<String>) -> i64 {
        self.ctx.error = Some(Failure { line: self.line, msg: msg.into() });
        1
    }
}

macro_rules! natives {
    ($($name:ident($c:ident) $body:block)*) => {
        $(#[no_mangle]
        pub unsafe extern "C" fn $name(ctx: &mut Ctx, args: *const u64, out: *mut u64, line: i64) -> i64 {
            #[allow(unused_mut)]
            let mut $c = Call { ctx, args, out, line };
            $body
        })*
        pub const NATIVES: &[(&str, Native)] = &[$((stringify!($name), $name)),*];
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
pub(crate) fn url_decode(s: &str) -> String {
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
            (b'+', ..) => out.push(b' '),
            (c, ..) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

natives! {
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
    rt_n_url_encode(c) {
        use std::fmt::Write;
        let mut out = String::new();
        for b in c.str(0).bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                out.push(b as char);
            } else {
                let _ = write!(out, "%{b:02X}");
            }
        }
        c.ret_str(&out)
    }
    rt_n_url_decode(c) { let s = url_decode(c.str(0)); c.ret_str(&s) }
    rt_n_repeat(c) {
        let (s, n) = (c.str(0), c.int(1));
        if n < 0 || (s.len() as i64).checked_mul(n).is_none_or(|n| n > 1 << 40) {
            return c.fail(format!("cannot repeat a string {n} times"));
        }
        let s = s.repeat(n as usize);
        c.ret_str(&s)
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
    rt_n_join(c) { let s = c.strs(0).join(c.str(1)); c.ret_str(&s) }
}
