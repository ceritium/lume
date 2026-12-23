//! Runtime for Lume programs: per-task arenas, a work-stealing scheduler
//! and the few helpers that generated code calls into.
#![allow(clippy::missing_safety_doc)]
use rayon::prelude::*;
use std::alloc::{alloc, dealloc, Layout};
use std::cell::Cell;
use std::fmt::Write as _;
use std::io::Write as _;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[cfg(target_family = "wasm")]
mod absent;
mod crypto;
pub mod embed;
mod entities;
mod evacuate;
mod hash;
#[cfg(not(target_family = "wasm"))]
mod http;
mod json;
#[cfg(not(target_family = "wasm"))]
mod multipart;
mod sql;
pub mod natives;
mod png;
#[cfg(not(target_family = "wasm"))]
mod process;
mod shape;
mod time;
pub use evacuate::*;
pub use hash::*;
#[cfg(target_family = "wasm")]
use absent::*;
#[cfg(not(target_family = "wasm"))]
pub use http::*;
pub use json::*;
pub use shape::*;
pub use natives::*;

const FIRST_CHUNK: usize = 32 * 1024;
const MAX_CHUNK: usize = 4 * 1024 * 1024;
/// Generated code reads some structures as 64-bit words, also where `usize` is smaller.
type Pad = [u32; 2 - size_of::<usize>() / 4];
const PAD: Pad = [0; 2 - size_of::<usize>() / 4];
const STACK_MARGIN: usize = 256 * 1024;

struct Chunk {
    base: *mut u8,
    size: usize,
}
unsafe impl Send for Chunk {}
impl Chunk {
    fn range(&self) -> Range<usize> {
        self.base as usize..self.base as usize + self.size
    }
}
impl Drop for Chunk {
    fn drop(&mut self) {
        poison(self.range());
        unsafe { dealloc(self.base, Layout::from_size_align_unchecked(self.size, 16)) }
    }
}

/// `LUME_ARENA_DEBUG=1` exposes uses of freed memory: it is overwritten, and
/// loops free theirs on every turn.
fn debug() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LUME_ARENA_DEBUG").is_some())
}
/// Small chunks make overwriting cheap and spread values over more of them.
fn max_chunk() -> usize {
    if debug() { FIRST_CHUNK } else { MAX_CHUNK }
}
fn poison(freed: Range<usize>) {
    if debug() && !freed.is_empty() {
        unsafe { std::ptr::write_bytes(freed.start as *mut u8, 0x5A, freed.len()) }
    }
}

/// Execution context of one task. Generated code reads `stack_limit` and
/// `bytes` directly, so they must stay the first fields.
#[repr(C)]
pub struct Ctx {
    stack_limit: usize,
    _limit: Pad,
    /// Total size of `chunks`.
    bytes: usize,
    _bytes: Pad,
    /// How much a loop may allocate before it has to free its garbage.
    quota: usize,
    ptr: usize,
    end: usize,
    next_size: usize,
    chunks: Vec<Chunk>,
    spare: Vec<Chunk>,
    buffers: Vec<String>,
    pub error: Option<Failure>,
    /// The line of the last error that was rescued.
    rescued: i64,
}
pub struct Failure {
    line: i64,
    msg: String,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&place(self.line, &self.msg, &FILES.lock().unwrap()))
    }
}
/// Lines have the number of their file above these bits.
pub const LINE_BITS: u32 = 20;
/// Names of the files of the program. The first one is not shown.
static FILES: Mutex<Vec<String>> = Mutex::new(vec![]);

pub fn place(line: i64, msg: &str, files: &[String]) -> String {
    let (file, line) = ((line >> LINE_BITS) as usize, line & ((1 << LINE_BITS) - 1));
    match files.get(file) {
        Some(name) if file > 0 => format!("{name}: line {line}: {msg}"),
        _ => format!("line {line}: {msg}"),
    }
}
pub fn set_files(names: Vec<String>) {
    *FILES.lock().unwrap() = names;
}
/// The names, one per line, that a binary carries.
#[no_mangle]
pub unsafe extern "C" fn rt_files(names: *const usize) {
    set_files(str_ref(names).split('\n').map(String::from).collect());
}

