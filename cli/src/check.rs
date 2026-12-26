//! Type checker: turns the AST into a typed tree and enforces value
//! semantics, read-only parameters and data-race freedom.
use crate::hints::{self, inside, methods, natives, near, on_type};
use crate::natives;
use crate::syntax::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone)]
pub enum Ty {
    Int,
    Float,
    Bool,
    Str,
    /// Immutable, as strings, and with their shape in memory.
    Bytes,
    Nil,
    /// The type of a bare `nil`, before it becomes an optional.
    Null,
    /// The type of code that never finishes normally, such as `return`.
    Never,
    Range,
    /// The number of a struct with memo methods, in a last field that nobody sees.
    Memo,
    Array(Box<Ty>),
    /// In memory, an array of keys and values that also has an index.
    Hash(Box<Ty>, Box<Ty>),
    Opt(Box<Ty>),
    Tuple(Vec<(Option<String>, Ty)>),
    Struct(Id, Vec<(Option<String>, Ty)>),
    Enum(Id, Variants),
    /// What a block takes and gives. Only parameters have this type.
    Block(Vec<Ty>, Box<Ty>),
    /// A function that is a value: a pointer to its code and what it uses.
    Fn(Vec<Ty>, Box<Ty>),
    /// A type that each call decides, such as T.
    Var(String),
    /// A struct or enum inside of its own definition.
    Rec(Named),
}
/// The name of a struct or an enum with its types, such as `Page[Order]`.
#[derive(Clone)]
pub struct Id(Arc<(String, usize, Vec<Ty>)>);
impl Id {
    pub fn new(base: &str, args: Vec<Ty>) -> Id {
        let all: Vec<String> = args.iter().map(Ty::key).collect();
        let full = if all.is_empty() { base.into() } else { format!("{base}[{}]", all.join(", ")) };
        Id(Arc::new((full, base.len(), args)))
    }
    pub fn base(&self) -> &str {
        &self.0.0[..self.0.1]
    }
    fn args(&self) -> &[Ty] {
        &self.0.2
    }
}
impl std::ops::Deref for Id {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0.0
    }
}
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.replace(MARK, ""))
    }
}
impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self}")
    }
}
/// The name of a type and its definition, which is known a bit later.
#[derive(Clone)]
pub struct Named(Arc<(Id, OnceLock<Ty>)>);
impl Named {
    pub fn def(&self) -> &Ty {
        self.0.1.get().expect("a definition")
    }
}
impl fmt::Debug for Named {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.0.0)
    }
}
impl PartialEq for Ty {
    fn eq(&self, other: &Ty) -> bool {
        match (self, other) {
            (Ty::Array(a), Ty::Array(b)) | (Ty::Opt(a), Ty::Opt(b)) => a == b,
            (Ty::Hash(a, b), Ty::Hash(c, d)) => a == c && b == d,
            (Ty::Tuple(a), Ty::Tuple(b)) => a == b,
            (Ty::Block(a, b), Ty::Block(c, d)) | (Ty::Fn(a, b), Ty::Fn(c, d)) => a == c && b == d,
            (Ty::Var(a), Ty::Var(b)) => a == b,
            _ => match (self.name(), other.name()) {
                (None, None) => std::mem::discriminant(self) == std::mem::discriminant(other),
                (a, b) => a == b,
            },
        }
    }
}
/// The types that a call decides.
pub type Types = BTreeMap<String, Ty>;
impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let key = self.key().replace(MARK, "");
        let mut parts = key.split(CORE);
        let mut out = parts.next().unwrap().to_string();
        for part in parts {
            // Not the end of the name of another package.
            if out.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                out.push_str(CORE);
            }
            out.push_str(part);
        }
        f.write_str(&out)
    }
}
/// Goes after the name of a type that is not known yet, as a struct can be called T or Record too.
const MARK: char = '\'';
/// Before the types that every program has, such as `File`.
pub const CORE: &str = "core.";
impl Ty {
    /// The name of this type, that no other has.
    fn key(&self) -> String {
        let list = |types: &[Ty]| types.iter().map(Ty::key).collect::<Vec<_>>().join(", ");
        match self {
            Ty::Str => "String".into(),
            Ty::Bytes => "Bytes".into(),
            Ty::Array(t) => format!("[{}]", t.key()),
            Ty::Hash(k, v) => format!("{{{} => {}}}", k.key(), v.key()),
            Ty::Opt(t) => format!("{}?", t.key()),
            Ty::Null => "nil".into(),
            Ty::Struct(n, _) | Ty::Enum(n, _) => n.0.0.clone(),
            Ty::Rec(n) => n.0.0.0.0.clone(),
            Ty::Var(n) => format!("{n}{MARK}"),
            Ty::Block(takes, gives) if takes.is_empty() => format!("-> {}", gives.key()),
            Ty::Block(takes, gives) => format!("{} -> {}", list(takes), gives.key()),
            Ty::Fn(takes, gives) => format!("({})", Ty::Block(takes.clone(), gives.clone()).key()),
            Ty::Tuple(items) => {
                let item = |(n, t): &(Option<String>, Ty)| n.as_ref().map_or(t.key(), |n| format!("{n}: {}", t.key()));
                format!("{{{}}}", items.iter().map(item).collect::<Vec<_>>().join(", "))
            }
            other => format!("{other:?}"),
        }
    }
    fn id(&self) -> Option<&Id> {
        match self {
            Ty::Struct(n, _) | Ty::Enum(n, _) => Some(n),
            Ty::Rec(n) => Some(&n.0.0),
            _ => None,
        }
    }
    pub fn name(&self) -> Option<&str> {
        self.id().map(|n| &**n)
    }
    /// With the definition of every type whose value is here, and not behind an
    /// array or a hash.
    fn open(self) -> Ty {
        let fields = |f: Vec<(Option<String>, Ty)>| f.into_iter().map(|(n, t)| (n, t.open())).collect();
        match self {
            Ty::Rec(n) => n.def().clone().open(),
            Ty::Opt(t) => Ty::Opt(Box::new(t.open())),
            Ty::Tuple(t) => Ty::Tuple(fields(t)),
            Ty::Struct(n, t) => Ty::Struct(n, fields(t)),
            Ty::Enum(n, v) => Ty::Enum(n, v.into_iter().map(|(n, f)| (n, fields(f))).collect()),
            other => other,
        }
    }
    /// The types that make this one, but not those inside of them.
    fn parts(&self) -> Vec<&Ty> {
        match self {
            Ty::Array(t) | Ty::Opt(t) => vec![t],
            Ty::Hash(k, v) => vec![k, v],
            Ty::Tuple(t) | Ty::Struct(_, t) => t.iter().map(|t| &t.1).collect(),
            Ty::Enum(_, v) => v.iter().flat_map(|v| &v.1).map(|t| &t.1).collect(),
            Ty::Block(takes, gives) | Ty::Fn(takes, gives) => takes.iter().chain([&**gives]).collect(),
            _ => vec![],
        }
    }
    /// A type inside of this one that a call has to decide and is not in `types`.
    fn unknown(&self, types: &Types) -> Option<&str> {
        match self {
            Ty::Var(n) => Some(n.as_str()).filter(|n| !types.contains_key(*n)),
            _ => match self.id() {
                Some(id) => id.args().iter().find_map(|t| t.unknown(types)),
                None => self.parts().into_iter().find_map(|t| t.unknown(types)),
            },
        }
    }
    fn with(&self, types: &Types) -> Ty {
        self.with_in(types, &mut HashMap::new())
    }
    /// `made` are the types that contain themselves.
    fn with_in(&self, types: &Types, made: &mut HashMap<String, Named>) -> Ty {
        let mut fields = |f: &[(Option<String>, Ty)]| f.iter().map(|(n, t)| (n.clone(), t.with_in(types, made))).collect::<Vec<_>>();
        if let Some(id) = self.id() {
            if id.args().is_empty() {
                return self.clone();
            }
            let new = Id::new(id.base(), id.args().iter().map(|t| t.with(types)).collect());
            return match self {
                Ty::Struct(_, f) => Ty::Struct(new, fields(f)),
                Ty::Enum(_, v) => Ty::Enum(new, v.iter().map(|(n, f)| (n.clone(), fields(f))).collect()),
                Ty::Rec(def) => {
                    if let Some(known) = made.get(&*new) {
                        return Ty::Rec(known.clone());
                    }
                    let named = Named(Arc::new((new.clone(), OnceLock::new())));
                    made.insert(new.0.0.clone(), named.clone());
                    _ = named.0.1.set(def.def().with_in(types, made));
                    Ty::Rec(named)
                }
                _ => unreachable!(),
            };
        }
        let mut one = |t: &Ty| Box::new(t.with_in(types, made));
        match self {
            Ty::Var(n) => types.get(n).unwrap_or(self).clone(),
            Ty::Array(t) => Ty::Array(one(t)),
            Ty::Opt(t) => Ty::Opt(one(t)),
            Ty::Hash(k, v) => Ty::Hash(one(k), one(v)),
            Ty::Tuple(t) => Ty::Tuple(t.iter().map(|(n, t)| (n.clone(), *one(t))).collect()),
            Ty::Block(takes, gives) => Ty::Block(takes.iter().map(|t| *one(t)).collect(), one(gives)),
            Ty::Fn(takes, gives) => Ty::Fn(takes.iter().map(|t| *one(t)).collect(), one(gives)),
            _ => self.clone(),
        }
    }
    /// Decides the unknown types of this one so that it becomes `ty`.
    fn learn(&self, ty: &Ty, types: &mut Types) {
        match (self, ty) {
            (_, Ty::Never) => {}
            (Ty::Var(n), _) => _ = types.entry(n.clone()).or_insert_with(|| ty.clone().open()),
            (Ty::Opt(a), b) if !matches!(b, Ty::Opt(_)) => a.learn(b, types),
            _ if self.id().is_some() => {
                if let (Some(a), Some(b)) = (self.id(), ty.id().filter(|b| b.base() == self.id().unwrap().base())) {
                    a.args().iter().zip(b.args()).for_each(|(a, b)| a.learn(b, types));
                }
            }
            _ => self.parts().into_iter().zip(ty.parts()).for_each(|(a, b)| a.learn(b, types)),
        }
    }
    /// Can a value have others of the same type inside?
    pub fn recursive(&self) -> bool {
        matches!(self, Ty::Rec(_)) || self.parts().into_iter().any(Ty::recursive)
    }
    /// Would its values need infinite memory? `inside` are the types around it.
    fn endless(&self, inside: &mut Vec<String>) -> bool {
        match self {
            Ty::Array(_) | Ty::Hash(..) | Ty::Fn(..) => false,
            Ty::Rec(n) => n.def().endless(inside),
            _ => {
                let name = self.name().map(str::to_string);
                if name.as_ref().is_some_and(|n| inside.contains(n)) {
                    return true;
                }
                inside.extend(name.clone());
                let found = self.parts().into_iter().any(|t| t.endless(inside));
                if name.is_some() {
                    inside.pop();
                }
                found
            }
        }
    }
    /// Number of 64-bit slots. Structs and tuples are flattened.
    pub fn slots(&self) -> usize {
        match self {
            Ty::Nil | Ty::Null | Ty::Never => 0,
            Ty::Range => 2,
            // Its code, the variables around it and their layout.
            Ty::Block(..) => 3,
            Ty::Opt(t) => 1 + t.slots(),
            Ty::Enum(_, v) => 1 + payload(v).0.len(),
            Ty::Tuple(t) => t.iter().map(|t| t.1.slots()).sum(),
            Ty::Struct(_, t) => t.iter().map(|t| t.1.slots()).sum(),
            Ty::Rec(n) => n.def().slots(),
            _ => 1,
        }
    }
    fn any(&self, f: &impl Fn(&Ty) -> bool) -> bool {
        f(self)
            || match self {
                Ty::Tuple(t) => t.iter().any(|t| t.1.any(f)),
                Ty::Struct(_, t) => t.iter().any(|t| t.1.any(f)),
                Ty::Opt(t) => t.any(f),
                Ty::Enum(_, v) => v.iter().flat_map(|v| &v.1).any(|t| t.1.any(f)),
                Ty::Rec(n) => n.def().any(f),
                _ => false,
            }
    }
    /// Nothing that could be stored or printed on its own.
    pub fn no_value(&self) -> bool {
        matches!(self, Ty::Nil | Ty::Null | Ty::Never)
    }
    /// Does the value point into an arena? The results of memo methods, which are there, go with
    /// their struct.
    pub fn heap(&self) -> bool {
        self.any(&|t| matches!(t, Ty::Str | Ty::Bytes | Ty::Array(_) | Ty::Hash(..) | Ty::Fn(..) | Ty::Memo))
    }
    /// Does it hold memory that can be modified, and so must not be shared?
    pub fn has_array(&self) -> bool {
        self.any(&|t| matches!(t, Ty::Array(_) | Ty::Hash(..)))
    }
    /// Is there a function somewhere inside? `seen` are the names already checked.
    fn has_fn(&self, seen: &mut Vec<String>) -> bool {
        if let Some(name) = self.name() {
            if seen.iter().any(|s| s == name) {
                return false;
            }
            seen.push(name.into());
        }
        match self {
            Ty::Fn(..) => true,
            Ty::Rec(n) => {
                seen.pop();
                n.def().has_fn(seen)
            }
            _ => self.parts().into_iter().any(|t| t.has_fn(seen)),
        }
    }
    /// What a block over this collection receives.
    pub fn elem(&self) -> Option<Ty> {
        match self {
            Ty::Array(t) => Some((**t).clone().open()),
            Ty::Range => Some(Ty::Int),
            Ty::Hash(k, v) => Some(Ty::Tuple(vec![(None, (**k).clone()), (None, (**v).clone().open())])),
            _ => None,
        }
    }
}

pub type Variants = Vec<(String, Vec<(Option<String>, Ty)>)>;
/// The slots that an enum needs after its tag, and which of them each variant
/// uses. Variants only share slots of the same type, so a slot always holds the
/// same kind of pointer. Pointers that a variant does not use are zero.
pub fn payload(variants: &Variants) -> (Vec<Ty>, Vec<Vec<usize>>) {
    fn flatten(ty: &Ty) -> Vec<Ty> {
        match ty {
            Ty::Tuple(t) | Ty::Struct(_, t) => t.iter().flat_map(|t| flatten(&t.1)).collect(),
            Ty::Opt(t) => [vec![Ty::Int], flatten(t)].concat(),
            Ty::Enum(_, v) => [vec![Ty::Int], payload(v).0].concat(),
            Ty::Range => vec![Ty::Int, Ty::Int],
            Ty::Bool => vec![Ty::Int],
            Ty::Rec(n) => flatten(n.def()),
            ty => vec![ty.clone()],
        }
    }
    let mut slots: Vec<Ty> = vec![];
    let mut places = vec![];
    for (_, fields) in variants {
        let mut mine: Vec<usize> = vec![];
        for ty in fields.iter().flat_map(|f| flatten(&f.1)) {
            let free = (0..slots.len()).find(|i| slots[*i] == ty && !mine.contains(i));
            mine.push(free.unwrap_or_else(|| {
                slots.push(ty);
                slots.len() - 1
            }));
        }
        places.push(mine.into_iter().map(|i| i + 1).collect());
    }
    (slots, places)
}

pub type Var = usize;
#[derive(Debug, Clone, PartialEq)]
pub struct TExpr {
    pub ty: Ty,
    pub line: u32,
    pub kind: TKind,
}
#[derive(Debug, Clone, PartialEq)]
pub enum TStr {
    Lit(String),
    Code(TExpr),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub root: Var,
    pub steps: Vec<Step>,
    pub ty: Ty,
    /// The structs with memo methods on the way: how many steps there are before each one, and where its number is.
    pub memos: Vec<(usize, usize)>,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Field(usize),
    /// Index, source line and slots per element.
    Index(TExpr, u32, usize),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IterOp {
    Each,
    Map,
    Select,
    Sum,
    Any,
    All,
    Reduce,
    Find,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub captures: Vec<Var>,
    pub param: Option<Var>,
    pub body: TExpr,
}
#[derive(Debug, Clone, PartialEq)]
pub struct BlockFn {
    /// Variables below this one belong to the code around it.
    pub base: Var,
    pub params: Vec<Var>,
    pub body: TExpr,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Lambda {
    pub params: Vec<Var>,
    pub body: TExpr,
    /// The variables around it that it uses, and the values that it keeps.
    pub captures: Vec<Var>,
    pub given: Vec<TExpr>,
}
#[derive(Debug, Clone, PartialEq)]
pub enum TKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    /// An optional without a value: every slot is zero.
    Empty,
    /// An optional with one: 1 and then its slots.
    Some(Box<TExpr>),
    /// A value of an enum: the number of the variant and its fields.
    Variant(usize, Vec<TExpr>),
    /// Picks slots of a flattened value.
    Slots(Box<TExpr>, Vec<usize>),
    Str(Vec<TStr>),
    /// The name of a folder that goes inside of a binary.
    Folder(String),
    Local(Var),
    Seq(Vec<TExpr>),
    Array(Vec<TExpr>),
    Hash(Vec<(TExpr, TExpr)>),
    /// The optional value of a key.
    HashGet(Box<TExpr>, Box<TExpr>),
    HashSet(Place, Box<TExpr>, Box<TExpr>),
    HashDelete(Place, Box<TExpr>),
    /// A function of the runtime from `natives.rs`.
    Native(&'static str, Vec<TExpr>),
    /// To or from JSON, or from the rows of a query.
    Convert(&'static str, Box<TExpr>),
    /// A function of the runtime that makes an array from the elements of others.
    NewArray(&'static str, Vec<TExpr>),
    /// Structs and tuples: the fields one after another.
    Group(Vec<TExpr>),
    Range(Box<TExpr>, Box<TExpr>, bool),
    /// Skips `offset` slots of a flattened value.
    Field(Box<TExpr>, usize),
    Index(Box<TExpr>, Box<TExpr>),
    Copy(Box<TExpr>),
    /// Frees everything the inner expression allocated.
    Region(Box<TExpr>),
    Let(Var, Box<TExpr>),
    Set(Place, Box<TExpr>),
    Bin(&'static str, Box<TExpr>, Box<TExpr>),
    Neg(Box<TExpr>),
    Not(Box<TExpr>),
    ToFloat(Box<TExpr>),
    ToInt(Box<TExpr>),
    Sqrt(Box<TExpr>),
    Abs(Box<TExpr>),
    If(Box<TExpr>, Box<TExpr>, Box<TExpr>),
    /// Condition, body and what the loop has to keep when it frees its garbage.
    While(Box<TExpr>, Box<TExpr>, Option<Vec<Var>>),
    Return(Box<TExpr>),
    /// The body of a loop or a block where `Next` jumps to the end with a value.
    Turn(Box<TExpr>),
    Next(Box<TExpr>),
    Break,
    Raise(Box<TExpr>),
    /// The line and the message of an error that was rescued.
    Reraise(Box<TExpr>, Box<TExpr>),
    /// Body, variables with the message and the line, and what to do after an error.
    /// At the end, what stays of the first one when it fails.
    Rescue(Box<TExpr>, [Var; 2], Box<TExpr>, Vec<Var>),
    /// The last argument of some calls.
    Block(Box<BlockFn>),
    /// A function that is a value, with its own copy of the variables that it uses.
    Lambda(Box<Lambda>),
    /// Calls one with some arguments.
    Invoke(Box<TExpr>, Vec<TExpr>),
    /// Runs the block that is in a variable.
    Yield(Var, Vec<TExpr>),
    Call(String, Vec<TExpr>),
    CallBang(String, Place, Vec<TExpr>),
    /// A number for a struct with memo methods.
    NewMemo,
    /// A call to one, that only runs once for each number, and what says which method it is.
    Memo(u64, Box<TExpr>),
    Push(Place, Box<TExpr>),
    Pop(Place),
    Size(Box<TExpr>),
    StrSize(Box<TExpr>),
    ToArray(Box<TExpr>),
    ToStr(Box<TExpr>),
    Iter { op: IterOp, over: Box<TExpr>, params: Vec<Var>, init: Option<Box<TExpr>>, body: Box<TExpr>, keep: Option<Vec<Var>> },
    ParMap(Box<TExpr>, Box<Task>),
    /// Runs every task, then evaluates the result, which reads the tasks'
    /// outputs from the paired variables.
    Parallel(Vec<(Var, Task)>, Box<TExpr>),
    /// The arguments of http.serve and what answers each request.
    Serve(Vec<TExpr>, Box<Task>),
    Puts(Box<TExpr>),
    Show(Box<TExpr>),
    Clock,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum VarKind {
    Local,
    Param,
}
#[derive(Debug, Clone)]
pub struct VarInfo {
    pub name: String,
    pub ty: Ty,
    kind: VarKind,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Sig {
    pub params: Vec<(String, Ty)>,
    pub ret: Ty,
    pub bang_self: bool,
}
#[derive(Debug, Clone)]
pub struct TFunc {
    /// The function of the program that it comes from.
    pub def: String,
    pub sig: Sig,
    pub vars: Vec<VarInfo>,
    pub body: TExpr,
    /// Console variables that the code touches: they occupy the first ids.
    pub globals: usize,
    /// Without the types of a call there is nothing to compile.
    pub open: bool,
}

#[derive(Default, Clone)]
pub struct Program {
    pub structs: BTreeMap<String, StructDef>,
    /// The line of each one. Their methods are in `defs`, without a body.
    pub interfaces: BTreeMap<String, u32>,
    /// The interfaces that include Record.
    pub records: BTreeSet<String>,
    /// The other interfaces that each one includes.
    pub parents: BTreeMap<String, Vec<Include>>,
    pub macros: BTreeMap<String, Macro>,
    pub defs: BTreeMap<String, Def>,
    pub constants: BTreeMap<String, Constant>,
    pub files: BTreeMap<u32, Scope>,
    /// Functions that the last file or console line defined.
    pub added: Vec<String>,
    pub added_types: Vec<String>,
}
impl Program {
    /// Whether a type that is not known yet has to be a struct that can be JSON.
    fn is_record(&self, var: &str) -> bool {
        var == "Record" || self.interfaces.keys().filter(|i| short(i) == var).any(|i| self.chain(vec![i.clone()]).iter().any(|i| self.records.contains(i)))
    }
    /// Some interfaces and all that they include. Each one goes before those that it includes, so
    /// the first that has a method is the one that says what it does.
    pub fn chain(&self, of: Vec<String>) -> Vec<String> {
        fn visit(prog: &Program, full: String, seen: &mut BTreeSet<String>, out: &mut Vec<String>) {
            if seen.insert(full.clone()) {
                prog.parents_of(&full).into_iter().rev().for_each(|p| visit(prog, p, seen, out));
                out.push(full);
            }
        }
        let (mut seen, mut out) = (BTreeSet::new(), vec![]);
        of.into_iter().rev().for_each(|i| visit(self, i, &mut seen, &mut out));
        out.reverse();
        out
    }
    fn parents_of(&self, full: &str) -> Vec<String> {
        self.parents.get(full).into_iter().flatten().map(|i| self.full(&i.name, i.line)).collect()
    }
    /// Another one of `have`, from a chain, that the first does not include: a mistake.
    pub fn clash<'a>(&self, have: &'a [String]) -> Option<&'a String> {
        let known = self.chain(have.first().cloned().into_iter().collect());
        have.iter().find(|i| !known.contains(i))
    }
    /// Those that an interface writes, without their default values. `mark` is `#` for the methods
    /// of its values, and `.` for those of the type.
    pub fn methods<'a>(&'a self, full: &str, mark: &str) -> impl Iterator<Item = (&'a String, &'a Def)> + use<'a> {
        let prefix = format!("{full}{mark}");
        self.defs.range(prefix.clone()..).take_while(move |d| d.0.starts_with(&prefix)).filter(|d| !d.1.is_default())
    }
    /// The key of a method of a type or of an interface: `mark` is `#`, or `.` for those of the type.
    fn method(&self, of: &str, mark: &str, name: &str) -> Option<String> {
        self.chain(vec![of.into()]).iter().map(|i| format!("{i}{mark}{name}")).find(|key| self.defs.contains_key(key))
    }
    pub fn constant(&self, name: &str, line: u32) -> Option<&Constant> {
        self.constants.get(&self.full(name, line))
    }
    /// The full name of `name` in the file of `line`, which may start with that
    /// of an imported package.
    pub fn full(&self, name: &str, line: u32) -> String {
        if let Some(whole) = name.strip_prefix(WHOLE) {
            return whole.into();
        }
        let scope = self.files.get(&file_of(line));
        match (name.split_once('.'), scope) {
            (Some((alias, name)), Some(s)) if s.imports.contains_key(alias) => format!("{}.{name}", s.imports[alias]),
            (package, _) => {
                let own = match scope {
                    Some(s) if package.is_none() && !s.package.is_empty() => format!("{}.{name}", s.package),
                    _ => name.into(),
                };
                let core = format!("{CORE}{name}");
                if !self.structs.contains_key(&own) && self.structs.contains_key(&core) { core } else { own }
            }
        }
    }
}
impl Program {
    /// Whether some method of a struct keeps its result.
    pub fn has_memo(&self, name: &str) -> bool {
        self.methods(name, "#").any(|m| m.1.memo)
    }
    pub fn macro_key(&self, m: &Macro) -> String {
        match &m.of {
            Some(i) => format!("{}.{}", self.full(i, m.line), m.name),
            None => self.full(&m.name, m.line),
        }
    }
    /// The macro of a line of `s`: one of the interfaces that it includes, or one on its own.
    pub fn used(&self, s: &StructDef, u: &Use) -> Res<&Macro> {
        let mut have = self.chain(s.includes.iter().map(|i| self.full(&i.name, i.line)).collect());
        have.retain(|i| self.macros.contains_key(&format!("{i}.{}", u.name)));
        let mut found: Vec<String> = have.first().into_iter().chain(self.clash(&have)).map(|i| format!("{i}.{}", u.name)).collect();
        found.extend(Some(self.full(&u.name, u.line)).filter(|key| self.macros.contains_key(key)));
        found.dedup();
        match &found[..] {
            [key] => return Ok(&self.macros[key]),
            [one, two, ..] => return err(u.line, format!("both {one} and {two} are macros that {} can use as '{}': it can only have one", s.name, u.name)),
            [] => {}
        }
        let name = u.name.rsplit('.').next().unwrap();
        let hint = match self.macros.iter().find(|(_, m)| m.of.is_some() && m.name == name) {
            Some((key, _)) => format!("{name} comes with include {}", &key[..key.len() - name.len() - 1]),
            None => format!("a field needs its type, as in {}: Int", u.word),
        };
        err(u.line, format!("unknown macro '{}': {hint}", u.name))
    }
}
/// Goes in `known` with the number of a path while the task that checked it goes on. Another one
/// computes its own memo methods, with maybe another result.
fn here(id: Var) -> Var {
    id - 1
}
/// What a condition on `given?` gives, which is known when the macro is used.
fn decided(cond: &Expr) -> Option<bool> {
    match &cond.kind {
        Kind::Name(n) => [(GIVEN, true), (MISSING, false)].iter().find(|(name, _)| n == name).map(|g| g.1),
        Kind::Not(e) => decided(e).map(|yes| !yes),
        // Once each, or a long condition takes forever.
        Kind::Bin(op @ ("&&" | "||"), a, b) => match decided(a)? {
            yes if yes == (*op == "&&") => decided(b),
            yes => Some(yes),
        },
        _ => None,
    }
}
pub fn def_key(d: &Def) -> String {
    method_key(d.owner.as_deref(), d.on_type, &d.name)
}

const PLAIN_FOLDER: &str = "the folder of http.embed has to be plain text, because it goes inside of the program";

pub struct Checker<'a> {
    prog: &'a Program,
    structs: HashMap<String, Ty>,
    pub funcs: BTreeMap<String, TFunc>,
    in_progress: HashSet<String>,
    /// Those of the function being checked.
    types: Types,
    /// Every struct and enum, from when its definition starts.
    names: HashMap<String, Named>,
    /// The structs and enums around the one being defined, without their types.
    defining: Vec<String>,
    /// Those defined since the last one that was not inside of another.
    fresh: Vec<(String, u32)>,
    /// Types that have to have the methods of an interface: the line that uses
    /// each one, the interface, and the line that asks for it.
    bounds: Vec<(u32, Ty, String, u32)>,
    ready: bool,
    cursor: Option<Cursor>,
    f: Frame,
}
#[derive(Default)]
struct Frame {
    vars: Vec<VarInfo>,
    scopes: Vec<HashMap<String, Var>>,
    ret: Option<Ty>,
    /// Variables below this id belong to the code outside of the task.
    task_base: Option<usize>,
    captures: Vec<Var>,
    spawns: Option<Vec<(Var, Task)>>,
    console: bool,
    /// Optional variables that cannot be nil at this point.
    known: BTreeSet<Var>,
    /// The same for others such as `page.notice`: the number that each one has in `known`, which is
    /// of no variable, and the variables in it.
    paths: BTreeMap<String, (Var, Vec<Var>)>,
    /// The message and the line of the error, inside of a rescue.
    rescued: Option<[Var; 2]>,
    /// The parameter with the block of the function.
    block: Option<Var>,
    in_block: bool,
    /// Where the variables of the function that is a value start.
    lambda: Option<Var>,
    /// The loops and blocks around this code, from the outside.
    turns: Vec<Turn>,
}
struct Turn {
    /// The type of its value, once something decides it.
    want: Option<Ty>,
    /// Is there a `next`?
    used: bool,
    /// Can `break` leave it?
    exit: bool,
}
fn t(ty: Ty, line: u32, kind: TKind) -> TExpr {
    let ty = if ty.any(&|t| matches!(t, Ty::Rec(_))) { ty.open() } else { ty };
    TExpr { ty, line, kind }
}
fn bx(e: TExpr) -> Box<TExpr> {
    Box::new(e)
}

/// Checks every function, and then `main` with the variables of the console.
/// Those that are open are only there for their signature.
pub fn check(prog: &Program, main: &Body, globals: &[(String, Ty)], console: bool) -> Res<(BTreeMap<String, TFunc>, TFunc)> {
    let mut c = Checker::new(prog)?;
    let main = c.program(main, globals, console)?;
    Ok((c.funcs, main))
}

/// The name that the console writes where the cursor is, to complete it.
pub const CURSOR: &str = "\u{1c3}cursor";
/// What `CURSOR` follows.
pub enum Cursor {
    /// Nothing: the variables that it can see, and the type of `self`.
    Name(Vec<String>, Option<Ty>),
    Value(Ty),
    Type(String),
    Package(String),
}
pub fn cursor(prog: &Program, main: &Body, globals: &[(String, Ty)]) -> Option<Cursor> {
    let mut c = Checker::new(prog).ok()?;
    let _ = c.program(main, globals, true);
    c.cursor
}

impl<'a> Checker<'a> {
    pub fn new(prog: &'a Program) -> Res<Self> {
        let mut c =
            Checker {
                prog,
                structs: HashMap::new(),
                funcs: BTreeMap::new(),
                in_progress: HashSet::new(),
                types: Types::new(),
                names: HashMap::new(),
                defining: vec![],
                fresh: vec![],
                bounds: vec![],
                ready: false,
                cursor: None,
                f: Frame::default(),
            };
        for (name, s) in &prog.structs {
            if let Some(u) = s.uses.iter().find(|u| !u.ty.is_empty() && !prog.structs.contains_key(&prog.full(&u.ty, u.line))) {
                return err(u.line, format!("unknown type {}{}", u.ty, constant(prog, &u.ty, u.line)));
            }
            if let Some(p) = s.params.iter().find(|p| !c.is_var(p, s.line)) {
                return err(s.line, format!("the types of {name} are capital letters, such as T, or interfaces, and {p} is neither"));
            }
            let ty = c.struct_ty(name, s.params.iter().map(|p| Ty::Var(p.clone())).collect(), s.line)?;
            s.includes.iter().for_each(|i| c.bounds.push((i.line, ty.clone(), i.name.clone(), i.line)));
        }
        c.ready = true;
        c.check_bounds()?;
        Ok(c)
    }

