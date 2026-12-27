//! What an error adds when the name is almost one that exists, or when Ruby says it in another way.
use crate::check::{core, no_json, own_fields, own_methods, Program, Ty};
use crate::natives::NATIVES;
use crate::syntax::{Tok, Token};
use std::collections::BTreeSet;

/// The names of `prog` that start with `before`, without those inside of others.
pub fn inside(prog: &Program, before: &str) -> BTreeSet<String> {
    let names = prog.defs.keys().chain(prog.structs.keys()).chain(prog.interfaces.keys()).chain(prog.constants.keys());
    let names = names.filter_map(|k| k.strip_prefix(before));
    names.filter(|n| !n.contains(['.', '#', '(', ' '])).map(String::from).collect()
}
pub fn natives(on: &str) -> impl Iterator<Item = String> + '_ {
    let named = |n: &str| n.starts_with(char::is_alphabetic) && !n.contains(' ');
    NATIVES.iter().filter(move |n| n.on == on && named(n.name)).map(|n| n.name.to_string())
}
pub fn methods(prog: &Program, ty: &Ty) -> BTreeSet<String> {
    if ty.no_value() || matches!(ty, Ty::Opt(_) | Ty::Null | Ty::Block(..)) {
        return BTreeSet::new();
    }
    let mut out: BTreeSet<String> = own_methods(ty).iter().map(|s| s.to_string()).collect();
    out.insert("to_s".into());
    if no_json(prog, ty, &mut vec![]).is_none() {
        out.insert("to_json".into());
    }
    out.extend(natives(&ty.to_string()));
    if let Some(on) = core(ty) {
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
            out.extend(own_fields(fields).iter().filter_map(|f| f.0.clone()));
            out.extend(inside(prog, &format!("{}#", n.base())));
        }
        Ty::Enum(n, _) => out.extend(inside(prog, &format!("{}#", n.base()))),
        Ty::Var(n) => out.extend(inside(prog, &format!("{n}#"))),
        Ty::Tuple(items) => out.extend(items.iter().filter_map(|i| i.0.clone())),
        _ => {}
    }
    out
}
pub fn on_type(prog: &Program, name: &str) -> BTreeSet<String> {
    let mut out = inside(prog, &format!("{name}."));
    match prog.structs.get(name) {
        // Nobody makes one with `new`.
        Some(_) if name.starts_with("core.") => out.extend(natives(&name[5..])),
        Some(s) if s.variants.is_empty() => out.extend(["new", "from_json", "from_row", "fields", "defaults", "name"].map(String::from)),
        Some(s) => out.extend(s.variants.iter().map(|v| v.0.clone()).chain(["name".into()])),
        // Those of a String are for its values.
        None if !["Runtime", "String", "Float"].contains(&name) => out.extend(natives(name)),
        None => {}
    }
    out
}

/// `: did you mean 'starts_with?'?`, or nothing if no name is close.
pub fn near(name: &str, all: impl IntoIterator<Item = String>) -> String {
    let long = name.chars().count();
    let most = if long < 7 { 1 } else { 2 };
    let letters = |n: &str| {
        let mut all: Vec<char> = n.chars().collect();
        all.sort();
        all
    };
    // Short names look like others that have nothing to do, as to_a and to_s.
    let alike = |n: &str| long > 4 || n.chars().count() != long || letters(n) == letters(name);
    let all = all.into_iter().filter(|n| n != name && !n.starts_with('(') && long > 2 && alike(n));
    all.map(|n| (changes(name, &n), n)).filter(|c| c.0 <= most).min().map_or(String::new(), |(_, n)| format!(": did you mean '{n}'?"))
}
/// How many letters change, are missing, are too many or go before the previous one.
fn changes(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut all = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            all[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let one = all[i - 1][j].min(all[i][j - 1]) + 1;
                let one = one.min(all[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
                let swapped = i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1];
                if swapped { one.min(all[i - 2][j - 2] + 1) } else { one }
            };
        }
    }
    all[a.len()][b.len()]
}