thread_local!(static STACK_LIMIT: Cell<usize> = const { Cell::new(0) });

#[cfg(target_os = "linux")]
unsafe fn stack_bottom() -> usize {
    let mut attr: libc::pthread_attr_t = std::mem::zeroed();
    libc::pthread_getattr_np(libc::pthread_self(), &mut attr);
    let mut addr = std::ptr::null_mut();
    let mut size = 0;
    libc::pthread_attr_getstack(&attr, &mut addr, &mut size);
    libc::pthread_attr_destroy(&mut attr);
    addr as usize
}
#[cfg(target_os = "macos")]
unsafe fn stack_bottom() -> usize {
    let me = libc::pthread_self();
    libc::pthread_get_stackaddr_np(me) as usize - libc::pthread_get_stacksize_np(me)
}

/// The generated code of a browser has its own stack.
#[cfg(target_family = "wasm")]
unsafe fn stack_bottom() -> usize {
    0
}
/// For code that does not run in the stack of its thread, which starts at `bottom`.
pub fn set_stack(bottom: usize) {
    STACK_LIMIT.set(bottom + STACK_MARGIN);
}

fn stack_limit() -> usize {
    STACK_LIMIT.with(|c| {
        if c.get() == 0 {
            c.set(unsafe { stack_bottom() } + STACK_MARGIN);
        }
        c.get()
    })
}

impl Default for Ctx {
    fn default() -> Self {
        Self::new()
    }
}

impl Ctx {
    pub fn new() -> Self {
        Ctx {
            stack_limit: stack_limit(),
            _limit: PAD,
            bytes: 0,
            _bytes: PAD,
            quota: MIN_QUOTA,
            ptr: 0,
            end: 0,
            next_size: FIRST_CHUNK,
            chunks: vec![],
            spare: vec![],
            buffers: vec![],
            error: None,
            rescued: 0,
        }
    }
    #[inline]
    fn alloc(&mut self, size: usize) -> *mut u8 {
        let size = (size + 7) & !7;
        if self.ptr + size > self.end {
            self.add_chunk(size);
        }
        let p = self.ptr;
        self.ptr += size;
        p as *mut u8
    }
    #[cold]
    fn add_chunk(&mut self, size: usize) {
        let chunk = match self.spare.pop() {
            Some(c) if c.size >= size => c,
            _ => {
                let size = size.max(self.next_size);
                self.next_size = (self.next_size * 2).min(max_chunk());
                let layout = Layout::from_size_align(size, 16).expect("allocation too large");
                let base = unsafe { alloc(layout) };
                if base.is_null() {
                    std::alloc::handle_alloc_error(layout);
                }
                Chunk { base, size }
            }
        };
        self.ptr = chunk.base as usize;
        self.end = self.ptr + chunk.size;
        self.bytes += chunk.size;
        self.chunks.push(chunk);
    }
    fn mark(&self) -> (usize, usize) {
        (self.chunks.len(), self.ptr)
    }
    fn reset(&mut self, (count, ptr): (usize, usize)) {
        let mut used = self.ptr;
        if self.chunks.len() > count {
            self.bytes -= self.chunks[count..].iter().map(|c| c.size).sum::<usize>();
            let first = self.chunks.drain(count..).next();
            // Keep one small chunk around so that loops do not hit malloc.
            self.spare = first.into_iter().filter(|c| c.size <= MAX_CHUNK).collect();
            self.spare.iter().for_each(|c| poison(c.range()));
            used = self.chunks.last().map_or(0, |c| c.range().end);
        }
        poison(ptr..used);
        self.ptr = ptr;
        self.end = self.chunks.last().map_or(0, |c| c.range().end);
    }
    /// Takes ownership of memory that a finished child task handed over.
    fn adopt(&mut self, chunks: Vec<Chunk>, ptr: usize) {
        if let Some(last) = chunks.last() {
            self.end = last.base as usize + last.size;
            self.ptr = ptr;
            self.bytes += chunks.iter().map(|c| c.size).sum::<usize>();
            self.chunks.extend(chunks);
        }
    }
    pub fn arena_bytes(&self) -> usize {
        self.bytes
    }
    pub fn clear_buffers(&mut self) {
        self.buffers.clear();
    }
    fn buf(&mut self) -> &mut String {
        self.buffers.last_mut().expect("string buffer")
    }
}