    fn program(&mut self, main: &Body, globals: &[(String, Ty)], console: bool) -> Res<TFunc> {
        for c in self.prog.constants.values() {
            self.expr(&c.value, None)?;
        }
        for (key, d) in &self.prog.defs {
            // With types that nothing is known about, it is right for any other.
            let mut types: Types = self.type_vars(d)?.into_iter().map(|n| (n.clone(), Ty::Var(n))).collect();
            if d.body.is_none() {
                let me = short(d.owner.as_ref().unwrap()).to_string();
                types.insert(me.clone(), Ty::Var(me));
                self.signature(d, &types)?;
                continue;
            }
            if let Some(me) = self.of_interface(d) {
                types.insert(me.into(), Ty::Var(me.into()));
            }
            self.func(key, &types, 0)?;
        }
        self.main(main, globals, console)
    }
    fn found<T>(&mut self, line: u32, cursor: Cursor) -> Res<T> {
        self.cursor = Some(cursor);
        err(line, "the cursor")
    }
    /// Checks loose statements. `globals` are the console's variables.
    pub fn main(&mut self, body: &Body, globals: &[(String, Ty)], console: bool) -> Res<TFunc> {
        self.f = Frame { scopes: vec![HashMap::new()], ret: Some(Ty::Nil), console, ..Default::default() };
        for (n, ty) in globals {
            self.new_var(n, ty.clone(), VarKind::Local);
        }
        let mut items = vec![];
        for (i, e) in body.iter().enumerate() {
            let mut v = self.expr(e, None)?;
            if console && i == body.len() - 1 {
                let stored = if let Kind::Assign(a, _) = &e.kind { root(a).and_then(|n| self.lookup(n)) } else { None };
                if let (Some(var), _) | (_, TKind::Let(var, _)) = (stored.as_ref(), &v.kind) {
                    let var = *var;
                    items.push(v);
                    v = t(self.f.vars[var].ty.clone(), e.line, TKind::Local(var));
                }
                if !v.ty.no_value() {
                    v = t(Ty::Nil, e.line, TKind::Show(bx(v)));
                }
            }
            items.push(v);
        }
        items.push(t(Ty::Nil, 0, TKind::Nil));
        let top_level = self.f.scopes[0].values().copied().max().map_or(0, |m| m + 1);
        // Memory reachable from console variables has to outlive the line.
        let base = if console { top_level } else { 0 };
        let body = region(t(Ty::Nil, 0, TKind::Seq(items)), base);
        let f = std::mem::take(&mut self.f);
        Ok(TFunc { def: String::new(), sig: Sig { params: vec![], ret: Ty::Nil, bang_self: false }, vars: f.vars, body, globals: globals.len(), open: false })
    }
    /// Top-level variables created by the last `main` call are found by name.
    pub fn top_level_names(f: &TFunc) -> Vec<(String, Var)> {
        let mut out = vec![];
        if let TKind::Region(b) = &f.body.kind {
            collect_lets(b, f, &mut out);
        } else {
            collect_lets(&f.body, f, &mut out);
        }
        out
    }

    fn check_bounds(&mut self) -> Res<()> {
        for (line, ty, interface, at) in std::mem::take(&mut self.bounds) {
            self.satisfies(line, &ty, &interface, at)?;
        }
        Ok(())
    }
    /// The struct or enum `name` with some types, which are defined just once.
    fn struct_ty(&mut self, name: &str, args: Vec<Ty>, line: u32) -> Res<Ty> {
        let id = Id::new(name, args);
        if let Some(ty) = self.structs.get(&*id) {
            return Ok(ty.clone());
        }
        if self.prog.interfaces.contains_key(name) {
            return err(line, format!("{name} is an interface, so only the functions that have it in a parameter can use it as a type"));
        }
        let Some(s) = self.prog.structs.get(name) else { return err(line, format!("unknown type {name}{}", constant(self.prog, name, line))) };
        let (takes, found) = (s.params.len(), id.args().len());
        if takes != found {
            let short = short(name);
            return err(line, match (takes, found) {
                (0, _) => format!("{short} does not take types"),
                (_, 0) => format!("{short} needs its types, for example {short}[{}]", vec!["Int"; takes].join(", ")),
                _ => format!("{short} takes {takes} type{}, found {found}", if takes == 1 { "" } else { "s" }),
            });
        }
        if let Some(named) = self.names.get(&*id) {
            return Ok(Ty::Rec(named.clone()));
        }
        if self.defining.iter().filter(|n| *n == name).count() > 10 {
            return err(s.line, format!("{name} contains itself with other types without end"));
        }
        for (p, ty) in s.params.iter().zip(id.args()) {
            if self.is_interface(&self.full(p, s.line)) {
                self.bounds.push((line, ty.clone(), p.clone(), s.line));
            }
        }
        let types = s.params.iter().cloned().zip(id.args().iter().cloned()).collect();
        let outside = std::mem::replace(&mut self.types, types);
        self.defining.push(name.into());
        let ty = self.define(s, &id);
        self.defining.pop();
        self.types = outside;
        // What is right for any type can still be wrong for these.
        let ty = ty.map_err(|e| if line == s.line { e } else { Error { line, msg: format!("{} (in {id})", e.msg), ..e } })?;
        if !self.defining.is_empty() {
            return Ok(ty);
        }
        let mut fresh = std::mem::take(&mut self.fresh);
        // `W[Node]` contains itself because of `Node`.
        fresh.sort_by_key(|(name, _)| name.ends_with(']'));
        for (name, line) in &fresh {
            if self.structs[name].endless(&mut vec![]) {
                let name = name.replace(MARK, "");
                return err(*line, format!("{name} contains itself, so it would never end: put it inside of an array, such as [{name}], or of a hash"));
            }
        }
        for (name, _) in fresh {
            let ty = self.structs[&name].clone().open();
            self.structs.insert(name, ty);
        }
        if self.ready {
            self.check_bounds()?;
        }
        Ok(self.structs[&*id].clone())
    }
    fn define(&mut self, s: &StructDef, id: &Id) -> Res<Ty> {
        let named = Named(Arc::new((id.clone(), OnceLock::new())));
        self.names.insert(id.0.0.clone(), named.clone());
        let mut fields = vec![];
        for (n, ty) in &s.fields {
            fields.push((Some(n.clone()), self.ty(ty, s.line)?));
        }
        if let Some((_, m)) = self.prog.methods(&s.name, "#").find(|m| m.1.memo) {
            if !s.variants.is_empty() {
                return err(s.line, format!("{} is an enum, so it cannot have '{}', which is memo", s.name, m.name));
            }
            fields.push((Some("(memo)".into()), Ty::Memo));
        }
        let mut variants = vec![];
        for (v, has) in &s.variants {
            let mut fields = vec![];
            for (n, ty) in has {
                fields.push((Some(n.clone()), self.ty(ty, s.line)?));
            }
            variants.push((v.clone(), fields));
        }
        let ty = if variants.is_empty() { Ty::Struct(id.clone(), fields) } else { Ty::Enum(id.clone(), variants) };
        _ = named.0.1.set(ty.clone());
        self.structs.insert(id.0.0.clone(), ty.clone());
        self.fresh.push((id.0.0.clone(), s.line));
        Ok(ty)
    }
    fn full(&self, name: &str, line: u32) -> String {
        self.prog.full(name, line)
    }
    fn ty(&mut self, a: &TypeAst, line: u32) -> Res<Ty> {
        Ok(match a {
            TypeAst::Name(n) => match n.as_str() {
                "Int" => Ty::Int,
                "Float" => Ty::Float,
                "Bool" => Ty::Bool,
                "String" => Ty::Str,
                "Bytes" => Ty::Bytes,
                "Nil" => Ty::Nil,
                "Range" => Ty::Range,
                _ if self.types.contains_key(n) => self.types[n].clone(),
                _ => {
                    let full = self.full(n, line);
                    self.struct_ty(&full, vec![], line)?
                }
            },
            TypeAst::Of(n, args) => {
                let args: Res<Vec<Ty>> = args.iter().map(|t| self.ty(t, line)).collect();
                let args = args?;
                if let Some(t) = args.iter().find(|t| matches!(t, Ty::Nil | Ty::Block(..))) {
                    return err(line, format!("{n}[{t}] is not a type"));
                }
                let full = self.full(n, line);
                self.struct_ty(&full, args, line)?
            }
            TypeAst::Opt(t) => match self.ty(t, line)? {
                t @ (Ty::Opt(_) | Ty::Nil) => return err(line, format!("{t}? is not a type")),
                t => Ty::Opt(Box::new(t)),
            },
            TypeAst::Hash(k, v) => match self.ty(k, line)? {
                k if basic(self.prog, &k, "Key") => match self.ty(v, line)? {
                    Ty::Opt(_) => return err(line, "the values of a hash cannot be optional: leave the key out instead"),
                    v => Ty::Hash(Box::new(k), Box::new(v)),
                },
                k => return err(line, format!("the keys of a hash have to be Int or String, not {k}")),
            },
            TypeAst::Array(t) => Ty::Array(Box::new(self.ty(t, line)?)),
            TypeAst::Block(takes, gives) => {
                let takes: Res<Vec<Ty>> = takes.iter().map(|t| self.ty(t, line)).collect();
                Ty::Block(takes?, Box::new(self.ty(gives, line)?))
            }
            TypeAst::Fn(takes, gives) => {
                let takes: Res<Vec<Ty>> = takes.iter().map(|t| self.ty(t, line)).collect();
                let takes = takes?;
                if takes.contains(&Ty::Nil) {
                    return err(line, "a parameter cannot be Nil");
                }
                Ty::Fn(takes, Box::new(self.ty(gives, line)?))
            }
            TypeAst::Tuple(items) => {
                let mut out = vec![];
                for (n, t) in items {
                    out.push((n.clone(), self.ty(t, line)?));
                }
                Ty::Tuple(out)
            }
        })
    }

