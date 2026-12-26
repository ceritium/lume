//! A small HTTP/1.1 server. Every connection has a thread and every request an
//! arena, which is freed once the response is sent.
use crate::natives::{url_decode, Call};
use crate::multipart::{self, Form, Upload};
use crate::{bytes_ref, new_bytes, new_str, rt_array_new, rt_hash_entry, rt_hash_new, stopping, str_ref, Array, Ctx, Hash, INTERRUPTED};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_CONNECTIONS: usize = 1000;
pub const MAX_HEAD: usize = 64 * 1024;
/// How long to wait for the next request, for each `PART` of one, and for a client
/// that does not read its response.
const IDLE: Duration = Duration::from_secs(10);
const WHOLE: Duration = Duration::from_secs(30);
const WRITE: Duration = Duration::from_secs(30);
const PART: usize = 1024 * 1024;
/// How often waiting threads look at the clock and at Ctrl+C.
pub const TICK: Duration = Duration::from_millis(200);

type Handler = unsafe extern "C" fn(*mut Ctx, *const u64, *const u64, *mut u64) -> i64;
#[derive(Clone, Copy)]
struct Job {
    handler: Handler,
    env: *const u64,
    limits: Limits,
}
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    /// What stays in memory: a body, or the fields of a form with files.
    pub body: usize,
    /// All the files of a request, which go to disk.
    pub upload: usize,
}
/// The variables that the block captures are read-only while the server runs.
unsafe impl Send for Job {}

struct Request {
    verb: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Its files are deleted with the request.
    form: Form,
    keep: bool,
}
impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0 == name).map(|h| h.1.as_str())
    }
}
#[derive(Debug)]
pub(crate) enum Stop {
    /// The client left, or it is better to close without an answer.
    Close,
    Refuse(u16),
}

pub fn stopped() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}
pub fn token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

struct Connection {
    stream: TcpStream,
    /// What has arrived and is not used yet.
    data: Vec<u8>,
}
impl Connection {
    fn fill(&mut self, until: Instant, idle: bool) -> Result<(), Stop> {
        let mut part = [0; 16 * 1024];
        loop {
            if stopped() || Instant::now() >= until {
                return Err(Stop::Refuse(408));
            }
            match self.stream.read(&mut part) {
                Ok(0) => return Err(Stop::Close),
                Ok(n) => {
                    self.data.extend(&part[..n]);
                    return Ok(());
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                    if idle && stopping() {
                        return Err(Stop::Close);
                    }
                }
                Err(_) => return Err(Stop::Close),
            }
        }
    }
    fn request(&mut self, limits: Limits) -> Result<Request, Stop> {
        if self.data.is_empty() {
            self.fill(Instant::now() + IDLE, true).map_err(|_| Stop::Close)?;
        }
        let mut until = Instant::now() + WHOLE;
        let mut seen = 0;
        let end = loop {
            if let Some(i) = self.data[seen..].windows(4).position(|w| w == b"\r\n\r\n") {
                break seen + i;
            }
            if self.data.len() > MAX_HEAD {
                return Err(Stop::Refuse(431));
            }
            seen = self.data.len().saturating_sub(3);
            self.fill(until, false)?;
        };
        if end > MAX_HEAD {
            return Err(Stop::Refuse(431));
        }
        let head = String::from_utf8_lossy(&self.data[..end]).into_owned();
        self.data.drain(..end + 4);
        let mut request = parse_head(&head).map_err(Stop::Refuse)?;
        let size = match request.header("content-length") {
            None => 0,
            Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => n.parse().unwrap_or(usize::MAX),
            Some(_) => return Err(Stop::Refuse(400)),
        };
        let boundary = multipart::boundary(request.header("content-type").unwrap_or("")).transpose()?;
        if size > limits.body.saturating_add(if boundary.is_some() { limits.upload } else { 0 }) {
            return Err(Stop::Refuse(413));
        }
        if size > self.data.len() && request.header("expect").is_some_and(|e| e.eq_ignore_ascii_case("100-continue")) {
            self.stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").map_err(|_| Stop::Close)?;
        }
        let (mut left, mut part) = (size, 0);
        let mut more = |out: &mut Vec<u8>| {
            if left > 0 && self.data.is_empty() {
                self.fill(until, false)?;
            }
            let n = left.min(self.data.len());
            out.extend(self.data.drain(..n));
            left -= n;
            part += n;
            if part >= PART {
                (until, part) = (Instant::now() + WHOLE, 0);
            }
            Ok(n > 0)
        };
        match boundary {
            Some(b) => request.form = multipart::parse(&b, limits, &mut more)?,
            None => while more(&mut request.body)? {},
        }
        Ok(request)
    }
}