// ---- memory ----

#[repr(C)]
pub struct Array {
    len: usize,
    _len: Pad,
    cap: usize,
    _cap: Pad,
    data: *mut u64,
    _data: Pad,
}
impl Array {
    fn of(len: usize, cap: usize, data: *mut u64) -> Self {
        Array { len, cap, data, _len: PAD, _cap: PAD, _data: PAD }
    }
}

#[no_mangle]
pub unsafe extern "C" fn rt_mark(ctx: &mut Ctx, out: *mut (usize, usize)) {
    *out = ctx.mark();
}
#[no_mangle]
pub unsafe extern "C" fn rt_reset(ctx: &mut Ctx, mark: *const (usize, usize)) {
    ctx.reset(*mark);
}
#[no_mangle]
pub unsafe extern "C" fn rt_alloc(ctx: &mut Ctx, bytes: usize) -> *mut u8 {
    ctx.alloc(bytes)
}
#[no_mangle]
pub unsafe extern "C" fn rt_array_new(ctx: &mut Ctx, cap: usize, slots: usize) -> *mut Array {
    let header = ctx.alloc(size_of::<Array>()) as *mut Array;
    let data = ctx.alloc(cap * slots * 8) as *mut u64;
    header.write(Array::of(0, cap, data));
    header
}
#[no_mangle]
pub unsafe extern "C" fn rt_array_grow(ctx: &mut Ctx, a: &mut Array, slots: usize) {
    let cap = (a.cap * 2).max(4);
    let old_end = a.data as usize + a.cap * slots * 8;
    let extra = (cap - a.cap) * slots * 8;
    // Extend in place when the buffer is the last thing in the arena.
    if a.cap > 0 && old_end == ctx.ptr && ctx.ptr + extra <= ctx.end {
        ctx.ptr += extra;
    } else {
        let data = ctx.alloc(cap * slots * 8) as *mut u64;
        std::ptr::copy_nonoverlapping(a.data, data, a.len * slots);
        a.data = data;
    }
    a.cap = cap;
}
#[no_mangle]
pub unsafe extern "C" fn rt_array_copy(ctx: &mut Ctx, a: &Array, slots: usize) -> *mut Array {
    let copy = rt_array_new(ctx, a.len, slots);
    std::ptr::copy_nonoverlapping(a.data, (*copy).data, a.len * slots);
    (*copy).len = a.len;
    copy
}

