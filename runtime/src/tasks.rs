//! Runs the tasks of `parallel` and `par_map`: as many at the same time as there are
//! cores, without counting those that wait for something outside, such as the network.
//!
//! Who starts some tasks runs them too, so they end even if no other thread helps.
//! Recursive programs start many small ones: a thread keeps those for itself until a
//! core is free, or until it has to wait.
use crate::{Chunk, Ctx, Failure};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

pub type Task = unsafe extern "C" fn(*mut Ctx, *const u64, i64, i64) -> i64;
const STACK: usize = 64 * 1024 * 1024;
/// Groups inside of this many others are the small ones of a recursive program.
const DEEP: usize = 6;
/// How long a thread without work stays, if there are more than cores.
const IDLE: Duration = Duration::from_secs(5);

/// The tasks that one `parallel` starts, in pieces.
struct Group {
    id: u64,
    task: Task,
    env: *const u64,
    n: i64,
    pieces: i64,
    /// The first piece that nobody has taken, and how many have not ended.
    next: i64,
    left: i64,
    keep: bool,
    kept: Vec<(Vec<Chunk>, usize)>,
    failed: Option<Option<Failure>>,
    /// Those that the caller is in.
    transactions: Vec<crate::sql::Transaction>,
}
unsafe impl Send for Group {}
struct State {
    groups: Vec<Group>,
    /// Threads that run a task and do not wait.
    running: usize,
    /// Threads without work, and how many of them, or new ones, have been called.
    idle: usize,
    called: usize,
    threads: usize,
}
static STATE: Mutex<State> = Mutex::new(State { groups: vec![], running: 0, idle: 0, called: 0, threads: 0 });
/// There is work, and some group has ended.
static WORK: Condvar = Condvar::new();
static ENDED: Condvar = Condvar::new();
/// Whether another thread could run something now. It can be a bit late.
static FREE: AtomicBool = AtomicBool::new(true);
thread_local! {
    /// How many groups the task that runs here is in.
    static DEPTH: Cell<usize> = const { Cell::new(0) };
    /// The groups that only this thread knows.
    static OWN: RefCell<Vec<Group>> = const { RefCell::new(vec![]) };
}

fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| {
        let asked = std::env::var("LUME_THREADS").ok().and_then(|v| v.parse().ok()).filter(|n| *n > 0);
        asked.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
    })
}
/// Nothing panics halfway while it has the lock.
fn lock() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A piece to run. The oldest group goes first: in recursive programs it has the
/// largest pieces, so there is less to share out.
fn take(groups: &mut [Group], only: Option<u64>) -> Option<Piece> {
    let g = groups.iter_mut().find(|g| g.next < g.pieces && only.is_none_or(|id| g.id == id))?;
    let bound = |i: i64| (i as i128 * g.n as i128 / g.pieces as i128) as i64;
    let piece = Piece { group: g.id, task: g.task, env: g.env, from: bound(g.next), to: bound(g.next + 1), transactions: g.transactions.clone() };
    g.next += 1;
    Some(piece)
}
impl Group {
    fn end(&mut self, status: i64, mut ctx: Ctx) {
        self.left -= 1;
        if status != 0 {
            self.failed.get_or_insert(ctx.error.take());
            self.left -= self.pieces - self.next;
            self.next = self.pieces;
        } else if self.keep {
            self.kept.push((std::mem::take(&mut ctx.chunks), ctx.ptr));
        }
    }
}
impl State {
    /// Counts one more thread that runs, or one less.
    fn change(&mut self, by: isize) {
        self.running = self.running.wrapping_add_signed(by);
        self.call();
    }
    /// Calls another thread if there is a free core and something to do.
    fn call(&mut self) {
        if self.running + self.called < cores() && self.groups.iter().any(|g| g.next < g.pieces) {
            self.called += 1;
            if self.idle >= self.called {
                WORK.notify_one();
            } else if std::thread::Builder::new().stack_size(STACK).spawn(work).is_ok() {
                self.threads += 1;
            } else {
                // Those that there are will do it.
                self.called -= 1;
            }
        }
        FREE.store(self.running + self.called < cores(), Ordering::Relaxed);
    }
    fn end(&mut self, group: u64, status: i64, ctx: Ctx) {
        let g = self.groups.iter_mut().find(|g| g.id == group).unwrap();
        g.end(status, ctx);
        if g.left == 0 {
            ENDED.notify_all();
        }
    }
}
struct Piece {
    group: u64,
    task: Task,
    env: *const u64,
    from: i64,
    to: i64,
    transactions: Vec<crate::sql::Transaction>,
}
impl Piece {
    fn run(&mut self) -> (i64, Ctx) {
        let mut ctx = Ctx::new();
        ctx.transactions = std::mem::take(&mut self.transactions);
        let status = unsafe { (self.task)(&mut ctx, self.env, self.from, self.to) };
        (status, ctx)
    }
}
/// Runs it without the lock.
fn run(state: MutexGuard<'static, State>, mut p: Piece) -> MutexGuard<'static, State> {
    drop(state);
    let (status, ctx) = p.run();
    let mut state = lock();
    state.end(p.group, status, ctx);
    state
}
/// Lets the other threads take what this one had for itself.
fn share() -> MutexGuard<'static, State> {
    let mut state = lock();
    OWN.with_borrow_mut(|own| state.groups.append(own));
    state.call();
    state
}
fn work() {
    DEPTH.set(1);
    let mut state = lock();
    loop {
        while state.called == 0 {
            state.idle += 1;
            let (s, late) = WORK.wait_timeout(state, IDLE).unwrap_or_else(|e| e.into_inner());
            state = s;
            state.idle -= 1;
            if late.timed_out() && state.called == 0 && state.threads > cores() {
                state.threads -= 1;
                return;
            }
        }
        state.called -= 1;
        while state.running < cores() {
            let Some(piece) = take(&mut state.groups, None) else { break };
            state.change(1);
            state = run(state, piece);
            state.change(-1);
        }
        state.call();
    }
}