    fn params(&mut self, d: &Def) -> Res<Vec<(String, Ty)>> {
        let mut params = vec![];
        if let Some(o) = d.owner.as_ref().filter(|_| !d.on_type) {
            let me = if self.of_interface(d).is_some() {
                self.types[short(o)].clone()
            } else {
                let args = self.prog.structs.get(o).map_or(vec![], |s| s.params.iter().map(|p| self.types[p].clone()).collect());
                self.struct_ty(o, args, d.line)?
            };
            params.push(("self".to_string(), me));
        }
        for (n, ty) in &d.params {
            if params.iter().any(|(p, _)| p == bare(n)) {
                return err(d.line, format!("duplicate parameter '{n}'"));
            }
            params.push((n.clone(), self.ty(ty, d.line)?));
        }
        Ok(params)
    }
    /// The name of the interface that a method belongs to, which stands for the type itself.
    fn of_interface<'d>(&self, d: &'d Def) -> Option<&'d str> {
        d.owner.as_ref().filter(|o| self.prog.interfaces.contains_key(*o)).map(|o| short(o))
    }
    fn is_interface(&self, full: &str) -> bool {
        self.prog.interfaces.contains_key(full) || BASIC.contains(&short(full)) && !self.prog.structs.contains_key(full)
    }
    fn is_var(&self, n: &str, line: u32) -> bool {
        let full = self.full(n, line);
        self.is_interface(&full) || n.len() == 1 && !self.prog.structs.contains_key(&full)
    }
    /// The names in the signature that stand for any type: a capital letter that
    /// is not the name of a type, or an interface.
    fn type_vars(&self, d: &Def) -> Res<Vec<String>> {
        fn names(t: &TypeAst, out: &mut Vec<String>) {
            match t {
                TypeAst::Name(n) => out.push(n.clone()),
                TypeAst::Of(_, args) => args.iter().for_each(|t| names(t, out)),
                TypeAst::Array(t) | TypeAst::Opt(t) => names(t, out),
                TypeAst::Hash(k, v) => [k, v].into_iter().for_each(|t| names(t, out)),
                TypeAst::Tuple(items) => items.iter().for_each(|t| names(&t.1, out)),
                TypeAst::Block(takes, gives) | TypeAst::Fn(takes, gives) => takes.iter().chain([&**gives]).for_each(|t| names(t, out)),
            }
        }
        let known = |n: &String| self.is_var(n, d.line);
        let (mut out, mut ret) = (vec![], vec![]);
        d.params.iter().for_each(|p| names(&p.1, &mut out));
        d.ret.iter().for_each(|t| names(t, &mut ret));
        // In a method that an interface gives, its name is the type that includes it.
        let given = d.from.as_ref().map(|i| short(i));
        out.retain(|n| known(n) && given != Some(n));
        if d.is_default() {
            ret.retain(known);
            return Ok(ret);
        }
        out.extend(d.owner.iter().filter_map(|o| self.prog.structs.get(o)).flat_map(|s| s.params.clone()));
        let me = self.of_interface(d).or(given);
        if let Some(n) = ret.into_iter().find(|n| known(n) && !out.contains(n) && me != Some(n)) {
            return err(d.line, format!("no parameter of '{}' says what {n} is", d.name));
        }
        Ok(out)
    }
    /// The signature that a method of an interface has with some types.
    fn signature(&mut self, d: &Def, types: &Types) -> Res<Sig> {
        let outside = std::mem::replace(&mut self.types, types.clone());
        let params = self.params(d);
        let ret = d.ret.as_ref().map_or(Ok(Ty::Nil), |r| self.ty(r, d.line));
        self.types = outside;
        Ok(Sig { params: params?, ret: ret?, bang_self: d.name.ends_with('!') })
    }
    /// Checks that a type has the methods of an interface, by calling each one.
    /// `at` is the line that asks for it.
    fn satisfies(&mut self, line: u32, ty: &Ty, interface: &str, at: u32) -> Res<()> {
        let prog = self.prog;
        let full = self.full(interface, at);
        if !prog.interfaces.contains_key(&full) {
            let only = match interface {
                "Key" => "Int and String",
                "Record" => "structs that can be JSON",
                _ => "Int, Float and String",
            };
            return if basic(self.prog, ty, interface) { Ok(()) } else { err(line, format!("{ty} cannot be {interface}: only {only} can")) };
        }
        if let Ty::Var(n) = ty {
            if [at, line].iter().any(|l| prog.chain(vec![self.full(n, *l)]).contains(&full)) {
                return Ok(());
            }
        }
        let chain = prog.chain(vec![full]);
        if chain.iter().any(|i| prog.records.contains(i)) && !basic(prog, ty, "Record") {
            return err(line, format!("{ty} cannot be {interface}: only structs that can be JSON can"));
        }
        for (_, m) in chain.iter().flat_map(|i| prog.methods(i, "#")) {
            let mut types: Types = self.type_vars(m)?.into_iter().map(|n| (n.clone(), Ty::Var(n))).collect();
            types.insert(short(m.owner.as_ref().unwrap()).into(), ty.clone());
            let sig = self.signature(m, &types)?;
            let name = |n: &str| Expr { line, kind: Kind::Name(n.into()) };
            let saved = std::mem::replace(&mut self.f, Frame { scopes: vec![HashMap::new()], ..Default::default() });
            self.new_var("value", ty.clone(), VarKind::Local);
            let (mut args, mut block) = (vec![], None);
            for (n, ty) in &sig.params[1..] {
                if let Ty::Block(takes, gives) = ty {
                    self.new_var("(result)", (**gives).clone(), VarKind::Local);
                    let body = if **gives == Ty::Nil { vec![] } else { vec![name("(result)")] };
                    block = Some(Block { params: (0..takes.len()).map(|i| format!("(value {i})")).collect(), body });
                } else {
                    let n = format!("({n})");
                    // One value is enough where any number of them can go.
                    let ty = if n.starts_with("(*") { ty.elem().unwrap() } else { ty.clone() };
                    self.new_var(&n, ty, VarKind::Local);
                    args.push((None, name(&n)));
                }
            }
            let call = Kind::Call { recv: Some(Box::new(name("value"))), name: m.name.clone(), args, block };
            let got = self.expr(&Expr { line, kind: call }, None);
            self.f = saved;
            let why = match got {
                Ok(v) if m.ret.is_none() || v.ty == sig.ret => continue,
                Ok(v) => format!("'{}' has to return {}, and it returns {}", m.name, sig.ret, v.ty),
                Err(e) if e.line != line => return Err(e),
                Err(e) => e.msg,
            };
            let missing = m.body.is_some() && self.type_name(ty, at).is_some() && self.method(ty, at, &m.name).is_none();
            let hint = match field(ty, &m.name) {
                Some(_) if m.body.is_some() => format!(" (its field hides the method of {interface}, so one of them needs another name)"),
                None if missing => format!(" (write include {interface} in {ty} to have it)"),
                _ => String::new(),
            };
            return err(line, format!("{ty} cannot be {interface}: {why}{hint}"));
        }
        for (full, (_, m)) in chain.iter().flat_map(|i| prog.methods(i, ".").map(move |m| (i, m))) {
            let own = ty.id().map(|id| format!("{}.{}", id.base(), m.name)).unwrap_or_default();
            let Some(d) = prog.defs.get(&own) else {
                let hint = if m.body.is_some() && ty.id().is_some() { format!(" (write include {interface} in {ty} to have it)") } else { String::new() };
                return err(line, format!("{ty} cannot be {interface}: {ty} has no 'def self.{}'{hint}", m.name));
            };
            if d.from.as_ref() == Some(full) {
                continue;
            }
            let mut types: Types = self.type_vars(m)?.into_iter().map(|n| (n.clone(), Ty::Var(n))).collect();
            types.insert(short(full).into(), ty.clone());
            let asked = self.signature(m, &types)?;
            let id = ty.id().unwrap();
            let mut types: Types = self.type_vars(d)?.into_iter().map(|n| (n.clone(), Ty::Var(n))).collect();
            types.extend(prog.structs[id.base()].params.iter().cloned().zip(id.args().iter().cloned()));
            types.extend(d.from.iter().map(|i| (short(i).into(), ty.clone())));
            let takes = |s: &Sig| s.params.iter().map(|p| p.1.clone()).collect::<Vec<_>>();
            if d.ret.is_some() || m.ret.is_none() {
                let own = self.signature(d, &types)?;
                if takes(&own) == takes(&asked) && own.ret == asked.ret {
                    continue;
                }
            }
            return err(line, format!("{ty} cannot be {interface}: its 'def self.{}' has other parameters, or does not say that it returns {}", m.name, asked.ret));
        }
        Ok(())
    }
    /// The full name of a type that can have methods.
    fn type_name(&self, ty: &Ty, line: u32) -> Option<String> {
        match ty {
            Ty::Struct(n, _) | Ty::Enum(n, _) => Some(n.base().into()),
            Ty::Var(n) => Some(self.full(n, line)),
            _ => None,
        }
    }
    fn method(&self, ty: &Ty, line: u32, name: &str) -> Option<String> {
        self.prog.method(&self.type_name(ty, line)?, "#", name)
    }
    /// Returns the signature, checking the body first if nobody has yet.
    fn func(&mut self, key: &str, types: &Types, line: u32) -> Res<Sig> {
        let name = version(key, types);
        if let Some(f) = self.funcs.get(&name) {
            return Ok(f.sig.clone());
        }
        let d = &self.prog.defs[key];
        let mut inside = types.clone();
        if let (Some(i), Some(o)) = (&d.from, &d.owner) {
            let args = self.prog.structs[o].params.iter().map(|p| types[p].clone()).collect();
            inside.insert(short(i).into(), self.struct_ty(o, args, d.line)?);
        }
        let outside = std::mem::replace(&mut self.types, inside);
        let saved = std::mem::take(&mut self.f);
        let sig = self.func_body(key, &name, d, line);
        self.f = saved;
        self.types = outside;
        sig.map_err(|mut e| {
            if let Some(at) = d.at.as_ref().filter(|a| (a.lines.0..=a.lines.1).contains(&e.line)) {
                e = Error { line: at.line, msg: format!("{} (in the code of {})", e.msg, at.name), ..e };
            }
            // Those of the functions that called this one say less.
            let made = types.iter().filter(|(n, t)| **t != Ty::Var(n.to_string()) && !e.msg.contains(" (where "));
            let made: Vec<_> = made.collect();
            made.into_iter().for_each(|(n, t)| e.msg += &format!(" (where {n} is {t})"));
            e
        })
    }
    fn func_body(&mut self, key: &str, name: &str, d: &Def, line: u32) -> Res<Sig> {
        let params = self.params(d)?;
        let declared = d.ret.as_ref().map(|r| self.ty(r, d.line)).transpose()?;
        let bang_self = d.owner.is_some() && !d.on_type && d.name.ends_with('!');
        let versions = format!("{key}<");
        if self.in_progress.iter().filter(|k| k.starts_with(&versions)).count() > 20 {
            return err(line, format!("'{}' calls itself with other types without end", d.name));
        }
        if !self.in_progress.insert(name.into()) {
            return match declared {
                Some(ret) => Ok(Sig { params, ret, bang_self }),
                None => err(line, format!("'{}' is recursive, so it needs a return type", d.name)),
            };
        }
        self.f = Frame { scopes: vec![HashMap::new()], ret: declared.clone(), ..Default::default() };
        for (n, ty) in &params {
            let kind = if n == "self" && bang_self { VarKind::Local } else { VarKind::Param };
            let v = self.new_var(if n.starts_with('&') { "(block)" } else { bare(n) }, ty.clone(), kind);
            self.f.block = Some(v).filter(|_| n.starts_with('&'));
        }
        let mut body = self.body(d.body.as_ref().unwrap(), declared.as_ref())?;
        let ret = match declared {
            Some(Ty::Nil) => {
                body = discard(body);
                Ty::Nil
            }
            Some(want) => {
                body = self.coerce(body, &want)?;
                want
            }
            None => self.f.ret.clone().unwrap_or(if body.ty == Ty::Never { Ty::Nil } else { body.ty.clone() }),
        };
        if ret == Ty::Null {
            return err(d.line, format!("'{}' only returns nil, so it needs a return type such as Int?", d.name));
        }
        if body.ty != Ty::Never && body.ty != ret {
            return err(d.line, format!("'{}' returns both {} and {}", d.name, ret, body.ty));
        }
        let moved = matches!(tail(&body), TKind::Local(v) if self.f.vars[*v].kind == VarKind::Local && !bang_self);
        let mut body = if moved { body } else { consume(body) };
        let self_escapes = bang_self && params[0].1.heap();
        // A block can keep what it makes in variables around it.
        if !ret.heap() && !self_escapes && self.f.block.is_none() {
            body = region(body, 0);
        }
        let vars = std::mem::take(&mut self.f.vars);
        let sig = Sig { params, ret, bang_self };
        let open = self.types.values().any(|t| t.unknown(&Types::new()).is_some());
        self.funcs.insert(name.into(), TFunc { def: key.into(), sig: sig.clone(), vars, body, globals: 0, open });
        self.in_progress.remove(name);
        Ok(sig)
    }
    /// Checks a call to a function of the program. Returns the type of its value,
    /// the version that the types of the call need, and its arguments after
    /// `all`. `changes` is the variable that a method modifies, `me` the type
    /// that the method belongs to, and `want` the type that the value should have.
    #[allow(clippy::too_many_arguments)]
    fn call_with(&mut self, line: u32, key: &str, name: &str, me: &Ty, mut all: Vec<TExpr>, changes: Option<Var>, args: &[(Option<String>, Expr)], block: &Option<Block>, want: Option<&Ty>) -> Res<(Ty, String, Vec<TExpr>)> {
        let d = &self.prog.defs[key];
        let vars = self.type_vars(d)?;
        let mut open: Types = vars.iter().map(|n| (n.clone(), Ty::Var(n.clone()))).collect();
        let mut types = Types::new();
        if let Some(i) = self.of_interface(d) {
            open.insert(i.into(), me.clone());
            types.insert(i.into(), me.clone());
        }
        if let Some(i) = &d.from {
            open.insert(short(i).into(), me.clone());
        }
        if let (Some(s), Some(id)) = (d.owner.as_ref().and_then(|o| self.prog.structs.get(o)), me.id()) {
            types.extend(s.params.iter().cloned().zip(id.args().iter().map(|t| t.clone().open())));
        }
        if let (Some(i), Some(o), Ty::Nil) = (&d.from, &d.owner, me) {
            let args = self.prog.structs[o].params.iter().map(|p| Ty::Var(p.clone())).collect();
            open.insert(short(i).into(), self.struct_ty(o, args, line)?);
        }
        let outside = std::mem::replace(&mut self.types, open);
        let params = self.params(d);
        let ret = d.ret.as_ref().filter(|_| d.on_type).map(|r| self.ty(r, d.line));
        self.types = outside;
        let mut params = params?;
        // The methods of core are functions that take their value first.
        let on_core = d.owner.is_none() && !all.is_empty();
        if on_core {
            params[0].1.learn(me, &mut types);
            if params[0].1.unknown(&types).is_some() || params[0].1.with(&types) != *me {
                return self.no_method(line, me, name);
            }
        }
        let mut params = params.split_off(usize::from(on_core || d.owner.is_some() && !d.on_type));
        let wanted = params.pop_if(|p| matches!(p.1, Ty::Block(..)));

        // When the last one is a struct, the names that no parameter has are its fields.
        let is_field = |a: &&(Option<String>, Expr)| a.0.as_ref().is_some_and(|n| !n.starts_with('*') && params.iter().all(|p| p.0 != *n));
        let fields: Vec<_> = args.iter().filter(is_field).cloned().collect();
        let others: Vec<_> = args.iter().filter(|a| !is_field(a)).collect();
        let free = |name: &String| others.len() < params.len() && others.iter().all(|a| a.0.as_ref() != Some(name));
        let made = params.last().filter(|p| !fields.is_empty() && free(&p.0)).map(|p| p.1.with(&types));
        let own = changes.is_some();
        if let Some(ty) = made.filter(|ty| matches!(ty, Ty::Struct(..)) && ty.unknown(&types).is_none()) {
            let others: Vec<_> = others.into_iter().cloned().collect();
            all.extend(self.args(line, name, key, &params[..params.len() - 1], &others, own, &mut types)?);
            let mut known = self.types_in(&ty);
            let new = self.new_struct(line, &ty, &fields, &mut known)?;
            all.push(t(ty, line, new));
        } else {
            all.extend(self.args(line, name, key, &params, args, own, &mut types)?);
        }
        match (wanted, block) {
            (Some((_, Ty::Block(takes, gives))), Some(b)) => {
                let b = self.block(line, name, (&takes, &gives), b, &mut types)?;
                if changes.is_some_and(|v| uses(&b).contains_key(&v)) {
                    return err(line, format!("the block cannot use '{}', because {name} is changing it", self.f.vars[changes.unwrap()].name));
                }
                all.push(b);
            }
            (Some(_), _) => return err(line, format!("{name} needs a block")),
            (None, Some(_)) => return err(line, format!("'{name}' does not take a block")),
            (None, None) => {}
        }
        if let (Some(ret), Some(want)) = (ret.transpose()?, want) {
            let mut more = Types::new();
            ret.learn(want, &mut more);
            more.into_iter().for_each(|(n, ty)| _ = types.entry(n).or_insert(ty));
        }
        if let Some(n) = vars.iter().find(|n| !types.contains_key(*n)) {
            return err(line, format!("nothing in this call to {name} says what {n} is"));
        }
        for n in &vars {
            if self.is_interface(&self.full(n, d.line)) {
                self.satisfies(line, &types[n], n, d.line)?;
            }
        }
        // An interface uses the code of another as it was checked, where its name is this one.
        let other = self.of_interface(d).filter(|i| matches!(me, Ty::Var(n) if n != i)).map(String::from);
        types.extend(other.iter().map(|i| (i.clone(), Ty::Var(i.clone()))));
        let sig = if d.body.is_none() { self.signature(d, &types)? } else { self.func(key, &types, line)? };
        let ret = other.map_or(sig.ret.clone(), |i| sig.ret.with(&Types::from([(i, me.clone())])));
        Ok((ret, version(key, &types), all))
    }
    fn want_with(&mut self, e: &Expr, ty: &Ty, types: &mut Types) -> Res<TExpr> {
        if ty.unknown(types).is_none() {
            return self.want(e, &ty.with(types));
        }
        let v = self.expr(e, None)?;
        if v.ty == Ty::Null {
            return err(e.line, "nil needs a type here");
        }
        if v.ty == Ty::Nil {
            return err(e.line, "this expression has no value");
        }
        ty.learn(&v.ty, types);
        self.coerce(v, &ty.with(types))
    }
    /// The code of a block becomes a function that shares the variables around it.
    fn block(&mut self, line: u32, name: &str, (takes, gives): (&[Ty], &Ty), b: &Block, types: &mut Types) -> Res<TExpr> {
        if b.params.len() > takes.len() {
            return err(line, format!("the block of '{name}' takes {} values, and it only gets {}", b.params.len(), takes.len()));
        }
        if let Some(n) = takes.iter().find_map(|t| t.unknown(types)) {
            return err(line, format!("nothing before the block of {name} says what {n} is"));
        }
        let takes: Vec<Ty> = takes.iter().map(|t| t.with(types)).collect();
        // It may run many times.
        self.forget_assigned(&b.body);
        let known = self.f.known.clone();
        let base = self.f.vars.len();
        let spawns = self.f.spawns.take();
        let in_block = std::mem::replace(&mut self.f.in_block, true);
        self.f.scopes.push(HashMap::new());
        let params = b.params.iter().zip(&takes).map(|(n, ty)| self.new_var(n, ty.clone(), VarKind::Param)).collect();
        let want = Some(gives.with(types)).filter(|_| gives.unknown(types).is_none());
        let body = self.turn(want.clone(), false, |c| c.statements(&b.body, want.as_ref()));
        self.f.scopes.pop();
        self.f.in_block = in_block;
        self.f.spawns = spawns;
        self.f.known = known;

        let mut body = body?;
        let want = match (want, &body.ty) {
            (Some(want), _) => want,
            (None, Ty::Null) => return err(body.line, "nil needs a type here"),
            (None, ty) => {
                gives.learn(if *ty == Ty::Never { &Ty::Nil } else { ty }, types);
                gives.with(types)
            }
        };
        if want == Ty::Nil {
            body = discard(body);
        } else {
            body = consume(self.coerce(body, &want)?);
        }
        let body = region_if_plain(body, base);
        Ok(t(Ty::Block(takes, Box::new(want)), line, TKind::Block(Box::new(BlockFn { base, params, body }))))
    }
    /// A function that is a value. Like a task, it cannot change what is around it.
    fn lambda(&mut self, line: u32, params: &[(String, Option<TypeAst>)], body: &Body, expected: Option<&Ty>) -> Res<TExpr> {
        let expected = match expected.map(without_nil) {
            Some(Ty::Fn(takes, gives)) => Some((takes.clone(), (**gives).clone())),
            _ => None,
        };
        if let Some((takes, _)) = expected.as_ref().filter(|e| e.0.len() != params.len()) {
            return err(line, format!("this function has to take {} values, and it takes {}", takes.len(), params.len()));
        }
        let mut takes = vec![];
        for (i, (name, ty)) in params.iter().enumerate() {
            takes.push(match (ty, &expected) {
                (Some(ty), _) => self.ty(ty, line)?,
                (None, Some((takes, _))) => takes[i].clone().open(),
                _ => return err(line, format!("parameter '{name}' needs a type, for example {name}: Int")),
            });
        }
        let base = self.f.vars.len();
        let known = self.f.known.clone();
        let outside = (std::mem::replace(&mut self.f.in_block, true), self.f.lambda.replace(base));
        let mut vars = vec![];
        let mut want = expected.map(|e| e.1.open());
        let task = self.task(|c| {
            for ((name, _), ty) in params.iter().zip(&takes) {
                if c.f.scopes.last().unwrap().contains_key(name) {
                    return err(line, format!("duplicate parameter '{name}'"));
                }
                vars.push(c.new_var(name, ty.clone(), VarKind::Param));
            }
            let body = c.turn(want.clone(), false, |c| c.statements(body, want.as_ref()))?;
            if body.ty == Ty::Null && want.is_none() {
                return err(body.line, "nil needs a type here");
            }
            let gives = want.get_or_insert_with(|| if body.ty == Ty::Never { Ty::Nil } else { body.ty.clone() });
            Ok(if *gives == Ty::Nil { discard(body) } else { consume(c.coerce(body, gives)?) })
        });
        (self.f.in_block, self.f.lambda) = outside;
        self.f.known = known;
        let task = task?;
        let given = task.captures.iter().map(|v| t(self.f.vars[*v].ty.clone(), line, TKind::Local(*v))).map(consume).collect();
        let lambda = Lambda { params: vars, body: task.body, captures: task.captures, given };
        Ok(t(Ty::Fn(takes, Box::new(want.unwrap())), line, TKind::Lambda(Box::new(lambda))))
    }
    fn yields(&mut self, line: u32, args: &[(Option<String>, Expr)]) -> Res<TExpr> {
        let Some(v) = self.f.block else {
            return err(line, "yield needs a function with a block, for example def twice(&block: Int -> String)");
        };
        if self.f.task_base.is_some_and(|b| v < b) {
            return err(line, "a task cannot use the block of its function, because blocks can change variables");
        }
        let Ty::Block(takes, gives) = self.f.vars[v].ty.clone() else { unreachable!() };
        if args.len() != takes.len() || args.iter().any(|a| a.0.is_some()) {
            return err(line, format!("this block takes {} values without names, found {}", takes.len(), args.len()));
        }
        let mut values = vec![];
        for ((_, e), ty) in args.iter().zip(&takes) {
            values.push(self.want(e, ty)?);
        }
        Ok(t(*gives, line, TKind::Yield(v, detach_all(values))))
    }

