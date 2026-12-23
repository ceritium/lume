//! The shape of a type, which the compiler describes with a string. See `describe`
//! in its codegen.rs.
use crate::{str_ref, Array, Ctx};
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
    Opt(Box<Shape<'a>>),
    Array(Box<Shape<'a>>),
    /// Whether the keys are strings, and the values.
    Hash(bool, Box<Shape<'a>>),
    /// The name is empty in tuples.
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
            b'?' => Shape::Opt(Box::new(Shape::read(s))),
            b'[' => Shape::Array(Box::new(Shape::read(s))),
            b'{' => {
                let text = matches!(Shape::read(s), Shape::Str);
                Shape::Hash(text, Box::new(Shape::read(s)))
            }
            b'r' => Shape::Range,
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
        Shape::Range => _ = write!(out, "{}...{}", *v as i64, *v.add(1) as i64),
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
            out.push_str(name);
            out.push(if name.is_empty() { '{' } else { '(' });
            for (i, (n, t)) in fields.iter().enumerate() {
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
        Shape::Rec(..) => unreachable!(),
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_buf_value(ctx: &mut Ctx, shape: *const usize, value: *const u64, limit: i64) {
    let all = Shapes::new(shape);
    show(&all, &all.main, value, limit as usize, 0, ctx.buf());
}