/// Strict on purpose: servers and proxies that read a request differently can be
/// made to see different requests.
fn parse_head(head: &str) -> Result<Request, u16> {
    let mut lines = head.split("\r\n");
    let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
    let [verb, target, version] = first[..] else { return Err(400) };
    if !token(verb) || !target.starts_with('/') || head.contains('\0') {
        return Err(400);
    }
    let modern = match version {
        "HTTP/1.1" => true,
        "HTTP/1.0" => false,
        _ => return Err(505),
    };
    let mut headers: Vec<(String, String)> = vec![];
    for line in lines {
        let (name, value) = line.split_once(':').filter(|(n, _)| token(n)).ok_or(400u16)?;
        if value.contains(['\r', '\n']) {
            return Err(400);
        }
        let (name, value) = (name.to_ascii_lowercase(), value.trim_matches([' ', '\t']));
        match headers.iter_mut().find(|h| h.0 == name) {
            Some(_) if matches!(name.as_str(), "content-length" | "host") => return Err(400),
            Some(h) => h.1 += &format!("{} {value}", if name == "cookie" { ";" } else { "," }),
            None => headers.push((name, value.into())),
        }
    }
    let mut request = Request { verb: verb.into(), target: target.into(), headers, body: vec![], form: Form::default(), keep: modern };
    if modern && request.header("host").is_none() {
        return Err(400);
    }
    if request.header("transfer-encoding").is_some() {
        return Err(501);
    }
    let connection = request.header("connection").unwrap_or("").to_ascii_lowercase();
    if connection.split(',').any(|c| c.trim() == "close") {
        request.keep = false;
    }
    Ok(request)
}

/// As in Rails, the last address that is not of a private network, or the furthest one if all
/// of them are. But only a proxy of a private network can say who was before.
fn remote_ip(peer: IpAddr, forwarded: &str) -> String {
    let private = |ip: &IpAddr| match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    };
    let peer = peer.to_canonical();
    let before = forwarded.split(',').filter_map(|ip| ip.trim().parse::<IpAddr>().ok()).map(|ip| ip.to_canonical());
    let before: Vec<IpAddr> = before.filter(|_| private(&peer)).collect();
    let last = std::iter::once(&peer).chain(before.iter().rev()).find(|ip| !private(ip));
    last.or(before.first()).unwrap_or(&peer).to_string()
}

/// `a=1&b=2`. A name that comes twice keeps its last value.
fn pairs(s: &str) -> impl Iterator<Item = (String, String)> + '_ {
    s.split('&').filter(|p| !p.is_empty()).map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (url_decode(k, true), url_decode(v, true))
    })
}
unsafe fn hash(ctx: &mut Ctx, items: impl Iterator<Item = (String, String)>) -> u64 {
    let h = rt_hash_new(ctx, 0, 2);
    for (k, v) in items {
        let (k, v) = (new_str(ctx, &[&k]) as u64, new_str(ctx, &[&v]) as u64);
        *rt_hash_entry(ctx, &mut *h, k, 1, 2).add(1) = v;
    }
    h as u64
}

unsafe fn uploads(ctx: &mut Ctx, files: &[Upload]) -> u64 {
    let list = rt_array_new(ctx, files.len(), 5);
    for (i, f) in files.iter().enumerate() {
        let path = f.path.to_string_lossy();
        let slots = [&f.field, &f.name, &f.kind].map(|s| new_str(ctx, &[s]) as u64);
        let slots = [slots[0], slots[1], slots[2], f.size as u64, new_str(ctx, &[&path]) as u64];
        (*list).data.add(i * 5).copy_from(slots.as_ptr(), 5);
    }
    (*list).len = files.len();
    list as u64
}