    fn new_var(&mut self, name: &str, ty: Ty, kind: VarKind) -> Var {
        let id = self.f.vars.len();
        self.f.vars.push(VarInfo { name: name.into(), ty, kind });
        self.f.scopes.last_mut().unwrap().insert(name.into(), id);
        id
    }
    fn lookup(&mut self, name: &str) -> Option<Var> {
        let v = self.f.scopes.iter().rev().find_map(|s| s.get(name).copied())?;
        if self.f.task_base.is_some_and(|b| v < b) && !self.f.captures.contains(&v) {
            self.f.captures.push(v);
        }
        Some(v)
    }
    fn local(&self, v: Var, line: u32) -> TExpr {
        let e = t(self.f.vars[v].ty.clone(), line, TKind::Local(v));
        if self.f.known.contains(&v) { unwrap(e) } else { e }
    }
    /// Marks the optional variables that are not nil when `cond` is `yes`.
    fn learn(&mut self, cond: &Expr, yes: bool) {
        self.learn_from(cond, yes);
        self.forget_assigned([cond]);
    }
    fn learn_from(&mut self, cond: &Expr, yes: bool) {
        match &cond.kind {
            Kind::Name(n) if yes => {
                if let Some(v) = self.lookup(n).filter(|v| matches!(self.f.vars[*v].ty, Ty::Opt(_))) {
                    self.f.known.insert(v);
                } else {
                    self.learn_path(cond);
                }
            }
            Kind::Call { .. } | Kind::Index(..) if yes => self.learn_path(cond),
            Kind::Not(e) => self.learn_from(e, !yes),
            Kind::Bin(op, a, b) => match (*op, &a.kind, &b.kind) {
                ("==" | "!=", _, Kind::Nil) => self.learn_from(a, yes == (*op == "!=")),
                ("==" | "!=", Kind::Nil, _) => self.learn_from(b, yes == (*op == "!=")),
                ("&&", ..) if yes => {
                    self.learn_from(a, true);
                    self.learn_from(b, true);
                }
                ("||", ..) if !yes => {
                    self.learn_from(a, false);
                    self.learn_from(b, false);
                }
                _ => {}
            },
            _ => {}
        }
    }
    fn learn_path(&mut self, e: &Expr) {
        let mut roots = vec![];
        if let Some(path) = self.path(e, &mut roots) {
            let next = Var::MAX - 2 * self.f.paths.len();
            let id = self.f.paths.entry(path).or_insert((next, roots)).0;
            self.f.known.extend([id, here(id)]);
        }
    }
    /// A text that is the same for the same variable, fields and indexes. It can be that of a method
    /// too, until `stays` knows the types.
    fn path(&mut self, e: &Expr, roots: &mut Vec<Var>) -> Option<String> {
        let own = |c: &mut Self, name: &str, roots: &mut Vec<Var>| {
            let me = c.lookup("self")?;
            roots.push(me);
            Some(format!("{me}.{name}"))
        };
        match &e.kind {
            Kind::Name(n) => match self.lookup(n) {
                Some(v) => {
                    roots.push(v);
                    Some(v.to_string())
                }
                None => own(self, n, roots),
            },
            Kind::Call { recv, name, args, block: None } if args.is_empty() && !name.ends_with('!') => match recv {
                Some(r) => Some(format!("{}.{name}", self.path(r, roots)?)),
                None => own(self, name, roots),
            },
            Kind::Index(a, i) => Some(format!("{}[{}]", self.path(a, roots)?, self.path(i, roots)?)),
            Kind::Int(n) => Some(format!("#{n}")),
            Kind::Str(parts) => match &parts[..] {
                [StrPart::Lit(s)] => Some(format!("{s:?}")),
                _ => None,
            },
            _ => None,
        }
    }
    /// What changes a variable may change what was known about its fields.
    fn forget_paths(&mut self, name: &str) {
        if let (Some(v), false) = (self.lookup(name), self.f.paths.is_empty()) {
            for (id, roots) in self.f.paths.values() {
                if roots.contains(&v) {
                    self.f.known.remove(id);
                }
            }
        }
    }
    /// Code that repeats cannot rely on variables that it assigns to later.
    fn forget_assigned<'e>(&mut self, body: impl IntoIterator<Item = &'e Expr>) {
        let mut names = vec![];
        body.into_iter().for_each(|e| assigned(e, &mut names));
        for n in names {
            self.forget_paths(n.trim_start_matches('.'));
            if let Some(v) = self.lookup(&n) {
                self.f.known.remove(&v);
            }
        }
    }
    /// A Bool, or an optional that counts as true when it has a value.
    /// Asking for nil again is fine, so `e`, which gives `v`, is an optional here if it was declared as one.
    fn maybe(&mut self, e: &Expr, v: TExpr) -> Res<TExpr> {
        let var = if let Kind::Name(n) = &e.kind { self.lookup(n) } else { None };
        let id = var.or_else(|| self.path(e, &mut vec![]).and_then(|p| self.f.paths.get(&p)).map(|p| p.0));
        let Some(id) = id.filter(|id| !matches!(v.ty, Ty::Opt(_)) && self.f.known.contains(id)) else { return Ok(v) };
        let known = self.f.known.clone();
        self.f.known.remove(&id);
        let v = self.asked(e, None);
        self.f.known = known;
        v
    }
    fn cond(&mut self, e: &Expr) -> Res<TExpr> {
        if let Kind::Bin(op @ ("&&" | "||"), a, b) = &e.kind {
            let a2 = self.cond(a)?;
            return self.logic(e.line, op, a, a2, b);
        }
        let mut v = self.asked(e, None)?;
        if v.ty != Ty::Bool {
            v = self.maybe(e, v)?;
        }
        match &v.ty {
            Ty::Opt(t) if **t == Ty::Bool => err(e.line, "this Bool? can be nil or false, so compare it with nil"),
            Ty::Opt(_) => Ok(has_value(v)),
            _ => self.coerce(v, &Ty::Bool),
        }
    }
    fn logic(&mut self, line: u32, op: &str, a: &Expr, a2: TExpr, b: &Expr) -> Res<TExpr> {
        let before = self.f.known.clone();
        self.learn(a, op == "&&");
        let b = self.cond(b)?;
        self.f.known = &self.f.known & &before;
        let konst = t(Ty::Bool, line, TKind::Bool(op == "||"));
        let (yes, no) = if op == "&&" { (b, konst) } else { (konst, b) };
        Ok(t(Ty::Bool, line, TKind::If(bx(a2), bx(yes), bx(no))))
    }
    /// Raises an error with both values if it is a comparison.
    fn assert(&mut self, line: u32, e: &Expr) -> Res<TExpr> {
        let raise = |text: Vec<TStr>| t(Ty::Never, line, TKind::Raise(bx(t(Ty::Str, line, TKind::Str(text)))));
        let lit = |s: &str| TStr::Lit(s.into());
        if let Kind::Bin(op @ ("==" | "!=" | "<" | "<=" | ">" | ">="), a, b) = &e.kind {
            let test = self.binary(line, op, a, b)?;
            if let TKind::Bin(_, a, b) = test.kind {
                let ((first, a), (second, b)) = (self.keep(*a), self.keep(*b));
                let show = |v: &TExpr| {
                    let mark = lit(if v.ty == Ty::Str { "\"" } else { "" });
                    vec![mark.clone(), TStr::Code(v.clone()), mark]
                };
                let text = if *op == "==" {
                    [vec![lit("expected ")], show(&b), vec![lit(", found ")], show(&a)].concat()
                } else {
                    [show(&a), vec![lit(&format!(" {op} "))], show(&b), vec![lit(" is false")]].concat()
                };
                let test = t(Ty::Bool, line, TKind::Bin(op, bx(a), bx(b)));
                let check = t(Ty::Nil, line, TKind::If(bx(test), bx(t(Ty::Nil, line, TKind::Nil)), bx(raise(text))));
                return Ok(after(vec![first, second], check));
            }
        }
        // Like an `if`, so that optionals are known to have a value from here.
        let why = Expr { line, kind: Kind::Str(vec![StrPart::Lit("the condition is false".into())]) };
        let raise = Kind::Call { recv: None, name: "raise".into(), args: vec![(None, why)], block: None };
        let failed = Expr { line, kind: Kind::Not(Box::new(e.clone())) };
        self.expr(&Expr { line, kind: Kind::If(Box::new(failed), vec![Expr { line, kind: raise }], None) }, None)
    }
    /// Makes `e` safe to evaluate more than once. The first part of the result
    /// has to run before.
    fn reuse(&mut self, e: TExpr) -> (TExpr, TExpr) {
        fn simple(e: &TExpr) -> bool {
            match &e.kind {
                TKind::Local(_) | TKind::Int(_) => true,
                TKind::Field(a, _) => simple(a),
                TKind::Index(a, i) => simple(a) && simple(i),
                _ => false,
            }
        }
        let line = e.line;
        if simple(&e) {
            return (t(Ty::Nil, line, TKind::Nil), e);
        }
        self.keep(e)
    }
    fn keep(&mut self, e: TExpr) -> (TExpr, TExpr) {
        let line = e.line;
        let tmp = self.new_var("(value)", e.ty.clone(), VarKind::Local);
        let ty = e.ty.clone();
        (t(Ty::Nil, line, TKind::Let(tmp, bx(consume(e)))), t(ty, line, TKind::Local(tmp)))
    }
    fn not_nil(&mut self, ty: &Ty, from: &Expr, line: u32) -> Res<()> {
        if !matches!(ty, Ty::Opt(_)) {
            return Ok(());
        }
        let asked = self.path(from, &mut vec![]).and_then(|p| self.f.paths.get(&p)).is_some_and(|p| self.f.known.contains(&p.0) && !self.f.known.contains(&here(p.0)));
        match &from.kind {
            Kind::Name(n) | Kind::Call { name: n, .. } if asked && self.asked(from, None).is_ok_and(|v| has_memo(&v)) => {
                err(line, format!("this {ty} may be nil: '{n}' runs again in each task, so check it with 'if' here too, or store it in a variable before"))
            }
            Kind::Name(n) if self.lookup(n).is_some() => err(line, format!("this {ty} may be nil: use it inside of 'if {n}', or give another value with '{n} || ...'")),
            Kind::Name(n) | Kind::Call { name: n, .. } if self.path(from, &mut vec![]).is_some_and(|p| self.f.paths.contains_key(&p)) && self.is_method(from) => {
                err(line, format!("this {ty} may be nil: '{n}' is a method, which can give something else the second time, so store it in a variable and check it with 'if'"))
            }
            _ => err(line, format!("this {ty} may be nil: store it in a variable and check it with 'if', or give another value with '||'")),
        }
    }
    fn is_method(&mut self, e: &Expr) -> bool {
        self.asked(e, None).is_ok_and(|v| !stays(&v))
    }
    /// `value&.name`, which is nil when the value is.
    fn safe(&mut self, line: u32, value: &Expr, call: &Expr) -> Res<TExpr> {
        let v = self.asked(value, None)?;
        let v = self.maybe(value, v)?;
        if !matches!(v.ty, Ty::Opt(_)) {
            return err(line, format!("this {} is never nil: use . instead of &.", v.ty));
        }
        let Kind::Call { name, args, block, .. } = &call.kind else { unreachable!() };
        let own = if let Kind::Name(n) = &value.kind { self.lookup(n) } else { None };
        self.f.scopes.push(HashMap::new());
        let (first, var) = match own {
            Some(var) => (t(Ty::Nil, line, TKind::Nil), var),
            None => {
                let ty = v.ty.clone();
                let var = self.new_var(MAYBE, ty, VarKind::Local);
                (t(Ty::Nil, line, TKind::Let(var, bx(consume(v)))), var)
            }
        };
        self.f.scopes.last_mut().unwrap().insert(MAYBE.into(), var);
        let before = self.f.known.clone();
        self.f.known.insert(var);
        let recv = if own.is_some() { value } else { &Expr { line, kind: Kind::Name(MAYBE.into()) } };
        let some = if name.ends_with('!') && own.is_none() {
            self.call_unchanging(line, recv, name, args, block, None)
        } else {
            self.call(line, Some(recv), name, args, block, None)
        };
        self.f.known = &self.f.known & &before;
        self.f.scopes.pop();
        let test = has_value(t(self.f.vars[var].ty.clone(), line, TKind::Local(var)));
        let e = self.join(line, test, some?, t(Ty::Null, line, TKind::Empty), None)?;
        Ok(t(e.ty.clone(), line, TKind::Seq(vec![first, e])))
    }
    /// A method with ! on a value that is not in a variable, as post.comments.create!(...). What it
    /// changes would be lost, so it has to change nothing. `wrong` is why it is not in a variable.
    fn call_unchanging(&mut self, line: u32, recv: &Expr, name: &str, args: &[(Option<String>, Expr)], block: &Option<Block>, wrong: Option<Error>) -> Res<TExpr> {
        let v = self.expr(recv, None)?;
        // As what is in a hash, which has an error of its own.
        if matches!(v.ty, Ty::Opt(_)) && wrong.is_some() && stays(&v) {
            return Err(wrong.unwrap());
        }
        self.not_nil(&v.ty, recv, line)?;
        let lost = wrong.filter(|_| stays(&v)).unwrap_or(Error { line, msg: format!("{name} changes a value: store it in a variable first"), incomplete: false });
        let ty = v.ty.clone();
        let Some(key) = self.method(&ty, line, name) else {
            return if name == "push!" || name == "pop!" || name == "delete!" { Err(lost) } else { self.no_method(line, &ty, name) };
        };
        self.f.scopes.push(HashMap::new());
        let root = self.new_var(MAYBE, ty.clone(), VarKind::Local);
        self.f.scopes.pop();
        let (ret, key, args) = self.call_with(line, &key, name, &ty, vec![], Some(root), args, block, None)?;
        if self.changes_self(&key, &mut BTreeSet::new()) {
            return Err(lost);
        }
        let first = t(Ty::Nil, line, TKind::Let(root, bx(consume(v))));
        let call = t(ret.clone(), line, TKind::CallBang(key, Place { root, steps: vec![], ty, memos: vec![] }, args));
        Ok(t(ret, line, TKind::Seq(vec![first, call])))
    }
    fn changes_self(&self, key: &str, seen: &mut BTreeSet<String>) -> bool {
        // One that is still being checked may do it.
        let Some(f) = self.funcs.get(key) else { return true };
        let mut calls = vec![];
        let mut found = false;
        scan(&f.body, &mut |x| match &x.kind {
            TKind::CallBang(to, p, _) if p.root == 0 => calls.push(to.clone()),
            TKind::Set(p, _) | TKind::Push(p, _) | TKind::Pop(p) | TKind::HashSet(p, ..) | TKind::HashDelete(p, _) => found |= p.root == 0,
            _ => {}
        });
        found || calls.into_iter().any(|to| seen.insert(to.clone()) && self.changes_self(&to, seen))
    }
    fn check_writable(&self, v: Var, line: u32) -> Res<()> {
        let info = &self.f.vars[v];
        if self.f.lambda.is_some_and(|b| v < b) {
            return err(line, format!("this function has its own copy of '{}', so it cannot modify it", info.name));
        }
        if self.f.task_base.is_some_and(|b| v < b) {
            return err(line, format!("'{}' is shared with other tasks here, so it cannot be modified", info.name));
        }
        if info.kind == VarKind::Param {
            return match info.name.as_str() {
                "self" => err(line, "only methods ending in '!' can modify self"),
                n => err(line, format!("'{n}' is a parameter, and parameters are read-only")),
            };
        }
        Ok(())
    }

    fn body(&mut self, body: &Body, expected: Option<&Ty>) -> Res<TExpr> {
        self.f.scopes.push(HashMap::new());
        let r = self.statements(body, expected);
        self.f.scopes.pop();
        r
    }
    fn statements(&mut self, body: &Body, expected: Option<&Ty>) -> Res<TExpr> {
        let mut out = vec![];
        for (i, e) in body.iter().enumerate() {
            let last = i == body.len() - 1;
            out.push(self.expr(e, if last { expected } else { None })?);
        }
        Ok(match out.len() {
            0 => t(Ty::Nil, 0, TKind::Nil),
            1 => out.pop().unwrap(),
            _ => {
                let l = out.last().unwrap();
                t(l.ty.clone(), l.line, TKind::Seq(out))
            }
        })
    }

    fn coerce(&self, e: TExpr, want: &Ty) -> Res<TExpr> {
        if e.ty == *want || e.ty == Ty::Never {
            return Ok(e);
        }
        if let Ty::Opt(inner) = want {
            if e.ty == Ty::Null {
                let line = e.line;
                let empty = t(want.clone(), line, TKind::Empty);
                // Whatever ran before the final nil still has to run.
                return Ok(if e.kind == TKind::Empty { empty } else { t(want.clone(), line, TKind::Seq(vec![e, empty])) });
            }
            if let Ok(v) = self.coerce(e.clone(), inner) {
                return Ok(t(want.clone(), v.line, TKind::Some(bx(v))));
            }
        }
        if let (TKind::Int(n), Ty::Float) = (&e.kind, want) {
            return Ok(t(Ty::Float, e.line, TKind::Float(*n as f64)));
        }
        err(e.line, format!("expected {want}, found {}", e.ty))
    }
    fn want(&mut self, e: &Expr, ty: &Ty) -> Res<TExpr> {
        let v = self.expr(e, Some(ty))?;
        self.coerce(v, ty)
    }
    /// A value that will be stored somewhere: copies arrays that are in use.
    fn owned(&mut self, e: &Expr, ty: Option<&Ty>) -> Res<TExpr> {
        let v = match ty {
            Some(ty) => self.want(e, ty)?,
            None => self.expr(e, None)?,
        };
        if v.ty == Ty::Nil && self.types.values().any(|t| *t == Ty::Nil) {
            // Functions keep a T without knowing that in this call it is nothing.
            return Ok(v);
        }
        if v.ty == Ty::Null {
            return err(e.line, "nil needs a type here, for example x: Int? = nil");
        }
        if v.ty.no_value() {
            let case = matches!(&e.kind, Kind::Case(_, _, None));
            return err(e.line, if case { "this case needs an else, because its value is used" } else { "this expression has no value" });
        }
        Ok(consume(v))
    }

    fn place(&mut self, e: &Expr) -> Res<Place> {
        match &e.kind {
            Kind::Name(n) => {
                if let Some(root) = self.lookup(n) {
                    self.check_writable(root, e.line)?;
                    return Ok(match &self.f.vars[root].ty {
                        Ty::Opt(t) if self.f.known.contains(&root) => Place { root, steps: vec![Step::Field(1)], ty: (**t).clone(), memos: vec![] },
                        ty => Place { root, steps: vec![], ty: ty.clone(), memos: vec![] },
                    });
                }
                if let Some(s) = self.lookup("self") {
                    if let Some((off, ty)) = field(&self.f.vars[s].ty, n) {
                        self.check_writable(s, e.line)?;
                        let memos = number(&self.f.vars[s].ty).map(|at| (0, at)).into_iter().collect();
                        return Ok(Place { root: s, steps: vec![Step::Field(off)], ty, memos });
                    }
                }
                err(e.line, format!("unknown variable '{n}'{}", near(n, self.visible(e.line))))
            }
            Kind::Call { recv: Some(r), name, args, block: None } if args.is_empty() => {
                let mut p = self.place(r)?;
                self.not_nil(&p.ty, r, e.line)?;
                let Some((off, ty)) = field(&p.ty, name) else {
                    return err(e.line, format!("{} has no field '{name}'{}", p.ty, near(name, methods(self.prog, &p.ty))));
                };
                p.memos.extend(number(&p.ty).map(|at| (p.steps.len(), at)));
                p.steps.push(Step::Field(off));
                p.ty = ty;
                Ok(p)
            }
            Kind::Index(a, i) => {
                let mut p = self.place(a)?;
                if let Ty::Hash(..) = p.ty {
                    return err(e.line, "a value inside a hash cannot be modified in place: change a copy and store it again");
                }
                let Ty::Array(elem) = p.ty.clone() else { return err(e.line, format!("cannot index {}", p.ty)) };
                let i = self.want(i, &Ty::Int)?;
                p.steps.push(Step::Index(i, e.line, elem.slots()));
                p.ty = elem.open();
                Ok(p)
            }
            Kind::Const(n) => err(e.line, format!("{n} is not a variable: a constant gets its value once, outside of the functions")),
            _ => err(e.line, "only variables, fields and array elements can be modified"),
        }
    }

    /// `target += other`, and the same with the rest of `UPDATES`.
    fn update(&mut self, target: &Expr, op: &str, other: &Expr) -> Res<TExpr> {
        let line = target.line;
        let e = |kind| Expr { line, kind };
        let (mut now, mut first) = (Box::new(target.clone()), vec![]);
        self.once(&mut now, &mut first)?;
        let op = match op {
            "||=" => {
                let v = self.asked(&now, None)?;
                let none = match self.maybe(&now, v)?.ty {
                    Ty::Opt(_) => Kind::Bin("==", now.clone(), Box::new(e(Kind::Nil))),
                    Ty::Bool => Kind::Not(now.clone()),
                    ty => return err(line, format!("this is never nil, so ||= does nothing: its type is {ty}")),
                };
                let store = e(Kind::Assign(now, Box::new(other.clone())));
                first.push(self.expr(&e(Kind::If(Box::new(e(none)), vec![store], None)), None)?);
                return Ok(after(first, t(Ty::Nil, line, TKind::Nil)));
            }
            "+=" => "+",
            "-=" => "-",
            "*=" => "*",
            "/=" => "/",
            _ => "%",
        };
        let sum = e(Kind::Bin(op, now.clone(), Box::new(other.clone())));
        let set = self.expr(&e(Kind::Assign(now, Box::new(sum))), None)?;
        Ok(after(first, set))
    }
    /// Stores the positions of `xs[next!].total` that do more than read a variable, to run them once.
    fn once(&mut self, target: &mut Expr, first: &mut Vec<TExpr>) -> Res<()> {
        match &mut target.kind {
            Kind::Call { recv: Some(r), .. } => self.once(r, first),
            Kind::Index(a, i) => {
                self.once(a, first)?;
                let plain = match &i.kind {
                    Kind::Int(_) => true,
                    Kind::Name(n) => self.lookup(n).is_some(),
                    Kind::Str(parts) => parts.iter().all(|p| matches!(p, StrPart::Lit(_))),
                    _ => false,
                };
                if !plain {
                    let v = self.owned(i, None)?;
                    let name = format!("(at {})", self.f.vars.len());
                    let id = self.new_var(&name, v.ty.clone(), VarKind::Local);
                    first.push(t(Ty::Nil, i.line, TKind::Let(id, bx(v))));
                    i.kind = Kind::Name(name);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn assign(&mut self, target: &Expr, value: &Expr) -> Res<TExpr> {
        let line = target.line;
        if let Kind::Name(n) = &target.kind {
            if self.lookup(n).is_none() {
                if let Some(s) = self.lookup("self") {
                    if field(&self.f.vars[s].ty, n).is_some() {
                        return err(line, format!("write self.{n} = ... to change the field"));
                    }
                }
                let v = self.owned(value, None)?;
                let id = self.new_var(n, v.ty.clone(), VarKind::Local);
                return Ok(t(Ty::Nil, line, TKind::Let(id, bx(v))));
            }
        }
        // The console may rebind a variable to a value of another type.
        if let (Kind::Name(n), true) = (&target.kind, self.f.console && self.f.scopes.len() == 1) {
            let old = self.lookup(n).unwrap();
            let v = self.owned(value, Some(&self.f.vars[old].ty.clone())).or_else(|_| self.owned(value, None))?;
            if v.ty != self.f.vars[old].ty {
                let id = self.new_var(n, v.ty.clone(), VarKind::Local);
                return Ok(t(Ty::Nil, line, TKind::Let(id, bx(v))));
            }
        }
        if let Kind::Index(a, i) = &target.kind {
            let p = self.place(a)?;
            if let Ty::Hash(k, v) = p.ty.clone() {
                let (k, v) = (self.want(i, &k)?, self.owned(value, Some(&v))?);
                return Ok(t(Ty::Nil, line, TKind::HashSet(p, bx(k), bx(v))));
            }
        }
        let mut p = self.place(target)?;
        if let Kind::Name(_) = &target.kind {
            if self.f.known.contains(&p.root) && p.steps == [Step::Field(1)] {
                p = Place { root: p.root, steps: vec![], ty: self.f.vars[p.root].ty.clone(), memos: vec![] };
            }
        }
        let v = self.owned(value, Some(&p.ty))?;
        if p.steps.is_empty() {
            self.f.known.remove(&p.root);
            if has(&p.ty, &v) {
                self.f.known.insert(p.root);
            }
        }
        Ok(t(Ty::Nil, line, TKind::Set(p, bx(v))))
    }

    /// Without the optional if a condition around says that this has a value. `asked` is for what asks about nil, which can ask again.
    fn expr(&mut self, e: &Expr, expected: Option<&Ty>) -> Res<TExpr> {
        let v = self.asked(e, expected)?;
        if matches!(v.ty, Ty::Opt(_)) && !self.f.paths.is_empty() {
            let known = self.path(e, &mut vec![]).and_then(|p| self.f.paths.get(&p)).map(|p| p.0).filter(|id| self.f.known.contains(id));
            if known.is_some_and(|id| stays(&v) && (self.f.known.contains(&here(id)) || !has_memo(&v))) {
                return Ok(unwrap(v));
            }
        }
        Ok(v)
    }
    fn asked(&mut self, e: &Expr, expected: Option<&Ty>) -> Res<TExpr> {
        let v = self.value(e, expected)?;
        match &e.kind {
            Kind::Assign(_, value) if matches!(value.kind, Kind::Bin(op, ..) if UPDATES.contains(&op)) => {}
            Kind::Assign(a, _) => {
                root(a).into_iter().for_each(|n| self.forget_paths(n));
                match &v.kind {
                    TKind::Set(p, v) if !p.steps.is_empty() && has(&p.ty, v) => self.learn_path(a),
                    TKind::HashSet(_, _, v) if v.ty != Ty::Bool => self.learn_path(a),
                    _ => {}
                }
            }
            Kind::Destructure(names, _) => names.iter().for_each(|n| self.forget_paths(n)),
            Kind::Name(n) if n.ends_with('!') => self.forget_paths("self"),
            Kind::Call { recv, name, .. } if name.ends_with('!') => {
                recv.as_deref().map_or(Some("self"), root).into_iter().for_each(|n| self.forget_paths(n));
            }
            _ => {}
        }
        Ok(v)
    }
    fn value(&mut self, e: &Expr, expected: Option<&Ty>) -> Res<TExpr> {
        let line = e.line;
        let ok = |ty, kind| Ok(t(ty, line, kind));
        match &e.kind {
            Kind::Int(n) => ok(Ty::Int, TKind::Int(*n)),
            Kind::Float(n) => ok(Ty::Float, TKind::Float(*n)),
            Kind::Bool(b) => ok(Ty::Bool, TKind::Bool(*b)),
            Kind::Name(n) if n == GIVEN || n == MISSING => ok(Ty::Bool, TKind::Bool(n == GIVEN)),
            Kind::Nil => ok(Ty::Null, TKind::Empty),
            Kind::Str(parts) => {
                let mut out = vec![];
                for p in parts {
                    match p {
                        StrPart::Lit(s) if s.is_empty() => {}
                        StrPart::Lit(s) => out.push(TStr::Lit(s.clone())),
                        StrPart::Code(e) => {
                            let v = self.expr(e, None)?;
                            if v.ty.no_value() {
                                return err(line, "this interpolation has no value");
                            }
                            out.push(TStr::Code(v))
                        }
                    }
                }
                ok(Ty::Str, TKind::Str(out))
            }
            Kind::Name(n) => {
                if let Some(v) = self.lookup(n) {
                    return Ok(self.local(v, line));
                }
                self.call(line, None, n, &[], &None, expected)
            }
            Kind::Const(n) if self.prog.constant(n, line).is_some() => {
                let prog = self.prog;
                let v = self.expr(&prog.constant(n, line).unwrap().value, expected)?;
                Ok(TExpr { line, ..v })
            }
            Kind::Const(n) if is_constant(short(n)) && n.len() > 1 && !self.prog.structs.contains_key(&self.full(n, line)) => err(line, format!("unknown constant {n}{}", constant(self.prog, n, line))),
            Kind::Const(n) | Kind::Generic(n, _) => err(line, format!("{n} is a type; use {n}.new(...) to create a value")),
            Kind::Array(items) => {
                let mut elem = match expected.map(without_nil) {
                    Some(a @ Ty::Array(_)) => a.elem(),
                    _ => None,
                };
                let mut out = vec![];
                for i in items {
                    let v = self.owned(i, elem.as_ref())?;
                    elem.get_or_insert(v.ty.clone());
                    out.push(v);
                }
                match elem {
                    Some(t) => ok(Ty::Array(Box::new(t)), TKind::Array(out)),
                    None => err(line, "an empty array needs a type, for example names: [String] = []"),
                }
            }
            Kind::Tuple(items) => {
                let mut tys = vec![];
                let mut out = vec![];
                for (i, (n, e)) in items.iter().enumerate() {
                    let want = match expected.map(without_nil) {
                        Some(Ty::Tuple(t)) if t.len() == items.len() => Some(t[i].1.clone()),
                        _ => None,
                    };
                    let v = self.owned(e, want.as_ref())?;
                    tys.push((n.clone(), v.ty.clone()));
                    out.push(v);
                }
                ok(Ty::Tuple(tys), TKind::Group(out))
            }
            Kind::Hash(pairs) => {
                let mut types = match expected.map(without_nil) {
                    Some(Ty::Hash(k, v)) => Some(((**k).clone(), (**v).clone().open())),
                    _ => None,
                };
                let mut out = vec![];
                for (k, v) in pairs {
                    let k = self.owned(k, types.as_ref().map(|t| &t.0))?;
                    if !basic(self.prog, &k.ty, "Key") {
                        return err(line, format!("the keys of a hash have to be Int or String, not {}", k.ty));
                    }
                    let v = self.owned(v, types.as_ref().map(|t| &t.1))?;
                    if let Ty::Opt(_) = v.ty {
                        return err(line, "the values of a hash cannot be optional: leave the key out instead");
                    }
                    types.get_or_insert((k.ty.clone(), v.ty.clone()));
                    out.push((k, v));
                }
                match types {
                    Some((k, v)) => ok(Ty::Hash(Box::new(k), Box::new(v)), TKind::Hash(out)),
                    None => err(line, "an empty hash needs a type, for example ages: {String => Int} = {}"),
                }
            }
            Kind::Range(a, b, inclusive) => {
                let (a, b) = (self.want(a, &Ty::Int)?, self.want(b, &Ty::Int)?);
                ok(Ty::Range, TKind::Range(bx(a), bx(b), *inclusive))
            }
            Kind::Index(a, i) => {
                let from = a;
                let a = self.expr(a, None)?;
                if let (Ty::Array(_) | Ty::Str | Ty::Bytes, Some(range)) = (&a.ty, self.slice(i)?) {
                    let ty = a.ty.clone();
                    let args = detach_all([vec![a], range].concat());
                    let kind = match ty {
                        Ty::Str => TKind::Native("rt_n_slice", args),
                        Ty::Bytes => TKind::Native("rt_n_bytes_slice", args),
                        _ => TKind::NewArray("rt_array_slice", args),
                    };
                    return ok(ty, kind);
                }
                match a.ty.clone() {
                    Ty::Str => {
                        let i = self.want(i, &Ty::Int)?;
                        ok(Ty::Str, TKind::Native("rt_n_char_at", vec![a, i]))
                    }
                    Ty::Array(elem) => {
                        let i = self.want(i, &Ty::Int)?;
                        ok(*elem, TKind::Index(bx(a), bx(i)))
                    }
                    Ty::Bytes => {
                        let i = self.want(i, &Ty::Int)?;
                        ok(Ty::Int, TKind::Index(bx(a), bx(i)))
                    }
                    Ty::Hash(k, v) => {
                        let i = self.want(i, &k)?;
                        ok(Ty::Opt(v), TKind::HashGet(bx(a), bx(i)))
                    }
                    Ty::Tuple(items) => {
                        let Kind::Int(i) = i.kind else { return err(line, "a tuple index must be a literal number") };
                        let Some((_, ty)) = usize::try_from(i).ok().and_then(|i| items.get(i)) else {
                            return err(line, format!("tuple index {i} out of bounds for {}", a.ty));
                        };
                        let off = items[..i as usize].iter().map(|t| t.1.slots()).sum();
                        ok(ty.clone(), TKind::Field(bx(a), off))
                    }
                    other => {
                        self.not_nil(&other, from, line)?;
                        err(line, format!("cannot index {other}"))
                    }
                }
            }
            Kind::Safe(value, call) => self.safe(line, value, call),
            Kind::Neg(a) => {
                let a = self.expr(a, expected)?;
                match a.ty {
                    Ty::Int | Ty::Float => ok(a.ty.clone(), TKind::Neg(bx(a))),
                    _ => err(line, format!("cannot negate {}", a.ty)),
                }
            }
            Kind::Not(a) => {
                let a = self.cond(a)?;
                ok(Ty::Bool, TKind::Not(bx(a)))
            }
            Kind::Bin(op @ ("&&" | "||"), a, b) if decided(a).is_some() => match decided(a) {
                Some(yes) if yes == (*op == "&&") => self.expr(b, expected),
                yes => ok(Ty::Bool, TKind::Bool(yes == Some(true))),
            },
            Kind::Bin(op, a, b) => self.binary(line, op, a, b),
            // In a macro only one of them is there, and the other can be wrong for this type.
            Kind::If(c, a, b) if decided(c).is_some() => match b {
                _ if decided(c) == Some(true) => self.body(a, expected),
                Some(b) => self.body(b, expected),
                None if matches!(expected, Some(Ty::Opt(_))) => ok(Ty::Null, TKind::Empty),
                None => ok(Ty::Nil, TKind::Nil),
            },
            // `if x = value`, whose x is only for this `if` when there was no other.
            Kind::If(c, a, b) if matches!(c.kind, Kind::Assign(..)) => {
                let Kind::Assign(name, _) = &c.kind else { unreachable!() };
                self.f.scopes.push(HashMap::new());
                let first = self.asked(c, None)?;
                let ty = self.asked(name, None)?.ty;
                if !matches!(ty, Ty::Opt(_)) {
                    return err(line, format!("this {ty} is never nil, so there is nothing to ask: to compare, write =="));
                }
                let rest = self.expr(&Expr { line, kind: Kind::If(name.clone(), a.clone(), b.clone()) }, expected)?;
                // The console keeps the variables whose name anybody can write.
                self.f.scopes.pop().unwrap().values().for_each(|v| self.f.vars[*v].name.insert(0, '('));
                ok(rest.ty.clone(), TKind::Seq(vec![first, rest]))
            }
            Kind::If(c, a, b) => {
                let test = c;
                let c = self.cond(test)?;
                let before = self.f.known.clone();
                self.learn(test, true);
                let a = self.body(a, expected)?;
                let after = std::mem::replace(&mut self.f.known, before);
                self.learn(test, false);
                let b = match (b, expected) {
                    (Some(b), _) => self.body(b, expected)?,
                    (None, Some(Ty::Opt(_))) => t(Ty::Null, line, TKind::Empty),
                    (None, _) => t(Ty::Nil, line, TKind::Nil),
                };
                if b.ty == Ty::Never {
                    self.f.known = after;
                } else if a.ty != Ty::Never {
                    self.f.known = &self.f.known & &after;
                }
                self.join(line, c, a, b, expected)
            }
            Kind::Case(subject, arms, other) => self.case(line, subject, arms, other.as_ref(), expected),
            Kind::Rescue(body, name, other) => {
                let base = self.f.vars.len();
                let before = self.f.known.clone();
                let a = self.body(body, expected)?;
                let after = std::mem::replace(&mut self.f.known, before);
                self.forget_assigned(body);
                self.f.scopes.push(HashMap::new());
                let vars = [self.new_var(name, Ty::Str, VarKind::Param), self.new_var("(line)", Ty::Int, VarKind::Param)];
                let outer = self.f.rescued.replace(vars);
                let b = self.statements(other, expected);
                self.f.rescued = outer;
                self.f.scopes.pop();
                let b = b?;
                if b.ty == Ty::Never {
                    self.f.known = after;
                } else if a.ty != Ty::Never {
                    self.f.known = &self.f.known & &after;
                }
                // The branches have to agree like those of an `if`.
                let both = self.join(line, t(Ty::Bool, line, TKind::Bool(true)), a, b, expected)?;
                let TKind::If(_, a, b) = both.kind else { unreachable!() };
                let keep = effects(&a, base).1.into_iter().collect();
                ok(both.ty, TKind::Rescue(a, vars, b, keep))
            }
            Kind::While(c, body) => {
                let base = self.f.vars.len();
                self.forget_assigned(body.iter().chain([&**c]));
                let known = self.f.known.clone();
                let test = c;
                let c = self.cond(test)?;
                self.learn(test, true);
                let body = discard(self.turn(Some(Ty::Nil), true, |c| c.body(body, None))?);
                self.f.known = known;
                let keep = survivors(&[&c, &body], base);
                ok(Ty::Nil, TKind::While(bx(region(c, base)), bx(region(body, base)), keep))
            }
            Kind::Declare(n, ty, v) => {
                let ty = self.ty(ty, line)?;
                let v = self.owned(v, Some(&ty))?;
                if !self.f.console && self.f.scopes.last().unwrap().contains_key(n) {
                    return err(line, format!("'{n}' already exists"));
                }
                let id = self.new_var(n, ty, VarKind::Local);
                ok(Ty::Nil, TKind::Let(id, bx(v)))
            }
            Kind::Assign(a, b) => match &b.kind {
                Kind::Bin(op, _, other) if UPDATES.contains(op) => self.update(a, op, other),
                _ => self.assign(a, b),
            },
            Kind::Destructure(names, v) => {
                let v = self.owned(v, None)?;
                let Ty::Tuple(items) = v.ty.clone() else {
                    return err(line, format!("only tuples can be unpacked, this is {}", v.ty));
                };
                if items.len() != names.len() {
                    return err(line, format!("{} has {} values, but there are {} variables", v.ty, items.len(), names.len()));
                }
                let tmp = self.new_var("(tuple)", v.ty.clone(), VarKind::Local);
                let mut out = vec![t(Ty::Nil, line, TKind::Let(tmp, bx(v)))];
                let mut off = 0;
                for (n, (_, ty)) in names.iter().zip(items) {
                    let part = t(ty.clone(), line, TKind::Field(bx(self.local(tmp, line)), off));
                    off += ty.slots();
                    let kind = if let Some(root) = self.lookup(n) {
                        self.check_writable(root, line)?;
                        self.f.known.remove(&root);
                        let place = Place { root, steps: vec![], ty: self.f.vars[root].ty.clone(), memos: vec![] };
                        TKind::Set(place.clone(), bx(self.coerce(part, &place.ty)?))
                    } else {
                        TKind::Let(self.new_var(n, ty, VarKind::Local), bx(part))
                    };
                    out.push(t(Ty::Nil, line, kind));
                }
                ok(Ty::Nil, TKind::Seq(out))
            }
            Kind::Return(v) => {
                if self.f.in_block {
                    return err(line, "a block cannot return from the function it is in: use next to end the block with a value");
                }
                if self.f.task_base.is_some() {
                    return err(line, "a task cannot return from the function that started it");
                }
                let v = match (v, self.f.ret.clone()) {
                    (None, _) => t(Ty::Nil, line, TKind::Nil),
                    (Some(v), Some(Ty::Nil)) => match self.expr(v, None)? {
                        v if v.ty.no_value() => self.coerce(v, &Ty::Nil)?,
                        _ => return err(line, "nothing takes the value of this return, so write it without one"),
                    },
                    (Some(v), Some(ret)) => self.owned(v, Some(&ret))?,
                    (Some(v), None) => self.owned(v, None)?,
                };
                match &self.f.ret {
                    None => self.f.ret = Some(v.ty.clone()),
                    Some(r) if *r != v.ty => return err(line, format!("expected {r}, found {}", v.ty)),
                    _ => {}
                }
                ok(Ty::Never, TKind::Return(bx(v)))
            }
            Kind::Next(v) => {
                let Some(turn) = self.f.turns.last() else {
                    return err(line, "next only works inside a loop or a block");
                };
                let v = match (v, turn.want.clone()) {
                    (None, _) => t(Ty::Nil, line, TKind::Nil),
                    (Some(v), Some(Ty::Nil)) => discard(self.expr(v, None)?),
                    (Some(v), want) => self.owned(v, want.as_ref())?,
                };
                let ty = v.ty.clone();
                let turn = self.f.turns.last_mut().unwrap();
                turn.used = true;
                let want = turn.want.get_or_insert(ty).clone();
                ok(Ty::Never, TKind::Next(bx(self.coerce(v, &want)?)))
            }
            Kind::Break => match self.f.turns.last() {
                Some(Turn { exit: true, .. }) => ok(Ty::Never, TKind::Break),
                _ => err(line, "break only works inside of while and each"),
            },
            Kind::Spawn(body) => {
                if self.f.spawns.is_none() {
                    return err(line, "spawn only works directly inside a parallel block");
                }
                let task = self.task(|c| {
                    let v = c.expr(body, None)?;
                    Ok(consume(v))
                })?;
                let ty = task.body.ty.clone();
                let out = self.f.vars.len();
                self.f.vars.push(VarInfo { name: "(task)".into(), ty: ty.clone(), kind: VarKind::Local });
                self.f.spawns.as_mut().unwrap().push((out, task));
                ok(ty, TKind::Local(out))
            }
            Kind::Parallel(body) => self.parallel(line, body),
            Kind::Lambda(params, body) => self.lambda(line, params, body, expected),
            Kind::Call { recv, name, args, block } => self.call(line, recv.as_deref(), name, args, block, expected),
        }
    }

    /// An `if` whose branches agree on a type, or have no value.
    fn join(&self, line: u32, c: TExpr, mut a: TExpr, mut b: TExpr, expected: Option<&Ty>) -> Res<TExpr> {
        let want = match (expected, &a.ty, &b.ty) {
            (Some(want @ Ty::Opt(_)), ..) => Some(want.clone()),
            (_, Ty::Null, t) | (_, t, Ty::Null) if !t.no_value() => Some(optional(t.clone())),
            _ => None,
        };
        if let Some((want, Ok(x), Ok(y))) = want.map(|w| (w.clone(), self.coerce(a.clone(), &w), self.coerce(b.clone(), &w))) {
            let ty = if x.ty == Ty::Never && y.ty == Ty::Never { Ty::Never } else { want };
            return Ok(t(ty, line, TKind::If(bx(c), bx(x), bx(y))));
        }
        let ty = if a.ty == Ty::Never {
            b.ty.clone()
        } else if b.ty == Ty::Never || a.ty == b.ty {
            a.ty.clone()
        } else if let Ok(b2) = self.coerce(b.clone(), &a.ty) {
            b = b2;
            a.ty.clone()
        } else if let Ok(a2) = self.coerce(a.clone(), &b.ty) {
            a = a2;
            b.ty.clone()
        } else {
            a = discard(a);
            b = discard(b);
            Ty::Nil
        };
        Ok(t(ty, line, TKind::If(bx(c), bx(a), bx(b))))
    }

    fn case(&mut self, line: u32, subject: &Expr, arms: &[Arm], other: Option<&Body>, expected: Option<&Ty>) -> Res<TExpr> {
        let name = subject;
        let mut subject = self.asked(subject, None)?;
        if arms.iter().any(|a| a.patterns.iter().any(is_nil)) {
            subject = self.maybe(name, subject)?;
        }
        let ty = subject.ty.clone();
        let inner = without_nil(&ty).clone();
        if !matches!(inner, Ty::Enum(..) | Ty::Int | Ty::Float | Ty::Str | Ty::Bool) && inner == ty {
            return err(line, format!("case does not work with {ty}"));
        }
        let (first, value) = if matches!(inner, Ty::Enum(..)) || inner.has_array() {
            self.reuse(subject)
        } else {
            // A pattern can run code that changes the subject.
            self.keep(subject)
        };
        let mut missing: Vec<String> = match &inner {
            Ty::Enum(_, variants) => variants.iter().map(|v| v.0.clone()).collect(),
            Ty::Bool => vec!["true".into(), "false".into()],
            _ => vec!["other values".into()],
        };
        if inner != ty {
            missing.insert(0, "nil".into());
        }
        let values: Vec<_> = arms.iter().flat_map(|a| &a.patterns).filter_map(|p| if let Pattern::Value(e) = p { Some(e) } else { None }).collect();
        self.forget_assigned(values.iter().copied());
        let before = self.f.known.clone();
        let mut after: Option<BTreeSet<Var>> = None;
        let mut seen = vec![];
        let mut checked = vec![];
        for arm in arms {
            self.f.known = before.clone();
            self.f.scopes.push(HashMap::new());
            let (mut tests, mut fields) = (vec![], vec![]);
            for p in &arm.patterns {
                tests.push(self.pattern(p, &value, arm.patterns.len() == 1, &mut seen, &mut missing, &mut fields)?);
            }
            if inner != ty && !arm.patterns.iter().any(is_nil) {
                self.learn_name(name, &values);
            }
            let body = self.statements(&arm.body, expected)?;
            self.f.scopes.pop();
            let test = tests.into_iter().reduce(|a, b| {
                t(Ty::Bool, line, TKind::If(bx(a), bx(t(Ty::Bool, line, TKind::Bool(true))), bx(b)))
            });
            let ty = body.ty.clone();
            let mut items: Vec<_> = fields
                .into_iter()
                .map(|(id, v)| t(Ty::Nil, line, TKind::Let(id, bx(detach(v, [&body])))))
                .collect();
            let body = if items.is_empty() {
                body
            } else {
                items.push(body);
                t(ty, line, TKind::Seq(items))
            };
            self.merge_known(&mut after, &body);
            checked.push((test.unwrap(), body));
        }
        let must_cover = inner != ty || matches!(inner, Ty::Enum(..));
        let mut result = match other {
            Some(b) => {
                self.f.known = before;
                if inner != ty && arms.iter().flat_map(|a| &a.patterns).any(is_nil) {
                    self.learn_name(name, &values);
                }
                let b = self.body(b, expected)?;
                self.merge_known(&mut after, &b);
                b
            }
            None if missing.is_empty() => checked.pop().unwrap().1,
            None if must_cover => return err(line, format!("this case does not cover {}", missing.join(", "))),
            None if expected.is_some_and(|t| !t.no_value()) => return err(line, "this case needs an else, because its value is used"),
            None => {
                self.f.known = before;
                let nothing = t(Ty::Nil, line, TKind::Nil);
                self.merge_known(&mut after, &nothing);
                nothing
            }
        };
        self.f.known = after.unwrap_or_default();
        for (test, body) in checked.into_iter().rev() {
            result = self.join(line, test, body, result, expected)?;
        }
        Ok(t(result.ty.clone(), line, TKind::Seq(vec![first, result])))
    }
    /// The subject of a `case` is not nil here, unless a pattern assigns to it.
    fn learn_name(&mut self, subject: &Expr, patterns: &[&Expr]) {
        if let Kind::Name(_) = subject.kind {
            self.learn(subject, true);
            self.forget_assigned(patterns.iter().copied());
        }
    }
    /// Does `value` match? Also collects the variables that the pattern names.
    fn pattern<'p>(
        &mut self,
        p: &'p Pattern,
        value: &TExpr,
        alone: bool,
        seen: &mut Vec<&'p Kind>,
        missing: &mut Vec<String>,
        fields: &mut Vec<(Var, TExpr)>,
    ) -> Res<TExpr> {
        let optional = matches!(value.ty, Ty::Opt(_));
        let inner = unwrap(value.clone());
        let ty = inner.ty.clone();
        let (line, test) = match p {
            Pattern::Value(e) => {
                let line = e.line;
                if matches!(e.kind, Kind::Int(_) | Kind::Bool(_) | Kind::Str(_) | Kind::Nil) {
                    if seen.contains(&&e.kind) {
                        return err(line, "this value is already covered");
                    }
                    seen.push(&e.kind);
                }
                if e.kind == Kind::Nil {
                    if !optional {
                        return err(line, format!("this is never nil: its type is {ty}"));
                    }
                    missing.retain(|m| m != "nil");
                    return Ok(t(Ty::Bool, line, TKind::Not(bx(has_value(value.clone())))));
                }
                let compare = |op, a, b| t(Ty::Bool, line, TKind::Bin(op, bx(a), bx(b)));
                let test = match (&ty, &e.kind) {
                    (Ty::Enum(name, _), _) => return err(line, format!("expected a variant of {name}")),
                    (Ty::Int | Ty::Float, Kind::Range(a, b, inclusive)) => {
                        let (a, b) = (self.want(a, &ty)?, self.want(b, &ty)?);
                        let below = compare(if *inclusive { "<=" } else { "<" }, inner.clone(), b);
                        let no = t(Ty::Bool, line, TKind::Bool(false));
                        t(Ty::Bool, line, TKind::If(bx(compare(">=", inner, a)), bx(below), bx(no)))
                    }
                    (Ty::Int | Ty::Float | Ty::Str | Ty::Bool, _) => {
                        if let Kind::Bool(b) = e.kind {
                            missing.retain(|m| *m != b.to_string());
                        }
                        compare("==", inner, self.want(e, &ty)?)
                    }
                    _ => return err(line, format!("cannot compare {ty} in a 'when'")),
                };
                (line, test)
            }
            // Without parentheses, only the type says if it is a variant or a constant.
            Pattern::Variant { line, name, fields: None } if matches!(ty, Ty::Int | Ty::Float | Ty::Str | Ty::Bool) && self.prog.constant(name, *line).is_some() => {
                let c = self.want(&Expr { line: *line, kind: Kind::Const(name.clone()) }, &ty)?;
                (*line, t(Ty::Bool, *line, TKind::Bin("==", bx(inner), bx(c))))
            }
            Pattern::Variant { line, name, fields: names } => {
                let line = *line;
                let Ty::Enum(_, variants) = &ty else { return err(line, format!("{ty} has no variant '{name}'")) };
                let Some(tag) = variants.iter().position(|v| v.0 == *name) else {
                    return err(line, format!("{ty} has no variant '{name}'"));
                };
                if !missing.contains(name) {
                    return err(line, format!("'{name}' is already covered"));
                }
                missing.retain(|m| m != name);
                if let Some(names) = names {
                    let has = &variants[tag].1;
                    if names.len() != has.len() {
                        return err(line, format!("'{name}' has {} fields, but there are {} variables", has.len(), names.len()));
                    }
                    let places = &payload(variants).1[tag];
                    let mut at = 0;
                    for (n, (_, ty)) in names.iter().zip(has) {
                        let slots = places[at..at + ty.slots()].to_vec();
                        at += ty.slots();
                        if n == "_" {
                            continue;
                        }
                        if !alone {
                            return err(line, "a 'when' with several variants cannot name their fields");
                        }
                        if self.f.scopes.last().unwrap().contains_key(n) {
                            return err(line, format!("'{n}' is used twice"));
                        }
                        let id = self.new_var(n, ty.clone(), VarKind::Param);
                        fields.push((id, t(ty.clone(), line, TKind::Slots(bx(inner.clone()), slots))));
                    }
                }
                let tag_is = t(Ty::Int, line, TKind::Field(bx(inner), 0));
                (line, t(Ty::Bool, line, TKind::Bin("==", bx(tag_is), bx(t(Ty::Int, line, TKind::Int(tag as i64))))))
            }
        };
        if !optional {
            return Ok(test);
        }
        let no = t(Ty::Bool, line, TKind::Bool(false));
        Ok(t(Ty::Bool, line, TKind::If(bx(has_value(value.clone())), bx(test), bx(no))))
    }
    /// What is known after several branches is what all that finish agree on.
    fn merge_known(&self, all: &mut Option<BTreeSet<Var>>, branch: &TExpr) {
        if branch.ty != Ty::Never {
            *all = Some(all.as_ref().map_or(self.f.known.clone(), |a| a & &self.f.known));
        }
    }

    fn parallel(&mut self, line: u32, body: &Body) -> Res<TExpr> {
        let saved = self.f.spawns.replace(vec![]);
        let mut result = t(Ty::Nil, line, TKind::Nil);
        for (i, e) in body.iter().enumerate() {
            let last = i == body.len() - 1;
            let plain = match &e.kind {
                Kind::Spawn(_) => true,
                Kind::Tuple(items) => last && items.iter().all(|i| matches!(i.1.kind, Kind::Spawn(_))),
                Kind::Array(items) => last && items.iter().all(|i| matches!(i.kind, Kind::Spawn(_))),
                _ => false,
            };
            if !plain {
                return err(e.line, "for now, a parallel block can only contain spawns, ending in a tuple or array of them");
            }
            result = self.expr(e, None)?;
        }
        strip_copies(&mut result);
        let tasks = std::mem::replace(&mut self.f.spawns, saved).unwrap();
        Ok(t(result.ty.clone(), line, TKind::Parallel(tasks, bx(result))))
    }

    /// Checks the body of a loop or a block, which `next` can end.
    fn turn(&mut self, want: Option<Ty>, exit: bool, f: impl FnOnce(&mut Self) -> Res<TExpr>) -> Res<TExpr> {
        self.f.turns.push(Turn { want, used: false, exit });
        let body = f(self);
        let turn = self.f.turns.pop().unwrap();
        let body = body?;
        let Some(want) = turn.want.filter(|_| turn.used) else { return Ok(body) };
        let line = body.line;
        let body = if want == Ty::Nil { discard(body) } else { consume(self.coerce(body, &want)?) };
        Ok(t(want, line, TKind::Turn(bx(body))))
    }
    /// Checks code that will run on another core.
    fn task(&mut self, f: impl FnOnce(&mut Self) -> Res<TExpr>) -> Res<Task> {
        let base = self.f.vars.len();
        let saved = (self.f.task_base.replace(base), std::mem::take(&mut self.f.captures), self.f.spawns.take());
        let turns = std::mem::take(&mut self.f.turns);
        let before = self.f.known.clone();
        self.f.known.retain(|id| *id < Var::MAX / 2 || id % 2 == 1);
        self.f.scopes.push(HashMap::new());
        let body = f(self);
        self.f.scopes.pop();
        self.f.known = &self.f.known & &before;
        let captures = std::mem::replace(&mut self.f.captures, saved.1);
        self.f.task_base = saved.0;
        self.f.spawns = saved.2;
        self.f.turns = turns;
        for v in &captures {
            // An enclosing task has to capture the variable too.
            if self.f.task_base.is_some_and(|b| *v < b) && !self.f.captures.contains(v) {
                self.f.captures.push(*v);
            }
        }
        Ok(Task { captures, param: None, body: region_if_plain(body?, base) })
    }

    /// The first and last position of an index that is a range, and whether it
    /// includes the last.
    fn slice(&mut self, i: &Expr) -> Res<Option<Vec<TExpr>>> {
        let Kind::Range(from, to, inclusive) = &i.kind else { return Ok(None) };
        let (from, to) = (self.want(from, &Ty::Int)?, self.want(to, &Ty::Int)?);
        Ok(Some(vec![from, to, t(Ty::Bool, i.line, TKind::Bool(*inclusive))]))
    }
    fn binary(&mut self, line: u32, op: &'static str, a: &Expr, b: &Expr) -> Res<TExpr> {
        let sources = (a, b);
        if op == "&&" {
            let a2 = self.cond(a)?;
            return self.logic(line, op, a, a2, b);
        }
        if op == "||" {
            let mut a2 = self.asked(a, None)?;
            if a2.ty != Ty::Bool {
                a2 = self.maybe(a, a2)?;
            }
            let Ty::Opt(inner) = a2.ty.clone() else {
                if a2.ty != Ty::Never && self.coerce(a2.clone(), &Ty::Bool).is_err() {
                    return err(line, format!("this {} is never nil, so || does nothing", a2.ty));
                }
                let a2 = self.coerce(a2, &Ty::Bool)?;
                return self.logic(line, op, a, a2, b);
            };
            let (first, value) = self.reuse(a2);
            let before = self.f.known.clone();
            let b = self.expr(b, Some(&inner))?;
            self.f.known = &self.f.known & &before;
            let whole = matches!(b.ty, Ty::Opt(_));
            let ty = if whole { value.ty.clone() } else { *inner };
            let b = self.coerce(b, &ty)?;
            let yes = if whole { value.clone() } else { unwrap(value.clone()) };
            let e = t(ty.clone(), line, TKind::If(bx(has_value(value)), bx(yes), bx(b)));
            return Ok(t(ty, line, TKind::Seq(vec![first, e])));
        }
        if let ("==" | "!=", Kind::Nil, other) | ("==" | "!=", other, Kind::Nil) = (op, &a.kind, &b.kind) {
            let other = Expr { line, kind: other.clone() };
            let v = self.asked(&other, None)?;
            let v = self.maybe(&other, v)?;
            if !matches!(v.ty, Ty::Opt(_)) {
                return err(line, format!("this is never nil: its type is {}", v.ty));
            }
            let v = has_value(v);
            return Ok(if op == "!=" { v } else { t(Ty::Bool, line, TKind::Not(bx(v))) });
        }
        let mut a = self.expr(a, None)?;
        let equal = matches!(op, "==" | "!=");
        let like = Some(a.ty.clone()).filter(|_| equal);
        let mut b = self.expr(b, like.as_ref())?;
        if a.ty == Ty::Int && b.ty == Ty::Float {
            a = to_float(a);
        } else if a.ty == Ty::Float && b.ty == Ty::Int {
            b = to_float(b);
        }
        if let Some(ty) = [&a.ty, &b.ty].into_iter().find(|ty| equal && ty.has_fn(&mut vec![])) {
            return err(line, format!("{ty} cannot be compared, because functions cannot"));
        }
        if equal && !a.ty.no_value() {
            // An optional can be compared with a value that is there.
            if let Ok(same) = self.coerce(b.clone(), &a.ty) {
                b = same;
            } else if let Ok(same) = self.coerce(a.clone(), &b.ty) {
                a = same;
            }
            if a.ty == b.ty && !a.ty.no_value() {
                return Ok(t(Ty::Bool, line, TKind::Bin(op, bx(detach(a, [&b])), bx(b))));
            }
        }
        self.not_nil(&a.ty, sources.0, line)?;
        self.not_nil(&b.ty, sources.1, line)?;
        if let ("*", Ty::Str, Ty::Int) = (op, &a.ty, &b.ty) {
            return Ok(t(Ty::Str, line, TKind::Native("rt_n_repeat", vec![a, b])));
        }
        if let ("+", Ty::Array(_), true) = (op, &a.ty, a.ty == b.ty) {
            let ty = a.ty.clone();
            return Ok(t(ty, line, TKind::NewArray("rt_array_concat", detach_all(vec![a, b]))));
        }
        let compares = matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=");
        let fine = a.ty == b.ty
            && match a.ty {
                Ty::Int | Ty::Float => true,
                Ty::Str => compares || op == "+",
                Ty::Bytes => op == "+",
                _ => compares && basic(self.prog, &a.ty, "Comparable"),
            };
        if !fine {
            return err(line, format!("cannot use '{op}' with {} and {}{}", a.ty, b.ty, hints::operator(op, &a.ty, &b.ty)));
        }
        let ty = if compares { Ty::Bool } else { a.ty.clone() };
        Ok(t(ty, line, TKind::Bin(op, bx(a), bx(b))))
    }

    /// Among any number of values, those that are not of the type of an enum
    /// become the variant that has just one field of their type, and nil the one
    /// without fields.
    fn wrap(&mut self, v: TExpr, want: &Ty) -> Res<TExpr> {
        let Ty::Enum(_, variants) = want else { return Ok(consume(self.coerce(v, want)?)) };
        if v.ty == *want || v.ty == Ty::Never {
            return Ok(consume(v));
        }
        let line = v.line;
        let none = variants.iter().position(|x| x.1.is_empty()).map(|tag| t(want.clone(), line, TKind::Variant(tag, vec![])));
        if let (Ty::Null, Some(none)) = (&v.ty, &none) {
            return Ok(none.clone());
        }
        if let (Ty::Opt(_), Some(none)) = (&v.ty, none) {
            let (first, value) = self.reuse(v);
            let some = self.wrap(unwrap(value.clone()), want)?;
            let e = t(want.clone(), line, TKind::If(bx(has_value(value)), bx(some), bx(none)));
            return Ok(t(want.clone(), line, TKind::Seq(vec![first, e])));
        }
        match variants.iter().position(|x| matches!(&x.1[..], [(_, ty)] if *ty == v.ty)) {
            Some(tag) => Ok(t(want.clone(), line, TKind::Variant(tag, vec![consume(v)]))),
            None => {
                let text = variants.iter().any(|x| matches!(&x.1[..], [(_, Ty::Str)])) && matches!(v.ty, Ty::Enum(..) | Ty::Struct(..));
                err(line, format!("{want} cannot be made from {}{}", v.ty, if text { ": .to_json gives its text" } else { "" }))
            }
        }
    }
    /// One of the values that a parameter such as `*names: String` takes.
    fn rest(&mut self, e: &Expr, elem: &Ty, types: &mut Types) -> Res<TExpr> {
        if elem.unknown(types).is_some() {
            return Ok(consume(self.want_with(e, elem, types)?));
        }
        let elem = elem.with(types);
        let v = self.expr(e, Some(&elem))?;
        self.wrap(v, &elem)
    }
    fn new_struct(&mut self, line: u32, ty: &Ty, args: &[(Option<String>, Expr)], types: &mut Types) -> Res<TKind> {
        let Ty::Struct(n, fields) = ty else { unreachable!() };
        let memo = number(ty).map(|_| t(Ty::Memo, line, TKind::NewMemo));
        let fields: Vec<_> = own_fields(fields).iter().map(|(n, t)| (n.clone().unwrap(), t.clone())).collect();
        let mut args = self.args(line, &format!("{}.new", n.base()), n.base(), &fields, args, true, types)?;
        args.extend(memo);
        Ok(TKind::Group(args))
    }
    /// `of` is where the default values of the parameters are.
    #[allow(clippy::too_many_arguments)]
    fn args(&mut self, line: u32, what: &str, of: &str, params: &[(String, Ty)], args: &[(Option<String>, Expr)], own: bool, types: &mut Types) -> Res<Vec<TExpr>> {
        // With `**names: String` at the end, that parameter takes all the names, as in Ruby. If one
        // could go to another, a column called `condition` would be SQL.
        if let Some(((rest, ty), first)) = params.split_last().filter(|p| p.0 .0.starts_with("**")) {
            let is_rest = |n: &str| n != "*";
            let (others, own_args): (Vec<_>, Vec<_>) = args.iter().cloned().partition(|a| a.0.as_deref().is_some_and(is_rest));
            let named = |p: &&(String, Ty)| others.iter().any(|a| a.0.as_ref() == Some(&p.0)) && !self.prog.defs.contains_key(&default_key(of, &p.0));
            if let Some((name, _)) = first.iter().skip(own_args.len()).find(named) {
                return err(line, format!("'{name}' of {what} goes without its name, because {rest} takes all the names"));
            }
            let mut out = self.args(line, what, of, first, &own_args, own, types)?;
            if let Some((_, e)) = others.iter().find(|a| a.0.as_deref() == Some("**")) {
                if others.len() > 1 {
                    return err(line, format!("{what} takes either {rest} or separate values"));
                }
                let v = self.want_with(e, ty, types)?;
                out.push(if own { consume(v) } else { v });
                return Ok(out);
            }
            let Ty::Hash(_, elem) = ty else { unreachable!() };
            let mut items: Vec<(TExpr, TExpr)> = vec![];
            for (i, (name, e)) in others.iter().enumerate() {
                let name = name.clone().unwrap();
                if others[..i].iter().any(|o| o.0.as_ref() == Some(&name)) {
                    return err(line, format!("'{name}' is given twice"));
                }
                let v = self.rest(e, elem, types)?;
                items.push((t(Ty::Str, line, TKind::Str(vec![TStr::Lit(name)])), v));
            }
            out.push(t(ty.with(types), line, TKind::Hash(items)));
            return Ok(out);
        }
        // With `*names: String` at the end, that parameter takes the rest.
        if let Some(((rest, ty), first)) = params.split_last().filter(|p| p.0 .0.starts_with('*')) {
            let is_rest = |i: usize, name: Option<&str>| name == Some("*") || name.is_none() && i >= first.len();
            let (others, own_args): (Vec<_>, Vec<_>) = args.iter().cloned().enumerate().partition(|(i, a)| is_rest(*i, a.0.as_deref()));
            let own_args: Vec<_> = own_args.into_iter().map(|a| a.1).collect();
            let mut out = self.args(line, what, of, first, &own_args, own, types)?;
            let whole = others.iter().find(|(_, a)| a.0.is_some());
            out.push(match (whole, &others[..]) {
                (Some(_), [(_, (_, e))]) => {
                    let v = self.want_with(e, ty, types)?;
                    if own { consume(v) } else { v }
                }
                (Some(_), _) => return err(line, format!("{what} takes either {rest} or separate values")),
                (None, _) => {
                    let elem = ty.elem().unwrap();
                    let mut items = vec![];
                    for (_, (_, e)) in &others {
                        items.push(self.rest(e, &elem, types)?);
                    }
                    t(ty.with(types), line, TKind::Array(items))
                }
            });
            return Ok(out);
        }
        let mut out: Vec<Option<TExpr>> = vec![None; params.len()];
        for (i, (name, e)) in args.iter().enumerate() {
            let at = match name {
                Some(n) => params.iter().position(|p| p.0 == *n),
                None => (i < params.len()).then_some(i),
            };
            let Some(at) = at else {
                return match name {
                    Some(n) => err(line, format!("{what} has no parameter '{n}'{}", near(n, params.iter().map(|p| p.0.clone())))),
                    None => err(line, format!("{what} takes {} arguments, found {}", params.len(), args.len())),
                };
            };
            if out[at].is_some() {
                return err(line, format!("'{}' is given twice", params[at].0));
            }
            let v = self.want_with(e, &params[at].1, types)?;
            out[at] = Some(if own { consume(v) } else { v });
        }
        let prog = self.prog;
        for (v, (n, ty)) in out.iter_mut().zip(params).filter(|p| p.0.is_none()) {
            let key = default_key(of, n);
            if !prog.defs.contains_key(&key) {
                return err(line, format!("{what} is missing '{n}: {ty}'"));
            }
            *v = Some(self.default_value(line, what, &key, types)?);
        }
        Ok(out.into_iter().flatten().collect())
    }
    fn default_value(&mut self, line: u32, what: &str, key: &str, types: &Types) -> Res<TExpr> {
        let vars = self.type_vars(&self.prog.defs[key])?;
        if let Some(n) = vars.iter().find(|n| !types.contains_key(*n)) {
            return err(line, format!("nothing in this call to {what} says what {n} is"));
        }
        let mine: Types = vars.into_iter().map(|n| (n.clone(), types[&n].clone())).collect();
        let sig = self.func(key, &mine, line)?;
        Ok(t(sig.ret, line, TKind::Call(version(key, &mine), vec![])))
    }

    fn no_method<T>(&self, line: u32, ty: &Ty, name: &str) -> Res<T> {
        err(line, format!("{ty} has no method '{name}'{}", hints::method(self.prog, ty, name)))
    }
    /// The names that can be used here without a value before.
    fn visible(&mut self, line: u32) -> BTreeSet<String> {
        let package = self.full("", line);
        let mut out = inside(self.prog, &package);
        out.extend(natives("").chain(["puts".into(), "assert".into(), "raise".into()]));
        out.extend(self.f.scopes.iter().flat_map(|s| s.keys().cloned()));
        out.extend(self.lookup("self").into_iter().flat_map(|s| methods(self.prog, &self.f.vars[s].ty)));
        out
    }
    fn call(&mut self, line: u32, recv: Option<&Expr>, name: &str, args: &[(Option<String>, Expr)], block: &Option<Block>, want: Option<&Ty>) -> Res<TExpr> {
        let ok = |ty, kind| Ok(t(ty, line, kind));
        let Some(recv) = recv else {
            if name == CURSOR {
                let names = self.f.scopes.iter().flat_map(|s| s.keys().cloned()).collect();
                let me = self.lookup("self").map(|s| self.f.vars[s].ty.clone());
                return self.found(line, Cursor::Name(names, me));
            }
            if name == "yield" {
                return self.yields(line, args);
            }
            if let Some(s) = self.lookup("self") {
                let ty = self.f.vars[s].ty.clone();
                if let (Some((off, ty)), true) = (field(&ty, name), args.is_empty()) {
                    return ok(ty, TKind::Field(bx(self.local(s, line)), off));
                }
                if self.method(&ty, line, name).is_some() {
                    let me = Expr { line, kind: Kind::Name("self".into()) };
                    return self.call(line, Some(&me), name, args, block, want);
                }
            }
            let full = self.full(name, line);
            if self.prog.defs.contains_key(&full) {
                return self.call_def(line, full, &Ty::Nil, args, block, None);
            }
            if let (crate::html::VALUE, [(None, e)]) = (name, args) {
                let v = self.expr(e, None)?;
                return match &v.ty {
                    Ty::Str => Ok(v),
                    Ty::Int | Ty::Float | Ty::Bool => ok(Ty::Str, TKind::ToStr(bx(v))),
                    Ty::Opt(_) | Ty::Null => err(line, "this can be nil: give another value with ||, or ask for it with if, and store it in a variable if it is what a method gives"),
                    ty => err(line, format!("{ty} cannot be written in a page: use its fields, or to_s")),
                };
            }
            if name == "test" {
                return match block {
                    None => err(line, "test needs a name and a block, for example test \"adds\" do"),
                    _ if self.prog.defs.contains_key("test.run") => self.call_def(line, "test.run".into(), &Ty::Nil, args, block, None),
                    _ => err(line, "tests run with lume test"),
                };
            }
            if block.is_some() {
                return err(line, format!("'{name}' does not take a block{}", hints::function(name, self.visible(line))));
            }
            return match (name, args) {
                ("puts", [_, ..]) if args.iter().all(|a| a.0.is_none()) => {
                    let mut lines = vec![];
                    for (_, e) in args {
                        let v = self.expr(e, None)?;
                        if v.ty.no_value() {
                            return err(line, "this expression has no value to print");
                        }
                        lines.push(t(Ty::Nil, line, TKind::Puts(bx(v))));
                    }
                    if lines.len() == 1 { Ok(lines.remove(0)) } else { ok(Ty::Nil, TKind::Seq(lines)) }
                }
                ("puts", []) => ok(Ty::Nil, TKind::Puts(bx(t(Ty::Str, line, TKind::Str(vec![]))))),
                ("clock", []) => ok(Ty::Float, TKind::Clock),
                ("assert", [(None, e)]) => self.assert(line, e),
                ("raise", []) => {
                    let base = self.f.task_base.unwrap_or(0);
                    let Some([message, at]) = self.f.rescued.filter(|r| r[0] >= base) else {
                        return err(line, "raise needs a message outside of a rescue");
                    };
                    ok(Ty::Never, TKind::Reraise(bx(self.local(at, line)), bx(self.local(message, line))))
                }
                ("raise", [(None, e)]) => {
                    let v = self.want(e, &Ty::Str)?;
                    ok(Ty::Never, TKind::Raise(bx(v)))
                }
                ("exit", []) => self.native(line, natives::function(name).unwrap(), vec![], &[(None, Expr { kind: Kind::Int(0), line })]),
                (_, _) if natives::function(name).is_some() => self.native(line, natives::function(name).unwrap(), vec![], args),
                ("puts", _) => err(line, "the values of puts have no names"),
                ("clock", _) => err(line, "clock takes no values"),
                ("raise", _) => err(line, format!("raise takes one value: {}", hints::RAISE)),
                ("assert", _) => err(line, "assert takes one value"),
                _ if crate::load::is_standard(name) || self.prog.files.values().any(|f| f.package == name) => {
                    err(line, format!("unknown name '{name}': for the package, write import {name} in this file, or <% import {name} %> in a template"))
                }
                _ => err(line, format!("unknown name '{name}'{}", hints::function(name, self.visible(line)))),
            };
        };
        let (prog, mut recv) = (self.prog, recv);
        while let Kind::Const(n) = &recv.kind {
            let Some(c) = prog.constant(n, recv.line) else { break };
            recv = &c.value;
        }
        if let Kind::Name(alias) = &recv.kind {
            let imported = self.prog.files.get(&file_of(line)).is_some_and(|s| s.imports.contains_key(alias));
            if imported && self.lookup(alias).is_none() {
                let full = self.full(&format!("{alias}.{name}"), line);
                if name == CURSOR {
                    return self.found(line, Cursor::Package(full.replace(&format!(".{name}"), "")));
                }
                if full == "http.serve" {
                    return self.serve(line, args, block);
                }
                if full == "http.embed" {
                    return self.embed(line, args, block);
                }
                if !self.prog.defs.contains_key(&full) {
                    return err(line, format!("the package {alias} has no function '{name}'{}", near(name, inside(self.prog, full.strip_suffix(name).unwrap()))));
                }
                return self.call_def(line, full, &Ty::Nil, args, block, None);
            }
        }
        // The name of an interface stands for the type that includes it.
        let of = |c: &Self, n: &str| c.types.get(n).and_then(Ty::id).map_or_else(|| c.full(n, line), |id| id.base().to_string());
        if let ("from_json" | "from_rows" | "from_row", Some(ty), [(None, e)], None) = (name, type_named(recv), args, block) {
            let ty = self.ty(&ty, line)?;
            let defined = matches!(&recv.kind, Kind::Const(n) | Kind::Generic(n, _) if self.prog.defs.contains_key(&format!("{}.{name}", of(self, n))));
            if !defined {
                return self.convert(line, name, ty, e);
            }
        }
        if let ("fields", Kind::Const(n) | Kind::Generic(n, _), [], None) = (name, &recv.kind, args, block) {
            if !self.prog.defs.contains_key(&format!("{}.fields", of(self, n))) {
                let ty = self.ty(&type_named(recv).unwrap(), line)?;
                return self.fields(line, &ty);
            }
        }
        if let ("defaults", Kind::Const(n) | Kind::Generic(n, _), [], None) = (name, &recv.kind, args, block) {
            if !self.prog.defs.contains_key(&format!("{}.defaults", of(self, n))) {
                let ty = self.ty(&type_named(recv).unwrap(), line)?;
                return self.defaults(line, &ty);
            }
        }
        if let ("name", Kind::Const(n) | Kind::Generic(n, _), [], None) = (name, &recv.kind, args, block) {
            if !self.prog.defs.contains_key(&format!("{}.name", of(self, n))) {
                let ty = self.ty(&type_named(recv).unwrap(), line)?;
                let text = ty.id().map_or(ty.to_string(), |id| short(id.base()).into());
                return self.expr(&Expr { line, kind: Kind::Str(vec![StrPart::Lit(text)]) }, None);
            }
        }
        if let Kind::Const(n) | Kind::Generic(n, _) = &recv.kind {
            let short = n;
            let n = &of(self, n);
            if name == CURSOR {
                return self.found(line, Cursor::Type(n.clone()));
            }
            // `File` is a struct of core, and most of its functions are natives.
            let of_core = n.strip_prefix(CORE).is_some_and(|c| c == short);
            if !self.prog.structs.contains_key(n) || of_core && self.prog.method(n, ".", name).is_none() && name != "new" {
                let n = short;
                let standard = self.prog.files.get(&file_of(line)).is_some_and(|s| crate::load::is_standard(&s.package));
                if n == "Runtime" && !standard {
                    return err(line, "unknown type Runtime");
                }
                if let Some(native) = natives::NATIVES.iter().find(|f| f.on == n && f.name == name) {
                    return self.native(line, native, vec![], args);
                }
                if natives::NATIVES.iter().any(|f| f.on == n && f.name.starts_with(char::is_alphabetic)) {
                    return err(line, format!("{n} has no function '{name}'{}", near(name, on_type(self.prog, &of(self, n)))));
                }
            }
            let given = match &recv.kind {
                Kind::Generic(..) => self.ty(&type_named(recv).unwrap(), line)?,
                Kind::Const(c) if self.types.contains_key(c) => self.types[c].clone(),
                _ => Ty::Nil,
            };
            let want = want.map(|w| if let Ty::Opt(t) = w { t } else { w });
            if let Some(key) = self.prog.method(n, ".", name) {
                if given == Ty::Nil && self.prog.interfaces.contains_key(n) {
                    return err(line, format!("{short} is an interface: call '{name}' on a type that includes it"));
                }
                return self.call_def(line, key, &given, args, block, want);
            }
            let params = self.prog.structs.get(n).map_or(&[][..], |s| &s.params);
            let ty = self.struct_ty(n, params.iter().map(|p| Ty::Var(p.clone())).collect(), line)?;
            // What the types are comes from `Page[Order]`, from what is expected
            // here, or from the arguments.
            let from = given.id().or(want.and_then(Ty::id).filter(|w| w.base() == n));
            let mut types: Types = params.iter().cloned().zip(from.iter().flat_map(|f| f.args()).map(|t| t.clone().open())).collect();
            let made = |c: &mut Self, types: Types| {
                if params.is_empty() {
                    return Ok(ty.clone());
                }
                if let Some(p) = params.iter().find(|p| !types.contains_key(*p)) {
                    let example = vec!["Int"; params.len()].join(", ");
                    return err(line, format!("nothing here says what {p} is, so write it, for example {short}[{example}].{name}"));
                }
                c.struct_ty(n, params.iter().map(|p| types[p].clone()).collect(), line)
            };
            if let Ty::Enum(_, variants) = &ty {
                let Some(tag) = variants.iter().position(|v| v.0 == name) else {
                    return err(line, format!("{n} has no variant '{name}'{}", near(name, on_type(self.prog, n))));
                };
                let fields: Vec<_> = variants[tag].1.iter().map(|(n, t)| (n.clone().unwrap(), t.clone())).collect();
                let key = format!("{n}.{name}");
                let args = self.args(line, &key, &key, &fields, args, true, &mut types)?;
                return ok(made(self, types)?, TKind::Variant(tag, args));
            }
            if name != "new" {
                return err(line, format!("{n} has no function '{name}'{}", near(name, on_type(self.prog, n))));
            }
            let new = self.new_struct(line, &ty, args, &mut types)?;
            return ok(made(self, types)?, new);
        }
        if name.ends_with('!') {
            let p = match self.place(recv) {
                Ok(p) => p,
                Err(e) => return self.call_unchanging(line, recv, name, args, block, Some(e)),
            };
            self.not_nil(&p.ty, recv, line)?;
            return match (&p.ty.clone(), name, args) {
                (Ty::Array(elem), "push!", [(None, e)]) => {
                    let v = self.owned(e, Some(elem))?;
                    ok(Ty::Nil, TKind::Push(p, bx(v)))
                }
                (Ty::Hash(k, v), "delete!", [(None, e)]) => {
                    let k = self.want(e, k)?;
                    ok(Ty::Opt(v.clone()), TKind::HashDelete(p, bx(k)))
                }
                (Ty::Array(elem), "pop!", []) => ok((**elem).clone(), TKind::Pop(p)),
                (ty, _, _) if self.method(ty, line, name).is_some() => {
                    let key = self.method(ty, line, name).unwrap();
                    let (ret, key, args) = self.call_with(line, &key, name, ty, vec![], Some(p.root), args, block, None)?;
                    ok(ret, TKind::CallBang(key, p, args))
                }
                (ty, _, _) => self.no_method(line, ty, name),
            };
        }
        let r = self.expr(recv, None)?;
        if name == CURSOR {
            return self.found(line, Cursor::Value(r.ty));
        }
        if let ("nil?", Ty::Opt(_)) = (name, &r.ty) {
            return self.no_method(line, &r.ty, name);
        }
        self.not_nil(&r.ty, recv, line)?;
        if let (Some((off, ty)), true) = (field(&r.ty, name), args.is_empty()) {
            return ok(ty, TKind::Field(bx(r), off));
        }
        if let ("call", Ty::Fn(takes, gives)) = (name, &r.ty) {
            if args.len() != takes.len() || args.iter().any(|a| a.0.is_some()) || block.is_some() {
                return err(line, format!("this function takes {} values without names, found {}", takes.len(), args.len()));
            }
            let (takes, gives) = (takes.clone(), (**gives).clone().open());
            let mut values = vec![];
            for ((_, e), ty) in args.iter().zip(takes) {
                values.push(self.want(e, &ty.open())?);
            }
            return ok(gives, TKind::Invoke(bx(r), detach_all(values)));
        }
        if let Some(key) = self.method(&r.ty, line, name) {
            let memo = self.prog.defs[&key].memo.then(|| memo_key(&key));
            let (ret, key, all) = self.call_with(line, &key, name, &r.ty.clone(), vec![r], None, args, block, None)?;
            let call = t(ret.clone(), line, TKind::Call(key, detach_all(all)));
            return if let Some(memo) = memo { ok(ret, TKind::Memo(memo, bx(call))) } else { Ok(call) };
        }
        if name == "to_json" && args.is_empty() && block.is_none() {
            if let Some(bad) = no_json(self.prog, &r.ty, &mut vec![]) {
                return err(line, format!("{bad} cannot be written as JSON"));
            }
            return ok(Ty::Str, TKind::Convert("rt_to_json", bx(r)));
        }
        if name == "to_row" && args.is_empty() && block.is_none() && (matches!(r.ty, Ty::Struct(..)) || basic(self.prog, &r.ty, "Record")) {
            if let Some(bad) = no_json(self.prog, &r.ty, &mut vec![]) {
                return err(line, format!("{bad} cannot be written in a row"));
            }
            return ok(Ty::Hash(bx2(Ty::Str), bx2(Ty::Str)), TKind::Convert("rt_to_row", bx(r)));
        }
        if name == "to_s" && args.is_empty() && !matches!(r.ty, Ty::Nil | Ty::Never) {
            return ok(Ty::Str, TKind::ToStr(bx(r)));
        }
        let no_block = args.is_empty() && block.is_none();
        if let (Some(n), None) = (natives::find(&r.ty, name, args.len()), block) {
            return self.native(line, n, vec![r], args);
        }
        if let Some(key) = core(&r.ty).map(|on| format!("core.{on}_{name}")).filter(|k| self.prog.defs.contains_key(k)) {
            let r = if r.ty == Ty::Range { t(Ty::Array(Box::new(Ty::Int)), line, TKind::ToArray(bx(r))) } else { r };
            let (ret, key, all) = self.call_with(line, &key, name, &r.ty.clone(), vec![r], None, args, block, None)?;
            return ok(ret, TKind::Call(key, detach_all(all)));
        }
        match (&r.ty.clone(), name) {
            (Ty::Int, "to_f") if no_block => Ok(to_float(r)),
            (Ty::Float, "to_i") if no_block => ok(Ty::Int, TKind::ToInt(bx(r))),
            (Ty::Float, "sqrt") if no_block => ok(Ty::Float, TKind::Sqrt(bx(r))),
            (Ty::Int, "sqrt") if no_block => ok(Ty::Float, TKind::Sqrt(bx(to_float(r)))),
            (Ty::Int | Ty::Float, "abs") if no_block => ok(r.ty.clone(), TKind::Abs(bx(r))),
            (Ty::Int, "bit_and" | "bit_or" | "bit_xor" | "shift_left" | "shift_right") => {
                let ([(None, n)], None) = (args, block) else { return err(line, format!("{name} takes one number")) };
                let n = self.want(n, &Ty::Int)?;
                let op = *own_methods(&Ty::Int).iter().find(|m| **m == name).unwrap();
                ok(Ty::Int, TKind::Bin(op, bx(r), bx(n)))
            }
            (Ty::Bytes, "size") if no_block => ok(Ty::Int, TKind::Size(bx(r))),
            (Ty::Str, "size") if no_block => ok(Ty::Int, TKind::StrSize(bx(r))),
            (Ty::Array(_) | Ty::Hash(..) | Ty::Range, "size") if no_block => ok(Ty::Int, TKind::Size(bx(r))),
            (Ty::Array(_) | Ty::Hash(..) | Ty::Range, "empty?") if no_block => {
                let size = t(Ty::Int, line, TKind::Size(bx(r)));
                ok(Ty::Bool, TKind::Bin("==", bx(size), bx(t(Ty::Int, line, TKind::Int(0)))))
            }
            (Ty::Hash(k, v), "key?") => {
                let [(None, key)] = args else { return err(line, "key? takes one argument") };
                let key = self.want(key, k)?;
                Ok(has_value(t(Ty::Opt(v.clone()), line, TKind::HashGet(bx(r), bx(key)))))
            }
            (Ty::Hash(..), "keys" | "values") if no_block => {
                let params = vec!["key".to_string(), "value".to_string()];
                let body = vec![Expr { line, kind: Kind::Name(params[usize::from(name == "values")].clone()) }];
                self.iterate(line, r, "map", args, &Some(Block { params, body }))
            }
            // It has its first number, and the one after its last.
            (Ty::Range, "first") if no_block => ok(Ty::Int, TKind::Field(bx(r), 0)),
            (Ty::Range, "last") if no_block => {
                let one = t(Ty::Int, line, TKind::Int(1));
                ok(Ty::Int, TKind::Bin("-", bx(t(Ty::Int, line, TKind::Field(bx(r), 1))), bx(one)))
            }
            (Ty::Range, "include?") if block.is_none() => {
                let [(None, n)] = args else { return err(line, "include? takes one number") };
                let (first, r) = self.reuse(r);
                let (second, n) = { let n = self.want(n, &Ty::Int)?; self.reuse(n) };
                let end = |at| t(Ty::Int, line, TKind::Field(bx(r.clone()), at));
                let compare = |op, b| t(Ty::Bool, line, TKind::Bin(op, bx(n.clone()), bx(b)));
                let test = t(Ty::Bool, line, TKind::If(bx(compare(">=", end(0))), bx(compare("<", end(1))), bx(t(Ty::Bool, line, TKind::Bool(false)))));
                ok(Ty::Bool, TKind::Seq(vec![first, second, test]))
            }
            (Ty::Range, "to_a") if no_block => ok(Ty::Array(Box::new(Ty::Int)), TKind::ToArray(bx(r))),
            (Ty::Array(elem), "first" | "last") if no_block => {
                let int = |n| t(Ty::Int, line, TKind::Int(n));
                let ty = optional((**elem).clone());
                let (first, r) = self.reuse(r);
                let size = t(Ty::Int, line, TKind::Size(bx(r.clone())));
                let some = t(Ty::Bool, line, TKind::Bin("!=", bx(size), bx(int(0))));
                let item = t((**elem).clone(), line, TKind::Index(bx(r), bx(int(if name == "first" { 0 } else { -1 }))));
                let (item, none) = (self.coerce(item, &ty)?, t(ty.clone(), line, TKind::Empty));
                let e = t(ty.clone(), line, TKind::If(bx(some), bx(item), bx(none)));
                ok(ty, TKind::Seq(vec![first, e]))
            }
            (Ty::Array(_), "reverse") if no_block => ok(r.ty.clone(), TKind::NewArray("rt_array_reverse", vec![r])),
            (Ty::Array(_), "sort") if no_block => {
                let (first, r) = self.reuse(r);
                self.sort(first, r.clone(), r)
            }
            (Ty::Array(_), "sort_by") => {
                let (first, r) = self.reuse(r);
                let keys = self.iterate(line, r.clone(), "map", args, block)?;
                self.sort(first, detach(r, [&keys]), keys)
            }
            (Ty::Array(elem), "include?") => {
                let [(None, item)] = args else { return err(line, "include? takes one argument") };
                let item = self.owned(item, Some(elem))?;
                self.f.scopes.push(HashMap::new());
                let id = self.new_var("(item)", item.ty.clone(), VarKind::Local);
                let name = |n: &str| Box::new(Expr { line, kind: Kind::Name(n.into()) });
                let same = Expr { line, kind: Kind::Bin("==", name("it"), name("(item)")) };
                let found = self.iterate(line, r, "any?", &[], &Some(Block { params: vec!["it".into()], body: vec![same] }));
                self.f.scopes.pop();
                Ok(after(vec![t(Ty::Nil, line, TKind::Let(id, bx(item)))], found?))
            }
            (Ty::Int, "times") if args.is_empty() => {
                let range = t(Ty::Range, line, TKind::Range(bx(t(Ty::Int, line, TKind::Int(0))), bx(r), false));
                if block.is_none() { Ok(range) } else { self.iterate(line, range, "each", args, block) }
            }
            (Ty::Array(_) | Ty::Hash(..) | Ty::Range, _) => self.iterate(line, r, name, args, block),
            (ty, _) => self.no_method(line, ty, name),
        }
    }

    fn embed(&mut self, line: u32, args: &[(Option<String>, Expr)], block: &Option<Block>) -> Res<TExpr> {
        let mut call = self.call_def(line, "http.embed".into(), &Ty::Nil, args, block, None)?;
        let TKind::Call(_, args) = &mut call.kind else { unreachable!() };
        let TKind::Str(parts) = &args[0].kind else { return err(line, PLAIN_FOLDER) };
        let [TStr::Lit(path)] = parts.as_slice() else { return err(line, PLAIN_FOLDER) };
        let folder = match crate::syntax::join(&self.prog.files[&file_of(line)].dir, path) {
            f if f.is_empty() => ".".into(),
            f => f,
        };
        if !std::path::Path::new(&folder).is_dir() {
            crate::load::wait_for(std::path::Path::new(&folder));
            return err(line, format!("there is no folder {folder}"));
        }
        args[0].kind = TKind::Folder(folder);
        Ok(call)
    }
    fn serve(&mut self, line: u32, args: &[(Option<String>, Expr)], block: &Option<Block>) -> Res<TExpr> {
        let params = self.params(&self.prog.defs["http.serve"])?;
        let args = self.args(line, "http.serve", "http.serve", &params, args, false, &mut Types::new())?;
        let Some(block) = block.as_ref().filter(|b| b.params.len() == 1) else {
            return err(line, "http.serve needs a block, for example http.serve(3000) { |request| http.text(request.path) }");
        };
        let (request, response) = (self.struct_ty("http.Request", vec![], line)?, self.struct_ty("http.Response", vec![], line)?);
        self.forget_assigned(&block.body);
        let mut param = 0;
        let mut task = self.task(|c| {
            param = c.new_var(&block.params[0], request, VarKind::Param);
            let v = c.turn(Some(response.clone()), false, |c| c.statements(&block.body, Some(&response)))?;
            Ok(consume(c.coerce(v, &response)?))
        })?;
        task.param = Some(param);
        Ok(t(Ty::Nil, line, TKind::Serve(args, Box::new(task))))
    }
    fn call_def(&mut self, line: u32, name: String, me: &Ty, args: &[(Option<String>, Expr)], block: &Option<Block>, want: Option<&Ty>) -> Res<TExpr> {
        let (ret, key, args) = self.call_with(line, &name, name.strip_prefix(CORE).unwrap_or(&name), me, vec![], None, args, block, want)?;
        Ok(t(ret, line, TKind::Call(key, detach_all(args))))
    }
    fn native(&mut self, line: u32, n: &natives::Native, mut all: Vec<TExpr>, args: &[(Option<String>, Expr)]) -> Res<TExpr> {
        let params: Vec<_> = n.params.iter().map(|p| ("value".to_string(), natives::ty(p))).collect();
        all.extend(self.args(line, n.name, "", &params, args, false, &mut Types::new())?);
        Ok(t(natives::ty(n.ret), line, TKind::Native(n.symbol, detach_all(all))))
    }
    /// What T is in a Page[Int].
    fn types_in(&self, ty: &Ty) -> Types {
        let id = ty.id().unwrap();
        self.prog.structs[id.base()].params.iter().cloned().zip(id.args().iter().cloned()).collect()
    }
    /// What `new` puts in the fields that nobody gives, as a row.
    fn defaults(&mut self, line: u32, of: &Ty) -> Res<TExpr> {
        let mut row = vec![];
        match of {
            Ty::Struct(id, fields) => {
                if let Some(bad) = no_json(self.prog, of, &mut vec![]) {
                    return err(line, format!("{bad} cannot be written in a row"));
                }
                let types = self.types_in(of);
                for (name, _) in own_fields(fields) {
                    let key = default_key(id.base(), name.as_ref().unwrap());
                    if self.prog.defs.contains_key(&key) {
                        row.push((name.clone(), self.default_value(line, "defaults", &key, &types)?));
                    }
                }
            }
            Ty::Var(n) if self.prog.is_record(n) => {}
            _ => return err(line, format!("{of} is not a struct, so it has no fields")),
        }
        let text = Ty::Hash(bx2(Ty::Str), bx2(Ty::Str));
        let ty = Ty::Tuple(row.iter().map(|(n, v)| (n.clone(), v.ty.clone())).collect());
        let made = t(ty, line, TKind::Group(row.into_iter().map(|r| r.1).collect()));
        Ok(t(text, line, TKind::Convert("rt_to_row", bx(made))))
    }
    /// The type of each field, by its name.
    fn fields(&mut self, line: u32, of: &Ty) -> Res<TExpr> {
        let fields = match of {
            Ty::Struct(_, fields) => own_fields(fields),
            // Never runs: each type has a version of its own.
            Ty::Var(n) if self.prog.is_record(n) => &[],
            _ => return err(line, format!("{of} is not a struct, so it has no fields")),
        };
        let named = |n: &str, kind| (Some(n.to_string()), Expr { line, kind });
        let text = |s: String| Kind::Str(vec![StrPart::Lit(s)]);
        let one = |(name, ty): &(Option<String>, Ty)| {
            let (ty, optional) = if let Ty::Opt(t) = ty { (&**t, true) } else { (ty, false) };
            let parts = vec![named("type", text(ty.to_string())), named("optional", Kind::Bool(optional))];
            (Expr { line, kind: text(name.clone().unwrap_or_default()) }, Expr { line, kind: Kind::Tuple(parts) })
        };
        let all = Expr { line, kind: Kind::Hash(fields.iter().map(one).collect()) };
        let parts = [("type", Ty::Str), ("optional", Ty::Bool)];
        let each = Ty::Tuple(parts.into_iter().map(|(n, t)| (Some(n.to_string()), t)).collect());
        self.expr(&all, Some(&Ty::Hash(bx2(Ty::Str), bx2(each))))
    }
    fn convert(&mut self, line: u32, name: &str, ty: Ty, from: &Expr) -> Res<TExpr> {
        if let Some(bad) = no_json(self.prog, &ty, &mut vec![]) {
            return err(line, format!("{bad} cannot be read with {name}"));
        }
        let row = Ty::Hash(bx2(Ty::Str), bx2(Ty::Str));
        let is_struct = |t: &Ty| matches!(t, Ty::Struct(..) | Ty::Var(_));
        let (symbol, want) = match (name, &ty) {
            ("from_json", _) => ("rt_from_json", Ty::Str),
            ("from_row", t) if is_struct(t) => ("rt_from_rows", row),
            ("from_rows", Ty::Array(t)) if is_struct(t) => ("rt_from_rows", Ty::Array(bx2(row))),
            _ => return err(line, "rows become structs: use Order.from_row(row) or [Order].from_rows(rows)"),
        };
        let from = self.want(from, &want)?;
        Ok(t(ty, line, TKind::Convert(symbol, bx(from))))
    }
    fn sort(&self, first: TExpr, a: TExpr, keys: TExpr) -> Res<TExpr> {
        let (ty, line) = (a.ty.clone(), a.line);
        let kind = match keys.ty.elem() {
            Some(Ty::Int) => 0,
            Some(Ty::Float) => 1,
            Some(Ty::Str) => 2,
            // Never runs: each type has a version of its own.
            Some(ty) if basic(self.prog, &ty, "Comparable") => 0,
            _ => return err(line, "only Int, Float and String can be sorted: use sort_by with one of them"),
        };
        let args = vec![a, keys, t(Ty::Int, line, TKind::Int(kind))];
        Ok(after(vec![first], t(ty, line, TKind::NewArray("rt_array_sort", args))))
    }
    /// Names the parts of a tuple that a block receives.
    fn take_apart(&mut self, tuple: Var, parts: &[(Option<String>, Ty)], names: &[String], line: u32) -> Vec<TExpr> {
        let mut out = vec![];
        let mut off = 0;
        for (n, (_, ty)) in names.iter().zip(parts) {
            let part = t(ty.clone(), line, TKind::Field(bx(self.local(tuple, line)), off));
            off += ty.slots();
            let v = self.new_var(n, ty.clone(), VarKind::Param);
            out.push(t(Ty::Nil, line, TKind::Let(v, bx(part))));
        }
        out
    }
    fn iterate(&mut self, line: u32, over: TExpr, name: &str, args: &[(Option<String>, Expr)], block: &Option<Block>) -> Res<TExpr> {
        let elem = over.ty.elem().unwrap();
        let op = match name {
            "each" => IterOp::Each,
            "map" | "par_map" => IterOp::Map,
            "select" if !matches!(over.ty, Ty::Hash(..)) => IterOp::Select,
            "sum" => IterOp::Sum,
            "any?" => IterOp::Any,
            "all?" => IterOp::All,
            "reduce" => IterOp::Reduce,
            "find" => IterOp::Find,
            _ => return self.no_method(line, &over.ty, name),
        };
        let init = match (op, args) {
            (IterOp::Reduce, [(None, e)]) => Some(self.owned(e, None)?),
            (IterOp::Reduce, _) => return err(line, "reduce needs an initial value, for example reduce(0) { |acc, x| acc + x }"),
            (_, []) => None,
            _ => return err(line, format!("{name} takes no arguments")),
        };
        let short = Block { params: vec!["it".into()], body: vec![Expr { line, kind: Kind::Name("it".into()) }] };
        let block = match block {
            Some(b) => b,
            None if op == IterOp::Sum => &short,
            None if name == "any?" => return err(line, "any? needs a block: to know if there is something, write !x.empty?"),
            None => return err(line, format!("{name} needs a block")),
        };
        let parts = match &elem {
            Ty::Tuple(items) if op != IterOp::Reduce && block.params.len() > 1 => items.clone(),
            _ => vec![],
        };
        let arity = if op == IterOp::Reduce { 2 } else { parts.len().max(1) };
        if block.params.len() > arity {
            return err(line, format!("this block takes at most {arity} parameters"));
        }
        self.forget_assigned(&block.body);
        if name == "par_map" {
            let mut param = 0;
            let mut task = self.task(|c| {
                let name = block.params.first().filter(|_| parts.is_empty()).map_or("_", |s| s);
                param = c.new_var(name, elem, VarKind::Param);
                let lets = c.take_apart(param, &parts, &block.params, line);
                let v = after(lets, c.turn(None, false, |c| c.statements(&block.body, None))?);
                if v.ty.no_value() {
                    return err(line, "the par_map block has to return a value");
                }
                Ok(consume(v))
            })?;
            task.param = Some(param);
            let ty = Ty::Array(Box::new(task.body.ty.clone()));
            return Ok(t(ty, line, TKind::ParMap(bx(over), Box::new(task))));
        }
        let base = self.f.vars.len();
        self.f.scopes.push(HashMap::new());
        let spawns = self.f.spawns.take();
        let mut tys = vec![elem.clone()];
        if let Some(i) = &init {
            tys.insert(0, i.ty.clone());
        }
        let mut params = vec![];
        for (i, ty) in tys.into_iter().enumerate() {
            let name = block.params.get(i).filter(|_| parts.is_empty()).map_or("_", |s| s);
            params.push(self.new_var(name, ty, VarKind::Param));
        }
        let lets = self.take_apart(params[0], &parts, &block.params, line);
        let known = self.f.known.clone();
        let want = match op {
            IterOp::Each => Some(Ty::Nil),
            IterOp::Map | IterOp::Sum => None,
            IterOp::Reduce => init.as_ref().map(|i| i.ty.clone()),
            IterOp::Select | IterOp::Any | IterOp::All | IterOp::Find => Some(Ty::Bool),
        };
        let expected = init.as_ref().map(|i| &i.ty);
        let body = self.turn(want, op == IterOp::Each, |c| c.statements(&block.body, expected));
        self.f.known = known;
        self.f.spawns = spawns;
        self.f.scopes.pop();
        let mut body = after(lets, body?);
        let ty = match op {
            IterOp::Each => {
                body = discard(body);
                Ty::Nil
            }
            IterOp::Map if body.ty.no_value() => return err(line, "the map block has to return a value"),
            IterOp::Map => {
                body = consume(body);
                Ty::Array(Box::new(body.ty.clone()))
            }
            IterOp::Sum if matches!(body.ty, Ty::Int | Ty::Float) => body.ty.clone(),
            IterOp::Sum => return err(line, format!("cannot sum {}", body.ty)),
            IterOp::Reduce => {
                let want = init.as_ref().unwrap().ty.clone();
                body = consume(self.coerce(body, &want)?);
                want
            }
            IterOp::Select | IterOp::Any | IterOp::All | IterOp::Find => {
                body = self.coerce(body, &Ty::Bool)?;
                match op {
                    IterOp::Select => Ty::Array(Box::new(elem)),
                    IterOp::Find => optional(elem),
                    _ => Ty::Bool,
                }
            }
        };
        let mut keep = survivors(&[&body], base);
        if op == IterOp::Reduce && ty.heap() && effects(&body, base).0 || op == IterOp::Map && body.ty.heap() && !tidy(&body) {
            keep.get_or_insert_default();
        }
        let over = detach(over, init.iter().chain([&body]));
        let body = region_if_plain(body, base);
        Ok(t(ty, line, TKind::Iter { op, over: bx(over), params, init: init.map(bx), body: bx(body), keep }))
    }
}

fn field(ty: &Ty, name: &str) -> Option<(usize, Ty)> {
    let mut off = 0;
    if let Ty::Struct(_, items) | Ty::Tuple(items) = ty {
        for (n, ty) in items {
            if n.as_deref() == Some(name) {
                return Some((off, ty.clone()));
            }
            off += ty.slots();
        }
    }
    None
}
/// The fields that the program wrote.
pub fn own_fields(fields: &[(Option<String>, Ty)]) -> &[(Option<String>, Ty)] {
    if let Some((_, Ty::Memo)) = fields.last() { &fields[..fields.len() - 1] } else { fields }
}
/// The slot with the number of a struct that has memo methods.
pub fn number(ty: &Ty) -> Option<usize> {
    matches!(ty, Ty::Struct(_, f) if matches!(f.last(), Some((_, Ty::Memo)))).then(|| ty.slots() - 1)
}
fn memo_key(method: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    method.hash(&mut h);
    h.finish()
}
/// The methods that `call` and `iterate` know by themselves.
pub fn own_methods(ty: &Ty) -> &'static [&'static str] {
    match ty {
        Ty::Int => &["abs", "bit_and", "bit_or", "bit_xor", "shift_left", "shift_right", "sqrt", "times", "to_f"],
        Ty::Float => &["abs", "sqrt", "to_i"],
        Ty::Str | Ty::Bytes => &["size"],
        Ty::Fn(..) => &["call"],
        Ty::Range => &["all?", "any?", "each", "empty?", "find", "first", "include?", "last", "map", "par_map", "reduce", "select", "size", "sum", "to_a"],
        Ty::Hash(..) => &["all?", "any?", "delete!", "each", "empty?", "find", "key?", "keys", "map", "par_map", "reduce", "size", "sum", "values"],
        Ty::Array(_) => &[
            "all?", "any?", "each", "empty?", "find", "first", "include?", "last", "map", "par_map", "pop!", "push!", "reduce", "reverse", "select", "size",
            "sort", "sort_by", "sum",
        ],
        _ => &[],
    }
}
/// How the methods of a basic type start in `cli/std/core.lume`.
pub fn core(ty: &Ty) -> Option<&'static str> {
    match ty {
        Ty::Array(_) | Ty::Range => Some("array"),
        Ty::Hash(..) => Some("hash"),
        Ty::Str => Some("string"),
        _ => None,
    }
}
/// Interfaces of the language: what `<` compares, what finds the values of a hash, and
/// what can be a row of a database.
const BASIC: [&str; 3] = ["Comparable", "Key", "Record"];
fn basic(prog: &Program, ty: &Ty, interface: &str) -> bool {
    match ty {
        Ty::Int | Ty::Str => interface != "Record",
        Ty::Float => interface == "Comparable",
        Ty::Struct(..) => interface == "Record" && no_json(prog, ty, &mut vec![]).is_none(),
        Ty::Var(n) => n == interface || interface == "Record" && prog.is_record(n),
        _ => false,
    }
}
/// The end of the error for a type or a constant that is not there.
fn constant(prog: &Program, name: &str, line: u32) -> String {
    let basic = ["Int", "Float", "Bool", "String", "Bytes", "Range", "File"].map(String::from);
    hints::constant(name, inside(prog, &prog.full("", line)).into_iter().chain(basic).filter(|n| n.starts_with(char::is_uppercase)))
}
fn optional(ty: Ty) -> Ty {
    if let Ty::Opt(_) = ty { ty } else { Ty::Opt(Box::new(ty)) }
}
fn is_nil(p: &Pattern) -> bool {
    matches!(p, Pattern::Value(Expr { kind: Kind::Nil, .. }))
}
fn without_nil(ty: &Ty) -> &Ty {
    if let Ty::Opt(t) = ty { t } else { ty }
}
/// The name of a parameter without the mark of those that are special.
fn bare(name: &str) -> &str {
    name.trim_start_matches(['*', '&'])
}
/// The name of a type without its package.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap()
}
/// The version of a function for some types.
fn version(key: &str, types: &Types) -> String {
    let types: Vec<String> = types.values().map(Ty::key).collect();
    if types.is_empty() { key.into() } else { format!("{key}<{}>", types.join(", ")) }
}
/// Whether an expression gives the same until one of its variables changes: a variable, a field of
/// one, what is in a list or a hash, or a memo method, but not any other.
fn stays(e: &TExpr) -> bool {
    match &e.kind {
        TKind::Local(_) | TKind::Int(_) => true,
        TKind::Str(parts) => parts.iter().all(|p| matches!(p, TStr::Lit(_))),
        TKind::Field(a, _) | TKind::Slots(a, _) => stays(a),
        TKind::HashGet(a, b) | TKind::Index(a, b) => stays(a) && stays(b),
        TKind::Memo(_, call) => matches!(&call.kind, TKind::Call(_, args) if args.iter().all(stays)),
        _ => false,
    }
}
fn has_memo(e: &TExpr) -> bool {
    let mut found = false;
    scan(e, &mut |e| found |= matches!(e.kind, TKind::Memo(..)));
    found
}
/// Whether `ty` is an optional and `e`, which goes in it, is never nil. A `Bool?` does not count, as
/// `||` is another thing with a `Bool`.
fn has(ty: &Ty, e: &TExpr) -> bool {
    match &e.kind {
        _ if !matches!(ty, Ty::Opt(t) if **t != Ty::Bool) => false,
        TKind::Some(_) => true,
        TKind::Copy(a) | TKind::Region(a) => has(ty, a),
        TKind::Seq(all) => all.last().is_some_and(|e| has(ty, e)),
        TKind::If(_, a, b) => has(ty, a) && has(ty, b),
        _ => !matches!(e.ty, Ty::Opt(_) | Ty::Null | Ty::Nil),
    }
}
/// Only valid where an optional is known to have a value.
fn unwrap(e: TExpr) -> TExpr {
    match e.ty.clone() {
        Ty::Opt(inner) => t(*inner, e.line, TKind::Field(bx(e), 1)),
        _ => e,
    }
}
fn bx2(t: Ty) -> Box<Ty> {
    Box::new(t)
}
/// `Order`, `[Order]` or `{String => Order}` in the place of a value.
fn type_named(e: &Expr) -> Option<TypeAst> {
    Some(match &e.kind {
        Kind::Const(n) => TypeAst::Name(n.clone()),
        Kind::Generic(n, args) => TypeAst::Of(n.clone(), args.clone()),
        Kind::Array(items) if items.len() == 1 => TypeAst::Array(Box::new(type_named(&items[0])?)),
        Kind::Hash(items) if items.len() == 1 => TypeAst::Hash(Box::new(type_named(&items[0].0)?), Box::new(type_named(&items[0].1)?)),
        _ => return None,
    })
}
/// The part of a type that JSON does not have. `seen` are the names already checked.
pub fn no_json(prog: &Program, ty: &Ty, seen: &mut Vec<String>) -> Option<Ty> {
    if let Some(name) = ty.name() {
        if seen.iter().any(|s| s == name) {
            return None;
        }
        seen.push(name.into());
    }
    match ty {
        Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Memo => None,
        Ty::Rec(n) => {
            seen.pop();
            no_json(prog, n.def(), seen)
        }
        Ty::Var(n) if prog.is_record(n) => None,
        // The name of the variant takes that place.
        Ty::Enum(n, v) if &**n != "json.Value" && v.iter().flat_map(|v| &v.1).any(|f| f.0.as_deref() == Some("type")) => Some(ty.clone()),
        Ty::Array(_) | Ty::Opt(_) | Ty::Hash(..) | Ty::Tuple(_) | Ty::Struct(..) | Ty::Enum(..) => ty.parts().into_iter().find_map(|t| no_json(prog, t, seen)),
        _ => Some(ty.clone()),
    }
}
fn has_value(e: TExpr) -> TExpr {
    t(Ty::Bool, e.line, TKind::Field(bx(e), 0))
}
fn to_float(e: TExpr) -> TExpr {
    match e.kind {
        TKind::Int(n) => t(Ty::Float, e.line, TKind::Float(n as f64)),
        _ => t(Ty::Float, e.line, TKind::ToFloat(bx(e))),
    }
}
fn discard(e: TExpr) -> TExpr {
    if matches!(e.ty, Ty::Nil | Ty::Never) {
        return e;
    }
    let line = e.line;
    t(Ty::Nil, line, TKind::Seq(vec![e, t(Ty::Nil, line, TKind::Nil)]))
}
fn after(mut first: Vec<TExpr>, e: TExpr) -> TExpr {
    if first.is_empty() {
        return e;
    }
    let (ty, line) = (e.ty.clone(), e.line);
    first.push(e);
    t(ty, line, TKind::Seq(first))
}
fn tail(e: &TExpr) -> &TKind {
    match &e.kind {
        TKind::Seq(items) => tail(items.last().unwrap()),
        k => k,
    }
}
/// Copies arrays that somebody else still owns, so values never alias.
fn consume(mut e: TExpr) -> TExpr {
    if !e.ty.has_array() {
        return e;
    }
    match e.kind {
        TKind::Local(_) | TKind::Field(..) | TKind::Slots(..) | TKind::Index(..) | TKind::HashGet(..) | TKind::Memo(..) => t(e.ty.clone(), e.line, TKind::Copy(bx(e))),
        TKind::Some(a) => {
            e.kind = TKind::Some(bx(consume(*a)));
            e
        }
        TKind::Seq(ref mut items) => {
            let last = items.pop().unwrap();
            items.push(consume(last));
            e
        }
        TKind::If(c, a, b) => {
            e.kind = TKind::If(c, bx(consume(*a)), bx(consume(*b)));
            e
        }
        TKind::Rescue(a, v, b, keep) => {
            e.kind = TKind::Rescue(bx(consume(*a)), v, bx(consume(*b)), keep);
            e
        }
        _ => e,
    }
}
/// Task results are already private, so collecting them needs no copy.
fn strip_copies(e: &mut TExpr) {
    if let TKind::Copy(inner) = &e.kind {
        *e = (**inner).clone();
    }
    if let TKind::Group(items) | TKind::Array(items) = &mut e.kind {
        items.iter_mut().for_each(strip_copies);
    }
}
fn region_if_plain(e: TExpr, base: Var) -> TExpr {
    if e.ty.heap() {
        e
    } else {
        region(e, base)
    }
}
/// Wraps `e` in a region when it allocates and nothing it allocates can be
/// reached afterwards through a variable older than `base`.
fn region(e: TExpr, base: Var) -> TExpr {
    let (allocs, escapes) = effects(&e, base);
    if allocs && escapes.is_empty() {
        t(e.ty.clone(), e.line, TKind::Region(bx(e)))
    } else {
        e
    }
}
/// The variables older than `base` that may point to memory allocated by the
/// `parts` of a loop, or None when regions already free all of it.
fn survivors(parts: &[&TExpr], base: Var) -> Option<Vec<Var>> {
    let parts: Vec<_> = parts.iter().map(|e| effects(e, base)).collect();
    let leaks = parts.iter().any(|(allocs, escapes)| *allocs && !escapes.is_empty());
    leaks.then(|| parts.into_iter().flat_map(|p| p.1).collect::<BTreeSet<_>>().into_iter().collect())
}
/// Does `e` allocate, and which variables older than `base` does it make point
/// to other memory?
pub fn effects(e: &TExpr, base: Var) -> (bool, BTreeSet<Var>) {
    let (mut allocs, mut escapes) = (false, BTreeSet::new());
    // What changes inside of a struct with memo methods gives it another number.
    scan(e, &mut |x| {
        if let TKind::Set(p, _) | TKind::Push(p, _) | TKind::Pop(p) | TKind::CallBang(_, p, _) | TKind::HashSet(p, ..) | TKind::HashDelete(p, _) = &x.kind {
            if !p.memos.is_empty() {
                allocs = true;
                escapes.insert(p.root);
            }
        }
    });
    scan(e, &mut |x| match &x.kind {
        TKind::NewMemo | TKind::Memo(..) => allocs = true,
        TKind::Array(_) | TKind::Copy(_) | TKind::ToStr(_) | TKind::ToArray(_) | TKind::ParMap(..) | TKind::Pop(_) => allocs = true,
        // The body may leave regions open, and the message is a new string.
        TKind::Rescue(..) | TKind::Block(_) | TKind::Lambda(_) => allocs = true,
        // It may change variables that this function does not see.
        TKind::Yield(v, _) => {
            allocs = true;
            escapes.insert(*v);
        }
        TKind::Hash(_) | TKind::HashDelete(..) | TKind::NewArray(..) | TKind::Convert(..) => allocs = true,
        TKind::Native(..) => allocs |= x.ty.heap(),
        TKind::Parallel(..) => allocs = true,
        TKind::Str(parts) => allocs |= parts.iter().any(|p| matches!(p, TStr::Code(_))),
        TKind::Bin("+", ..) => allocs |= x.ty.heap(),
        TKind::Iter { op: IterOp::Map | IterOp::Select, .. } => allocs = true,
        TKind::Iter { op: IterOp::Find, .. } => allocs |= x.ty.has_array(),
        TKind::Call(..) | TKind::Invoke(..) => allocs |= x.ty.heap(),
        TKind::Set(p, v) if v.ty.heap() => _ = escapes.insert(p.root),
        TKind::Let(v, e) if e.ty.heap() => _ = escapes.insert(*v),
        TKind::Push(p, _) | TKind::HashSet(p, ..) => {
            allocs = true;
            escapes.insert(p.root);
        }
        TKind::CallBang(_, p, _) => {
            allocs = true;
            if p.ty.heap() {
                escapes.insert(p.root);
            }
        }
        _ => {}
    });
    escapes.retain(|v| *v < base);
    (allocs, escapes)
}

