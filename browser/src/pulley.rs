//! A module of Cranelift for the bytecode of Pulley, and the machine that runs it.
use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::cursor::{Cursor, FuncCursor};
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::isa::{self, TargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::{ir, Context};
use cranelift_module::*;
use lume_runtime as rt;
use pulley_interpreter::interp::{DoneReason, RegType, Val, Vm};
use pulley_interpreter::regs::{FReg, Reg, XReg};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::Arc;

const STACK: usize = 8 * 1024 * 1024;

pub struct Pulley {
    isa: Arc<dyn TargetIsa>,
    names: ModuleDeclarations,
    /// Code and data together, because the code finds both by their distance.
    text: Vec<u64>,
    len: usize,
    /// Where functions and data are, with the namespaces of `ModuleRelocTarget`.
    places: HashMap<(u32, u32), usize>,
    relocs: Vec<(usize, ModuleReloc)>,
}

impl Pulley {
    pub fn new() -> Self {
        let mut f = settings::builder();
        f.set("opt_level", "speed").unwrap();
        let isa = isa::lookup_by_name("pulley64").unwrap().finish(settings::Flags::new(f)).unwrap();
        Pulley { isa, names: Default::default(), text: vec![], len: 0, places: HashMap::new(), relocs: vec![] }
    }
    fn add(&mut self, place: (u32, u32), bytes: &[u8]) -> usize {
        let at = self.len.next_multiple_of(16);
        self.len = at + bytes.len();
        self.text.resize(self.len.div_ceil(8), 0);
        self.text()[at..at + bytes.len()].copy_from_slice(bytes);
        self.places.insert(place, at);
        at
    }
    fn text(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.text.as_mut_ptr() as *mut u8, self.text.len() * 8) }
    }
    /// Links everything. `main` is the function to start with.
    pub fn finish(mut self, main: FuncId) -> Machine {
        let mut hosts: Vec<Host> = vec![];
        let mut ids: HashMap<u32, u8> = HashMap::new();
        let base = self.text.as_ptr() as usize;
        for (at, r) in std::mem::take(&mut self.relocs) {
            let at = at + r.offset as usize;
            let ModuleRelocTarget::User { namespace, index } = r.name else { panic!("cannot link {}", r.name) };
            if r.kind == Reloc::PulleyCallIndirectHost {
                let id = *ids.entry(index).or_insert_with(|| {
                    let name = self.names.get_function_decl(FuncId::from_u32(index)).name.clone().unwrap();
                    hosts.push(host(&name));
                    u8::try_from(hosts.len() - 1).expect("too many functions of the runtime")
                });
                // After the opcode, which is one byte for `ExtendedOp` and two for its number.
                self.text()[at + 3] = id;
                continue;
            }
            let to = self.places[&(namespace, index)] as i64 + r.addend;
            match r.kind {
                Reloc::Abs8 => self.text()[at..at + 8].copy_from_slice(&(base as i64 + to).to_le_bytes()),
                Reloc::PulleyPcRel => {
                    let field: &mut [u8; 4] = (&mut self.text()[at..at + 4]).try_into().unwrap();
                    *field = (i32::from_le_bytes(*field).wrapping_add((to - at as i64) as i32)).to_le_bytes();
                }
                kind => panic!("cannot link {kind}"),
            }
        }
        let main = base + self.places[&(0, main.as_u32())];
        Machine { vm: Vm::with_stack(STACK).unwrap(), hosts, main, _text: self.text }
    }
}

/// Pulley has no arithmetic that says if the result did not fit.
fn expand_overflows(f: &mut ir::Function) {
    use ir::{InstBuilder, InstructionData, Opcode};
    let mut at = FuncCursor::new(f);
    while at.next_block().is_some() {
        while let Some(inst) = at.next_inst() {
            let InstructionData::Binary { opcode, args: [a, b] } = at.func.dfg.insts[inst] else { continue };
            let (value, over) = match opcode {
                Opcode::SmulOverflow => {
                    let value = at.ins().imul(a, b);
                    let (high, sign) = (at.ins().smulhi(a, b), at.ins().sshr_imm_u(value, 63));
                    (value, at.ins().icmp(IntCC::NotEqual, high, sign))
                }
                Opcode::SaddOverflow | Opcode::SsubOverflow => {
                    // It did not fit if the sign is not the one that both sides imply.
                    let add = opcode == Opcode::SaddOverflow;
                    let value = if add { at.ins().iadd(a, b) } else { at.ins().isub(a, b) };
                    let (x, y) = (at.ins().bxor(a, value), if add { at.ins().bxor(b, value) } else { at.ins().bxor(a, b) });
                    let both = at.ins().band(x, y);
                    (value, at.ins().icmp_imm_s(IntCC::SignedLessThan, both, 0))
                }
                _ => continue,
            };
            let old = at.func.dfg.inst_results(inst).to_vec();
            at.func.dfg.clear_results(inst);
            at.func.dfg.change_to_alias(old[0], value);
            at.func.dfg.change_to_alias(old[1], over);
            at.remove_inst_and_step_back();
        }
    }
}