fn reason(status: i64) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Content Too Large",
        416 => "Range Not Satisfiable",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Status",
    }
}
/// `Wed, 23 Dec 2026 09:20:45 GMT`
fn date(seconds: u64) -> String {
    let iso = crate::natives::iso(seconds);
    let month = iso[5..7].parse::<usize>().unwrap_or(1) - 1;
    let day = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(seconds / 86400 % 7) as usize];
    let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{day}, {} {} {} {} GMT", &iso[8..10], names[month], &iso[..4], &iso[11..19])
}
fn send(stream: &mut TcpStream, status: i64, headers: &str, size: u64, keep: bool, body: Option<&mut dyn Read>) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut head = format!("HTTP/1.1 {status} {}\r\ndate: {}\r\n{headers}", reason(status), date(now));
    if status != 204 && status != 304 {
        head += &format!("content-length: {size}\r\n");
    }
    head += if keep { "\r\n" } else { "connection: close\r\n\r\n" };
    // Small answers go in one packet.
    let mut first = head.into_bytes();
    let Some(body) = body else { return stream.write_all(&first).is_ok() };
    let mut body = body.take(size);
    if size <= 16 * 1024 && body.read_to_end(&mut first).is_err() {
        return false;
    }
    stream.write_all(&first).is_ok() && std::io::copy(&mut body, stream).is_ok_and(|_| body.limit() == 0)
}
fn refuse(stream: &mut TcpStream, status: u16, keep: bool, head_only: bool) -> bool {
    let text = format!("{}\n", reason(status as i64));
    let mut body = text.as_bytes();
    let headers = "content-type: text/plain; charset=utf-8\r\n";
    send(stream, status as i64, headers, text.len() as u64, keep, if head_only { None } else { Some(&mut body) })
}

/// Runs the block of the program. Returns whether the connection stays open.
unsafe fn answer(ctx: &mut Ctx, job: Job, r: &Request, stream: &mut TcpStream) -> bool {
    let (path, query) = r.target.split_once('?').unwrap_or((&r.target, ""));
    let path = url_decode(path, false);
    let head_only = r.verb == "HEAD";
    let failed = |ctx: &mut Ctx, stream: &mut TcpStream, why: String| {
        ctx.buffers.clear();
        eprintln!("error: {} {path:?}: {why}", r.verb);
        refuse(stream, 500, r.keep, head_only) && r.keep
    };
    let kind = r.header("content-type").unwrap_or("");
    let body = String::from_utf8_lossy(&r.body);
    let content: &[u8] = if matches!(body, std::borrow::Cow::Owned(_)) { &r.body } else { &[] };
    let mut fields = r.form.fields.clone();
    if kind.starts_with("application/x-www-form-urlencoded") {
        fields.extend(pairs(&body));
    }
    let request = [
        new_str(ctx, &[&r.verb]) as u64,
        new_str(ctx, &[&path]) as u64,
        hash(ctx, pairs(query)),
        hash(ctx, r.headers.iter().cloned()),
        new_str(ctx, &[&body]) as u64,
        hash(ctx, fields.into_iter()),
        uploads(ctx, &r.form.files),
        new_str(ctx, &[&stream.peer_addr().map_or(String::new(), |a| remote_ip(a.ip(), r.header("x-forwarded-for").unwrap_or("")))]) as u64,
        new_bytes(ctx, &[content]) as u64,
    ];
    // status, headers, body, whether there is a file, file, cookies, content
    let mut out = [0u64; 7];
    if (job.handler)(ctx, job.env, request.as_ptr(), out.as_mut_ptr()) != 0 {
        let why = ctx.error.take().map_or(String::new(), |e| e.to_string());
        return failed(ctx, stream, why);
    }
    let status = out[0] as i64;
    if !(200..600).contains(&status) {
        return failed(ctx, stream, format!("{status} is not a valid status"));
    }
    let (mut headers, mut sniff) = (String::new(), true);
    let entries = &*(out[1] as *const Hash as *const Array);
    for i in 0..entries.len {
        let get = |slot| str_ref(*entries.data.add(i * 2 + slot) as *const usize);
        let (name, value) = (get(0), get(1));
        if !token(name) || value.contains(['\r', '\n', '\0']) {
            return failed(ctx, stream, format!("the header {name:?} has characters that are not allowed"));
        }
        if !["content-length", "connection", "transfer-encoding", "date"].contains(&name.to_ascii_lowercase().as_str()) {
            sniff &= !name.eq_ignore_ascii_case("x-content-type-options");
            headers += &format!("{name}: {value}\r\n");
        }
    }
    if sniff {
        headers += "x-content-type-options: nosniff\r\n";
    }
    let cookies = &*(out[5] as *const Array);
    for i in 0..cookies.len {
        let cookie = str_ref(*cookies.data.add(i) as *const usize);
        if cookie.contains(['\r', '\n', '\0']) {
            return failed(ctx, stream, "a cookie has characters that are not allowed".into());
        }
        headers += &format!("set-cookie: {cookie}\r\n");
    }
    let keep = r.keep && !stopping();
    let no_body = head_only || status == 204 || status == 304;
    if out[3] == 0 {
        let content = bytes_ref(out[6] as *const usize);
        let mut body = if content.is_empty() { str_ref(out[2] as *const usize).as_bytes() } else { content };
        let size = body.len() as u64;
        return send(stream, status, &headers, size, keep, if no_body { None } else { Some(&mut body) }) && keep;
    }
    let name = str_ref(out[4] as *const usize);
    let embedded = crate::embed::contents(name);
    let opened = match embedded {
        Some(data) => Ok((data.len() as u64, None)),
        None => std::fs::File::open(name).and_then(|f| Ok((f.metadata()?.len(), Some(f)))),
    };
    let (size, file) = match opened {
        Ok(f) => f,
        Err(e) => return failed(ctx, stream, format!("{name}: {e}")),
    };
    let (mut status, mut from, mut len) = (status, 0, size);
    if status == 200 {
        headers += "accept-ranges: bytes\r\n";
        // Only the version that it already has a part of. Without an etag nobody knows.
        let same = r.header("if-range").is_none_or(|v| !v.starts_with("W/") && headers.lines().any(|h| h.split_once(": ").is_some_and(|(n, tag)| n.eq_ignore_ascii_case("etag") && tag == v)));
        match r.header("range").filter(|_| r.verb == "GET" && same).map(|v| range(v, size)) {
            Some(Some(part)) if part.is_empty() => {
                headers += &format!("content-range: bytes */{size}\r\n");
                return send(stream, 416, &headers, 0, keep, None) && keep;
            }
            Some(Some(part)) => {
                headers += &format!("content-range: bytes {}-{}/{size}\r\n", part.start, part.end - 1);
                (status, from, len) = (206, part.start, part.end - part.start);
            }
            _ => {}
        }
    }
    let mut body: Box<dyn Read> = match (file, embedded) {
        (Some(mut f), _) => match std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(from)) {
            Ok(_) => Box::new(f),
            Err(e) => return failed(ctx, stream, format!("{name}: {e}")),
        },
        (None, data) => Box::new(&data.unwrap()[from as usize..]),
    };
    send(stream, status, &headers, len, keep, if no_body { None } else { Some(&mut *body) }) && keep
}
/// The part of a file that `bytes=0-99`, `bytes=100-` or `bytes=-100` asks for, which is empty
/// if the file does not have it. Several parts at once get the whole file, as what is not valid.
fn range(value: &str, size: u64) -> Option<std::ops::Range<u64>> {
    let (from, to) = value.strip_prefix("bytes=")?.trim().split_once('-')?;
    let number = |s: &str| s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().unwrap_or(u64::MAX));
    if from.is_empty() {
        let last = number(to).filter(|_| !to.is_empty())?;
        return Some(size - last.min(size)..size);
    }
    let from = number(from)?;
    let to = if to.is_empty() { u64::MAX } else { number(to)? };
    if to < from { None } else { Some(from.min(size)..to.saturating_add(1).min(size)) }
}

