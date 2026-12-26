//! Generates machine code with Cranelift, for the console (JIT) and for
//! standalone binaries (object files) alike.
use crate::check::*;
use crate::load::is_standard;
use crate::natives::NATIVES;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{types::*, *};
use cranelift_codegen::Context;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use std::collections::HashMap;

type Vals = Vec<Value>;
const PTR: Type = I64;
/// Size of the arena position that `rt_mark` saves.
const MARK_BYTES: u32 = 32;
/// Size of `Loop` in the runtime. Its last field is the limit.
const LOOP_BYTES: u32 = 96;

/// name, parameters, results
const RUNTIME: &[(&str, &[Type], &[Type])] = &[
    ("rt_mark", &[PTR, PTR], &[]),
    ("rt_reset", &[PTR, PTR], &[]),
    ("rt_loop", &[PTR, PTR], &[]),
    ("rt_evacuate", &[PTR, PTR, PTR, PTR], &[]),
    ("rt_harvest", &[PTR, PTR, PTR, PTR], &[]),
    ("rt_copy", &[PTR, PTR, PTR], &[]),
    ("rt_memo_id", &[PTR], &[I64]),
    ("rt_memo", &[PTR, I64, I64], &[PTR]),
    ("rt_memo_keep", &[PTR, I64, I64, PTR, I64, PTR], &[PTR]),
    ("rt_buf_value", &[PTR, PTR, PTR, I64], &[]),
    ("rt_equal", &[PTR, PTR, PTR], &[I64]),
    ("rt_alloc", &[PTR, I64], &[PTR]),
    ("rt_array_new", &[PTR, I64, I64], &[PTR]),
    ("rt_array_try", &[PTR, I64, I64], &[PTR]),
    ("rt_array_grow", &[PTR, PTR, I64], &[]),
    ("rt_array_copy", &[PTR, PTR, I64], &[PTR]),
    ("rt_hash_new", &[PTR, I64, I64], &[PTR]),
    ("rt_hash_find", &[PTR, I64, I64, I64], &[PTR]),
    ("rt_hash_entry", &[PTR, PTR, I64, I64, I64], &[PTR]),
    ("rt_hash_remove", &[PTR, PTR, I64, I64], &[]),
    ("rt_hash_copy", &[PTR, PTR, I64], &[PTR]),
    ("rt_str_concat", &[PTR, PTR, PTR], &[PTR]),
    ("rt_str_eq", &[PTR, PTR], &[I64]),
    ("rt_str_cmp", &[PTR, PTR], &[I64]),
    ("rt_array_slice", &[PTR, PTR, I64, I64, I64, I64], &[PTR]),
    ("rt_array_concat", &[PTR, PTR, PTR, I64], &[PTR]),
    ("rt_array_reverse", &[PTR, PTR, I64], &[PTR]),
    ("rt_array_sort", &[PTR, PTR, PTR, I64, I64], &[PTR]),
    ("rt_str_size", &[PTR], &[I64]),
    ("rt_buf_start", &[PTR], &[]),
    ("rt_buf_int", &[PTR, I64], &[]),
    ("rt_buf_float", &[PTR, F64], &[]),
    ("rt_buf_bool", &[PTR, I64], &[]),
    ("rt_buf_str", &[PTR, PTR, I64], &[]),
    ("rt_buf_finish", &[PTR], &[PTR]),
    ("rt_buf_print", &[PTR], &[]),
    ("rt_buf_show", &[PTR], &[]),
    ("rt_clock", &[], &[F64]),
    ("rt_error", &[PTR, I64, I64, I64, I64], &[]),
    ("rt_raise", &[PTR, I64, PTR], &[]),
    ("rt_blame", &[PTR, I64], &[]),
    ("rt_error_line", &[PTR], &[I64]),
    ("rt_buf_depth", &[PTR], &[I64]),
    ("rt_rescue", &[PTR, I64], &[PTR]),
    ("rt_to_json", &[PTR, PTR, PTR, I64, PTR], &[I64]),
    ("rt_to_row", &[PTR, PTR, PTR, I64, PTR], &[I64]),
    ("rt_from_json", &[PTR, PTR, PTR, I64, PTR], &[I64]),
    ("rt_from_rows", &[PTR, PTR, PTR, I64, PTR], &[I64]),
    ("rt_serve", &[PTR, I64, PTR, I64, I64, I64, PTR, PTR], &[I64]),
    ("rt_parallel", &[PTR, I64, PTR, PTR, I64, I64], &[I64]),
];
const OVERFLOW: i64 = 0;
const DIV_ZERO: i64 = 1;
const BOUNDS: i64 = 2;
const STACK: i64 = 3;
const EMPTY: i64 = 4;
const SHIFT: i64 = 5;
const INTERRUPT: i64 = 6;
const BAD_FLOAT: i64 = 7;
const MEMORY: i64 = 8;

#[derive(Clone, Copy)]
pub enum Callee {
    /// It has nothing until the first call.
    Direct(Option<FuncId>),
    /// Address of a cell that holds the current version of the function.
    Cell(usize),
}

struct Outlined {
    id: FuncId,
    vars: Vec<VarInfo>,
    /// Captured variables in the order they appear in the environment.
    captures: Vec<Var>,
    kind: OutlinedKind,
}
enum OutlinedKind {
    ParMap { over: Ty, task: Box<Task> },
    Spawns(Vec<(Var, Task)>),
    Serve(Box<Task>),
    /// A block, its type and the places where it leaves the variables it changes.
    Block(Box<BlockFn>, Ty, Vec<(Var, i32)>, Vec<(Var, i32)>),
    Lambda(Box<Lambda>, Ty),
}

pub struct Backend<M: Module> {
    pub module: M,
    pub funcs: HashMap<String, (Callee, Sig)>,
    /// Address of the flag that stops running code. Only the console has one.
    pub interrupt: Option<usize>,
    /// The functions of the runtime that the program uses.
    runtime: HashMap<&'static str, FuncId>,
    literals: HashMap<String, DataId>,
    pending: Vec<Outlined>,
    /// Functions with calls that are not compiled yet.
    pub called: Vec<(String, FuncId)>,
    /// Those that go inside of a binary, or nothing for a program in memory.
    pub folders: Option<Vec<String>>,
    counter: usize,
    fctx: FunctionBuilderContext,
}

fn types_of(ty: &Ty) -> Vec<Type> {
    match ty {
        Ty::Nil | Ty::Null | Ty::Never => vec![],
        Ty::Opt(t) => [vec![I64], types_of(t)].concat(),
        Ty::Enum(_, v) => [vec![I64], payload(v).0.iter().flat_map(types_of).collect()].concat(),
        Ty::Float => vec![F64],
        Ty::Rec(n) => types_of(n.def()),
        Ty::Range => vec![I64, I64],
        Ty::Block(..) => vec![I64; 3],
        Ty::Tuple(t) | Ty::Struct(_, t) => t.iter().flat_map(|t| types_of(&t.1)).collect(),
        _ => vec![I64],
    }
}
/// Tells the runtime where the pointers of some values are. See `Layout` there.
/// Arrays with a type that contains itself are defined in lines of their own.
fn layout<'a>(types: impl IntoIterator<Item = &'a Ty>) -> String {
    fn one(ty: &Ty, defs: &mut Vec<(Ty, String)>) -> String {
        match ty {
            Ty::Array(_) | Ty::Hash(..) if ty.recursive() => {
                let known = defs.iter().position(|d| d.0 == *ty);
                let at = known.unwrap_or_else(|| {
                    let at = defs.len();
                    defs.push((ty.clone(), String::new()));
                    defs[at].1 = list(ty, defs);
                    at
                });
                format!("@{at};")
            }
            Ty::Block(..) => ".&.".into(),
            Ty::Fn(..) => "x".into(),
            Ty::Memo => "m".into(),
            Ty::Str | Ty::Bytes => "s".into(),
            Ty::Array(_) | Ty::Hash(..) => list(ty, defs),
            Ty::Opt(t) => format!(".{}", one(t, defs)),
            Ty::Enum(_, v) => format!(".{}", payload(v).0.iter().map(|t| one(t, defs)).collect::<String>()),
            Ty::Tuple(t) | Ty::Struct(_, t) => t.iter().map(|t| one(&t.1, defs)).collect(),
            Ty::Rec(n) => one(n.def(), defs),
            _ => ".".repeat(ty.slots()),
        }
    }
    fn list(ty: &Ty, defs: &mut Vec<(Ty, String)>) -> String {
        match ty {
            Ty::Hash(k, v) => format!("{{{}{}}}", one(k, defs), one(v, defs)),
            _ => format!("[{}]", one(&ty.elem().unwrap(), defs)),
        }
    }
    let mut defs = vec![];
    let main: String = types.into_iter().map(|t| one(t, &mut defs)).collect();
    defs.into_iter().fold(main, |all, d| all + "\n" + &d.1)
}

/// The type for the functions that convert JSON and rows or show values. See
/// `Shape` in the runtime. Types that contain themselves have their own line.
fn describe(ty: &Ty) -> String {
    type Defs = Vec<(String, String)>;
    fn fields(name: &str, f: &[(Option<String>, Ty)], defs: &mut Defs) -> String {
        let all: String = f.iter().map(|(n, t)| format!("{}:{}", n.as_deref().unwrap_or(""), one(t, defs))).collect();
        format!("({};{all})", name.rsplit('.').next().unwrap())
    }
    fn one(ty: &Ty, defs: &mut Defs) -> String {
        let Some(name) = ty.name().filter(|_| ty.recursive()) else { return inline(ty, defs) };
        let known = defs.iter().position(|d| d.0 == name);
        let at = known.unwrap_or_else(|| {
            let at = defs.len();
            defs.push((name.into(), String::new()));
            defs[at].1 = inline(if let Ty::Rec(n) = ty { n.def() } else { ty }, defs);
            at
        });
        format!("@{at},{};", ty.slots())
    }
    fn inline(ty: &Ty, defs: &mut Defs) -> String {
        match ty {
            Ty::Int => "i".into(),
            Ty::Float => "f".into(),
            Ty::Bool => "b".into(),
            Ty::Str => "s".into(),
            Ty::Bytes => "y".into(),
            Ty::Range => "r".into(),
            Ty::Memo => "m".into(),
            Ty::Fn(..) => format!("x{ty};"),
            Ty::Opt(t) => format!("?{}", one(t, defs)),
            Ty::Array(t) => format!("[{}", one(t, defs)),
            Ty::Hash(k, v) => format!("{{{}{}", one(k, defs), one(v, defs)),
            Ty::Tuple(t) if t.iter().any(|t| t.0.is_none()) => format!("<{}>", t.iter().map(|t| one(&t.1, defs)).collect::<String>()),
            Ty::Tuple(t) => fields("", t, defs),
            Ty::Struct(n, t) => fields(n.base(), t, defs),
            Ty::Enum(name, variants) => {
                let mut out = format!("{}{};", if &**name == "json.Value" { "*" } else { "|" }, ty.slots());
                for ((name, f), at) in variants.iter().zip(payload(variants).1) {
                    let at: Vec<String> = at.iter().map(usize::to_string).collect();
                    out += &format!("{name}@{};{}", at.join(","), fields(name, f, defs));
                }
                out + "|"
            }
            _ => unreachable!("{ty}"),
        }
    }
    let mut defs = vec![];
    let main = one(ty, &mut defs);
    defs.into_iter().fold(main, |all, d| all + "\n" + &d.1)
}