/// Runs `task` over `0..n` and waits for all of it. Each piece gets its own arena. With
/// `keep` those arenas move to the caller, because the results point into them.
pub(crate) fn parallel(ctx: &mut Ctx, n: i64, task: Task, env: *const u64, single: bool, keep: bool) -> i64 {
    if n <= 0 {
        return 0;
    }
    let pieces = if single { n } else { n.min(cores() as i64 * 8) };
    static LAST: AtomicU64 = AtomicU64::new(0);
    let id = LAST.fetch_add(1, Ordering::Relaxed);
    let depth = DEPTH.replace(DEPTH.get() + 1);
    let group = Group { id, task, env, n, pieces, next: 0, left: pieces, keep, kept: vec![], failed: None, transactions: crate::sql::inherited(&ctx.transactions) };
    OWN.with_borrow_mut(|own| own.push(group));
    let own = || depth > DEEP && !FREE.load(Ordering::Relaxed);
    let mut group = None;
    // The groups of the tasks that a piece starts have ended when it does, so this
    // is the last one, unless some task had to share them all.
    while own() {
        let Some(mut piece) = OWN.with_borrow_mut(|own| take(own, Some(id))) else {
            group = OWN.with_borrow_mut(|own| own.pop_if(|g| g.id == id));
            break;
        };
        let (status, ctx) = piece.run();
        let ctx = OWN.with_borrow_mut(|own| match own.last_mut() {
            Some(g) if g.id == id => {
                g.end(status, ctx);
                None
            }
            _ => Some(ctx),
        });
        if let Some(ctx) = ctx {
            lock().end(id, status, ctx);
        }
    }
    let group = group.unwrap_or_else(|| shared(id, depth == 0));
    DEPTH.set(depth);
    if let Some(error) = group.failed {
        ctx.error = error;
        return 1;
    }
    group.kept.into_iter().for_each(|(chunks, ptr)| ctx.adopt(chunks, ptr));
    0
}

/// Runs a group that every thread knows, until it ends.
fn shared(id: u64, first: bool) -> Group {
    let mut state = share();
    if first {
        state.change(1);
    }
    while let Some(piece) = take(&mut state.groups, Some(id)) {
        state = run(state, piece);
    }
    let ended = |s: &State| s.groups.iter().any(|g| g.id == id && g.left == 0);
    if !ended(&state) {
        state.change(-1);
        state = ENDED.wait_while(state, |s| !ended(s)).unwrap_or_else(|e| e.into_inner());
        state.change(1);
    }
    if first {
        state.change(-1);
    }
    let at = state.groups.iter().position(|g| g.id == id).unwrap();
    state.groups.remove(at)
}

/// Runs `f`, which waits for something outside, while another task uses the core.
pub fn waiting<T>(f: impl FnOnce() -> T) -> T {
    if DEPTH.get() == 0 {
        return f();
    }
    share().change(-1);
    let r = f();
    lock().change(1);
    r
}