/// The methods of Ruby that have another name here, for the types that have it.
const SAME: &[(&str, &str)] = &[
    ("append", "push!"), ("collect", "map"), ("count", "size"), ("detect", "find"), ("each_char", "chars"), ("each_with_object", "reduce"),
    ("filter", "select"), ("gsub", "replace"), ("has_key?", "key?"), ("include?", "key?"), ("inject", "reduce"), ("inspect", "to_s"), ("length", "size"),
    ("member?", "include?"), ("sub", "replace"), ("update", "merge"), ("with_index", "map_with_index"),
];
/// Those that are written in another way. The type starts as the first text.
const OTHER: &[(&str, &str, &str)] = &[
    ("", "class", "the compiler knows the type of everything, and a case tells the variants of an enum"),
    ("", "clone", "it is a value, so y = x is already a copy"),
    ("", "dup", "it is a value, so y = x is already a copy"),
    ("", "freeze", "it is a value, so nobody else can change it"),
    ("", "is_a?", "the compiler knows the type of everything, and a case tells the variants of an enum"),
    ("", "nil?", "write x == nil"),
    ("", "respond_to?", "the compiler knows the type of everything, and an interface asks for methods"),
    ("[", "first", "write take(n)"),
    ("[", "last", "it takes no values, so write drop(size - n)"),
    ("[", "none?", "write !x.any? { ... }"),
    ("{", "dig", "write h[key], which is nil if it is not there"),
    ("{", "fetch", "write h[key], which is nil if it is not there, or h[key] || other"),
    ("{", "none?", "write !x.any? { ... }"),
    ("Int", "clamp", "write x < low ? low : x > high ? high : x"),
    ("Int", "even?", "write x % 2 == 0"),
    ("Int", "odd?", "write x % 2 != 0"),
    ("Int", "upto", "write (a..b).each { |i| ... }"),
    ("Int", "zero?", "write x == 0"),
    ("String", "match?", REGEX),
    ("String", "message", "what rescue gives is already the text of the error"),
    ("String", "scan", REGEX),
    ("String", "to_sym", SYMBOL),
];
const REGEX: &str = "there are no regular expressions, so use include?, starts_with?, index, split or chars";
const SYMBOL: &str = "there are no symbols, so use a text, or an enum if it is one of a few";
pub const RAISE: &str = "errors are texts, so write raise \"what happened\"";

/// The end of the error for a method that `ty` does not have.
pub fn method(prog: &Program, ty: &Ty, name: &str) -> String {
    let all = methods(prog, ty);
    if let Some((_, ours)) = SAME.iter().find(|(ruby, ours)| *ruby == name && all.contains(*ours)) {
        return format!(": here it is {ours}");
    }
    let on = ty.to_string();
    match OTHER.iter().find(|(start, ruby, _)| *ruby == name && on.starts_with(start)) {
        Some((_, _, how)) => format!(": {how}"),
        None => near(name, all),
    }
}
/// The end of the error for a function that is not there.
pub fn function(name: &str, all: impl IntoIterator<Item = String>) -> String {
    let how = match name {
        "p" | "pp" | "print" | "printf" => "write puts",
        "format" | "sprintf" => "write \"#{x.fixed(2)}\", or rjust(3, \"0\")",
        "lambda" | "proc" => "write ->(x: Int) { x + 1 }",
        "loop" => "write while true",
        "rand" => "write random(n)",
        "require_relative" => "write require \"./file\"",
        _ => match word(name) {
            Some(how) => how,
            None => return near(name, all),
        },
    };
    format!(": {how}")
}
/// The end of the error for two values that an operator does not join.
pub fn operator(op: &str, a: &Ty, b: &Ty) -> &'static str {
    match (op, a, b) {
        ("+", Ty::Str, _) | ("+", _, Ty::Str) => ": write \"#{a}#{b}\"",
        ("%", Ty::Str, _) => ": write \"#{x.fixed(2)}\", or rjust(3, \"0\")",
        _ => "",
    }
}
/// The end of the error for a type or a constant that is not there.
pub fn constant(name: &str, all: impl IntoIterator<Item = String>) -> String {
    let how = match name {
        "ARGV" => "write arguments",
        "Array" => "write [Int], or names: [String] = [] for an empty one",
        "Dir" => "write File.list(folder)",
        "ENV" => "write env(\"HOME\")",
        "Hash" => "write {String => Int}, or ages: {String => Int} = {} for an empty one",
        "JSON" => "write Order.from_json(text) and order.to_json, or import json if nobody knows its shape",
        "Math" => "write x.sqrt, and x.pow(y) with Float",
        "Set" => "write a hash, seen: {String => Bool} = {}",
        "Thread" => "write names.par_map { ... }, or spawn inside of parallel",
        "Time" | "Date" => "write import time, and time.now",
        n if n.ends_with("Error") || n == "Exception" => RAISE,
        _ => return near(name, all),
    };
    format!(": {how}")
}
/// The end of the error for a character that means nothing.
pub fn character(ch: char) -> String {
    let how = match ch {
        '\'' => "texts go between double quotes",
        '@' => "a field is only its name, and self.name = value in a method that ends in !",
        '$' => "there are no global variables, so give the value to the function",
        '~' => REGEX,
        '`' => "to run another program, write import process",
        _ => return String::new(),
    };
    format!(": {how}")
}