fn converse(stream: TcpStream, job: Job) {
    let ready = stream.set_nonblocking(false).is_ok()
        && stream.set_read_timeout(Some(TICK)).is_ok()
        && stream.set_write_timeout(Some(WRITE)).is_ok();
    let _ = stream.set_nodelay(true);
    let mut c = Connection { stream, data: vec![] };
    let mut ctx = Ctx::new();
    while ready && !stopped() {
        match c.request(job.limits) {
            Ok(r) => {
                if let Some((kind, text)) = crate::dev::answer(&r.target) {
                    let headers = format!("content-type: {kind}; charset=utf-8\r\ncache-control: no-store\r\n");
                    if send(&mut c.stream, 200, &headers, text.len() as u64, r.keep, Some(&mut text.as_bytes())) && r.keep {
                        continue;
                    }
                    break;
                }
                let start = ctx.mark();
                let keep = unsafe { answer(&mut ctx, job, &r, &mut c.stream) };
                ctx.reset(start);
                ctx.forget();
                if !keep {
                    break;
                }
            }
            Err(Stop::Refuse(status)) => {
                refuse(&mut c.stream, status, false, false);
                break;
            }
            Err(Stop::Close) => return,
        }
    }
    // Closing with unread data would discard the answer on its way.
    let _ = c.stream.shutdown(std::net::Shutdown::Write);
    let until = Instant::now() + Duration::from_secs(1);
    let mut rest = [0; 4096];
    while Instant::now() < until && !stopped() && matches!(c.stream.read(&mut rest), Ok(n) if n > 0) {}
}

