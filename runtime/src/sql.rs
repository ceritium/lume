//! Queries for the `sql` package. SQLite is inside of the programs that use it, and the
//! PostgreSQL library is that of the machine, loaded when a program opens a database.
use crate::natives::Call;
use crate::tasks::waiting;
use crate::{new_str, rt_array_new, hash_entry, rt_hash_new, Ctx, INTERRUPTED};
use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

const MAX_CONNECTIONS: usize = 10;
const WAIT: Duration = Duration::from_secs(5);

type Ptr = *mut c_void;
type Res<T> = Result<T, String>;

#[cfg(not(target_family = "wasm"))]
use libc::{dlopen, dlsym, RTLD_NOW};
#[cfg(target_family = "wasm")]
const RTLD_NOW: c_int = 0;
#[cfg(target_family = "wasm")]
fn dlopen(_: *const c_char, _: c_int) -> Ptr {
    std::ptr::null_mut()
}
#[cfg(target_family = "wasm")]
fn dlsym(_: Ptr, _: *const c_char) -> Ptr {
    std::ptr::null_mut()
}

macro_rules! library {
    ($lib:ident, inside, $($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct $lib { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?),* }
        impl $lib {
            #[cfg(not(target_family = "wasm"))]
            fn get() -> Res<&'static $lib> {
                use libsqlite3_sys as _;
                extern "C" { $(fn $name($(_: $arg),*) $(-> $ret)?;)* }
                static LIB: $lib = $lib { $($name),* };
                Ok(&LIB)
            }
            #[cfg(target_family = "wasm")]
            fn get() -> Res<&'static $lib> {
                Err("this is not possible in a browser".into())
            }
        }
    };
    ($lib:ident, $title:literal, [$($file:literal),*], $($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct $lib { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?),* }
        impl $lib {
            fn get() -> Res<&'static $lib> {
                static LIB: OnceLock<Option<$lib>> = OnceLock::new();
                let load = || unsafe {
                    let lib = [$($file),*].iter().map(|f| dlopen(f.as_ptr(), RTLD_NOW)).find(|l| !l.is_null())?;
                    Some($lib { $($name: {
                        let f = dlsym(lib, concat!(stringify!($name), "\0").as_ptr() as *const c_char);
                        if f.is_null() {
                            return None;
                        }
                        std::mem::transmute::<Ptr, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(f)
                    }),* })
                };
                LIB.get_or_init(load).as_ref().ok_or(concat!($title, " is not installed on this machine").into())
            }
        }
    };
}
library! { Sqlite, inside,
    sqlite3_open_v2(*const c_char, *mut Ptr, c_int, *const c_char) -> c_int;
    sqlite3_close_v2(Ptr) -> c_int;
    sqlite3_errmsg(Ptr) -> *const c_char;
    sqlite3_busy_timeout(Ptr, c_int) -> c_int;
    sqlite3_exec(Ptr, *const c_char, Ptr, Ptr, Ptr) -> c_int;
    sqlite3_prepare_v2(Ptr, *const c_char, c_int, *mut Ptr, *mut *const c_char) -> c_int;
    sqlite3_bind_parameter_count(Ptr) -> c_int;
    sqlite3_bind_parameter_name(Ptr, c_int) -> *const c_char;
    sqlite3_bind_int64(Ptr, c_int, i64) -> c_int;
    sqlite3_bind_double(Ptr, c_int, f64) -> c_int;
    sqlite3_bind_text(Ptr, c_int, *const c_char, c_int, isize) -> c_int;
    sqlite3_step(Ptr) -> c_int;
    sqlite3_column_count(Ptr) -> c_int;
    sqlite3_column_name(Ptr, c_int) -> *const c_char;
    sqlite3_column_type(Ptr, c_int) -> c_int;
    sqlite3_column_text(Ptr, c_int) -> *const u8;
    sqlite3_column_double(Ptr, c_int) -> f64;
    sqlite3_column_bytes(Ptr, c_int) -> c_int;
    sqlite3_finalize(Ptr) -> c_int;
    sqlite3_total_changes(Ptr) -> c_int;
    sqlite3_get_autocommit(Ptr) -> c_int;
}
library! { Postgres, "the PostgreSQL library, libpq,", [c"libpq.so.5", c"libpq.5.dylib", c"/opt/homebrew/opt/libpq/lib/libpq.5.dylib", c"/usr/local/opt/libpq/lib/libpq.5.dylib", c"libpq.so"],
    PQconnectdb(*const c_char) -> Ptr;
    PQfinish(Ptr);
    PQstatus(Ptr) -> c_int;
    PQerrorMessage(Ptr) -> *const c_char;
    PQsetClientEncoding(Ptr, *const c_char) -> c_int;
    PQsetNoticeProcessor(Ptr, unsafe extern "C" fn(Ptr, *const c_char), Ptr) -> Ptr;
    PQtransactionStatus(Ptr) -> c_int;
    PQexec(Ptr, *const c_char) -> Ptr;
    PQexecParams(Ptr, *const c_char, c_int, *const u32, *const *const c_char, *const c_int, *const c_int, c_int) -> Ptr;
    PQresultStatus(Ptr) -> c_int;
    PQresultErrorMessage(Ptr) -> *const c_char;
    PQclear(Ptr);
    PQntuples(Ptr) -> c_int;
    PQnfields(Ptr) -> c_int;
    PQfname(Ptr, c_int) -> *const c_char;
    PQgetisnull(Ptr, c_int, c_int) -> c_int;
    PQgetvalue(Ptr, c_int, c_int) -> *const c_char;
    PQgetlength(Ptr, c_int, c_int) -> c_int;
    PQcmdTuples(Ptr) -> *const c_char;
}
unsafe extern "C" fn no_notice(_: Ptr, _: *const c_char) {}