impl<M: Module> Backend<M> {
    pub fn new(module: M) -> Self {
        Backend {
            module,
            funcs: HashMap::new(),
            interrupt: None,
            runtime: HashMap::new(),
            literals: HashMap::new(),
            folders: None,
            pending: vec![],
            called: vec![],
            counter: 0,
            fctx: FunctionBuilderContext::new(),
        }
    }
    /// Only declared when used: the linker loads what the object names.
    fn runtime(&mut self, name: &str) -> FuncId {
        if let Some(id) = self.runtime.get(name) {
            return *id;
        }
        let natives = NATIVES.iter().map(|n| (n.symbol, &[PTR, PTR, PTR, I64][..], &[I64][..]));
        let (name, params, rets) = RUNTIME.iter().copied().chain(natives).find(|f| f.0 == name).unwrap();
        let mut sig = self.module.make_signature();
        sig.params.extend(params.iter().map(|t| AbiParam::new(*t)));
        sig.returns.extend(rets.iter().map(|t| AbiParam::new(*t)));
        let id = self.module.declare_function(name, Linkage::Import, &sig).unwrap();
        self.runtime.insert(name, id);
        id
    }
    fn signature(&self, s: &Sig) -> Signature {
        let mut sig = self.module.make_signature();
        let mut add = |t| sig.params.push(AbiParam::new(t));
        add(PTR);
        for (i, (_, ty)) in s.params.iter().enumerate() {
            if i == 0 && s.bang_self {
                add(PTR);
            } else {
                types_of(ty).into_iter().for_each(&mut add);
            }
        }
        let ret = types_of(&s.ret);
        if ret.len() > 1 {
            add(PTR);
        } else {
            sig.returns.extend(ret.iter().map(|t| AbiParam::new(*t)));
        }
        sig.returns.push(AbiParam::new(I64));
        sig
    }
    /// Like a function whose first parameter is where its variables are.
    fn block_signature(&self, ty: &Ty) -> Signature {
        let (Ty::Block(takes, gives) | Ty::Fn(takes, gives)) = ty else { unreachable!() };
        let params = [&Ty::Int].into_iter().chain(takes).map(|t| (String::new(), t.clone())).collect();
        self.signature(&Sig { params, ret: (**gives).clone(), bang_self: false })
    }
    pub fn declare(&mut self, name: &str, sig: &Sig) -> FuncId {
        self.counter += 1;
        let unique = format!("{name}.{}", self.counter);
        let sig = self.signature(sig);
        self.module.declare_function(&unique, Linkage::Local, &sig).unwrap()
    }
    fn declare_task(&mut self) -> FuncId {
        self.counter += 1;
        let mut sig = self.module.make_signature();
        sig.params.extend([PTR, PTR, I64, I64].map(AbiParam::new));
        sig.returns.push(AbiParam::new(I64));
        self.module.declare_function(&format!("task.{}", self.counter), Linkage::Local, &sig).unwrap()
    }
    pub fn literal(&mut self, s: &str) -> DataId {
        if let Some(id) = self.literals.get(s) {
            return *id;
        }
        let id = self.bytes(s.as_bytes());
        self.literals.insert(s.into(), id);
        id
    }
    pub fn bytes(&mut self, s: &[u8]) -> DataId {
        let id = self.module.declare_anonymous_data(false, false).unwrap();
        let mut d = DataDescription::new();
        d.define([&(s.len() as u64).to_le_bytes(), s].concat().into_boxed_slice());
        d.set_align(8);
        self.module.define_data(id, &d).unwrap();
        id
    }
    /// What the program calls a folder: its path, or another name when it is inside.
    fn folder(&mut self, path: &str) -> String {
        let Some(folders) = &mut self.folders else {
            lume_runtime::dev::watch(path);
            return path.into();
        };
        let i = folders.iter().position(|f| f == path).unwrap_or_else(|| {
            folders.push(path.into());
            folders.len() - 1
        });
        format!("{}{i}", lume_runtime::embed::NAME)
    }

    /// `cells` pairs console variables with the memory that holds them.
    pub fn define(&mut self, id: FuncId, f: &TFunc, cells: &[(Var, usize)]) {
        let mut ctx = self.module.make_context();
        ctx.func.signature = self.signature(&f.sig);
        self.build(id, ctx, &f.vars, |g, params| g.function(f, params, cells));
        while let Some(o) = self.pending.pop() {
            let mut ctx = self.module.make_context();
            ctx.func.signature = self.module.declarations().get_function_decl(o.id).signature.clone();
            self.build(o.id, ctx, &o.vars, |g, params| g.outlined(&o, params));
        }
    }
    fn build(&mut self, id: FuncId, mut ctx: Context, vars: &[VarInfo], f: impl FnOnce(&mut Gen<M>, Vals)) {
        let mut fctx = std::mem::take(&mut self.fctx);
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let params = b.block_params(entry).to_vec();
        let fail = b.create_block();
        b.set_cold_block(fail);
        let mut g = Gen {
            b,
            be: self,
            infos: vars,
            vars: vec![None; vars.len()],
            ctx: params[0],
            fail,
            shared: vec![],
            before: vec![],
            block: None,
            sig: None,
            self_ptr: None,
            out_ptr: None,
            region: None,
            turns: vec![],
            exits: vec![],
            buffers: 0,
            line: 0,
        };
        f(&mut g, params);
        // The shared exit for runtime errors: return a non-zero status.
        g.b.switch_to_block(fail);
        g.share();
        let mut rets: Vals = vec![];
        let types: Vec<Type> = g.b.func.signature.returns.iter().map(|p| p.value_type).collect();
        for (i, ty) in types.iter().enumerate() {
            let last = i == types.len() - 1;
            rets.push(if *ty == F64 { g.b.ins().f64const(0.0) } else { g.b.ins().iconst(I64, last as i64) });
        }
        g.b.ins().return_(&rets);
        g.b.seal_all_blocks();
        let config = g.be.module.target_config();
        g.b.finalize(config);
        self.fctx = fctx;
        if let Err(e) = self.module.define_function(id, &mut ctx) {
            panic!("internal compiler error: {e:?}\n{}", ctx.func.display());
        }
    }
}

struct Gen<'a, 'b, M: Module> {
    b: FunctionBuilder<'b>,
    be: &'a mut Backend<M>,
    infos: &'a [VarInfo],
    vars: Vec<Option<Vec<Variable>>>,
    ctx: Value,
    fail: Block,
    /// The variables that a block changes, which the code around it reads there.
    shared: Vec<(Var, Value, i32)>,
    /// Memory with the value from before of some variables. After an error the
    /// caller or the console go on with it, but its arrays may have changed.
    before: Vec<(Var, Value, i32)>,
    /// The block that the next call takes: where its variables are, and which
    /// of them it changes.
    block: Option<(Value, Vec<(Var, i32)>)>,
    sig: Option<Sig>,
    self_ptr: Option<Value>,
    out_ptr: Option<Value>,
    region: Option<StackSlot>,
    /// Where `next` and `break` go, with the text buffers that are open there.
    turns: Vec<(Block, usize)>,
    exits: Vec<(Block, usize)>,
    buffers: usize,
    /// Source line of the expression being compiled.
    line: u32,
}
enum Loc {
    Vars(Vec<Variable>),
    Mem(Value, i32),
}