/// Is everything that `e` allocates part of its value?
fn tidy(e: &TExpr) -> bool {
    let plain = |e: &TExpr| !effects(e, 0).0;
    match &e.kind {
        TKind::Str(parts) => parts.iter().all(|p| if let TStr::Code(e) = p { plain(e) } else { true }),
        TKind::Array(items) | TKind::Group(items) | TKind::Variant(_, items) => items.iter().all(tidy),
        TKind::Copy(a) => plain(a),
        TKind::Some(a) | TKind::Turn(a) | TKind::Next(a) => tidy(a),
        TKind::Seq(items) => {
            let (last, others) = items.split_last().unwrap();
            tidy(last) && others.iter().all(plain)
        }
        TKind::If(c, a, b) => plain(c) && tidy(a) && tidy(b),
        _ => plain(e),
    }
}
/// The variables around a block that it uses, and whether it changes them.
pub fn uses(block: &TExpr) -> BTreeMap<Var, bool> {
    let TKind::Block(b) = &block.kind else { unreachable!() };
    let mut out = BTreeMap::new();
    scan(&b.body, &mut |x| match &x.kind {
        TKind::Local(v) | TKind::Yield(v, _) => _ = out.entry(*v).or_insert(false),
        TKind::Set(p, _) | TKind::Push(p, _) | TKind::Pop(p) | TKind::CallBang(_, p, _) | TKind::HashSet(p, ..) | TKind::HashDelete(p, _) => _ = out.insert(p.root, true),
        TKind::ParMap(_, task) | TKind::Serve(_, task) => task.captures.iter().for_each(|v| _ = out.entry(*v).or_insert(false)),
        TKind::Parallel(tasks, _) => tasks.iter().flat_map(|t| &t.1.captures).for_each(|v| _ = out.entry(*v).or_insert(false)),
        _ => {}
    });
    out.retain(|v, _| *v < b.base);
    out
}