impl Module for Pulley {
    fn isa(&self) -> &dyn TargetIsa {
        &*self.isa
    }
    fn declarations(&self) -> &ModuleDeclarations {
        &self.names
    }
    fn declare_function(&mut self, name: &str, linkage: Linkage, signature: &ir::Signature) -> ModuleResult<FuncId> {
        Ok(self.names.declare_function(name, linkage, signature)?.0)
    }
    fn declare_anonymous_function(&mut self, signature: &ir::Signature) -> ModuleResult<FuncId> {
        self.names.declare_anonymous_function(signature)
    }
    fn declare_data(&mut self, name: &str, linkage: Linkage, writable: bool, tls: bool) -> ModuleResult<DataId> {
        Ok(self.names.declare_data(name, linkage, writable, tls)?.0)
    }
    fn declare_anonymous_data(&mut self, writable: bool, tls: bool) -> ModuleResult<DataId> {
        self.names.declare_anonymous_data(writable, tls)
    }
    fn define_function_with_control_plane(&mut self, id: FuncId, ctx: &mut Context, plane: &mut ControlPlane) -> ModuleResult<()> {
        expand_overflows(&mut ctx.func);
        ctx.compile(&*self.isa, plane)?;
        let code = ctx.compiled_code().unwrap();
        let at = self.add((0, id.as_u32()), code.code_buffer());
        let relocs = code.buffer.relocs().iter().map(|r| (at, ModuleReloc::from_mach_reloc(r, &ctx.func, id)));
        self.relocs.extend(relocs);
        Ok(())
    }
    fn define_function_bytes(&mut self, _: FuncId, _: u64, _: &[u8], _: &[ModuleReloc]) -> ModuleResult<()> {
        unimplemented!()
    }
    fn define_data(&mut self, id: DataId, data: &DataDescription) -> ModuleResult<()> {
        let Init::Bytes { contents } = &data.init else { unimplemented!() };
        self.add((1, id.as_u32()), contents);
        Ok(())
    }
}

pub struct Machine {
    vm: Vm,
    hosts: Vec<Host>,
    main: usize,
    _text: Vec<u64>,
}
enum Host {
    Runtime(fn(&mut Registers)),
    Native(rt::Native),
    Parallel,
    Absent,
}

impl Machine {
    pub fn run(mut self) -> i32 {
        let top = self.vm.state()[XReg::sp].get_u64() as usize;
        rt::set_stack(top - STACK);
        let mut ctx = rt::Ctx::new();
        let main = self.main;
        if unsafe { self.call(main, &[&raw mut ctx as u64]) } != 0 {
            eprintln!("error: {}", ctx.error.map_or("unknown".into(), |e| e.to_string()));
            return 1;
        }
        0
    }
    /// Runs a function that returns a status. The runtime can call it inside of another.
    unsafe fn call(&mut self, code: usize, args: &[u64]) -> i64 {
        let args: Vec<Val> = args.iter().map(|a| Val::from(*a)).collect();
        let back = self.vm.call_start(&args);
        let mut pc = NonNull::new(code as *mut u8).unwrap();
        loop {
            match self.vm.call_run(pc) {
                DoneReason::ReturnToHost(()) => break,
                DoneReason::CallIndirectHost { id, resume } => {
                    self.host(id);
                    pc = resume;
                }
                DoneReason::Trap { kind, .. } => panic!("the code trapped ({})", kind.map_or(0, |k| k as u8)),
            }
        }
        let Some(Val::XReg(status)) = self.vm.call_end(back, [RegType::XReg]).next() else { unreachable!() };
        status.get_i64()
    }
    unsafe fn host(&mut self, id: u8) {
        let mut r = Registers { vm: &mut self.vm, ints: 0, floats: 0 };
        match self.hosts[id as usize] {
            Host::Runtime(f) => f(&mut r),
            Host::Native(f) => {
                let status = f(r.take(), r.take(), r.take(), r.take());
                r.put(status);
            }
            Host::Parallel => {
                let ctx: &mut rt::Ctx = r.take();
                let (n, task, env, single, keep): (i64, usize, u64, i64, i64) = (r.take(), r.take(), r.take(), r.take(), r.take());
                let status = rt::in_turns(ctx, n, single != 0, keep != 0, |ctx, from, to| {
                    self.call(task, &[&raw mut *ctx as u64, env, from as u64, to as u64])
                });
                Registers { vm: &mut self.vm, ints: 0, floats: 0 }.put(status);
            }
            Host::Absent => {
                let ctx: &mut rt::Ctx = r.take();
                let (_, _, line): (u64, u64, i64) = (r.take(), r.take(), r.take());
                r.put(rt::Call::new(ctx, line).fail("this is not possible in a browser"));
            }
        }
    }
}