unsafe fn text(s: *const c_char) -> String {
    if s.is_null() { String::new() } else { CStr::from_ptr(s).to_string_lossy().trim().into() }
}
unsafe fn sized(data: *const u8, len: c_int) -> String {
    let bytes = if data.is_null() { &[] } else { std::slice::from_raw_parts(data, len as usize) };
    String::from_utf8_lossy(bytes).into_owned()
}
fn c_text(s: &str) -> Res<CString> {
    CString::new(s).map_err(|_| "text for a database cannot have the character \\0".into())
}

/// Makes the rows of the result in the arena of the caller.
struct Rows<'a> {
    ctx: &'a mut Ctx,
    names: Vec<u64>,
    rows: Vec<u64>,
}
impl Rows<'_> {
    unsafe fn name(&mut self, s: *const c_char) {
        let s = new_str(self.ctx, &[&text(s)]);
        self.names.push(s as u64);
    }
    unsafe fn row(&mut self, value: impl Fn(c_int) -> Option<String>) {
        let h = rt_hash_new(self.ctx, self.names.len(), 2);
        for i in 0..self.names.len() {
            if let Some(text) = value(i as c_int) {
                let v = new_str(self.ctx, &[&text]) as u64;
                *hash_entry(self.ctx, &mut *h, self.names[i], 1, 2).add(1) = v;
            }
        }
        self.rows.push(h as u64);
    }
    unsafe fn array(self) -> u64 {
        let a = rt_array_new(self.ctx, self.rows.len(), 1);
        std::ptr::copy_nonoverlapping(self.rows.as_ptr(), (*a).data, self.rows.len());
        (*a).len = self.rows.len();
        a as u64
    }
}

