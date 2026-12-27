//! The shape of a type, which the compiler describes with a string. See `describe`
//! in its codegen.rs.
use crate::hash::rt_hash_find;
use crate::{bytes_ref, str_ref, Array, Ctx, Hash};
use std::fmt::Write;

/// How many values can be inside of others when they are read, written or shown.
/// More could need more stack than there is.
pub(crate) const DEEPEST: usize = 100;

pub(crate) enum Shape<'a> {
    Int,
    Float,
    Bool,
    Str,
    Range,
    Bytes,
    /// The number of a struct with methods that keep their results, which nobody sees.
    Memo,
    /// A function, with the name of its type.
    Fn(&'a str),
    Opt(Box<Shape<'a>>),
    Array(Box<Shape<'a>>),
    /// Whether the keys are strings, and the values.
    Hash(bool, Box<Shape<'a>>),
    /// The name has its package, and is empty in tuples.
    Fields(&'a str, Vec<(&'a str, Shape<'a>)>),
    /// Without names: an array in JSON.
    Tuple(Vec<Shape<'a>>),
    /// The slots of the whole enum, and for each variant its name, where its
    /// slots go and its fields. The first value tells if it is `json.Value`.
    Enum(bool, usize, Vec<(&'a str, Vec<usize>, Shape<'a>)>),
    /// A type that contains itself: its position in `Shapes` and its slots.
    Rec(usize, usize),
}
pub(crate) struct Shapes<'a> {
    pub main: Shape<'a>,
    named: Vec<Shape<'a>>,
}
impl<'a> Shapes<'a> {
    pub unsafe fn new(text: *const usize) -> Self {
        let mut lines = str_ref(text).split('\n').map(|mut l| Shape::read(&mut l));
        Shapes { main: lines.next().unwrap(), named: lines.collect() }
    }
    /// The definition, if it is a type with a name of its own.
    pub fn get<'s>(&'s self, shape: &'s Shape<'a>) -> &'s Shape<'a> {
        if let Shape::Rec(at, _) = shape { &self.named[*at] } else { shape }
    }
}
impl<'a> Shape<'a> {
    fn read(s: &mut &'a str) -> Shape<'a> {
        let kind = s.as_bytes()[0];
        *s = &s[1..];
        match kind {
            b'i' => Shape::Int,
            b'f' => Shape::Float,
            b'b' => Shape::Bool,
            b's' => Shape::Str,
            b'y' => Shape::Bytes,
            b'?' => Shape::Opt(Box::new(Shape::read(s))),
            b'[' => Shape::Array(Box::new(Shape::read(s))),
            b'{' => {
                let text = matches!(Shape::read(s), Shape::Str);
                Shape::Hash(text, Box::new(Shape::read(s)))
            }
            b'r' => Shape::Range,
            b'm' => Shape::Memo,
            b'x' => Shape::Fn(until(s, ';')),
            b'@' => {
                let at = until(s, ',').parse().unwrap();
                Shape::Rec(at, until(s, ';').parse().unwrap())
            }
            b'(' => {
                let name = until(s, ';');
                let mut fields = vec![];
                while !skip(s, ")") {
                    fields.push((until(s, ':'), Shape::read(s)));
                }
                Shape::Fields(name, fields)
            }
            b'<' => {
                let mut items = vec![];
                while !skip(s, ">") {
                    items.push(Shape::read(s));
                }
                Shape::Tuple(items)
            }
            _ => {
                let slots = until(s, ';').parse().unwrap_or(0);
                let mut variants = vec![];
                while !skip(s, "|") {
                    let name = until(s, '@');
                    let places = until(s, ';').split(',').filter_map(|n| n.parse().ok()).collect();
                    variants.push((name, places, Shape::read(s)));
                }
                Shape::Enum(kind == b'*', slots, variants)
            }
        }
    }
    pub fn slots(&self) -> usize {
        match self {
            Shape::Opt(t) => 1 + t.slots(),
            Shape::Range => 2,
            Shape::Rec(_, n) => *n,
            Shape::Fields(_, f) => f.iter().map(|f| f.1.slots()).sum(),
            Shape::Tuple(t) => t.iter().map(Shape::slots).sum(),
            Shape::Enum(_, n, _) => *n,
            _ => 1,
        }
    }
}
fn skip(s: &mut &str, end: &str) -> bool {
    s.strip_prefix(end).map(|rest| *s = rest).is_some()
}
fn until<'a>(s: &mut &'a str, end: char) -> &'a str {
    let (name, rest) = s.split_once(end).unwrap_or((s, ""));
    *s = rest;
    name
}

/// The variant of an enum and its fields, one after another.
pub(crate) unsafe fn variant<'s, 'a>(variants: &'s [(&'a str, Vec<usize>, Shape<'a>)], v: *const u64) -> (&'a str, &'s [(&'a str, Shape<'a>)], Vec<u64>) {
    let (name, places, fields) = &variants[*v as usize];
    let Shape::Fields(_, fields) = fields else { unreachable!() };
    (name, fields, places.iter().map(|i| *v.add(*i)).collect())
}

/// The same text that the compiler generates for the types that do not contain
/// themselves. `limit` is how many elements of each list it shows.
unsafe fn show(all: &Shapes, shape: &Shape, mut v: *const u64, limit: usize, depth: usize, out: &mut String) {
    if depth > DEEPEST {
        return out.push_str("...");
    }
    let shape = all.get(shape);
    let depth = depth + usize::from(matches!(shape, Shape::Array(_) | Shape::Hash(..)));
    let next = |shape: &Shape, v: *const u64, out: &mut String| show(all, shape, v, limit, depth, out);
    match shape {
        Shape::Int => _ = write!(out, "{}", *v as i64),
        Shape::Float => _ = write!(out, "{:?}", f64::from_bits(*v)),
        Shape::Bool => out.push_str(if *v != 0 { "true" } else { "false" }),
        Shape::Str => _ = write!(out, "{:?}", str_ref(*v as *const usize)),
        Shape::Range => _ = write!(out, "{}..{}", *v as i64, (*v.add(1) as i64).wrapping_sub(1)),
        Shape::Fn(name) => out.push_str(name),
        Shape::Bytes => {
            let bytes = bytes_ref(*v as *const usize);
            let shown = &bytes[..bytes.len().min(16)];
            let start = shown.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
            let more = if shown.len() < bytes.len() { " ..." } else { "" };
            _ = write!(out, "Bytes({}: {start}{more})", bytes.len());
        }
        Shape::Opt(_) if *v == 0 => out.push_str("nil"),
        Shape::Opt(t) => next(t, v.add(1), out),
        list @ (Shape::Array(t) | Shape::Hash(_, t)) => {
            let (a, key) = (&*(*v as *const Array), usize::from(matches!(list, Shape::Hash(..))));
            out.push(['[', '{'][key]);
            for i in 0..a.len {
                if i >= limit {
                    _ = write!(out, ", ... {} items", a.len);
                    break;
                }
                let e = a.data.add(i * (key + t.slots()));
                out.push_str(if i > 0 { ", " } else { "" });
                match list {
                    Shape::Hash(true, _) => _ = write!(out, "{:?} => ", str_ref(*e as *const usize)),
                    Shape::Hash(..) => _ = write!(out, "{} => ", *e as i64),
                    _ => {}
                }
                next(t, e.add(key), out);
            }
            out.push([']', '}'][key]);
        }
        Shape::Fields(name, fields) => {
            out.push_str(name.rsplit('.').next().unwrap());
            out.push(if name.is_empty() { '{' } else { '(' });
            for (i, (n, t)) in fields.iter().filter(|f| !matches!(f.1, Shape::Memo)).enumerate() {
                _ = write!(out, "{}{n}: ", if i > 0 { ", " } else { "" });
                next(t, v, out);
                v = v.add(t.slots());
            }
            out.push(if name.is_empty() { '}' } else { ')' });
        }
        Shape::Tuple(items) => {
            out.push('{');
            for (i, t) in items.iter().enumerate() {
                out.push_str(if i > 0 { ", " } else { "" });
                next(t, v, out);
                v = v.add(t.slots());
            }
            out.push('}');
        }
        Shape::Enum(_, _, variants) => {
            let (name, fields, values) = variant(variants, v);
            out.push_str(name);
            let mut v = values.as_ptr();
            for (i, (n, t)) in fields.iter().enumerate() {
                _ = write!(out, "{}{n}: ", if i > 0 { ", " } else { "(" });
                next(t, v, out);
                v = v.add(t.slots());
            }
            out.push_str(if fields.is_empty() { "" } else { ")" });
        }
        Shape::Rec(..) | Shape::Memo => unreachable!(),
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_buf_value(ctx: &mut Ctx, shape: *const usize, value: *const u64, limit: i64) {
    let all = Shapes::new(shape);
    show(&all, &all.main, value, limit as usize, 0, ctx.buf());
}

/// Lists that are very deep wait in `later` instead of using more stack.
unsafe fn equal<'s, 'a>(all: &'s Shapes<'a>, shape: &'s Shape<'a>, mut a: *const u64, mut b: *const u64, depth: usize, later: &mut Vec<(&'s Shape<'a>, u64, u64)>) -> bool {
    let shape = all.get(shape);
    match shape {
        Shape::Int | Shape::Bool | Shape::Fn(_) => *a == *b,
        Shape::Memo => true,
        Shape::Float => f64::from_bits(*a) == f64::from_bits(*b),
        Shape::Str | Shape::Bytes => bytes_ref(*a as *const usize) == bytes_ref(*b as *const usize),
        Shape::Range => *a == *b && *a.add(1) == *b.add(1),
        Shape::Opt(t) => *a == *b && (*a == 0 || equal(all, t, a.add(1), b.add(1), depth, later)),
        Shape::Array(_) | Shape::Hash(..) if depth > DEEPEST => {
            later.push((shape, *a, *b));
            true
        }
        Shape::Array(t) => {
            let (x, y, slots) = (&*(*a as *const Array), &*(*b as *const Array), t.slots());
            x.len == y.len && (0..x.len).all(|i| equal(all, t, x.data.add(i * slots), y.data.add(i * slots), depth + 1, later))
        }
        // The order of the keys does not matter.
        Shape::Hash(text, t) => {
            let (x, y, slots) = (&*(*a as *const Array), &*(*b as *const Hash), 1 + t.slots());
            x.len == (*(*b as *const Array)).len
                && (0..x.len).all(|i| {
                    let e = x.data.add(i * slots);
                    let found = rt_hash_find(y, *e, *text as i64, slots as i64);
                    !found.is_null() && equal(all, t, e.add(1), found.add(1), depth + 1, later)
                })
        }
        Shape::Enum(_, _, variants) => {
            *a == *b && {
                let ((_, fields, x), (_, _, y)) = (variant(variants, a), variant(variants, b));
                let mut at = 0;
                fields.iter().all(|(_, t)| {
                    at += t.slots();
                    let from = at - t.slots();
                    equal(all, t, x.as_ptr().add(from), y.as_ptr().add(from), depth, later)
                })
            }
        }
        Shape::Fields(..) | Shape::Tuple(_) => {
            let types: Vec<&Shape> = match shape {
                Shape::Fields(_, fields) => fields.iter().map(|f| &f.1).collect(),
                Shape::Tuple(items) => items.iter().collect(),
                _ => vec![],
            };
            types.into_iter().all(|t| {
                let same = equal(all, t, a, b, depth, later);
                (a, b) = (a.add(t.slots()), b.add(t.slots()));
                same
            })
        }
        Shape::Rec(..) => unreachable!(),
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_equal(shape: *const usize, a: *const u64, b: *const u64) -> i64 {
    let all = Shapes::new(shape);
    let mut later = vec![];
    let mut same = equal(&all, &all.main, a, b, 0, &mut later);
    while let (true, Some((shape, a, b))) = (same, later.pop()) {
        same = equal(&all, shape, &a, &b, 0, &mut later);
    }
    same as i64
}