/// Only returns after an error, Ctrl+C in the console, or SIGTERM, once every request has its answer.
#[no_mangle]
pub unsafe extern "C" fn rt_serve(
    ctx: &mut Ctx,
    port: i64,
    host: *const usize,
    max_body: i64,
    max_upload: i64,
    line: i64,
    handler: Handler,
    env: *const u64,
) -> i64 {
    let host = str_ref(host);
    let fail = |ctx: &mut Ctx, msg: String| Call::new(ctx, line).fail(msg);
    let Ok(number) = u16::try_from(port) else { return fail(ctx, format!("{port} is not a port")) };
    let (Ok(body), Ok(upload)) = (usize::try_from(max_body), usize::try_from(max_upload)) else {
        return fail(ctx, "max_body and max_upload cannot be negative".into());
    };
    let listener = match crate::dev::listen(host, number).and_then(|l| l.set_nonblocking(true).map(|_| l)) {
        Ok(l) => l,
        Err(e) => return fail(ctx, format!("cannot listen on {host}:{port}: {e}")),
    };
    // Otherwise a client that leaves early ends the program.
    libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    let port = listener.local_addr().map_or(number, |a| a.port());
    let name = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
    println!("Listening on http://{name}:{port}");
    let _ = std::io::stdout().flush();
    let open = AtomicUsize::new(0);
    let job = Job { handler, env, limits: Limits { body, upload } };
    std::thread::scope(|scope| {
        while !stopped() {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if open.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                        refuse(&mut stream, 503, false, false);
                        open.fetch_sub(1, Ordering::Relaxed);
                        continue;
                    }
                    let open = &open;
                    let started = std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn_scoped(scope, move || {
                        converse(stream, job);
                        open.fetch_sub(1, Ordering::Relaxed);
                    });
                    if started.is_err() {
                        open.fetch_sub(1, Ordering::Relaxed);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    // Here nobody is left waiting to come in.
                    if stopping() {
                        break;
                    }
                    let mut wait = libc::pollfd { fd: listener.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                    libc::poll(&mut wait, 1, TICK.as_millis() as i32);
                }
                // For example too many open files: others will close soon.
                Err(_) => std::thread::sleep(TICK),
            }
        }
    });
    if stopped() { fail(ctx, "interrupted".into()) } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heads() {
        let status = |s: &str| parse_head(&s.replace('\n', "\r\n")).err();
        assert_eq!(status("GET / HTTP/1.1\nHost: a"), None);
        assert_eq!(status("GET / HTTP/1.0"), None);
        assert_eq!(status("GET / HTTP/1.1"), Some(400));
        assert_eq!(status("GET / HTTP/2.0"), Some(505));
        assert_eq!(status("GET  / HTTP/1.1\nHost: a"), Some(400));
        assert_eq!(status("GET http://a/ HTTP/1.1\nHost: a"), Some(400));
        assert_eq!(status("GET / HTTP/1.1\nHost: a\nHost: b"), Some(400));
        assert_eq!(status("GET / HTTP/1.1\nHost : a"), Some(400));
        assert_eq!(status("GET / HTTP/1.1\nHost: a\n folded: b"), Some(400));
        assert_eq!(status("POST / HTTP/1.1\nHost: a\nContent-Length: 1\nContent-Length: 2"), Some(400));
        assert_eq!(status("POST / HTTP/1.1\nHost: a\nTransfer-Encoding: chunked"), Some(501));
    }
    #[test]
    fn remote_ips() {
        let ip = |peer: &str, forwarded| remote_ip(peer.parse().unwrap(), forwarded);
        assert_eq!(ip("8.8.8.8", ""), "8.8.8.8");
        assert_eq!(ip("8.8.8.8", "1.1.1.1"), "8.8.8.8");
        assert_eq!(ip("127.0.0.1", "1.1.1.1"), "1.1.1.1");
        assert_eq!(ip("::ffff:127.0.0.1", "6.6.6.6, 1.1.1.1, 10.0.0.2"), "1.1.1.1");
        assert_eq!(ip("::1", "x, 2001:db8::1"), "2001:db8::1");
        assert_eq!(ip("127.0.0.1", "192.168.1.5, 10.0.0.2"), "192.168.1.5");
        assert_eq!(ip("127.0.0.1", "unknown"), "127.0.0.1");
    }
    #[test]
    fn dates() {
        assert_eq!(date(1_798_017_645), "Wed, 23 Dec 2026 09:20:45 GMT");
    }
}