enum Connection {
    Sqlite(&'static Sqlite, Ptr),
    Postgres(&'static Postgres, Ptr),
}
/// Only one thread uses a connection at a time.
unsafe impl Send for Connection {}
impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            match self {
                Connection::Sqlite(l, db) => _ = (l.sqlite3_close_v2)(*db),
                Connection::Postgres(l, db) => (l.PQfinish)(*db),
            }
        }
    }
}
impl Connection {
    unsafe fn open(address: &str) -> Res<Connection> {
        let Some(path) = address.strip_prefix("sqlite:") else {
            let l = Postgres::get()?;
            let c = Connection::Postgres(l, (l.PQconnectdb)(c_text(address)?.as_ptr()));
            let Connection::Postgres(_, db) = &c else { unreachable!() };
            if (l.PQstatus)(*db) != 0 {
                return Err(text((l.PQerrorMessage)(*db)));
            }
            (l.PQsetClientEncoding)(*db, c"UTF8".as_ptr());
            (l.PQsetNoticeProcessor)(*db, no_notice, std::ptr::null_mut());
            return Ok(c);
        };
        let l = Sqlite::get()?;
        let mut db = std::ptr::null_mut();
        // Read and write, create, and no lock of its own.
        let status = (l.sqlite3_open_v2)(c_text(path)?.as_ptr(), &mut db, 2 | 4 | 0x8000, std::ptr::null());
        let c = Connection::Sqlite(l, db);
        if status != 0 {
            return Err(format!("{path}: {}", text((l.sqlite3_errmsg)(db))));
        }
        (l.sqlite3_busy_timeout)(db, WAIT.as_millis() as c_int);
        // With a write-ahead log, readers do not wait for the writer.
        c.script("pragma foreign_keys = on; pragma journal_mode = wal; pragma synchronous = normal").map_err(|e| format!("{path}: {e}"))?;
        Ok(c)
    }
    unsafe fn error(&self) -> String {
        match self {
            Connection::Sqlite(l, db) => text((l.sqlite3_errmsg)(*db)),
            Connection::Postgres(l, db) => text((l.PQerrorMessage)(*db)),
        }
    }
    unsafe fn works(&self) -> bool {
        match self {
            Connection::Sqlite(..) => true,
            Connection::Postgres(l, db) => (l.PQstatus)(*db) == 0,
        }
    }
    /// Undoes a transaction that was left open.
    unsafe fn clean(&self) {
        let open = match self {
            Connection::Sqlite(l, db) => (l.sqlite3_get_autocommit)(*db) == 0,
            Connection::Postgres(l, db) => (l.PQtransactionStatus)(*db) != 0,
        };
        if open {
            let _ = self.script("rollback");
        }
    }
    unsafe fn script(&self, sql: &str) -> Res<()> {
        let sql = c_text(sql)?;
        let null = std::ptr::null_mut();
        match self {
            Connection::Sqlite(l, db) => {
                if (l.sqlite3_exec)(*db, sql.as_ptr(), null, null, null) == 0 { Ok(()) } else { Err(self.error()) }
            }
            Connection::Postgres(l, db) => {
                let r = PgResult(l, waiting(|| (l.PQexec)(*db, sql.as_ptr())));
                r.check(self)
            }
        }
    }
    /// Runs a statement, adds its rows and returns how many it changed.
    unsafe fn run(&self, sql: &str, values: &[&str], rows: &mut Rows) -> Res<i64> {
        match self {
            Connection::Sqlite(l, db) => {
                let mut statement = std::ptr::null_mut();
                let mut rest = std::ptr::null();
                let c_sql = c_text(sql)?;
                if (l.sqlite3_prepare_v2)(*db, c_sql.as_ptr(), -1, &mut statement, &mut rest) != 0 {
                    return Err(self.error());
                }
                if statement.is_null() {
                    return Err("there is no statement to run".into());
                }
                let statement = Statement(l, statement);
                if !text(rest).trim_matches(|c: char| c == ';' || c.is_whitespace()).is_empty() {
                    return Err("only one statement can run at a time: use script for several".into());
                }
                let before = (l.sqlite3_total_changes)(*db);
                statement.bind(values)?;
                for i in 0..(l.sqlite3_column_count)(statement.1) {
                    rows.name((l.sqlite3_column_name)(statement.1, i));
                }
                loop {
                    match (l.sqlite3_step)(statement.1) {
                        100 => rows.row(|i| {
                            // As a text, SQLite gives only 15 digits.
                            if (l.sqlite3_column_type)(statement.1, i) == 2 {
                                return Some(format!("{:?}", (l.sqlite3_column_double)(statement.1, i)));
                            }
                            // The text first: asking for it may change its size.
                            let data = (l.sqlite3_column_text)(statement.1, i);
                            let null = (l.sqlite3_column_type)(statement.1, i) == 5 && data.is_null();
                            (!null).then(|| sized(data, (l.sqlite3_column_bytes)(statement.1, i)))
                        }),
                        101 => return Ok(((l.sqlite3_total_changes)(*db) - before) as i64),
                        _ => return Err(self.error()),
                    }
                    if INTERRUPTED.load(Ordering::Relaxed) {
                        return Err("interrupted".into());
                    }
                }
            }
            Connection::Postgres(l, db) => {
                let texts: Vec<Option<CString>> =
                    values.iter().map(|v| if *v == "n" { Ok(None) } else { c_text(&v[1..]).map(Some) }).collect::<Res<_>>()?;
                let pointers: Vec<*const c_char> = texts.iter().map(|t| t.as_ref().map_or(std::ptr::null(), |t| t.as_ptr())).collect();
                let (null, sql) = (std::ptr::null(), c_text(sql)?);
                let n = pointers.len() as c_int;
                let r = PgResult(l, waiting(|| (l.PQexecParams)(*db, sql.as_ptr(), n, null as _, pointers.as_ptr(), null as _, null as _, 0)));
                r.check(self)?;
                for i in 0..(l.PQnfields)(r.1) {
                    rows.name((l.PQfname)(r.1, i));
                }
                for row in 0..(l.PQntuples)(r.1) {
                    rows.row(|i| {
                        let null = (l.PQgetisnull)(r.1, row, i) != 0;
                        (!null).then(|| sized((l.PQgetvalue)(r.1, row, i) as *const u8, (l.PQgetlength)(r.1, row, i)))
                    });
                }
                Ok(text((l.PQcmdTuples)(r.1)).parse().unwrap_or(0))
            }
        }
    }
}
struct Statement(&'static Sqlite, Ptr);
impl Drop for Statement {
    fn drop(&mut self) {
        unsafe { (self.0.sqlite3_finalize)(self.1) };
    }
}
impl Statement {
    unsafe fn bind(&self, values: &[&str]) -> Res<()> {
        let Statement(l, statement) = self;
        let mut most = 0;
        for i in 1..=(l.sqlite3_bind_parameter_count)(*statement) {
            // `$2` is the second value, as in PostgreSQL. For SQLite it is a name.
            let name = text((l.sqlite3_bind_parameter_name)(*statement, i));
            let at = if name.is_empty() { Some(i as usize) } else { name[1..].parse().ok().filter(|n| *n > 0) };
            let at = at.ok_or(format!("use $1, $2... instead of {name}"))?;
            most = most.max(at);
            let Some(v) = values.get(at - 1) else { continue };
            let rest = &v[1..];
            let status = match v.as_bytes()[0] {
                b'i' | b'b' => (l.sqlite3_bind_int64)(*statement, i, rest.parse().unwrap_or(0)),
                b'f' => (l.sqlite3_bind_double)(*statement, i, rest.parse().unwrap_or(f64::NAN)),
                // SQLite copies the text.
                b's' => (l.sqlite3_bind_text)(*statement, i, rest.as_ptr() as *const c_char, rest.len() as c_int, -1),
                _ => 0,
            };
            if status != 0 {
                return Err(format!("the value {at} cannot be sent"));
            }
        }
        if most != values.len() {
            return Err(format!("the statement needs {most} values, found {}", values.len()));
        }
        Ok(())
    }
}
struct PgResult(&'static Postgres, Ptr);
impl Drop for PgResult {
    fn drop(&mut self) {
        unsafe { (self.0.PQclear)(self.1) };
    }
}
impl PgResult {
    unsafe fn check(&self, c: &Connection) -> Res<()> {
        // Finished with rows, without them, or an empty script.
        if !self.1.is_null() && matches!((self.0.PQresultStatus)(self.1), 0..=2) {
            return Ok(());
        }
        let why = if self.1.is_null() { String::new() } else { text((self.0.PQresultErrorMessage)(self.1)) };
        Err(if why.is_empty() { c.error() } else { why })
    }
}

/// An open database.
struct Pool {
    address: String,
    max: usize,
    /// Free connections, and how many there are in total.
    state: Mutex<(Vec<Connection>, usize)>,
    freed: Condvar,
}
/// Nothing here can panic halfway, so the data is good even if a thread died.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Pool {
    unsafe fn take(&self) -> Res<Connection> {
        let state = lock(&self.state);
        let busy = |s: &mut (Vec<Connection>, usize)| s.0.is_empty() && s.1 >= self.max;
        let (mut state, late) = self.freed.wait_timeout_while(state, WAIT, busy).unwrap_or_else(|e| e.into_inner());
        if let Some(c) = state.0.pop() {
            return Ok(c);
        }
        if late.timed_out() {
            return Err(format!("all the {} connections are busy", self.max));
        }
        state.1 += 1;
        drop(state);
        Connection::open(&self.address).inspect_err(|_| {
            lock(&self.state).1 -= 1;
            self.freed.notify_one();
        })
    }
    unsafe fn give(&self, c: Connection) {
        c.clean();
        let mut state = lock(&self.state);
        if c.works() {
            state.0.push(c);
        } else {
            // The server went away, so the others do not work either.
            state.1 -= 1 + state.0.len();
            state.0.clear();
        }
        drop(state);
        self.freed.notify_one();
    }
}
#[derive(Clone)]
enum Handle {
    Pool(Arc<Pool>),
    /// A connection that a transaction has for itself.
    Pinned(Arc<Mutex<Option<Connection>>>, Arc<Pool>),
}
/// Those that are open, with the number that programs have, which is never used again.
static HANDLES: Mutex<BTreeMap<i64, Handle>> = Mutex::new(BTreeMap::new());

fn add(h: Handle) -> u64 {
    static LAST: AtomicI64 = AtomicI64::new(0);
    let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    lock(&HANDLES).insert(id, h);
    id as u64
}
fn find(id: i64) -> Res<Handle> {
    lock(&HANDLES).get(&id).cloned().ok_or("the database is closed".into())
}
unsafe fn with<T>(id: i64, f: impl FnOnce(&Connection) -> Res<T>) -> Res<T> {
    match find(id)? {
        Handle::Pool(pool) => {
            let c = waiting(|| pool.take())?;
            let result = f(&c);
            pool.give(c);
            result
        }
        Handle::Pinned(c, _) => f(lock(&c).as_ref().ok_or("the connection was released")?),
    }
}

/// What a task does with the database `pool` goes through the connection `pinned`.
#[derive(Clone)]
pub(crate) struct Transaction {
    pool: i64,
    pinned: i64,
    /// Whether this task started it, or the one that started this task.
    own: bool,
}
pub(crate) fn inherited(all: &[Transaction]) -> Vec<Transaction> {
    all.iter().map(|t| Transaction { own: false, ..*t }).collect()
}
pub(crate) fn enter(ctx: &mut Ctx, pool: i64, pinned: i64) {
    ctx.transactions.push(Transaction { pool, pinned, own: true });
}
pub(crate) fn leave(ctx: &mut Ctx) {
    ctx.transactions.pop();
}
fn current(ctx: &Ctx, id: i64) -> Option<&Transaction> {
    ctx.transactions.iter().rev().find(|t| t.pool == id || t.pinned == id)
}
/// The connection of the transaction that this task is in, or 0.
pub(crate) fn inside(ctx: &Ctx, id: i64) -> Res<u64> {
    match current(ctx, id) {
        Some(t) if !t.own => Err("a task that starts inside of a transaction cannot start another".into()),
        t => Ok(t.map_or(0, |t| t.pinned as u64)),
    }
}
/// The database at `address`, which every call shares.
pub(crate) unsafe fn shared(address: &str) -> Res<u64> {
    static SHARED: Mutex<BTreeMap<String, i64>> = Mutex::new(BTreeMap::new());
    let known = || lock(&SHARED).get(address).copied().filter(|id| find(*id).is_ok());
    if let Some(id) = known() {
        return Ok(id as u64);
    }
    let id = open(address)?;
    let mut all = lock(&SHARED);
    match all.get(address).copied().filter(|id| find(*id).is_ok()) {
        // Another task was faster.
        Some(first) => {
            close(id as i64);
            Ok(first as u64)
        }
        None => {
            all.insert(address.into(), id as i64);
            Ok(id)
        }
    }
}
/// Remembers `id` as the database of the program, or gives the one that it is, if `id` is 0.
pub(crate) fn main(id: i64) -> u64 {
    static MAIN: AtomicI64 = AtomicI64::new(0);
    if id != 0 {
        MAIN.store(id, Ordering::Relaxed);
    }
    MAIN.load(Ordering::Relaxed) as u64
}

pub(crate) unsafe fn open(address: &str) -> Res<u64> {
    if !["sqlite:", "postgres://", "postgresql://"].iter().any(|p| address.starts_with(p)) {
        return Err("the address of a database starts with sqlite: or postgres://".into());
    }
    // Every connection to a database in memory would have its own.
    let max = if address.starts_with("sqlite::memory:") { 1 } else { MAX_CONNECTIONS };
    let pool = Pool { address: address.into(), max, state: Mutex::new((vec![], 0)), freed: Condvar::new() };
    // Now, so that a wrong address fails here and not in the first query.
    let first = waiting(|| pool.take())?;
    pool.give(first);
    Ok(add(Handle::Pool(Arc::new(pool))))
}
pub(crate) unsafe fn pin(id: i64) -> Res<u64> {
    let Handle::Pool(pool) = find(id)? else { return Err("this is already a single connection".into()) };
    let c = waiting(|| pool.take())?;
    Ok(add(Handle::Pinned(Arc::new(Mutex::new(Some(c))), pool)))
}
pub(crate) unsafe fn close(id: i64) {
    let handle = lock(&HANDLES).remove(&id);
    if let Some(Handle::Pinned(c, pool)) = handle {
        let c = lock(&c).take();
        if let Some(c) = c {
            pool.give(c);
        }
    }
}
pub(crate) unsafe fn script(ctx: &Ctx, id: i64, sql: &str) -> Res<()> {
    with(current(ctx, id).map_or(id, |t| t.pinned), |c| c.script(sql))
}
pub(crate) unsafe fn run(ctx: &mut Ctx, id: i64, sql: &str, values: &[&str]) -> Res<(u64, i64)> {
    let id = current(ctx, id).map_or(id, |t| t.pinned);
    let mut rows = Rows { ctx, names: vec![], rows: vec![] };
    let changed = with(id, |c| c.run(sql, values, &mut rows))?;
    Ok((rows.array(), changed))
}
pub(crate) unsafe fn answer<T>(c: &mut Call, result: Res<T>) -> Result<T, i64> {
    result.map_err(|e| c.fail(format!("sql: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A server makes one for each transaction, for as long as it runs.
    #[test]
    fn released() {
        unsafe {
            let db = open("sqlite::memory:").unwrap() as i64;
            for _ in 0..100 {
                close(pin(db).unwrap() as i64);
            }
            assert_eq!(lock(&HANDLES).len(), 1);
            let c = pin(db).unwrap() as i64;
            assert_eq!(c, db + 101);
            close(c);
            close(db);
            assert!(lock(&HANDLES).is_empty() && find(db).is_err());
        }
    }
}