/// The arguments that generated code leaves for a function of the runtime.
struct Registers<'a> {
    vm: &'a mut Vm,
    ints: u8,
    floats: u8,
}
impl Registers<'_> {
    fn take<T: Word>(&mut self) -> T {
        T::take(self)
    }
    fn int(&mut self) -> u64 {
        self.ints += 1;
        self.vm.state()[XReg::new(self.ints - 1).unwrap()].get_u64()
    }
    fn put<T: Word>(&mut self, v: T) {
        v.give(self)
    }
    fn set(&mut self, v: u64) {
        self.vm.state_mut()[XReg::new(0).unwrap()].set_u64(v)
    }
}
trait Word {
    fn take(r: &mut Registers) -> Self;
    fn give(self, r: &mut Registers);
}
macro_rules! words {
    ($([$($g:tt)*] $t:ty, $r:ident => $take:expr, $v:ident => $give:expr;)*) => { $(impl<$($g)*> Word for $t {
        fn take($r: &mut Registers) -> Self { $take }
        fn give(self, $r: &mut Registers) { let $v = self; $give }
    })* };
}
words! {
    [] (), _r => (), _v => ();
    [] i64, r => r.int() as i64, v => r.set(v as u64);
    [] u64, r => r.int(), v => r.set(v);
    [] usize, r => r.int() as usize, v => r.set(v as u64);
    [T] *const T, r => r.int() as *const T, v => r.set(v as u64);
    [T] *mut T, r => r.int() as *mut T, v => r.set(v as u64);
    [T] &T, r => unsafe { &*(r.int() as *const T) }, v => r.set(v as *const T as u64);
    [T] &mut T, r => unsafe { &mut *(r.int() as *mut T) }, v => r.set(v as *mut T as u64);
    [] f64, r => {
        r.floats += 1;
        r.vm.state()[FReg::new(r.floats - 1).unwrap()].get_f64()
    }, v => r.vm.state_mut()[FReg::new(0).unwrap()].set_f64(v);
}

fn host(name: &str) -> Host {
    macro_rules! runtime {
        ($($f:ident($($arg:tt)*))*) => { match name {
            $(stringify!($f) => return Host::Runtime(|r| {
                #[allow(unused_unsafe)]
                let v = unsafe { rt::$f($(runtime!(@$arg r)),*) };
                r.put(v);
            }),)*
            _ => {}
        } };
        (@_ $r:ident) => { $r.take() };
    }
    runtime! {
        rt_mark(_ _) rt_reset(_ _) rt_loop(_ _) rt_evacuate(_ _ _ _) rt_harvest(_ _ _ _) rt_copy(_ _ _)
        rt_memo_id(_) rt_memo(_ _ _) rt_memo_keep(_ _ _ _ _ _)
        rt_buf_value(_ _ _ _) rt_equal(_ _ _)
        rt_alloc(_ _) rt_array_new(_ _ _) rt_array_try(_ _ _) rt_array_grow(_ _ _) rt_array_copy(_ _ _) rt_array_slice(_ _ _ _ _ _)
        rt_array_concat(_ _ _ _) rt_array_reverse(_ _ _) rt_array_sort(_ _ _ _ _)
        rt_hash_new(_ _ _) rt_hash_find(_ _ _ _) rt_hash_entry(_ _ _ _ _) rt_hash_remove(_ _ _ _) rt_hash_copy(_ _ _)
        rt_str_concat(_ _ _) rt_str_eq(_ _) rt_str_cmp(_ _) rt_str_size(_)
        rt_buf_start(_) rt_buf_int(_ _) rt_buf_float(_ _) rt_buf_bool(_ _) rt_buf_str(_ _ _)
        rt_buf_finish(_) rt_buf_print(_) rt_buf_show(_) rt_buf_depth(_)
        rt_clock() rt_error(_ _ _ _ _) rt_raise(_ _ _) rt_blame(_ _) rt_error_line(_) rt_rescue(_ _)
        rt_to_json(_ _ _ _ _) rt_to_row(_ _ _ _ _) rt_from_json(_ _ _ _ _) rt_from_rows(_ _ _ _ _)
    }
    match rt::NATIVES.iter().find(|n| n.0 == name) {
        _ if name == "rt_parallel" => Host::Parallel,
        Some(n) => Host::Native(n.1),
        None => Host::Absent,
    }
}