impl<M: Module> Gen<'_, '_, M> {
    // ---- small helpers ----
    fn int(&mut self, n: i64) -> Value {
        self.b.ins().iconst(I64, n)
    }
    fn load(&mut self, ty: Type, p: Value, off: i32) -> Value {
        self.b.ins().load(ty, MemFlagsData::trusted(), p, off)
    }
    fn store(&mut self, v: Value, p: Value, off: i32) {
        self.b.ins().store(MemFlagsData::trusted(), v, p, off);
    }
    fn load_all(&mut self, ty: &Ty, p: Value, off: i32) -> Vals {
        types_of(ty).into_iter().enumerate().map(|(i, t)| self.load(t, p, off + 8 * i as i32)).collect()
    }
    fn store_all(&mut self, vals: &[Value], p: Value, off: i32) {
        for (i, v) in vals.iter().enumerate() {
            self.store(*v, p, off + 8 * i as i32);
        }
    }
    fn slot(&mut self, bytes: u32) -> Value {
        let s = self.new_slot(bytes);
        self.b.ins().stack_addr(PTR, s, 0)
    }
    fn new_slot(&mut self, bytes: u32) -> StackSlot {
        self.b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, bytes.max(8), 3))
    }
    fn rt(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        let f = self.be.runtime(name);
        let f = self.be.module.declare_func_in_func(f, self.b.func);
        let call = self.b.ins().call(f, args);
        self.b.inst_results(call).first().copied()
    }
    fn rt_ctx(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        let mut all = vec![self.ctx];
        all.extend(args);
        self.rt(name, &all)
    }
    /// For what can make something large, which does not exist if there is no memory for it.
    fn make(&mut self, name: &str, args: &[Value]) -> Value {
        let v = self.rt_ctx(name, args);
        self.check_limit(self.line);
        v.unwrap_or(self.ctx)
    }
    fn var(&mut self, v: Var) -> Vec<Variable> {
        if self.vars[v].is_none() {
            let vars = types_of(&self.infos[v].ty).into_iter().map(|t| self.b.declare_var(t)).collect();
            self.vars[v] = Some(vars);
        }
        self.vars[v].clone().unwrap()
    }
    fn set_var(&mut self, v: Var, vals: &[Value]) {
        for (var, val) in self.var(v).into_iter().zip(vals) {
            self.b.def_var(var, *val);
        }
    }
    fn get_var(&mut self, v: Var) -> Vals {
        self.var(v).into_iter().map(|v| self.b.use_var(v)).collect()
    }
    fn new_block_here(&mut self) {
        let b = self.b.create_block();
        self.b.switch_to_block(b);
    }
    /// Stops with a runtime error when `bad` is non-zero.
    fn check(&mut self, bad: Value, kind: i64, line: u32, a: Option<Value>, b: Option<Value>) {
        let (err, ok) = (self.b.create_block(), self.b.create_block());
        self.b.set_cold_block(err);
        self.b.ins().brif(bad, err, &[], ok, &[]);
        self.b.switch_to_block(err);
        let zero = self.int(0);
        let (kind, line) = (self.int(kind), self.int(line as i64));
        self.rt_ctx("rt_error", &[kind, line, a.unwrap_or(zero), b.unwrap_or(zero)]);
        self.b.ins().jump(self.fail, &[]);
        self.b.switch_to_block(ok);
    }
    fn check_interrupt(&mut self, line: u32) {
        if let Some(flag) = self.be.interrupt {
            let p = self.int(flag as i64);
            // Atomic, because the optimizer cannot see that a signal handler changes it.
            let stop = self.b.ins().atomic_load(I8, MemFlagsData::trusted(), p);
            self.check(stop, INTERRUPT, line, None, None);
        }
    }
    fn check_status(&mut self, status: Value) {
        let ok = self.b.create_block();
        self.b.ins().brif(status, self.fail, &[], ok, &[]);
        self.b.switch_to_block(ok);
    }
    /// Errors in the packages of the compiler belong to the line that calls them.
    fn check_call(&mut self, name: &str, status: Value) {
        if !name.split_once('.').is_some_and(|n| is_standard(n.0)) {
            return self.check_status(status);
        }
        let (bad, ok) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(status, bad, &[], ok, &[]);
        self.b.switch_to_block(bad);
        let line = self.int(self.line as i64);
        self.rt_ctx("rt_blame", &[line]);
        self.b.ins().jump(self.fail, &[]);
        self.b.switch_to_block(ok);
    }
    fn bool(&mut self, v: Value) -> Value {
        self.b.ins().uextend(I64, v)
    }
    /// Emits `for i in from..to`. The body may leave through `exit`.
    fn count(&mut self, from: Value, to: Value, body: impl FnOnce(&mut Self, Value, Block)) {
        let line = self.line;
        let i = self.b.declare_var(I64);
        self.b.def_var(i, from);
        let (head, inner, exit) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        self.b.ins().jump(head, &[]);
        self.b.switch_to_block(head);
        let now = self.b.use_var(i);
        let more = self.b.ins().icmp(IntCC::SignedLessThan, now, to);
        self.b.ins().brif(more, inner, &[], exit, &[]);
        self.b.switch_to_block(inner);
        body(self, now, exit);
        self.check_interrupt(line);
        let next = self.b.ins().iadd_imm_s(now, 1);
        self.b.def_var(i, next);
        self.b.ins().jump(head, &[]);
        self.b.switch_to_block(exit);
    }

    // ---- functions ----
    fn function(&mut self, f: &TFunc, params: Vals, cells: &[(Var, usize)]) {
        self.sig = Some(f.sig.clone());
        let mut at = 1;
        for (i, (_, ty)) in f.sig.params.iter().enumerate() {
            if i == 0 && f.sig.bang_self {
                self.self_ptr = Some(params[at]);
                self.before.push((i, params[at], 0));
                let vals = self.load_all(ty, params[at], 0);
                self.set_var(i, &vals);
                at += 1;
            } else {
                self.set_var(i, &params[at..at + ty.slots()]);
                at += ty.slots();
            }
        }
        if f.sig.ret.slots() > 1 {
            self.out_ptr = Some(params[at]);
        }
        for (v, addr) in cells.iter().filter(|c| c.0 < f.globals).copied() {
            let p = self.int(addr as i64);
            self.before.push((v, p, 0));
            let vals = self.load_all(&f.vars[v].ty, p, 0);
            self.set_var(v, &vals);
        }
        let mut calls = false;
        scan(&f.body, &mut |e| calls |= matches!(e.kind, TKind::Call(..) | TKind::CallBang(..) | TKind::Yield(..) | TKind::Invoke(..)));
        if calls {
            self.check_stack(f.body.line);
        }
        let body = match &f.body.kind {
            TKind::Region(inner) => {
                self.region = Some(self.open_region());
                inner
            }
            _ => &f.body,
        };
        let line = self.be.interrupt.is_some() && f.def.is_empty();
        let vals = if line { self.console_line(body, f.globals) } else { self.expr(body) };
        if body.ty == Ty::Never {
            self.b.ins().trap(TrapCode::unwrap_user(1));
            return;
        }
        for (v, addr) in cells {
            let p = self.int(*addr as i64);
            let vals = self.get_var(*v);
            self.store_all(&vals, p, 0);
        }
        self.ret(&vals);
    }
    /// The console goes on after an error, without what the line had allocated.
    fn console_line(&mut self, body: &TExpr, globals: usize) -> Vals {
        let (state, failed) = (self.open_loop(), self.b.create_block());
        self.b.set_cold_block(failed);
        let outer = std::mem::replace(&mut self.fail, failed);
        let vals = self.expr(body);
        self.fail = outer;
        let ok = self.b.create_block();
        self.b.ins().jump(ok, &[]);
        self.b.switch_to_block(failed);
        let keep: Vec<Var> = effects(body, globals).1.into_iter().collect();
        self.end_turn(state, &keep, (&Ty::Nil, &[]));
        self.b.ins().jump(outer, &[]);
        self.b.switch_to_block(ok);
        vals
    }
    fn check_stack(&mut self, line: u32) {
        self.check_limit(line);
        self.check_interrupt(line);
    }
    /// That of the stack, which the runtime changes when there is no more memory.
    fn check_limit(&mut self, line: u32) {
        let sp = self.b.ins().get_stack_pointer(PTR);
        let limit = self.load(PTR, self.ctx, 0);
        let bad = self.b.ins().icmp(IntCC::UnsignedLessThan, sp, limit);
        self.check(bad, STACK, line, None, None);
    }
    fn open_region(&mut self) -> StackSlot {
        let s = self.new_slot(MARK_BYTES);
        let p = self.b.ins().stack_addr(PTR, s, 0);
        self.rt_ctx("rt_mark", &[p]);
        s
    }
    fn close_region(&mut self, s: StackSlot) {
        let p = self.b.ins().stack_addr(PTR, s, 0);
        self.rt_ctx("rt_reset", &[p]);
    }
    fn open_loop(&mut self) -> StackSlot {
        let s = self.new_slot(LOOP_BYTES);
        let p = self.b.ins().stack_addr(PTR, s, 0);
        self.rt_ctx("rt_loop", &[p]);
        s
    }
    /// Goes to `next` unless the loop has allocated enough to free its garbage.
    fn when_full(&mut self, s: StackSlot, next: Block) -> Value {
        let full = self.b.create_block();
        self.b.set_cold_block(full);
        let state = self.b.ins().stack_addr(PTR, s, 0);
        let (bytes, limit) = (self.load(I64, self.ctx, 8), self.load(I64, state, 16));
        let over = self.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, bytes, limit);
        self.b.ins().brif(over, full, &[], next, &[]);
        self.b.switch_to_block(full);
        state
    }
    /// Between two turns of a `map` where only its results are alive.
    fn harvest(&mut self, s: StackSlot, ty: &Ty, results: Value) {
        let next = self.b.create_block();
        let state = self.when_full(s, next);
        let layout = self.str_lit(&layout([ty]));
        self.rt_ctx("rt_harvest", &[state, results, layout]);
        self.check_limit(self.line);
        self.b.ins().jump(next, &[]);
        self.b.switch_to_block(next);
    }
    /// Between two turns of a loop: frees its garbage if there is enough of it.
    /// `acc` is the value that the loop is building.
    fn end_turn(&mut self, s: StackSlot, keep: &[Var], acc: (&Ty, &[Variable])) {
        let next = self.b.create_block();
        let state = self.when_full(s, next);
        let mut roots = vec![(acc.0.clone(), Loc::Vars(acc.1.to_vec()))];
        for v in keep {
            let ty = self.infos[*v].ty.clone();
            for (_, p, off) in self.before.iter().filter(|b| b.0 == *v) {
                roots.push((ty.clone(), Loc::Mem(*p, *off)));
            }
            roots.push((ty, Loc::Vars(self.var(*v))));
        }
        let slots: usize = roots.iter().map(|r| r.0.slots()).sum();
        let buf = self.slot(8 * slots as u32);
        let mut at = 0;
        for (ty, loc) in &roots {
            let vals = self.read(loc, ty);
            self.store_all(&vals, buf, at);
            at += 8 * vals.len() as i32;
        }
        let layout = self.str_lit(&layout(roots.iter().map(|r| &r.0)));
        self.rt_ctx("rt_evacuate", &[state, buf, layout]);
        let mut at = 0;
        for (ty, loc) in &roots {
            let vals = self.load_all(ty, buf, at);
            at += 8 * vals.len() as i32;
            if let Loc::Vars(_) = loc {
                self.write(loc, &vals);
            }
        }
        self.check_limit(self.line);
        self.b.ins().jump(next, &[]);
        self.b.switch_to_block(next);
    }
    fn ret(&mut self, vals: &[Value]) {
        if let Some(s) = self.region {
            self.close_region(s);
        }
        if let Some(p) = self.self_ptr {
            let me = self.get_var(0);
            self.store_all(&me, p, 0);
        }
        let ok = self.int(0);
        if let Some(p) = self.out_ptr {
            self.store_all(vals, p, 0);
            self.b.ins().return_(&[ok]);
        } else {
            let mut rets = vals.to_vec();
            rets.push(ok);
            self.b.ins().return_(&rets);
        }
    }
    fn share(&mut self) {
        for (v, p, off) in self.shared.clone() {
            let vals = self.get_var(v);
            self.store_all(&vals, p, off);
        }
    }
    /// Compiles a block apart. Its value is its code, the variables around it that
    /// it uses and their layout for the runtime.
    fn make_block(&mut self, e: &TExpr) -> Vals {
        let TKind::Block(f) = &e.kind else { unreachable!() };
        let uses = uses(e);
        let (mut vals, mut types, mut changes, mut before): (Vals, Vec<Ty>, _, _) = (vec![], vec![], vec![], vec![]);
        for (v, changed) in &uses {
            let ty = &self.infos[*v].ty;
            if *changed {
                changes.push((*v, 8 * vals.len() as i32));
            }
            // Nothing else can point to memory from after the call.
            let points = *changed || matches!(ty, Ty::Block(..));
            types.push(if points { ty.clone() } else { Ty::Tuple(vec![(None, Ty::Int); ty.slots()]) });
            vals.extend(self.get_var(*v));
        }
        for (v, p, off) in self.before.clone() {
            if uses.get(&v) == Some(&true) {
                let ty = &self.infos[v].ty;
                before.push((v, 8 * vals.len() as i32));
                types.push(ty.clone());
                vals.extend(self.load_all(ty, p, off));
            }
        }
        let env = self.slot(8 * vals.len() as u32);
        self.store_all(&vals, env, 0);
        self.be.counter += 1;
        let name = format!("block.{}", self.be.counter);
        let sig = self.be.block_signature(&e.ty);
        let id = self.be.module.declare_function(&name, Linkage::Local, &sig).unwrap();
        self.block = Some((env, changes.clone()));
        let kind = OutlinedKind::Block(f.clone(), e.ty.clone(), changes, before);
        self.be.pending.push(Outlined { id, vars: self.infos.to_vec(), captures: uses.into_keys().collect(), kind });
        let f = self.be.module.declare_func_in_func(id, self.b.func);
        vec![self.b.ins().func_addr(PTR, f), env, self.str_lit(&layout(&types))]
    }
    /// In memory it is the bytes after this first word, its code, the layout of the
    /// variables that it keeps, and them. See `Pointer::Fn` in the runtime.
    fn make_lambda(&mut self, l: &Lambda, ty: &Ty) -> Vals {
        let given = self.all(&l.given);
        self.be.counter += 1;
        let name = format!("lambda.{}", self.be.counter);
        let sig = self.be.block_signature(ty);
        let id = self.be.module.declare_function(&name, Linkage::Local, &sig).unwrap();
        let kind = OutlinedKind::Lambda(Box::new(l.clone()), ty.clone());
        self.be.pending.push(Outlined { id, vars: self.infos.to_vec(), captures: l.captures.clone(), kind });
        let bytes = self.int(16 + 8 * given.len() as i64);
        let all = self.int(24 + 8 * given.len() as i64);
        let p = self.rt_ctx("rt_alloc", &[all]).unwrap();
        let f = self.be.module.declare_func_in_func(id, self.b.func);
        let code = self.b.ins().func_addr(PTR, f);
        let layout = self.str_lit(&layout(l.given.iter().map(|e| &e.ty)));
        self.store_all(&[bytes, code, layout], p, 0);
        self.store_all(&given, p, 24);
        vec![p]
    }
    /// Calls the code of a block or of a function that is a value.
    fn call_code(&mut self, ty: &Ty, gives: &Ty, code: Value, env: Value, args: Vals) -> Vals {
        let sig = self.be.block_signature(ty);
        let sig = self.b.import_signature(sig);
        let slots = gives.slots();
        let out = (slots > 1).then(|| self.slot(8 * slots as u32));
        let all = [vec![self.ctx, env], args, out.into_iter().collect()].concat();
        let call = self.b.ins().call_indirect(sig, code, &all);
        let mut r = self.b.inst_results(call).to_vec();
        let status = r.pop().unwrap();
        self.check_status(status);
        match out {
            Some(p) => self.load_all(gives, p, 0),
            None => r,
        }
    }
    fn outlined(&mut self, o: &Outlined, params: Vals) {
        let env = params[1];
        let mut off = 0;
        for v in &o.captures {
            let vals = self.load_all(&o.vars[*v].ty, env, off);
            off += 8 * vals.len() as i32;
            self.set_var(*v, &vals);
        }
        if let OutlinedKind::Block(f, ty, changes, before) = &o.kind {
            self.shared = changes.iter().map(|(v, off)| (*v, env, *off)).collect();
            self.before = before.iter().map(|(v, off)| (*v, env, *off)).collect();
            return self.code(ty, &f.params, &f.body, &params);
        }
        if let OutlinedKind::Lambda(l, ty) = &o.kind {
            self.check_stack(l.body.line);
            return self.code(ty, &l.params, &l.body, &params);
        }
        let (start, end) = (params[2], params[3]);
        match &o.kind {
            OutlinedKind::Block(..) | OutlinedKind::Lambda(..) => {}
            OutlinedKind::ParMap { over, task } => {
                self.line = task.body.line;
                let src = self.load(I64, env, off);
                let out = self.load(PTR, env, off + 8);
                self.count(start, end, |g, i, _| {
                    let elem = match over {
                        Ty::Range => vec![g.b.ins().iadd(src, i)],
                        _ => g.element(&over.elem().unwrap(), src, i),
                    };
                    g.set_var(task.param.unwrap(), &elem);
                    let vals = g.expr(&task.body);
                    let at = g.offset(out, i, vals.len());
                    g.store_all(&vals, at, 0);
                    if task.body.ty.heap() {
                        g.check_limit(g.line);
                    }
                });
            }
            // Here the other parameters are the request and where the response goes.
            OutlinedKind::Serve(task) => {
                self.line = task.body.line;
                let param = task.param.unwrap();
                let request = self.load_all(&o.vars[param].ty, start, 0);
                self.set_var(param, &request);
                let response = self.expr(&task.body);
                self.store_all(&response, end, 0);
            }
            OutlinedKind::Spawns(tasks) => {
                let out = self.load(PTR, env, off);
                let mut at = 0;
                for (k, (_, task)) in tasks.iter().enumerate() {
                    let (run, next) = (self.b.create_block(), self.b.create_block());
                    let mine = self.b.ins().icmp_imm_s(IntCC::Equal, start, k as i64);
                    self.b.ins().brif(mine, run, &[], next, &[]);
                    self.b.switch_to_block(run);
                    let vals = self.expr(&task.body);
                    self.store_all(&vals, out, at);
                    at += 8 * vals.len() as i32;
                    self.b.ins().jump(next, &[]);
                    self.b.switch_to_block(next);
                }
            }
        }
        let ok = self.int(0);
        self.b.ins().return_(&[ok]);
    }

    /// The code of a block or of a function that is a value.
    fn code(&mut self, ty: &Ty, vars: &[Var], body: &TExpr, params: &[Value]) {
        let (Ty::Block(takes, gives) | Ty::Fn(takes, gives)) = ty else { unreachable!() };
        let mut at = 2;
        for (i, ty) in takes.iter().enumerate() {
            if let Some(v) = vars.get(i) {
                self.set_var(*v, &params[at..at + ty.slots()]);
            }
            at += ty.slots();
        }
        self.out_ptr = params.get(at).copied();
        let vals = self.expr(body);
        if body.ty == Ty::Never && **gives != Ty::Never {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        } else {
            self.share();
            self.ret(&vals);
        }
    }

    // ---- arrays ----
    fn offset(&mut self, base: Value, i: Value, slots: usize) -> Value {
        let bytes = self.b.ins().imul_imm_s(i, 8 * slots as i64);
        self.b.ins().iadd(base, bytes)
    }
    fn element(&mut self, ty: &Ty, data: Value, i: Value) -> Vals {
        let p = self.offset(data, i, ty.slots());
        self.load_all(ty, p, 0)
    }
    fn len(&mut self, a: Value) -> Value {
        self.load(I64, a, 0)
    }
    fn data(&mut self, a: Value) -> Value {
        self.load(PTR, a, 16)
    }
    fn new_array(&mut self, cap: Value, slots: usize) -> Value {
        let slots = self.int(slots as i64);
        self.rt_ctx("rt_array_new", &[cap, slots]).unwrap()
    }
    /// For sizes that the program calculates, which can be more than what fits in memory.
    fn new_list(&mut self, n: Value, slots: usize) -> Value {
        let slots = self.int(slots as i64);
        let a = self.rt_ctx("rt_array_try", &[n, slots]).unwrap();
        let bad = self.b.ins().icmp_imm_s(IntCC::Equal, a, 0);
        self.check(bad, MEMORY, self.line, Some(n), None);
        a
    }
    fn push(&mut self, a: Value, vals: &[Value]) {
        let (len, cap) = (self.len(a), self.load(I64, a, 8));
        let full = self.b.ins().icmp(IntCC::Equal, len, cap);
        let (grow, ok) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(full, grow, &[], ok, &[]);
        self.b.switch_to_block(grow);
        let slots = self.int(vals.len() as i64);
        self.make("rt_array_grow", &[a, slots]);
        self.b.ins().jump(ok, &[]);
        self.b.switch_to_block(ok);
        let data = self.data(a);
        let p = self.offset(data, len, vals.len());
        self.store_all(vals, p, 0);
        let len = self.b.ins().iadd_imm_s(len, 1);
        self.store(len, a, 0);
    }
    /// Whether the keys are strings and the slots of an entry.
    fn hash_shape(&mut self, ty: &Ty) -> (Value, Value) {
        let Ty::Hash(k, v) = ty else { unreachable!() };
        (self.int((**k == Ty::Str) as i64), self.int(1 + v.slots() as i64))
    }
    /// Address of the entry of a key, or zero.
    fn hash_find(&mut self, ty: &Ty, h: Value, k: Value) -> Value {
        let (is_str, slots) = self.hash_shape(ty);
        self.rt("rt_hash_find", &[h, k, is_str, slots]).unwrap()
    }
    fn hash_set(&mut self, ty: &Ty, h: Value, k: Value, v: &[Value]) {
        let (is_str, slots) = self.hash_shape(ty);
        let entry = self.make("rt_hash_entry", &[h, k, is_str, slots]);
        self.store_all(v, entry, 8);
    }
    /// The value of an entry as the optional `ty`.
    fn hash_value(&mut self, ty: &Ty, entry: Value) -> Vals {
        let types = types_of(ty);
        let Ty::Opt(value) = ty else { unreachable!() };
        self.choose(entry, &types, |g| [vec![g.int(1)], g.load_all(value, entry, 8)].concat(), |g| g.zeros(ty))
    }
    /// Bounds-checked address of an element. Negative indexes count from the end.
    /// Counts from the end if it is negative, and has to exist.
    fn position(&mut self, a: Value, i: Value, line: u32) -> Value {
        let len = self.len(a);
        let from_end = self.b.ins().iadd(i, len);
        let neg = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, i, 0);
        let at = self.b.ins().select(neg, from_end, i);
        let bad = self.b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, at, len);
        self.check(bad, BOUNDS, line, Some(i), Some(len));
        at
    }
    fn index(&mut self, a: Value, i: Value, slots: usize, line: u32) -> Value {
        let at = self.position(a, i, line);
        let data = self.data(a);
        self.offset(data, at, slots)
    }
    /// First position and number of elements of an array or range.
    fn size_of(&mut self, ty: &Ty, v: &[Value]) -> Value {
        if *ty == Ty::Range {
            let n = self.b.ins().isub(v[1], v[0]);
            let zero = self.int(0);
            self.b.ins().smax(n, zero)
        } else {
            self.len(v[0])
        }
    }
    fn each(&mut self, ty: &Ty, v: &[Value], body: impl FnOnce(&mut Self, Vals, Value, Block)) {
        let n = self.size_of(ty, v);
        let zero = self.int(0);
        let v = v.to_vec();
        self.count(zero, n, |g, i, exit| {
            let elem = match ty {
                Ty::Range => vec![g.b.ins().iadd(v[0], i)],
                _ => {
                    let data = g.data(v[0]);
                    g.element(&ty.elem().unwrap(), data, i)
                }
            };
            body(g, elem, i, exit)
        });
    }
    fn choose(
        &mut self,
        cond: Value,
        types: &[Type],
        yes: impl FnOnce(&mut Self) -> Vals,
        no: impl FnOnce(&mut Self) -> Vals,
    ) -> Vals {
        let (a, b, end) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        types.iter().for_each(|t| _ = self.b.append_block_param(end, *t));
        self.b.ins().brif(cond, a, &[], b, &[]);
        self.b.switch_to_block(a);
        let v: Vec<BlockArg> = yes(self).into_iter().map(BlockArg::Value).collect();
        self.b.ins().jump(end, &v);
        self.b.switch_to_block(b);
        let v: Vec<BlockArg> = no(self).into_iter().map(BlockArg::Value).collect();
        self.b.ins().jump(end, &v);
        self.b.switch_to_block(end);
        self.b.block_params(end).to_vec()
    }
    fn zeros(&mut self, ty: &Ty) -> Vals {
        types_of(ty).into_iter().map(|t| if t == F64 { self.b.ins().f64const(0.0) } else { self.int(0) }).collect()
    }
    /// Makes an array private that still shares those inside of its elements.
    fn copy_elements(&mut self, ty: &Ty, a: Value) {
        let elem = ty.elem().unwrap();
        if elem.has_array() {
            self.each(ty, &[a], |g, e, i, _| {
                let e = g.copy(&elem, &e);
                let data = g.data(a);
                let p = g.offset(data, i, e.len());
                g.store_all(&e, p, 0);
            });
        }
    }
    fn copy(&mut self, ty: &Ty, v: &[Value]) -> Vals {
        match ty {
            Ty::Array(_) | Ty::Hash(..) if ty.recursive() => {
                let (p, layout) = (self.slot(8), self.str_lit(&layout([ty])));
                self.store_all(v, p, 0);
                self.make("rt_copy", &[p, layout]);
                self.load_all(ty, p, 0)
            }
            Ty::Rec(n) => self.copy(n.def(), v),
            Ty::Array(_) | Ty::Hash(..) => {
                let elem = ty.elem().unwrap();
                let slots = self.int(elem.slots() as i64);
                let copy = if let Ty::Array(_) = ty { "rt_array_copy" } else { "rt_hash_copy" };
                let c = self.make(copy, &[v[0], slots]);
                self.copy_elements(ty, c);
                vec![c]
            }
            Ty::Enum(_, variants) if ty.has_array() => {
                let mut out = vec![v[0]];
                for (i, t) in payload(variants).0.iter().enumerate() {
                    let p = v[i + 1];
                    // Zero when the variant does not use it.
                    let part = if t.has_array() { self.choose(p, &[I64], |g| g.copy(t, &[p]), |_| vec![p]) } else { vec![p] };
                    out.extend(part);
                }
                out
            }
            Ty::Opt(t) if t.has_array() => {
                let mut out = vec![v[0]];
                out.extend(self.choose(v[0], &types_of(t), |g| g.copy(t, &v[1..]), |_| v[1..].to_vec()));
                out
            }
            Ty::Tuple(items) | Ty::Struct(_, items) => {
                let mut out = vec![];
                for (_, t) in items {
                    let part = &v[out.len()..out.len() + t.slots()];
                    out.extend(self.copy(t, part));
                }
                out
            }
            _ => v.to_vec(),
        }
    }

    // ---- places ----
    fn place(&mut self, p: &Place) -> Loc {
        // The indexes go first because computing them may modify the arrays.
        let mut at = vec![];
        for s in &p.steps {
            if let Step::Index(i, ..) = s {
                at.push(self.expr(i)[0]);
            }
        }
        let mut at = at.into_iter();
        let mut loc = Loc::Vars(self.var(p.root));
        for (i, s) in p.steps.iter().enumerate() {
            p.memos.iter().filter(|m| m.0 == i).for_each(|m| self.renew(&loc, m.1));
            loc = match (s, loc) {
                (Step::Field(o), Loc::Vars(v)) => Loc::Vars(v[*o..].to_vec()),
                (Step::Field(o), Loc::Mem(p, off)) => Loc::Mem(p, off + 8 * *o as i32),
                (Step::Index(_, line, slots), loc) => {
                    let i = at.next().unwrap();
                    let a = self.read(&loc, &Ty::Str)[0];
                    Loc::Mem(self.index(a, i, *slots, *line), 0)
                }
            };
        }
        loc
    }
    /// Another number for the struct at `loc`, which is going to change.
    fn renew(&mut self, loc: &Loc, at: usize) {
        let id = self.rt_ctx("rt_memo_id", &[]).unwrap();
        match loc {
            Loc::Vars(v) => self.b.def_var(v[at], id),
            Loc::Mem(p, off) => self.store(id, *p, off + 8 * at as i32),
        }
    }
    fn read(&mut self, loc: &Loc, ty: &Ty) -> Vals {
        match loc {
            Loc::Vars(v) => v[..ty.slots()].iter().map(|v| self.b.use_var(*v)).collect(),
            Loc::Mem(p, off) => self.load_all(ty, *p, *off),
        }
    }
    fn write(&mut self, loc: &Loc, vals: &[Value]) {
        match loc {
            Loc::Vars(v) => v.iter().zip(vals).for_each(|(v, x)| self.b.def_var(*v, *x)),
            Loc::Mem(p, off) => self.store_all(vals, *p, *off),
        }
    }

    // ---- text ----
    fn str_lit(&mut self, s: &str) -> Value {
        let id = self.be.literal(s);
        let g = self.be.module.declare_data_in_func(id, self.b.func);
        self.b.ins().symbol_value(PTR, g)
    }
    fn text(&mut self, s: &str) {
        let (s, plain) = (self.str_lit(s), self.int(0));
        self.rt_ctx("rt_buf_str", &[s, plain]);
    }
    /// As `show`, when the runtime does it.
    fn show_shape(&mut self, ty: &Ty, v: &[Value], limit: Option<i64>) {
        let (shape, p, limit) = (self.str_lit(&describe(ty)), self.slot(8), self.int(limit.unwrap_or(i64::MAX)));
        self.store_all(v, p, 0);
        self.rt_ctx("rt_buf_value", &[shape, p, limit]);
    }
    /// Appends a value to the current string buffer.
    fn show(&mut self, ty: &Ty, v: &[Value], quoted: bool, limit: Option<i64>) {
        match ty {
            Ty::Int => _ = self.rt_ctx("rt_buf_int", v),
            Ty::Float => _ = self.rt_ctx("rt_buf_float", v),
            Ty::Bool => _ = self.rt_ctx("rt_buf_bool", v),
            Ty::Str => {
                let q = self.int(quoted as i64);
                self.rt_ctx("rt_buf_str", &[v[0], q]);
            }
            Ty::Range => {
                self.show(&Ty::Int, &v[..1], true, limit);
                self.text("...");
                self.show(&Ty::Int, &v[1..], true, limit);
            }
            Ty::Tuple(items) | Ty::Struct(_, items) => {
                let (open, close) = if let Ty::Struct(n, _) = ty { (format!("{}(", n.base().rsplit('.').next().unwrap()), ")") } else { ("{".into(), "}") };
                let mut at = 0;
                if own_fields(items).is_empty() {
                    self.text(&open);
                }
                for (i, (n, t)) in own_fields(items).iter().enumerate() {
                    let sep = if i == 0 { open.as_str() } else { ", " };
                    let name = n.as_ref().map_or(String::new(), |n| format!("{n}: "));
                    self.text(&format!("{sep}{name}"));
                    self.show(t, &v[at..at + t.slots()], true, limit);
                    at += t.slots();
                }
                self.text(close);
            }
            Ty::Array(_) | Ty::Hash(..) if ty.recursive() => self.show_shape(ty, v, limit),
            Ty::Bytes => self.show_shape(ty, v, limit),
            Ty::Rec(n) => self.show(n.def(), v, quoted, limit),
            Ty::Array(_) | Ty::Hash(..) => {
                let (open, close) = if let Ty::Array(_) = ty { ("[", "]") } else { ("{", "}") };
                self.text(open);
                self.each(ty, v, |g, e, i, exit| {
                    if let Some(max) = limit {
                        let (stop, go) = (g.b.create_block(), g.b.create_block());
                        let full = g.b.ins().icmp_imm_s(IntCC::Equal, i, max);
                        g.b.ins().brif(full, stop, &[], go, &[]);
                        g.b.switch_to_block(stop);
                        g.text(", ... ");
                        let len = g.len(v[0]);
                        g.show(&Ty::Int, &[len], true, None);
                        g.text(" items");
                        g.b.ins().jump(exit, &[]);
                        g.b.switch_to_block(go);
                    }
                    let (comma, go) = (g.b.create_block(), g.b.create_block());
                    g.b.ins().brif(i, comma, &[], go, &[]);
                    g.b.switch_to_block(comma);
                    g.text(", ");
                    g.b.ins().jump(go, &[]);
                    g.b.switch_to_block(go);
                    if let Ty::Hash(k, v) = ty {
                        g.show(k, &e[..1], true, limit);
                        g.text(" => ");
                        g.show(v, &e[1..], true, limit);
                    } else {
                        g.show(&ty.elem().unwrap(), &e, true, limit);
                    }
                });
                self.text(close);
            }
            Ty::Opt(t) => {
                let show = |g: &mut Self| {
                    g.show(t, &v[1..], quoted, limit);
                    vec![]
                };
                self.choose(v[0], &[], show, |g| {
                    g.text("nil");
                    vec![]
                });
            }
            Ty::Enum(_, variants) => {
                let places = payload(variants).1;
                let end = self.b.create_block();
                for (tag, (name, fields)) in variants.iter().enumerate() {
                    let (yes, next) = (self.b.create_block(), self.b.create_block());
                    let mine = self.b.ins().icmp_imm_s(IntCC::Equal, v[0], tag as i64);
                    self.b.ins().brif(mine, yes, &[], next, &[]);
                    self.b.switch_to_block(yes);
                    if fields.is_empty() {
                        self.text(name);
                    } else {
                        let vals: Vals = places[tag].iter().map(|i| v[*i]).collect();
                        self.show(&Ty::Struct(Id::new(name, vec![]), fields.clone()), &vals, quoted, limit);
                    }
                    self.b.ins().jump(end, &[]);
                    self.b.switch_to_block(next);
                }
                self.b.ins().jump(end, &[]);
                self.b.switch_to_block(end);
            }
            Ty::Fn(..) => self.text(&ty.to_string()),
            Ty::Nil | Ty::Null | Ty::Never | Ty::Block(..) | Ty::Var(_) | Ty::Memo => {}
        }
    }

    // ---- expressions ----
    fn arith(&mut self, op: &str, float: bool, a: Value, b: Value, line: u32, safe_div: bool) -> Value {
        if float {
            let ins = self.b.ins();
            return match op {
                "+" => ins.fadd(a, b),
                "-" => ins.fsub(a, b),
                "*" => ins.fmul(a, b),
                "/" => ins.fdiv(a, b),
                _ => {
                    let q = ins.fdiv(a, b);
                    let q = self.b.ins().floor(q);
                    let p = self.b.ins().fmul(q, b);
                    self.b.ins().fsub(a, p)
                }
            };
        }
        match op {
            "bit_and" => self.b.ins().band(a, b),
            "bit_or" => self.b.ins().bor(a, b),
            "bit_xor" => self.b.ins().bxor(a, b),
            "shift_left" | "shift_right" => {
                let bad = self.b.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, b, 63);
                self.check(bad, SHIFT, line, Some(b), None);
                if op == "shift_left" { self.b.ins().ishl(a, b) } else { self.b.ins().sshr(a, b) }
            }
            "+" | "-" | "*" => {
                let (v, over) = match op {
                    "+" => self.b.ins().sadd_overflow(a, b),
                    "-" => self.b.ins().ssub_overflow(a, b),
                    _ => self.b.ins().smul_overflow(a, b),
                };
                self.check(over, OVERFLOW, line, None, None);
                v
            }
            _ => {
                if !safe_div {
                    let zero = self.b.ins().icmp_imm_s(IntCC::Equal, b, 0);
                    self.check(zero, DIV_ZERO, line, None, None);
                    let min = self.b.ins().icmp_imm_s(IntCC::Equal, a, i64::MIN);
                    let neg = self.b.ins().icmp_imm_s(IntCC::Equal, b, -1);
                    let bad = self.b.ins().band(min, neg);
                    self.check(bad, OVERFLOW, line, None, None);
                }
                // Round towards negative infinity, like Ruby.
                let r = self.b.ins().srem(a, b);
                let inexact = self.b.ins().icmp_imm_s(IntCC::NotEqual, r, 0);
                let mixed = self.b.ins().bxor(r, b);
                let mixed = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, mixed, 0);
                let fix = self.b.ins().band(inexact, mixed);
                if op == "/" {
                    let q = self.b.ins().sdiv(a, b);
                    let down = self.b.ins().iadd_imm_s(q, -1);
                    self.b.ins().select(fix, down, q)
                } else {
                    let up = self.b.ins().iadd(r, b);
                    self.b.ins().select(fix, up, r)
                }
            }
        }
    }
    /// Are two values equal, with everything inside of them?
    fn same(&mut self, ty: &Ty, x: &[Value], y: &[Value]) -> Value {
        let v = match ty {
            Ty::Memo => return self.int(1),
            Ty::Int | Ty::Bool => self.b.ins().icmp(IntCC::Equal, x[0], y[0]),
            Ty::Float => self.b.ins().fcmp(FloatCC::Equal, x[0], y[0]),
            Ty::Str | Ty::Bytes => return self.rt("rt_str_eq", &[x[0], y[0]]).unwrap(),
            Ty::Struct(_, fields) | Ty::Tuple(fields) => {
                let mut all = self.int(1);
                let mut at = 0;
                for (_, ty) in fields {
                    let to = at + ty.slots();
                    let same = self.same(ty, &x[at..to], &y[at..to]);
                    all = self.b.ins().band(all, same);
                    at = to;
                }
                return all;
            }
            _ => {
                let shape = self.str_lit(&describe(ty));
                let (p, q) = (self.slot(8 * x.len() as u32), self.slot(8 * y.len() as u32));
                self.store_all(x, p, 0);
                self.store_all(y, q, 0);
                return self.rt("rt_equal", &[shape, p, q]).unwrap();
            }
        };
        self.bool(v)
    }
    fn binary(&mut self, op: &str, a: &TExpr, b: &TExpr, line: u32) -> Value {
        let safe_div = matches!(b.kind, TKind::Int(n) if n != 0 && n != -1);
        if !matches!(a.ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Bytes) {
            let (x, y) = (self.expr(a), self.expr(b));
            let same = self.same(&a.ty, &x, &y);
            return if op == "==" { same } else { self.b.ins().bxor_imm_s(same, 1) };
        }
        let (x, y) = (self.expr(a)[0], self.expr(b)[0]);
        let cc = match op {
            "==" => IntCC::Equal,
            "!=" => IntCC::NotEqual,
            "<" => IntCC::SignedLessThan,
            "<=" => IntCC::SignedLessThanOrEqual,
            ">" => IntCC::SignedGreaterThan,
            ">=" => IntCC::SignedGreaterThanOrEqual,
            _ if matches!(a.ty, Ty::Str | Ty::Bytes) => return self.make("rt_str_concat", &[x, y]),
            _ => return self.arith(op, a.ty == Ty::Float, x, y, line, safe_div),
        };
        let v = match a.ty {
            Ty::Float => {
                let cc = match op {
                    "==" => FloatCC::Equal,
                    "!=" => FloatCC::NotEqual,
                    "<" => FloatCC::LessThan,
                    "<=" => FloatCC::LessThanOrEqual,
                    ">" => FloatCC::GreaterThan,
                    _ => FloatCC::GreaterThanOrEqual,
                };
                self.b.ins().fcmp(cc, x, y)
            }
            Ty::Str if !matches!(op, "==" | "!=") => {
                let order = self.rt("rt_str_cmp", &[x, y]).unwrap();
                self.b.ins().icmp_imm_s(cc, order, 0)
            }
            Ty::Str | Ty::Bytes => {
                let eq = self.rt("rt_str_eq", &[x, y]).unwrap();
                self.b.ins().icmp_imm_s(if op == "==" { IntCC::NotEqual } else { IntCC::Equal }, eq, 0)
            }
            _ => self.b.ins().icmp(cc, x, y),
        };
        self.bool(v)
    }
    fn call(&mut self, name: &str, args: Vals) -> Vals {
        let block = self.block.take();
        let (callee, sig) = self.be.funcs[name].clone();
        let mut all = vec![self.ctx];
        all.extend(args);
        let slots = sig.ret.slots();
        let out = (slots > 1).then(|| self.slot(8 * slots as u32));
        all.extend(out);
        let call = match callee {
            Callee::Direct(id) => {
                let id = id.unwrap_or_else(|| {
                    let id = self.be.declare(name, &sig);
                    self.be.funcs.insert(name.into(), (Callee::Direct(Some(id)), sig.clone()));
                    self.be.called.push((name.into(), id));
                    id
                });
                let f = self.be.module.declare_func_in_func(id, self.b.func);
                self.b.ins().call(f, &all)
            }
            Callee::Cell(addr) => {
                let sig = self.be.signature(&sig);
                let sig = self.b.import_signature(sig);
                let cell = self.int(addr as i64);
                let f = self.load(PTR, cell, 0);
                self.b.ins().call_indirect(sig, f, &all)
            }
        };
        let mut r = self.b.inst_results(call).to_vec();
        let status = r.pop().unwrap();
        // Also after an error, because a rescue can use them.
        if let Some((env, changes)) = block {
            for (v, off) in changes {
                let vals = self.load_all(&self.infos[v].ty, env, off);
                self.set_var(v, &vals);
            }
        }
        self.check_call(name, status);
        match out {
            Some(p) => self.load_all(&sig.ret, p, 0),
            None => r,
        }
    }
    fn environment(&mut self, captures: &[Var], extra: &[Value]) -> Value {
        let mut vals: Vals = captures.iter().flat_map(|v| self.get_var(*v)).collect();
        vals.extend(extra);
        let env = self.slot(8 * vals.len() as u32);
        self.store_all(&vals, env, 0);
        env
    }
    fn run_parallel(&mut self, id: FuncId, n: Value, env: Value, single: bool, keep: bool) {
        let f = self.be.module.declare_func_in_func(id, self.b.func);
        let f = self.b.ins().func_addr(PTR, f);
        let (single, keep) = (self.int(single as i64), self.int(keep as i64));
        let status = self.rt_ctx("rt_parallel", &[n, f, env, single, keep]).unwrap();
        self.check_status(status);
    }
    fn all(&mut self, items: &[TExpr]) -> Vals {
        items.iter().flat_map(|e| self.expr(e)).collect()
    }

    fn expr(&mut self, e: &TExpr) -> Vals {
        self.line = e.line;
        match &e.kind {
            TKind::Int(n) => vec![self.int(*n)],
            TKind::Float(n) => vec![self.b.ins().f64const(*n)],
            TKind::Bool(b) => vec![self.int(*b as i64)],
            TKind::Nil => vec![],
            TKind::Empty => self.zeros(&e.ty),
            TKind::Variant(tag, fields) => {
                let Ty::Enum(_, variants) = &e.ty else { unreachable!() };
                let vals = self.all(fields);
                let mut out = self.zeros(&e.ty);
                out[0] = self.int(*tag as i64);
                for (i, v) in payload(variants).1[*tag].iter().zip(vals) {
                    out[*i] = v;
                }
                out
            }
            TKind::Slots(a, slots) => {
                let v = self.expr(a);
                slots.iter().map(|i| v[*i]).collect()
            }
            TKind::Some(a) => {
                let one = self.int(1);
                [vec![one], self.expr(a)].concat()
            }
            TKind::Str(parts) => {
                if let [] | [TStr::Lit(_)] = parts.as_slice() {
                    let s = if let [TStr::Lit(s)] = parts.as_slice() { s } else { "" };
                    return vec![self.str_lit(s)];
                }
                self.rt_ctx("rt_buf_start", &[]);
                self.str_parts(parts);
                vec![self.make("rt_buf_finish", &[])]
            }
            TKind::Folder(path) => {
                let name = self.be.folder(path);
                vec![self.str_lit(&name)]
            }
            TKind::Local(v) => self.get_var(*v),
            TKind::Seq(items) => {
                let mut last = vec![];
                for i in items {
                    last = self.expr(i);
                }
                last
            }
            TKind::Array(items) => {
                let Ty::Array(elem) = &e.ty else { unreachable!() };
                let vals: Vec<Vals> = items.iter().map(|i| self.expr(i)).collect();
                let n = self.int(items.len() as i64);
                let a = self.new_array(n, elem.slots());
                let data = self.data(a);
                for (i, v) in vals.iter().enumerate() {
                    self.store_all(v, data, (i * elem.slots() * 8) as i32);
                }
                self.store(n, a, 0);
                vec![a]
            }
            TKind::Hash(pairs) => {
                let pairs: Vec<(Value, Vals)> = pairs.iter().map(|(k, v)| (self.expr(k)[0], self.expr(v))).collect();
                let (n, slots) = (self.int(pairs.len() as i64), self.int(e.ty.elem().unwrap().slots() as i64));
                let h = self.rt_ctx("rt_hash_new", &[n, slots]).unwrap();
                for (k, v) in pairs {
                    self.hash_set(&e.ty, h, k, &v);
                }
                vec![h]
            }
            TKind::HashGet(h, k) => {
                let (hash, k) = if clashes(h, k) {
                    let k = self.expr(k)[0];
                    (self.expr(h)[0], k)
                } else {
                    (self.expr(h)[0], self.expr(k)[0])
                };
                let entry = self.hash_find(&h.ty, hash, k);
                self.hash_value(&e.ty, entry)
            }
            TKind::HashSet(p, k, v) => {
                let (v, k) = (self.expr(v), self.expr(k)[0]);
                let loc = self.place(p);
                let h = self.read(&loc, &p.ty)[0];
                self.hash_set(&p.ty, h, k, &v);
                vec![]
            }
            TKind::HashDelete(p, k) => {
                let k = self.expr(k)[0];
                let loc = self.place(p);
                let h = self.read(&loc, &p.ty)[0];
                let entry = self.hash_find(&p.ty, h, k);
                let old = self.hash_value(&e.ty, entry);
                let (is_str, slots) = self.hash_shape(&p.ty);
                self.rt("rt_hash_remove", &[h, entry, is_str, slots]);
                old
            }
            TKind::Convert(symbol, a) => {
                let vals = self.expr(a);
                let writes = ["rt_to_json", "rt_to_row"].contains(symbol);
                let shape = describe(if writes { &a.ty } else { &e.ty });
                let (shape, out) = (self.str_lit(&shape), self.slot(8 * e.ty.slots().max(1) as u32));
                let value = if writes {
                    let p = self.slot(8 * vals.len().max(1) as u32);
                    self.store_all(&vals, p, 0);
                    p
                } else {
                    vals[0]
                };
                let line = self.int(e.line as i64);
                let status = self.rt_ctx(symbol, &[shape, value, line, out]).unwrap();
                self.check_status(status);
                self.load_all(&e.ty, out, 0)
            }
            TKind::Native(symbol, args) => {
                let args = self.all(args);
                let (p, out) = (self.slot(8 * args.len() as u32), self.slot(8 * e.ty.slots() as u32));
                self.store_all(&args, p, 0);
                let line = self.int(e.line as i64);
                let status = self.rt_ctx(symbol, &[p, out, line]).unwrap();
                if e.ty == Ty::Never {
                    self.b.ins().jump(self.fail, &[]);
                    self.new_block_here();
                    return vec![];
                }
                self.check_status(status);
                self.load_all(&e.ty, out, 0)
            }
            TKind::NewArray(symbol, args) => {
                let mut args = self.all(args);
                args.push(self.int(e.ty.elem().unwrap().slots() as i64));
                let a = self.make(symbol, &args);
                self.copy_elements(&e.ty, a);
                vec![a]
            }
            TKind::Group(items) => self.all(items),
            TKind::Range(a, b, inclusive) => {
                let (a, mut b) = (self.expr(a)[0], self.expr(b)[0]);
                if *inclusive {
                    let one = self.int(1);
                    b = self.arith("+", false, b, one, e.line, false);
                }
                vec![a, b]
            }
            TKind::Field(a, off) => self.expr(a)[*off..off + e.ty.slots()].to_vec(),
            TKind::Index(from, i) => {
                let a = from;
                let (a, i) = if clashes(a, i) {
                    let i = self.expr(i)[0];
                    (self.expr(a)[0], i)
                } else {
                    (self.expr(a)[0], self.expr(i)[0])
                };
                if from.ty == Ty::Bytes {
                    let at = self.position(a, i, e.line);
                    let p = self.b.ins().iadd(a, at);
                    return vec![self.b.ins().uload8(I64, MemFlagsData::trusted(), p, 8)];
                }
                let p = self.index(a, i, e.ty.slots(), e.line);
                self.load_all(&e.ty, p, 0)
            }
            TKind::Copy(a) => {
                let v = self.expr(a);
                self.copy(&e.ty, &v)
            }
            TKind::Region(a) => {
                let s = self.open_region();
                let v = self.expr(a);
                self.close_region(s);
                v
            }
            TKind::Let(v, a) => {
                let vals = self.expr(a);
                self.set_var(*v, &vals);
                vec![]
            }
            TKind::Set(p, a) => {
                let vals = self.expr(a);
                let loc = self.place(p);
                self.write(&loc, &vals);
                vec![]
            }
            TKind::Bin(op, a, b) => vec![self.binary(op, a, b, e.line)],
            TKind::Neg(a) => {
                let v = self.expr(a)[0];
                if a.ty == Ty::Float {
                    return vec![self.b.ins().fneg(v)];
                }
                let zero = self.int(0);
                vec![self.arith("-", false, zero, v, e.line, false)]
            }
            TKind::Not(a) => {
                let v = self.expr(a)[0];
                vec![self.b.ins().bxor_imm_s(v, 1)]
            }
            TKind::ToFloat(a) => {
                let v = self.expr(a)[0];
                vec![self.b.ins().fcvt_from_sint(F64, v)]
            }
            TKind::ToInt(a) => {
                let v = self.expr(a)[0];
                let size = self.b.ins().fabs(v);
                let max = self.b.ins().f64const(9.2e18);
                let ok = self.b.ins().fcmp(FloatCC::LessThan, size, max);
                let bad = self.b.ins().icmp_imm_s(IntCC::Equal, ok, 0);
                self.check(bad, BAD_FLOAT, e.line, None, None);
                vec![self.b.ins().fcvt_to_sint_sat(I64, v)]
            }
            TKind::Sqrt(a) => {
                let v = self.expr(a)[0];
                vec![self.b.ins().sqrt(v)]
            }
            TKind::Abs(a) => {
                let v = self.expr(a)[0];
                if a.ty == Ty::Float {
                    return vec![self.b.ins().fabs(v)];
                }
                let zero = self.int(0);
                let neg = self.b.ins().icmp_imm_s(IntCC::SignedLessThan, v, 0);
                let from = self.b.ins().select(neg, v, zero);
                let up = self.arith("-", false, zero, from, e.line, false);
                vec![self.b.ins().select(neg, up, v)]
            }
            TKind::If(c, a, b) => {
                let c = self.expr(c)[0];
                let (yes, no, end) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                for t in types_of(&e.ty) {
                    self.b.append_block_param(end, t);
                }
                self.b.ins().brif(c, yes, &[], no, &[]);
                for (block, x) in [(yes, a), (no, b)] {
                    self.b.switch_to_block(block);
                    let v = self.expr(x);
                    self.leave(x, v, end);
                }
                self.b.switch_to_block(end);
                self.b.block_params(end).to_vec()
            }
            TKind::While(c, body, keep) => {
                let state = keep.as_ref().map(|_| self.open_loop());
                let (head, inner, exit) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
                self.b.ins().jump(head, &[]);
                self.b.switch_to_block(head);
                let c = self.expr(c)[0];
                self.b.ins().brif(c, inner, &[], exit, &[]);
                self.b.switch_to_block(inner);
                self.exits.push((exit, self.buffers));
                self.expr(body);
                self.exits.pop();
                if let (Some(s), Some(keep)) = (state, keep) {
                    self.end_turn(s, keep, (&Ty::Nil, &[]));
                }
                self.check_interrupt(e.line);
                self.b.ins().jump(head, &[]);
                self.b.switch_to_block(exit);
                vec![]
            }
            TKind::Turn(a) => {
                let end = self.b.create_block();
                for t in types_of(&e.ty) {
                    self.b.append_block_param(end, t);
                }
                self.turns.push((end, self.buffers));
                let v = self.expr(a);
                self.turns.pop();
                self.leave(a, v, end);
                self.b.switch_to_block(end);
                self.b.block_params(end).to_vec()
            }
            TKind::Next(a) => {
                let v = self.expr(a);
                let (end, buffers) = *self.turns.last().unwrap();
                self.close_buffers(buffers);
                self.leave(a, v, end);
                self.new_block_here();
                vec![]
            }
            // Whatever is around the loop frees the garbage of this turn.
            TKind::Break => {
                let (exit, buffers) = *self.exits.last().unwrap();
                self.close_buffers(buffers);
                self.b.ins().jump(exit, &[]);
                self.new_block_here();
                vec![]
            }
            TKind::Return(a) => {
                let v = self.expr(a);
                self.close_buffers(0);
                self.ret(&v);
                self.new_block_here();
                vec![]
            }
            TKind::Raise(a) => {
                let (msg, line) = (self.expr(a)[0], self.int(e.line as i64));
                self.rt_ctx("rt_raise", &[line, msg]);
                self.b.ins().jump(self.fail, &[]);
                self.new_block_here();
                vec![]
            }
            TKind::Reraise(line, message) => {
                let (line, message) = (self.expr(line)[0], self.expr(message)[0]);
                self.rt_ctx("rt_raise", &[line, message]);
                self.b.ins().jump(self.fail, &[]);
                self.new_block_here();
                vec![]
            }
            TKind::Rescue(body, vars, other, keep) => {
                let state = self.open_loop();
                let depth = self.rt_ctx("rt_buf_depth", &[]).unwrap();
                let (failed, end) = (self.b.create_block(), self.b.create_block());
                self.b.set_cold_block(failed);
                for t in types_of(&e.ty) {
                    self.b.append_block_param(end, t);
                }
                let outer = std::mem::replace(&mut self.fail, failed);
                let v = self.expr(body);
                self.fail = outer;
                self.leave(body, v, end);
                self.b.switch_to_block(failed);
                self.end_turn(state, keep, (&Ty::Nil, &[]));
                let line = self.rt_ctx("rt_error_line", &[]).unwrap();
                self.set_var(vars[1], &[line]);
                let text = self.rt_ctx("rt_rescue", &[depth]).unwrap();
                self.set_var(vars[0], &[text]);
                let v = self.expr(other);
                self.leave(other, v, end);
                self.b.switch_to_block(end);
                self.b.block_params(end).to_vec()
            }
            TKind::Call(name, args) => {
                let args = self.all(args);
                self.line = e.line;
                self.call(name, args)
            }
            TKind::NewMemo => vec![self.rt_ctx("rt_memo_id", &[]).unwrap()],
            TKind::Memo(key, call) => {
                let TKind::Call(name, args) = &call.kind else { unreachable!() };
                let me = self.all(args);
                self.line = e.line;
                let (id, key) = (*me.last().unwrap(), self.int(*key as i64));
                let found = self.rt_ctx("rt_memo", &[id, key]).unwrap();
                self.choose(
                    found,
                    &types_of(&e.ty),
                    |g| g.load_all(&e.ty, found, 0),
                    |g| {
                        let vals = g.call(name, me);
                        let p = g.slot(8 * vals.len() as u32);
                        g.store_all(&vals, p, 0);
                        let (slots, layout) = (g.int(vals.len() as i64), g.str_lit(&layout([&e.ty])));
                        let kept = g.rt_ctx("rt_memo_keep", &[id, key, p, slots, layout]).unwrap();
                        g.load_all(&e.ty, kept, 0)
                    },
                )
            }
            TKind::Block(_) => self.make_block(e),
            TKind::Yield(v, args) => {
                let args = self.all(args);
                self.line = e.line;
                let block = self.get_var(*v);
                self.call_code(&self.infos[*v].ty, &e.ty, block[0], block[1], args)
            }
            TKind::Lambda(l) => self.make_lambda(l, &e.ty),
            TKind::Invoke(f, args) => {
                let p = self.expr(f)[0];
                let args = self.all(args);
                self.line = e.line;
                let code = self.load(PTR, p, 8);
                let env = self.b.ins().iadd_imm_s(p, 24);
                self.call_code(&f.ty, &e.ty, code, env, args)
            }
            TKind::CallBang(name, p, args) => {
                // The variables of a block are read last, because an index can
                // change them.
                let (args, block) = match args.split_last() {
                    Some((b, rest)) if matches!(b.kind, TKind::Block(_)) => (rest, Some(b)),
                    _ => (&args[..], None),
                };
                let mut args = self.all(args);
                let loc = self.place(p);
                args.extend(block.map(|b| self.make_block(b)).unwrap_or_default());
                let me = self.read(&loc, &p.ty);
                // After an error the method may have changed its lists, with the number that it got.
                if let Some(at) = number(&p.ty) {
                    self.renew(&loc, at);
                }
                let tmp = self.slot(8 * me.len() as u32);
                self.store_all(&me, tmp, 0);
                let mut all = vec![tmp];
                all.extend(args);
                let r = self.call(name, all);
                let me = self.load_all(&p.ty, tmp, 0);
                self.write(&loc, &me);
                r
            }
            TKind::Push(p, a) => {
                let vals = self.expr(a);
                let loc = self.place(p);
                let arr = self.read(&loc, &p.ty)[0];
                self.push(arr, &vals);
                vec![]
            }
            TKind::Pop(p) => {
                let loc = self.place(p);
                let arr = self.read(&loc, &p.ty)[0];
                let len = self.len(arr);
                let empty = self.b.ins().icmp_imm_s(IntCC::Equal, len, 0);
                self.check(empty, EMPTY, e.line, None, None);
                let last = self.b.ins().iadd_imm_s(len, -1);
                self.store(last, arr, 0);
                let data = self.data(arr);
                self.element(&e.ty, data, last)
            }
            TKind::Size(a) => {
                let v = self.expr(a);
                vec![self.size_of(&a.ty, &v)]
            }
            TKind::StrSize(a) => {
                let v = self.expr(a);
                vec![self.rt("rt_str_size", &v).unwrap()]
            }
            TKind::ToArray(a) => {
                let v = self.expr(a);
                let n = self.size_of(&a.ty, &v);
                let out = self.new_list(n, 1);
                let data = self.data(out);
                self.each(&a.ty, &v, |g, x, i, _| {
                    let p = g.offset(data, i, 1);
                    g.store_all(&x, p, 0);
                });
                self.store(n, out, 0);
                vec![out]
            }
            TKind::ToStr(a) => {
                let v = self.expr(a);
                self.rt_ctx("rt_buf_start", &[]);
                self.show(&a.ty, &v, false, None);
                vec![self.make("rt_buf_finish", &[])]
            }
            TKind::Iter { op, over, params, init, body, keep } => {
                self.iterate(e, *op, over, params, init.as_deref(), body, keep.as_deref())
            }
            TKind::ParMap(over, task) => {
                let v = self.expr(over);
                let n = self.size_of(&over.ty, &v);
                let slots = task.body.ty.slots();
                let out = self.new_list(n, slots);
                let (src, data) = (if over.ty == Ty::Range { v[0] } else { self.data(v[0]) }, self.data(out));
                let env = self.environment(&task.captures, &[src, data]);
                let id = self.be.declare_task();
                self.be.pending.push(Outlined {
                    id,
                    vars: self.infos.to_vec(),
                    captures: task.captures.clone(),
                    kind: OutlinedKind::ParMap { over: over.ty.clone(), task: task.clone() },
                });
                self.run_parallel(id, n, env, false, task.body.ty.heap());
                self.store(n, out, 0);
                vec![out]
            }
            TKind::Parallel(tasks, result) => {
                let mut captures: Vec<Var> = vec![];
                for v in tasks.iter().flat_map(|t| &t.1.captures) {
                    if !captures.contains(v) {
                        captures.push(*v);
                    }
                }
                let slots: usize = tasks.iter().map(|t| t.1.body.ty.slots()).sum();
                let out = self.slot(8 * slots as u32);
                let env = self.environment(&captures, &[out]);
                let id = self.be.declare_task();
                self.be.pending.push(Outlined {
                    id,
                    vars: self.infos.to_vec(),
                    captures,
                    kind: OutlinedKind::Spawns(tasks.clone()),
                });
                let n = self.int(tasks.len() as i64);
                self.run_parallel(id, n, env, true, tasks.iter().any(|t| t.1.body.ty.heap()));
                let mut off = 0;
                for (v, t) in tasks {
                    let vals = self.load_all(&t.body.ty, out, off);
                    off += 8 * vals.len() as i32;
                    self.set_var(*v, &vals);
                }
                self.expr(result)
            }
            TKind::Serve(args, task) => {
                let mut args = self.all(args);
                let env = self.environment(&task.captures, &[]);
                let id = self.be.declare_task();
                self.be.pending.push(Outlined {
                    id,
                    vars: self.infos.to_vec(),
                    captures: task.captures.clone(),
                    kind: OutlinedKind::Serve(task.clone()),
                });
                let f = self.be.module.declare_func_in_func(id, self.b.func);
                let f = self.b.ins().func_addr(PTR, f);
                let line = self.int(e.line as i64);
                args.extend([line, f, env]);
                let status = self.rt_ctx("rt_serve", &args).unwrap();
                self.check_status(status);
                vec![]
            }
            TKind::Puts(a) => {
                // Interpolated text goes straight to the output buffer.
                if let TKind::Str(parts) = &a.kind {
                    self.rt_ctx("rt_buf_start", &[]);
                    self.str_parts(parts);
                } else {
                    let v = self.expr(a);
                    self.rt_ctx("rt_buf_start", &[]);
                    self.show(&a.ty, &v, false, None);
                }
                self.rt_ctx("rt_buf_print", &[]);
                vec![]
            }
            TKind::Show(a) => {
                let v = self.expr(a);
                self.rt_ctx("rt_buf_start", &[]);
                self.text("=> ");
                self.show(&a.ty, &v, true, Some(20));
                self.rt_ctx("rt_buf_show", &[]);
                vec![]
            }
            TKind::Clock => vec![self.rt("rt_clock", &[]).unwrap()],
        }
    }
    /// Ends a branch whose value goes to `end`.
    fn leave(&mut self, branch: &TExpr, v: Vals, end: Block) {
        if branch.ty == Ty::Never {
            self.b.ins().trap(TrapCode::unwrap_user(1));
        } else {
            let args: Vec<BlockArg> = v.into_iter().map(BlockArg::Value).collect();
            self.b.ins().jump(end, &args);
        }
    }
    /// Drops the unfinished texts that a jump leaves behind.
    fn close_buffers(&mut self, left: usize) {
        for _ in left..self.buffers {
            self.rt_ctx("rt_buf_finish", &[]);
        }
    }
    fn str_parts(&mut self, parts: &[TStr]) {
        self.buffers += 1;
        for p in parts {
            match p {
                TStr::Lit(s) => self.text(s),
                TStr::Code(e) => {
                    let v = self.expr(e);
                    self.show(&e.ty, &v, false, None);
                }
            }
        }
        self.buffers -= 1;
    }
    #[allow(clippy::too_many_arguments)]
    fn iterate(
        &mut self,
        e: &TExpr,
        op: IterOp,
        over: &TExpr,
        params: &[Var],
        init: Option<&TExpr>,
        body: &TExpr,
        keep: Option<&[Var]>,
    ) -> Vals {
        let v = self.expr(over);
        self.line = e.line;
        // The accumulator: an array, a number, a Bool or the value of reduce.
        let start: Vals = match (op, &e.ty) {
            (IterOp::Each, _) => vec![],
            (IterOp::Map, Ty::Array(t)) => {
                let n = self.size_of(&over.ty, &v);
                vec![self.new_list(n, t.slots())]
            }
            (IterOp::Select, Ty::Array(t)) => {
                let n = self.int(0);
                vec![self.new_array(n, t.slots())]
            }
            (IterOp::Reduce, _) => self.expr(init.unwrap()),
            (IterOp::Find, ty) => self.zeros(ty),
            (_, Ty::Float) => vec![self.b.ins().f64const(0.0)],
            _ => vec![self.int((op == IterOp::All) as i64)],
        };
        let acc: Vec<Variable> = types_of(&e.ty).into_iter().map(|t| self.b.declare_var(t)).collect();
        acc.iter().zip(&start).for_each(|(a, s)| self.b.def_var(*a, *s));
        let state = keep.map(|_| self.open_loop());
        self.line = e.line;
        self.each(&over.ty, &v, |g, x, i, exit| {
            let now: Vals = acc.iter().map(|a| g.b.use_var(*a)).collect();
            if op == IterOp::Reduce {
                g.set_var(params[0], &now);
                g.set_var(params[1], &x);
            } else {
                g.set_var(params[0], &x);
            }
            g.exits.push((exit, g.buffers));
            let r = g.expr(body);
            g.exits.pop();
            match op {
                IterOp::Each => {}
                IterOp::Map => {
                    let data = g.data(now[0]);
                    let p = g.offset(data, i, r.len());
                    g.store_all(&r, p, 0);
                }
                IterOp::Reduce => acc.iter().zip(&r).for_each(|(a, s)| g.b.def_var(*a, *s)),
                IterOp::Sum => {
                    let s = g.arith("+", e.ty == Ty::Float, now[0], r[0], e.line, false);
                    g.b.def_var(acc[0], s);
                }
                IterOp::Select => {
                    let (yes, end) = (g.b.create_block(), g.b.create_block());
                    g.b.ins().brif(r[0], yes, &[], end, &[]);
                    g.b.switch_to_block(yes);
                    let Ty::Array(t) = &e.ty else { unreachable!() };
                    let x = g.copy(t, &x);
                    g.push(now[0], &x);
                    g.b.ins().jump(end, &[]);
                    g.b.switch_to_block(end);
                }
                IterOp::Find => {
                    let (yes, go) = (g.b.create_block(), g.b.create_block());
                    g.b.ins().brif(r[0], yes, &[], go, &[]);
                    g.b.switch_to_block(yes);
                    let Ty::Opt(t) = &e.ty else { unreachable!() };
                    // An element that is an optional itself stays as it is.
                    let found = if x.len() == e.ty.slots() {
                        g.copy(&e.ty, &x)
                    } else {
                        let one = g.int(1);
                        [vec![one], g.copy(t, &x)].concat()
                    };
                    acc.iter().zip(&found).for_each(|(a, s)| g.b.def_var(*a, *s));
                    g.b.ins().jump(exit, &[]);
                    g.b.switch_to_block(go);
                }
                IterOp::Any | IterOp::All => {
                    g.b.def_var(acc[0], r[0]);
                    let go = g.b.create_block();
                    let (yes, no) = if op == IterOp::Any { (exit, go) } else { (go, exit) };
                    g.b.ins().brif(r[0], yes, &[], no, &[]);
                    g.b.switch_to_block(go);
                }
            }
            if let (Some(s), Some(keep)) = (state, keep) {
                if op == IterOp::Map {
                    // The runtime needs to know which elements exist already.
                    let done = g.b.ins().iadd_imm_s(i, 1);
                    g.store(done, now[0], 0);
                }
                if op == IterOp::Map && keep.is_empty() {
                    g.harvest(s, &e.ty, now[0]);
                } else {
                    g.end_turn(s, keep, (&e.ty, &acc));
                }
            } else if op == IterOp::Map && body.ty.heap() {
                g.check_limit(e.line);
            }
        });
        let out: Vals = acc.iter().map(|a| self.b.use_var(*a)).collect();
        if op == IterOp::Map {
            let n = self.size_of(&over.ty, &v);
            let cap = self.load(I64, out[0], 8);
            let n = self.b.ins().smin(n, cap);
            self.store(n, out[0], 0);
        }
        out
    }
}
