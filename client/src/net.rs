//! TCP connections for the package `net`, with TLS or not.
use crate::{dial, trusted, why, Stream, Wire};
use lume_runtime::tasks::waiting;
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Res<T> = Result<T, String>;
/// It is empty while it changes to TLS, and if that failed.
type Shared = Arc<Mutex<Option<BufReader<Stream>>>>;

fn all() -> MutexGuard<'static, HashMap<i64, Shared>> {
    static ALL: OnceLock<Mutex<HashMap<i64, Shared>>> = OnceLock::new();
    ALL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}
fn until(timeout: f64) -> Res<Instant> {
    let until = Duration::try_from_secs_f64(timeout).ok().and_then(|d| Instant::now().checked_add(d));
    until.ok_or("this timeout is not valid".into())
}
fn open(host: &str, port: i64, tls: bool, timeout: f64) -> Res<i64> {
    static LAST: AtomicI64 = AtomicI64::new(0);
    let place = |e| format!("{host}:{port}: {e}");
    let number = u16::try_from(port).map_err(|_| format!("{port} is not a port"))?;
    let mut stream = dial(host, number, tls, until(timeout)?).map_err(place)?;
    // Now, or a bad certificate would only appear with the first data.
    stream.shake().map_err(|e| place(why(e)))?;
    let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    all().insert(id, Arc::new(Mutex::new(Some(BufReader::new(stream)))));
    Ok(id)
}
/// Runs `f` with the connection, which two tasks cannot use at the same time. If it is `long`,
/// the timeout is for each part of it: a large file can take more than a server that does not answer.
fn with<T>(id: i64, timeout: f64, long: bool, f: impl FnOnce(&mut Option<BufReader<Stream>>) -> std::io::Result<T>) -> Res<T> {
    const CLOSED: &str = "this connection is closed";
    let until = until(timeout)?;
    let shared = all().get(&id).cloned().ok_or(CLOSED)?;
    let mut c = shared.lock().unwrap_or_else(|e| e.into_inner());
    let wire = c.as_mut().ok_or(CLOSED)?.get_mut().wire();
    (wire.until, wire.pause) = (until, long.then(|| Duration::from_secs_f64(timeout)));
    f(&mut c).map_err(why)
}
/// Up to the end of the line, or of the connection. It fails if there are more than `max` bytes.
fn all_of(from: &mut impl BufRead, line: bool, max: usize) -> std::io::Result<Vec<u8>> {
    let mut out = vec![];
    let mut from = from.take(max as u64 + 1);
    if line { from.read_until(b'\n', &mut out)? } else { from.read_to_end(&mut out)? };
    if out.len() > max {
        return Err(std::io::Error::other(format!("there are more than {max} bytes")));
    }
    Ok(out)
}
/// Without its end. Many servers do not write in UTF-8, and an error would hide what they say.
fn line(from: &mut impl BufRead, max: usize) -> std::io::Result<Option<String>> {
    let out = all_of(from, true, max)?;
    if out.is_empty() {
        return Ok(None);
    }
    let whole = out.strip_suffix(b"\n").ok_or(std::io::ErrorKind::UnexpectedEof)?;
    Ok(Some(String::from_utf8_lossy(whole.strip_suffix(b"\r").unwrap_or(whole)).into_owned()))
}
fn secure(c: &mut Option<BufReader<Stream>>, host: &str) -> std::io::Result<()> {
    let other = std::io::Error::other::<String>;
    let config = trusted().map_err(other)?;
    let name = ServerName::try_from(host.to_string()).map_err(|e| other(e.to_string()))?;
    let tls = ClientConnection::new(config, name).map_err(|e| other(e.to_string()))?;
    let old = c.take().unwrap();
    // Somebody in the middle could have added it, to pass as part of what is secure.
    if !old.buffer().is_empty() {
        return Err(other("the server sent data before TLS".into()));
    }
    let Stream::Plain(wire) = old.into_inner() else { return Err(other("this connection already has TLS".into())) };
    let mut stream = Stream::Secure(Box::new(StreamOwned::<_, Wire>::new(tls, wire)));
    stream.shake()?;
    *c = Some(BufReader::new(stream));
    Ok(())
}

lume_runtime::natives! {
    rt_n_net_open(c) {
        let r = waiting(|| open(c.str(0), c.int(1), c.int(2) != 0, f64::from_bits(c.int(3) as u64)));
        match r { Ok(id) => c.set(0, id as u64), Err(e) => c.fail(e) }
    }
    rt_n_net_write(c) {
        let (id, data, timeout) = (c.int(0), c.bytes(1), f64::from_bits(c.int(2) as u64));
        let r = waiting(|| with(id, timeout, true, |c| {
            let to = c.as_mut().unwrap().get_mut();
            to.write_all(data)?;
            to.flush()
        }));
        match r { Ok(()) => 0, Err(e) => c.fail(e) }
    }
    rt_n_net_read(c) {
        let (id, max, timeout) = (c.int(0), c.int(1).clamp(0, 1 << 20) as usize, f64::from_bits(c.int(2) as u64));
        let mut out = vec![0; max];
        match waiting(|| with(id, timeout, false, |c| c.as_mut().unwrap().read(&mut out))) {
            Ok(n) => c.ret_bytes(&out[..n]),
            Err(e) => c.fail(e),
        }
    }
    rt_n_net_read_all(c) {
        let (id, max, timeout) = (c.int(0), c.int(1).max(0) as usize, f64::from_bits(c.int(2) as u64));
        match waiting(|| with(id, timeout, true, |c| all_of(c.as_mut().unwrap(), false, max))) {
            Ok(data) => c.ret_bytes(&data),
            Err(e) => c.fail(e),
        }
    }
    rt_n_net_line(c) {
        let (id, max, timeout) = (c.int(0), c.int(1).max(0) as usize, f64::from_bits(c.int(2) as u64));
        match waiting(|| with(id, timeout, false, |c| line(c.as_mut().unwrap(), max))) {
            Ok(text) => c.ret_opt_str(text.as_deref()),
            Err(e) => c.fail(e),
        }
    }
    rt_n_net_address(c) {
        match with(c.int(0), 1.0, false, |c| c.as_mut().unwrap().get_mut().wire().stream.peer_addr()) {
            Ok(a) => c.ret_str(&a.ip().to_string()),
            Err(e) => c.fail(e),
        }
    }
    rt_n_net_secure(c) {
        let (id, host, timeout) = (c.int(0), c.str(1), f64::from_bits(c.int(2) as u64));
        match waiting(|| with(id, timeout, false, |c| secure(c, host))) { Ok(()) => 0, Err(e) => c.fail(e) }
    }
    rt_n_net_close(c) {
        let old = all().remove(&c.int(0));
        // Without this, a server with TLS cannot know that it is the end.
        if let Some(mut s) = old.as_ref().and_then(|s| s.try_lock().ok()).and_then(|mut s| s.take()) {
            let wire = s.get_mut().wire();
            (wire.until, wire.pause) = (Instant::now() + Duration::from_secs(1), None);
            waiting(|| s.get_mut().bye());
        }
        0
    }
}