/// The positions of a slice, where negative ones count from the end.
fn cut(len: usize, from: i64, to: i64, inclusive: bool) -> (usize, usize) {
    let len = len as i64;
    let at = |i: i64| if i < 0 { i.saturating_add(len) } else { i };
    let to = at(to).saturating_add(inclusive as i64).clamp(0, len);
    (at(from).clamp(0, to) as usize, to as usize)
}
#[no_mangle]
pub unsafe extern "C" fn rt_array_slice(ctx: &mut Ctx, a: &Array, from: i64, to: i64, inclusive: i64, slots: usize) -> *mut Array {
    let (from, to) = cut(a.len, from, to, inclusive != 0);
    rt_array_copy(ctx, &Array::of(to - from, 0, a.data.add(from * slots)), slots)
}
#[no_mangle]
pub unsafe extern "C" fn rt_array_concat(ctx: &mut Ctx, a: &Array, b: &Array, slots: usize) -> *mut Array {
    let out = rt_array_new(ctx, a.len + b.len, slots);
    std::ptr::copy_nonoverlapping(a.data, (*out).data, a.len * slots);
    std::ptr::copy_nonoverlapping(b.data, (*out).data.add(a.len * slots), b.len * slots);
    (*out).len = a.len + b.len;
    out
}
unsafe fn pick(ctx: &mut Ctx, a: &Array, order: impl Iterator<Item = usize>, slots: usize) -> *mut Array {
    let out = rt_array_new(ctx, a.len, slots);
    for (to, from) in order.enumerate() {
        std::ptr::copy_nonoverlapping(a.data.add(from * slots), (*out).data.add(to * slots), slots);
    }
    (*out).len = a.len;
    out
}
#[no_mangle]
pub unsafe extern "C" fn rt_array_reverse(ctx: &mut Ctx, a: &Array, slots: usize) -> *mut Array {
    pick(ctx, a, (0..a.len).rev(), slots)
}
/// `kind` is the type of the keys: 0 for Int, 1 for Float and 2 for String.
#[no_mangle]
pub unsafe extern "C" fn rt_array_sort(ctx: &mut Ctx, a: &Array, keys: &Array, kind: i64, slots: usize) -> *mut Array {
    let key = |i: usize| *keys.data.add(i);
    let mut order: Vec<usize> = (0..a.len).collect();
    match kind {
        0 => order.sort_by_key(|i| key(*i) as i64),
        1 => order.sort_by(|i, j| f64::from_bits(key(*i)).total_cmp(&f64::from_bits(key(*j)))),
        _ => order.sort_by_key(|i| str_ref(key(*i) as *const usize)),
    }
    pick(ctx, a, order.into_iter(), slots)
}

// ---- strings: a pointer to a length followed by the UTF-8 bytes ----

unsafe fn str_ref<'a>(s: *const usize) -> &'a str {
    std::str::from_utf8_unchecked(std::slice::from_raw_parts((s as *const u64).add(1) as *const u8, *s))
}
unsafe fn new_str(ctx: &mut Ctx, parts: &[&str]) -> *mut usize {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let s = ctx.alloc(8 + len) as *mut usize;
    *(s as *mut u64) = len as u64;
    let mut at = (s as *mut u8).add(8);
    for p in parts {
        std::ptr::copy_nonoverlapping(p.as_ptr(), at, p.len());
        at = at.add(p.len());
    }
    s
}
#[no_mangle]
pub unsafe extern "C" fn rt_str_concat(ctx: &mut Ctx, a: *const usize, b: *const usize) -> *mut usize {
    new_str(ctx, &[str_ref(a), str_ref(b)])
}
#[no_mangle]
pub unsafe extern "C" fn rt_str_eq(a: *const usize, b: *const usize) -> i64 {
    (str_ref(a) == str_ref(b)) as i64
}
#[no_mangle]
pub unsafe extern "C" fn rt_str_cmp(a: *const usize, b: *const usize) -> i64 {
    str_ref(a).cmp(str_ref(b)) as i64
}
#[no_mangle]
pub unsafe extern "C" fn rt_str_size(a: *const usize) -> i64 {
    str_ref(a).chars().count() as i64
}
#[no_mangle]
pub extern "C" fn rt_buf_start(ctx: &mut Ctx) {
    ctx.buffers.push(String::new());
}
#[no_mangle]
pub extern "C" fn rt_buf_int(ctx: &mut Ctx, v: i64) {
    let _ = write!(ctx.buf(), "{v}");
}
#[no_mangle]
pub extern "C" fn rt_buf_float(ctx: &mut Ctx, v: f64) {
    let _ = write!(ctx.buf(), "{v:?}");
}
#[no_mangle]
pub extern "C" fn rt_buf_bool(ctx: &mut Ctx, v: i64) {
    ctx.buf().push_str(if v != 0 { "true" } else { "false" });
}
#[no_mangle]
pub unsafe extern "C" fn rt_buf_str(ctx: &mut Ctx, s: *const usize, quoted: i64) {
    let s = str_ref(s);
    if quoted != 0 {
        let _ = write!(ctx.buf(), "{s:?}");
    } else {
        ctx.buf().push_str(s);
    }
}
#[no_mangle]
pub unsafe extern "C" fn rt_buf_finish(ctx: &mut Ctx) -> *mut usize {
    let s = ctx.buffers.pop().expect("string buffer");
    new_str(ctx, &[&s])
}
#[no_mangle]
pub extern "C" fn rt_buf_print(ctx: &mut Ctx) {
    let mut s = ctx.buffers.pop().expect("string buffer");
    s.push('\n');
    let _ = std::io::stdout().write_all(s.as_bytes());
}
/// How the console colors the values that it shows.
pub static PAINT: std::sync::OnceLock<fn(&str) -> String> = std::sync::OnceLock::new();
#[no_mangle]
pub extern "C" fn rt_buf_show(ctx: &mut Ctx) {
    if let Some(paint) = PAINT.get() {
        *ctx.buf() = paint(ctx.buf());
    }
    rt_buf_print(ctx);
}
#[no_mangle]
pub extern "C" fn rt_clock() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

