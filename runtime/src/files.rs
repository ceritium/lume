//! Files that stay open, for `File.open`.
use crate::Ctx;
use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Error, ErrorKind, Result};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

struct Open {
    file: File,
    write: bool,
    /// The folder does not have the name of a new file in the disk until it is written too.
    new: AtomicBool,
    /// The lock of the system does not stop two tasks that use the same open file.
    locked: AtomicBool,
}
fn all() -> MutexGuard<'static, HashMap<i64, Arc<Open>>> {
    static ALL: OnceLock<Mutex<HashMap<i64, Arc<Open>>>> = OnceLock::new();
    ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}
fn find(id: i64) -> Result<Arc<Open>> {
    all().get(&id).cloned().ok_or_else(|| Error::other("this file is closed"))
}
fn writable(id: i64) -> Result<Arc<Open>> {
    let open = find(id)?;
    if open.write { Ok(open) } else { Err(Error::other("it is only open to read: use File.open(path, write: true)")) }
}
fn position(n: i64) -> Result<u64> {
    u64::try_from(n).map_err(|_| Error::other(format!("{n} is not a position or a size")))
}
pub(crate) fn open(path: &str, write: bool) -> Result<i64> {
    static LAST: AtomicI64 = AtomicI64::new(0);
    let new = write && !Path::new(path).exists();
    let file = OpenOptions::new().read(true).write(write).create(write).truncate(false).open(path)?;
    let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    all().insert(id, Arc::new(Open { file, write, new: new.into(), locked: false.into() }));
    Ok(id)
}
pub(crate) fn close(id: i64) {
    all().remove(&id);
}
/// Fewer bytes only at the end of the file.
pub(crate) unsafe fn read(ctx: &mut Ctx, id: i64, at: i64, size: i64) -> Result<*mut usize> {
    let (open, at, size) = (find(id)?, position(at)?, position(size)?);
    let size = match open.file.metadata()?.len() {
        // Some, as those of /proc, do not say their size.
        0 => size.min(1 << 20),
        len => size.min(len.saturating_sub(at)),
    } as usize;
    if !ctx.room(16 + size) {
        return Err(ErrorKind::OutOfMemory.into());
    }
    let s = ctx.alloc(8 + size);
    std::ptr::write_bytes(s, 0, 8 + size);
    let data = std::slice::from_raw_parts_mut(s.add(8), size);
    let mut len = 0;
    while len < size {
        match read_at(&open.file, &mut data[len..], at + len as u64) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    *(s as *mut u64) = len as u64;
    Ok(s as *mut usize)
}
pub(crate) fn write(id: i64, at: i64, data: &[u8]) -> Result<()> {
    write_at(&writable(id)?.file, data, position(at)?)
}
pub(crate) fn size(id: i64) -> Result<u64> {
    Ok(find(id)?.file.metadata()?.len())
}
pub(crate) fn truncate(id: i64, size: i64) -> Result<()> {
    writable(id)?.file.set_len(position(size)?)
}
pub(crate) fn fsync(id: i64, path: &str) -> Result<()> {
    let open = find(id)?;
    open.file.sync_all()?;
    if open.new.load(Ordering::Relaxed) {
        let folder = Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        File::open(folder)?.sync_all()?;
        open.new.store(false, Ordering::Relaxed);
    }
    Ok(())
}
/// The systems have no way to wait for a lock only for some time.
pub(crate) fn lock(id: i64, shared: bool, timeout: f64) -> Result<()> {
    let open = find(id)?;
    let until = Duration::try_from_secs_f64(timeout).ok().and_then(|d| Instant::now().checked_add(d));
    let until = until.ok_or_else(|| Error::other("this timeout is not valid"))?;
    loop {
        if !open.locked.swap(true, Ordering::Acquire) {
            let got = if shared { open.file.try_lock_shared() } else { open.file.try_lock() };
            if got.is_ok() {
                return Ok(());
            }
            open.locked.store(false, Ordering::Release);
            if let Err(TryLockError::Error(e)) = got {
                return Err(e);
            }
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Error::other(if timeout > 0.0 { format!("it is still locked after {timeout} s") } else { "it is locked".into() }));
        }
        std::thread::sleep(left.min(Duration::from_millis(5)));
    }
}
pub(crate) fn unlock(id: i64) -> Result<()> {
    let open = find(id)?;
    open.file.unlock()?;
    open.locked.store(false, Ordering::Release);
    Ok(())
}
#[cfg(unix)]
fn read_at(file: &File, data: &mut [u8], at: u64) -> Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, data, at)
}
#[cfg(unix)]
fn write_at(file: &File, data: &[u8], at: u64) -> Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, data, at)
}
#[cfg(not(unix))]
fn read_at(_: &File, _: &mut [u8], _: u64) -> Result<usize> {
    Err(ErrorKind::Unsupported.into())
}
#[cfg(not(unix))]
fn write_at(_: &File, _: &[u8], _: u64) -> Result<()> {
    Err(ErrorKind::Unsupported.into())
}