/// What starts a line in Ruby, and is only a name here.
fn word(name: &str) -> Option<&'static str> {
    Some(match name {
        "class" => "there are no classes: a struct has fields and methods, and an interface has what several of them share",
        "module" => "there are no modules: an interface has what several structs share, and each package has its own names",
        "for" => "there is no for: write (1..3).each { |i| ... }",
        "until" => "there is no until: write while !(...)",
        "ensure" => "there is no ensure: rescue the error, do what goes last, and raise again",
        "private" | "protected" => "there is no private: anybody can call the methods of a struct",
        "attr_reader" | "attr_accessor" | "attr_writer" => "the fields of a struct are written as a: Int, and anybody can read them",
        _ => return None,
    })
}
/// For what the parser did not expect in `toks[at]`: the line of the mistake and what is wrong.
pub fn syntax(toks: &[Token], at: usize, wanted: &str) -> Option<(u32, String)> {
    let line = toks[at].line;
    let first = |i: usize| i == 0 || toks[i - 1].tok == Tok::Newline;
    // `class A` alone is a call, so the mistake comes later. A variable can have that name.
    let start = |i: usize| match (&toks[i].tok, toks.get(i + 1)) {
        (Tok::Ident(w), Some(next)) if first(i) && (next.space || next.tok == Tok::Newline) && !matches!(next.tok, Tok::Op("=" | "." | "+=" | "->")) => word(w),
        _ => None,
    };
    if let Some(i) = (0..=at).rev().find(|i| start(*i).is_some()) {
        return Some((toks[i].line, start(i).unwrap().into()));
    }
    if let (true, Some([Token { tok: Tok::Const(name), .. }, _])) = (wanted == "a type", at.checked_sub(2).and_then(|i| toks.get(i..at))) {
        return constant(name, []).strip_prefix(": ").map(|how| (line, how.into()));
    }
    let op = |i: Option<usize>, o: &str| matches!(i.and_then(|i| toks.get(i)), Some(Token { tok: Tok::Op(s), .. }) if *s == o);
    let (before, here, next) = (at.checked_sub(1), Some(at), Some(at + 1));
    let has = |k: &str| (0..at).rev().take_while(|i| toks[*i].tok != Tok::Newline).any(|i| matches!(&toks[i].tok, Tok::Ident(s) if s == k));
    let value = matches!(toks[at].tok, Tok::Str(_) | Tok::Int(_) | Tok::Float(_) | Tok::Ident(_));
    let how = if op(here, "=") && op(before, "&&") {
        "there is no &&=, so write x = other if x"
    } else if op(here, "=") && has("def") {
        "a function has its body in the next lines, and an end"
    } else if op(here, "=") && ["if", "elsif", "unless", "while"].iter().any(|k| has(k)) {
        "only if x = value, elsif and while can give a value to a variable, and nothing goes after it"
    } else if (op(here, "+") && op(before, "+")) || (op(here, "-") && op(before, "-")) {
        "there is no ++, so write x += 1"
    } else if op(here, "*") && op(before, "*") {
        "there is no **, so write x.pow(y) with Float"
    } else if op(here, ">") && op(before, "<=") {
        "there is no <=>, so use sort_by with what tells the order"
    } else if op(here, "&") && op(next, ":") {
        "write map(&.name)"
    } else if op(here, "=>") && has("rescue") {
        "errors are texts without a type, so write rescue => e"
    } else if has("def") && (op(here, ":") || matches!(toks[at].tok, Tok::Const(_)) && wanted == "end of line") {
        "what a function gives goes after ->, as in def size(a: Int) -> Int"
    } else if wanted == "'rescue'" {
        "a begin is only for errors"
    } else if wanted == "'when'" {
        "here a case only has when"
    } else if matches!(before.map(|i| &toks[i].tok), Some(Tok::Ident(n)) if n.ends_with('?')) && (at..toks.len()).take_while(|i| toks[*i].tok != Tok::Newline).any(|i| op(Some(i), ":")) {
        "the ? of x ? a : b goes after a space"
    } else if op(here, "/") {
        REGEX
    } else if op(here, ",") && wanted == "']'" {
        "a part of a list is names[0..1]"
    } else if op(here, ":") && wanted == "an expression" || op(before, ":") && wanted == "a type" && value {
        SYMBOL
    } else if value && wanted == "end of line" && matches!(before.map(|i| &toks[i].tok), Some(Tok::Ident(_))) {
        "the values of a call go between parentheses"
    } else {
        return None;
    };
    Some((line, how.into()))
}