// ---- errors ----

#[no_mangle]
pub extern "C" fn rt_error(ctx: &mut Ctx, kind: i64, line: i64, a: i64, b: i64) {
    let msg = match kind {
        0 => "integer overflow".to_string(),
        1 => "division by zero".to_string(),
        2 => format!("index {a} out of bounds for array of size {b}"),
        3 => "stack overflow".to_string(),
        4 => "array is empty".to_string(),
        6 => "interrupted".to_string(),
        _ => "float cannot be converted to Int".to_string(),
    };
    ctx.error = Some(Failure { line, msg });
}

#[no_mangle]
pub unsafe extern "C" fn rt_raise(ctx: &mut Ctx, line: i64, msg: *const usize) {
    ctx.error = Some(Failure { line, msg: str_ref(msg).into() });
}
#[no_mangle]
pub extern "C" fn rt_blame(ctx: &mut Ctx, line: i64) {
    if let Some(e) = &mut ctx.error {
        // Not those of a block that the program gave to the package.
        let file = (e.line >> LINE_BITS) as usize;
        if FILES.lock().unwrap().get(file).is_some_and(|n| n.ends_with(" package")) {
            e.line = line;
        }
    }
}
#[no_mangle]
pub extern "C" fn rt_error_line(ctx: &Ctx) -> i64 {
    ctx.error.as_ref().map_or(0, |e| e.line)
}
#[no_mangle]
pub extern "C" fn rt_buf_depth(ctx: &Ctx) -> usize {
    ctx.buffers.len()
}
/// Takes the message of the error and drops the text that was being built.
#[no_mangle]
pub unsafe extern "C" fn rt_rescue(ctx: &mut Ctx, depth: usize) -> *mut usize {
    ctx.buffers.truncate(depth);
    ctx.rescued = ctx.error.as_ref().map_or(0, |e| e.line);
    let msg = ctx.error.take().map_or(String::new(), |e| e.msg);
    new_str(ctx, &[&msg])
}

// ---- Ctrl+C ----

/// Code compiled for the console reads this flag and stops when it is set.
pub static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(not(target_family = "wasm"))]
pub fn catch_interrupts() {
    extern "C" fn on_sigint(_: libc::c_int) {
        INTERRUPTED.store(true, Ordering::Relaxed);
    }
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_sigint as extern "C" fn(libc::c_int) as usize;
        // Output that was being written continues after the signal.
        action.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
    }
}

// ---- SIGTERM ----

#[cfg(not(target_family = "wasm"))]
static STOPPING: AtomicBool = AtomicBool::new(false);

#[cfg(target_family = "wasm")]
pub fn stopping() -> bool {
    false
}
/// From the first call on, SIGTERM only asks the program to finish. A second one ends it.
#[cfg(not(target_family = "wasm"))]
pub fn stopping() -> bool {
    static CATCH: std::sync::Once = std::sync::Once::new();
    extern "C" fn on_sigterm(_: libc::c_int) {
        STOPPING.store(true, Ordering::Relaxed);
    }
    CATCH.call_once(|| unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_sigterm as extern "C" fn(libc::c_int) as usize;
        action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
    });
    STOPPING.load(Ordering::Relaxed)
}