/// The slots of variables that the value of `e` still points into.
fn borrows(e: &TExpr) -> Vec<(Var, Range<usize>)> {
    match &e.kind {
        TKind::Local(v) => vec![(*v, 0..e.ty.slots())],
        TKind::Field(a, off) => {
            let mut from = borrows(a);
            // After an index the slots are those of the whole array.
            for (_, r) in from.iter_mut().filter(|(_, r)| r.len() == a.ty.slots()) {
                *r = r.start + off..r.start + off + e.ty.slots();
            }
            from
        }
        TKind::Index(a, _) | TKind::HashGet(a, _) | TKind::Region(a) | TKind::Some(a) | TKind::Slots(a, _) => borrows(a),
        TKind::Seq(items) => borrows(items.last().unwrap()),
        TKind::If(_, a, b) | TKind::Rescue(a, _, b, _) => [borrows(a), borrows(b)].concat(),
        _ => vec![],
    }
}
/// The slots of its variable that writing to `p` changes.
fn written(p: &Place) -> Range<usize> {
    let mut at = 0;
    for s in &p.steps {
        match s {
            Step::Field(off) => at += off,
            Step::Index(..) => return at..at + 1,
        }
    }
    at..at + p.ty.slots()
}
/// Can `later` modify an array that the value of `e` points to?
pub fn clashes(e: &TExpr, later: &TExpr) -> bool {
    let held = if e.ty.has_array() { borrows(e) } else { vec![] };
    let mut found = false;
    scan(later, &mut |x| {
        if let TKind::Set(p, _) | TKind::Push(p, _) | TKind::Pop(p) | TKind::CallBang(_, p, _) | TKind::HashSet(p, ..) | TKind::HashDelete(p, _) = &x.kind {
            let w = written(p);
            found |= held.iter().any(|(v, r)| *v == p.root && r.start < w.end && w.start < r.end);
        }
    });
    found
}
/// Copies an array that `later` modifies while the value of `e` is in use.
/// Loops rely on this: values without a name never point to newer memory.
fn detach<'a>(e: TExpr, later: impl IntoIterator<Item = &'a TExpr>) -> TExpr {
    if later.into_iter().any(|l| clashes(&e, l)) {
        consume(e)
    } else {
        e
    }
}
fn detach_all(mut args: Vec<TExpr>) -> Vec<TExpr> {
    let mut out = vec![];
    while !args.is_empty() {
        let e = args.remove(0);
        out.push(detach(e, &args));
    }
    out
}
pub fn scan(e: &TExpr, f: &mut impl FnMut(&TExpr)) {
    f(e);
    let place = |p: &Place, f: &mut _| {
        for s in &p.steps {
            if let Step::Index(i, ..) = s {
                scan(i, f);
            }
        }
    };
    match &e.kind {
        TKind::Str(parts) => parts.iter().for_each(|p| {
            if let TStr::Code(e) = p {
                scan(e, f)
            }
        }),
        TKind::Seq(v) | TKind::Array(v) | TKind::Group(v) | TKind::Call(_, v) | TKind::Variant(_, v) | TKind::Native(_, v) | TKind::NewArray(_, v) | TKind::Yield(_, v) => {
            v.iter().for_each(|e| scan(e, f))
        }
        TKind::Hash(v) => v.iter().for_each(|(a, b)| {
            scan(a, f);
            scan(b, f);
        }),
        TKind::Range(a, b, _) | TKind::Index(a, b) | TKind::HashGet(a, b) | TKind::Bin(_, a, b) | TKind::While(a, b, _) | TKind::Rescue(a, _, b, _) | TKind::Reraise(a, b) => {
            scan(a, f);
            scan(b, f);
        }
        TKind::If(a, b, c) => {
            scan(a, f);
            scan(b, f);
            scan(c, f);
        }
        TKind::HashSet(p, k, v) => {
            scan(v, f);
            scan(k, f);
            place(p, f);
        }
        TKind::Set(p, v) | TKind::Push(p, v) | TKind::HashDelete(p, v) => {
            scan(v, f);
            place(p, f);
        }
        TKind::Pop(p) => place(p, f),
        TKind::Block(b) => scan(&b.body, f),
        TKind::Lambda(l) => {
            l.given.iter().for_each(|e| scan(e, f));
            scan(&l.body, f);
        }
        TKind::Invoke(a, v) => {
            scan(a, f);
            v.iter().for_each(|e| scan(e, f));
        }
        TKind::CallBang(_, p, v) => {
            place(p, f);
            v.iter().for_each(|e| scan(e, f));
        }
        TKind::Iter { over, init, body, .. } => {
            scan(over, f);
            if let Some(i) = init {
                scan(i, f);
            }
            scan(body, f);
        }
        TKind::Serve(args, task) => {
            args.iter().for_each(|e| scan(e, f));
            scan(&task.body, f);
        }
        TKind::ParMap(over, task) => {
            scan(over, f);
            scan(&task.body, f);
        }
        TKind::Parallel(tasks, r) => {
            tasks.iter().for_each(|(_, t)| scan(&t.body, f));
            scan(r, f);
        }
        TKind::Field(a, _) | TKind::Slots(a, _) | TKind::Some(a) | TKind::Copy(a) | TKind::Region(a) | TKind::Let(_, a) | TKind::Neg(a) | TKind::Not(a) => scan(a, f),
        TKind::Raise(a) | TKind::Convert(_, a) | TKind::ToFloat(a) | TKind::ToInt(a) | TKind::Sqrt(a) | TKind::Abs(a) | TKind::Return(a) | TKind::Turn(a) | TKind::Next(a) | TKind::Size(a) | TKind::Memo(_, a) => scan(a, f),
        TKind::StrSize(a) | TKind::ToArray(a) | TKind::ToStr(a) | TKind::Puts(a) | TKind::Show(a) => scan(a, f),
        TKind::Int(_) | TKind::Float(_) | TKind::Bool(_) | TKind::Nil | TKind::Empty | TKind::Folder(_) | TKind::Local(_) | TKind::Clock | TKind::Break | TKind::NewMemo => {}
    }
}
/// Only variables declared directly at the top level survive a console line.
fn collect_lets(e: &TExpr, f: &TFunc, out: &mut Vec<(String, Var)>) {
    match &e.kind {
        TKind::Seq(items) => items.iter().for_each(|e| collect_lets(e, f, out)),
        TKind::Let(v, _) if !f.vars[*v].name.starts_with('(') => out.push((f.vars[*v].name.clone(), *v)),
        _ => {}
    }
}