// ---- parallelism ----

type Task = unsafe extern "C" fn(*mut Ctx, *const u64, i64, i64) -> i64;
#[derive(Clone, Copy)]
struct Env(*const u64);
unsafe impl Send for Env {}
unsafe impl Sync for Env {}
impl Env {
    fn get(self) -> *const u64 {
        self.0
    }
}

pub fn init_threads() {
    let mut pool = rayon::ThreadPoolBuilder::new().stack_size(64 * 1024 * 1024);
    if let Some(n) = std::env::var("LUME_THREADS").ok().and_then(|v| v.parse().ok()) {
        pool = pool.num_threads(n);
    }
    let _ = pool.build_global();
}

/// Runs `task` over `0..n` on every core and waits for all of it. Each piece
/// gets its own arena. With `keep` those arenas move to the caller, because
/// the results point into them; otherwise they are freed right away.
#[no_mangle]
pub extern "C" fn rt_parallel(ctx: &mut Ctx, n: i64, task: Task, env: *const u64, single: i64, keep: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    let pieces = if single != 0 { n } else { n.min(rayon::current_num_threads() as i64 * 8) };
    let env = Env(env);
    let failed = AtomicBool::new(false);
    let error = Mutex::new(None);
    let kept = Mutex::new(Vec::new());
    (0..pieces as usize).into_par_iter().with_max_len(1).for_each(|i| {
        let i = i as i64;
        if failed.load(Ordering::Relaxed) {
            return;
        }
        let bound = |i: i64| (i as i128 * n as i128 / pieces as i128) as i64;
        let mut child = Ctx::new();
        let status = unsafe { task(&mut child, env.get(), bound(i), bound(i + 1)) };
        if status != 0 {
            failed.store(true, Ordering::Relaxed);
            error.lock().unwrap().get_or_insert(child.error.take());
        } else if keep != 0 {
            let chunks = std::mem::take(&mut child.chunks);
            kept.lock().unwrap().push((chunks, child.ptr));
        }
    });
    if failed.into_inner() {
        ctx.error = error.into_inner().unwrap().flatten();
        return 1;
    }
    for (chunks, ptr) in kept.into_inner().unwrap() {
        ctx.adopt(chunks, ptr);
    }
    0
}

/// `rt_parallel` for a single thread: one task after another.
pub fn in_turns(ctx: &mut Ctx, n: i64, single: bool, keep: bool, mut task: impl FnMut(&mut Ctx, i64, i64) -> i64) -> i64 {
    let step = if single { 1 } else { n.max(1) };
    let mut kept = vec![];
    for from in (0..n).step_by(step as usize) {
        let mut child = Ctx::new();
        if task(&mut child, from, from + step) != 0 {
            ctx.error = child.error.take();
            return 1;
        }
        if keep {
            kept.push((std::mem::take(&mut child.chunks), child.ptr));
        }
    }
    kept.into_iter().for_each(|(chunks, ptr)| ctx.adopt(chunks, ptr));
    0
}

/// Runs `f` on a thread with a large stack so deep recursion is usable.
pub fn with_big_stack<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    std::thread::scope(|s| {
        std::thread::Builder::new().stack_size(256 * 1024 * 1024).spawn_scoped(s, f).unwrap().join().unwrap()
    })
}

pub fn run_main(entry: unsafe extern "C" fn(*mut Ctx) -> i64) -> i32 {
    init_threads();
    with_big_stack(move || {
        let mut ctx = Ctx::new();
        if unsafe { entry(&mut ctx) } != 0 {
            eprintln!("error: {}", ctx.error.map_or("unknown".into(), |e| e.to_string()));
            return 1;
        }
        natives::test_summary()
    })
}

/// Called by the tiny C `main` that is linked into compiled programs.
#[no_mangle]
pub extern "C" fn rt_run_main(entry: unsafe extern "C" fn(*mut Ctx) -> i64) -> i32 {
    run_main(entry)
}
