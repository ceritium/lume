//! An HTTP/1.1 client. Connections stay open for a while, for the next requests.
//!
//! It has a crate of its own because TLS makes programs larger, and the linker only
//! leaves it out when no object of the runtime shares code with it.
use lume_runtime::tasks::waiting;
use lume_runtime::{stopped, token, MAX_HEAD, TICK};
use rustls::pki_types::{pem::PemObject, CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Seek, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub mod net;

struct Url {
    secure: bool,
    /// Without the brackets of an IPv6 address.
    host: String,
    port: u16,
    /// What goes in the header `host`.
    authority: String,
    target: String,
}
fn parse(url: &str) -> Result<Url, String> {
    let bad = |why: &str| Err(format!("this URL {why}"));
    if url.bytes().any(|b| b <= b' ' || b == 127) {
        return bad("has spaces or control characters: use url_encode in its parts");
    }
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let secure = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return bad("does not start with http:// or https://"),
    };
    let rest = rest.split('#').next().unwrap_or("");
    let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    if authority.contains('@') {
        return bad("has a password: send it in the header authorization");
    }
    let (host, port) = match authority.strip_prefix('[').and_then(|a| a.split_once(']')) {
        Some((host, port)) => (host, port),
        None => authority.split_at(authority.find(':').unwrap_or(authority.len())),
    };
    let known = |b: u8| b.is_ascii_alphanumeric() || b"-._:".contains(&b);
    if host.is_empty() || !host.bytes().all(known) {
        return bad("has a host that is not valid");
    }
    let port = match port.strip_prefix(':') {
        None if port.is_empty() => Some(if secure { 443 } else { 80 }),
        Some(n) if n.bytes().all(|b| b.is_ascii_digit()) => n.parse().ok(),
        _ => None,
    };
    let Some(port) = port else { return bad("has a port that is not valid") };
    let mut target = String::from(if path.starts_with('/') { "" } else { "/" });
    for c in path.chars() {
        if c.is_ascii() {
            target.push(c);
        } else {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| target += &format!("%{b:02X}"));
        }
    }
    Ok(Url { secure, host: host.into(), port, authority: authority.into(), target })
}

/// A connection that gives up at the deadline and with Ctrl+C.
struct Wire {
    stream: TcpStream,
    until: Instant,
    /// With it, the deadline moves each time that something goes or arrives.
    pause: Option<Duration>,
}
impl Wire {
    fn wait<T>(&mut self, mut f: impl FnMut(&mut TcpStream) -> std::io::Result<T>) -> std::io::Result<T> {
        loop {
            if stopped() {
                return Err(Error::other("interrupted"));
            }
            if Instant::now() >= self.until {
                return Err(ErrorKind::TimedOut.into());
            }
            match f(&mut self.stream) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                r => {
                    let later = self.pause.filter(|_| r.is_ok()).and_then(|p| Instant::now().checked_add(p));
                    self.until = later.unwrap_or(self.until);
                    return r;
                }
            }
        }
    }
}
impl Read for Wire {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.wait(|s| s.read(out))
    }
}
impl Write for Wire {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.wait(|s| s.write(data))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
enum Stream {
    Plain(Wire),
    Secure(Box<StreamOwned<ClientConnection, Wire>>),
}
impl Stream {
    fn wire(&mut self) -> &mut Wire {
        match self {
            Stream::Plain(w) => w,
            Stream::Secure(s) => &mut s.sock,
        }
    }
    /// Agrees on the keys of TLS and checks the certificate, before any data.
    fn shake(&mut self) -> std::io::Result<()> {
        if let Stream::Secure(s) = self {
            while s.conn.is_handshaking() {
                s.conn.complete_io(&mut s.sock)?;
            }
        }
        Ok(())
    }
    /// Says that nothing else will be sent, and waits until the server closes too. If
    /// something that it sent was not read, Linux drops what it still has to receive.
    fn bye(&mut self) {
        if let Stream::Secure(s) = self {
            s.conn.send_close_notify();
            let _ = s.conn.complete_io(&mut s.sock);
            let _ = s.sock.stream.shutdown(std::net::Shutdown::Write);
            while s.sock.read(&mut [0; 4096]).is_ok_and(|n| n > 0) {}
        }
    }
    /// Whether the server has not closed it, nor sent what nobody asked for.
    fn quiet(&mut self) -> bool {
        if let Stream::Secure(s) = self {
            if !s.conn.process_new_packets().is_ok_and(|s| s.plaintext_bytes_to_read() == 0 && !s.peer_has_closed()) {
                return false;
            }
        }
        let tcp = &self.wire().stream;
        let nothing = tcp.set_nonblocking(true).is_ok() && tcp.peek(&mut [0]).is_err_and(|e| e.kind() == ErrorKind::WouldBlock);
        tcp.set_nonblocking(false).is_ok() && nothing
    }
}
impl Read for Stream {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(out),
            Stream::Secure(s) => s.read(out),
        }
    }
}
impl Write for Stream {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.write(data),
            Stream::Secure(s) => s.write(data),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush(),
            Stream::Secure(s) => s.flush(),
        }
    }
}

/// Connections that wait for another request, with the newest at the end.
static IDLE: Mutex<Vec<Idle>> = Mutex::new(vec![]);
struct Idle {
    to: (bool, String, u16),
    since: Instant,
    stream: Stream,
}
/// Less than what servers wait, which is usually from 5 seconds up.
const MAX_IDLE: Duration = Duration::from_secs(4);
const MAX_IDLE_CONNECTIONS: usize = 64;

fn idle() -> std::sync::MutexGuard<'static, Vec<Idle>> {
    let mut all = IDLE.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|c| c.since.elapsed() < MAX_IDLE);
    all
}
fn reuse(url: &Url, until: Instant) -> Option<Stream> {
    loop {
        let mut stream = {
            let mut all = idle();
            let at = all.iter().rposition(|c| c.to.0 == url.secure && c.to.1 == url.host && c.to.2 == url.port)?;
            all.remove(at).stream
        };
        if stream.quiet() {
            stream.wire().until = until;
            return Some(stream);
        }
    }
}
fn give_back(url: &Url, mut stream: Stream) {
    if stream.quiet() {
        let mut all = idle();
        if all.len() < MAX_IDLE_CONNECTIONS {
            all.push(Idle { to: (url.secure, url.host.clone(), url.port), since: Instant::now(), stream });
        }
    }
}

/// The authorities that the machine trusts.
fn trusted() -> Result<Arc<ClientConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    let load = || {
        let file = std::env::var("SSL_CERT_FILE").ok().filter(|f| !f.is_empty()).or_else(|| {
            let known = [
                "/etc/ssl/certs/ca-certificates.crt", // Debian, Arch, Alpine, NixOS
                "/etc/pki/tls/certs/ca-bundle.crt",   // Fedora
                "/etc/ssl/ca-bundle.pem",             // openSUSE
                "/etc/ssl/cert.pem",                  // macOS
            ];
            known.into_iter().find(|f| std::path::Path::new(f).exists()).map(String::from)
        });
        let file = file.ok_or("this machine has no certificates: install ca-certificates or set SSL_CERT_FILE")?;
        let found = CertificateDer::pem_file_iter(&file).map_err(|e| format!("{file}: {e}"))?;
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(found.filter_map(Result::ok));
        if roots.is_empty() {
            return Err(format!("{file} has no certificates"));
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions();
        Ok(Arc::new(config.map_err(|e| e.to_string())?.with_root_certificates(roots).with_no_client_auth()))
    };
    CONFIG.get_or_init(load).clone()
}

fn dial(host: &str, port: u16, secure: bool, until: Instant) -> Result<Stream, String> {
    let config = if secure { Some(trusted()?) } else { None };
    let mut last = "the host has no address".to_string();
    for address in (host, port).to_socket_addrs().map_err(|e| e.to_string())? {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(why(ErrorKind::TimedOut.into()));
        }
        let stream = match TcpStream::connect_timeout(&address, left) {
            Ok(s) => s,
            Err(e) => {
                last = why(e);
                continue;
            }
        };
        let ready = stream.set_read_timeout(Some(TICK)).and_then(|_| stream.set_write_timeout(Some(TICK)));
        ready.and_then(|_| stream.set_nodelay(true)).map_err(why)?;
        let wire = Wire { stream, until, pause: None };
        let Some(config) = config else { return Ok(Stream::Plain(wire)) };
        let name = ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
        let tls = ClientConnection::new(config, name).map_err(|e| e.to_string())?;
        return Ok(Stream::Secure(Box::new(StreamOwned::new(tls, wire))));
    }
    Err(last)
}
fn why(e: Error) -> String {
    match e.kind() {
        ErrorKind::TimedOut => "it took too long".into(),
        ErrorKind::UnexpectedEof => "the connection closed before the end".into(),
        ErrorKind::ConnectionRefused => "connection refused".into(),
        _ => e.to_string(),
    }
}
fn invalid(what: &str) -> Error {
    Error::new(ErrorKind::InvalidData, format!("the response has {what} that is not valid"))
}

/// A line without its end. `left` is how much the lines can take together.
fn line(from: &mut impl BufRead, left: &mut usize) -> std::io::Result<String> {
    let mut line = vec![];
    from.take(*left as u64).read_until(b'\n', &mut line)?;
    if line.pop() != Some(b'\n') {
        return Err(if line.len() + 1 >= *left { invalid("a head") } else { ErrorKind::UnexpectedEof.into() });
    }
    *left -= line.len() + 1;
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(String::from_utf8_lossy(&line).into_owned())
}
struct Head {
    status: u16,
    /// Whether the connection can take another request after the body.
    keep: bool,
    headers: Vec<(String, String)>,
}
fn head(from: &mut impl BufRead) -> std::io::Result<Head> {
    let mut left = MAX_HEAD;
    let first = line(from, &mut left)?;
    let mut parts = first.splitn(3, ' ');
    let version = parts.next().unwrap_or("").to_string();
    let status = parts.next().filter(|s| s.len() == 3).and_then(|s| s.parse().ok());
    let status = status.filter(|s| ["HTTP/1.1", "HTTP/1.0"].contains(&version.as_str()) && (100..600).contains(s)).ok_or_else(|| invalid("a first line"))?;
    let mut headers: Vec<(String, String)> = vec![];
    loop {
        let line = line(from, &mut left)?;
        if line.is_empty() {
            let header = |name| headers.iter().find(|h| h.0 == name).map(|h| h.1.to_ascii_lowercase());
            let close = header("connection").is_some_and(|c| c.split(',').any(|c| c.trim() == "close"));
            // With only one of them, the end of the body is clear.
            let clear = header("transfer-encoding").is_some() != header("content-length").is_some() || status == 204 || status == 304;
            return Ok(Head { status, keep: version == "HTTP/1.1" && !close && clear, headers });
        }
        let (name, value) = line.split_once(':').filter(|(n, _)| token(n)).ok_or_else(|| invalid("a header"))?;
        let (name, value) = (name.to_ascii_lowercase(), value.trim_matches([' ', '\t']));
        match headers.iter_mut().find(|h| h.0 == name && name != "set-cookie") {
            Some(h) => h.1 += &format!(", {value}"),
            None => headers.push((name, value.into())),
        }
    }
}
fn copy(from: &mut impl BufRead, size: u64, to: &mut dyn Write) -> std::io::Result<()> {
    if std::io::copy(&mut from.take(size), to)? < size {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}
fn body(from: &mut impl BufRead, head: &Head, to: &mut dyn Write) -> std::io::Result<()> {
    let header = |name| head.headers.iter().find(|h| h.0 == name).map(|h| h.1.as_str());
    match (header("transfer-encoding"), header("content-length")) {
        (Some(e), _) if e.eq_ignore_ascii_case("chunked") => loop {
            let first = line(from, &mut 1024)?;
            let size = first.split(';').next().unwrap_or("").trim_end();
            let digits = !size.is_empty() && size.bytes().all(|b| b.is_ascii_hexdigit());
            let size = u64::from_str_radix(size, 16).ok().filter(|_| digits).ok_or_else(|| invalid("a chunk"))?;
            if size == 0 {
                let mut left = MAX_HEAD;
                while !line(from, &mut left)?.is_empty() {}
                return Ok(());
            }
            copy(from, size, to)?;
            if !line(from, &mut 2)?.is_empty() {
                return Err(invalid("a chunk"));
            }
        },
        (Some(_), _) => Err(invalid("a transfer-encoding")),
        (None, Some(n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            copy(from, n.parse().map_err(|_| invalid("a content-length"))?, to)
        }
        (None, Some(_)) => Err(invalid("a content-length")),
        (None, None) => std::io::copy(from, to).map(|_| ()),
    }
}

/// Gives up when a body is larger than what the program wants.
struct Limited<'a> {
    to: &'a mut dyn Write,
    left: u64,
    max: u64,
}
impl Write for Limited<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if data.len() as u64 > self.left {
            return Err(Error::other(format!("the response is larger than {} bytes", self.max)));
        }
        let n = self.to.write(data)?;
        self.left -= n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

/// Writes next to the file and moves it at the end, so that it is never half done.
fn save(from: &mut impl BufRead, head: &Head, path: &str, max: u64) -> std::io::Result<()> {
    let part = format!("{path}.part");
    let done = std::fs::File::create(&part)
        .and_then(|mut f| body(from, head, &mut Limited { to: &mut f, left: max, max }))
        .and_then(|_| std::fs::rename(&part, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

struct Request<'a> {
    verb: &'a str,
    url: &'a str,
    data: &'a [u8],
    /// A file to send instead of `data`, if it is not empty.
    upload: &'a str,
    /// Names and values.
    headers: &'a [&'a str],
    timeout: f64,
    /// Where the body of the response goes, unless it is empty.
    path: &'a str,
    /// The largest body, in bytes. Any if it is negative.
    max: i64,
}

/// The status, the body and the file of the response, and then its headers. And the body
/// again as it is, when it is not text.
fn request(r: Request) -> Result<(Vec<String>, Vec<u8>), String> {
    let Request { verb, url, data, upload, headers, timeout, path, max } = r;
    let max = u64::try_from(max).unwrap_or(u64::MAX);
    let url = parse(url)?;
    if !token(verb) {
        return Err(format!("{verb:?} is not a verb of HTTP"));
    }
    let until = Duration::try_from_secs_f64(timeout).ok().and_then(|d| Instant::now().checked_add(d));
    let until = until.ok_or("this timeout is not valid")?;
    let mut text = format!("{verb} {} HTTP/1.1\r\n", url.target);
    let mut given = vec![];
    for pair in headers.chunks(2) {
        let (name, value) = (pair[0].to_ascii_lowercase(), pair[1]);
        if !token(&name) || value.contains(['\r', '\n', '\0']) {
            return Err(format!("the header {name:?} has characters that are not allowed"));
        }
        if !["content-length", "connection", "transfer-encoding"].contains(&name.as_str()) {
            text += &format!("{name}: {value}\r\n");
        }
        given.push(name);
    }
    // Who asks for a format wants it as it is, and so does a file.
    let unpack = path.is_empty() && !given.iter().any(|g| g == "accept-encoding" || g == "range");
    for (name, value) in [("host", url.authority.as_str()), ("accept", "*/*"), ("user-agent", "lume")] {
        if !given.iter().any(|g| g == name) {
            text += &format!("{name}: {value}\r\n");
        }
    }
    if unpack {
        text += "accept-encoding: gzip\r\n";
    }
    let unreadable = |e: Error| match e.kind() {
        ErrorKind::NotFound => format!("{upload}: not found"),
        _ => format!("{upload}: {e}"),
    };
    let mut sending = if upload.is_empty() { None } else { Some(std::fs::File::open(upload).map_err(unreadable)?) };
    let size = match &sending {
        Some(file) => file.metadata().map_err(unreadable)?.len(),
        None => data.len() as u64,
    };
    if size > 0 || ["POST", "PUT", "PATCH"].contains(&verb) {
        text += &format!("content-length: {size}\r\n");
    }
    text += "\r\n";
    let first = [text.as_bytes(), data].concat();
    // Without the path, which can have secrets.
    let place = |e: String| format!("{}: {e}", url.authority);
    // The server may close it at the same moment, and only these can be sent twice.
    let repeatable = ["GET", "HEAD", "PUT", "DELETE", "OPTIONS"].contains(&verb);
    let mut old = if repeatable { reuse(&url, until) } else { None };
    let (mut head, mut memory, file) = loop {
        let again = old.is_some();
        let mut stream = match old.take() {
            Some(s) => s,
            None => dial(&url.host, url.port, url.secure, until).map_err(place)?,
        };
        let mut send = || {
            stream.write_all(&first)?;
            if let Some(file) = &mut sending {
                file.rewind()?;
                if std::io::copy(&mut file.take(size), &mut stream)? < size {
                    return Err(Error::other(format!("{upload} changed while it was being sent")));
                }
            }
            stream.flush()
        };
        let sent = send();
        let mut from = BufReader::new(stream);
        if again && !stopped() && Instant::now() < until && from.fill_buf().map_or(true, |b| b.is_empty()) {
            continue;
        }
        let mut receive = || {
            let head = loop {
                let head = head(&mut from)?;
                if head.status >= 200 {
                    break head;
                }
            };
            let (mut memory, mut file) = (vec![], "");
            if verb != "HEAD" && head.status != 204 && head.status != 304 {
                if !path.is_empty() && head.status < 300 {
                    save(&mut from, &head, path, max)?;
                    file = path;
                } else {
                    body(&mut from, &head, &mut Limited { to: &mut memory, left: max, max })?;
                }
            }
            Ok((head, memory, file))
        };
        let received = receive();
        if received.as_ref().is_ok_and(|r| r.0.keep) && sent.is_ok() && from.buffer().is_empty() {
            give_back(&url, from.into_inner());
        }
        // A server can answer and close before it reads everything.
        break received.map_err(|e| place(why(sent.err().unwrap_or(e))))?;
    };
    let packed = |h: &(String, String)| h.0 == "content-encoding" && ["gzip", "x-gzip"].contains(&h.1.to_ascii_lowercase().as_str());
    if unpack && !memory.is_empty() && head.headers.iter().any(packed) {
        let most = usize::try_from(max).unwrap_or(usize::MAX);
        memory = lume_runtime::deflate::gunzip(&memory, most).map_err(|e| place(e.into()))?;
        head.headers.retain(|h| h.0 != "content-encoding" && h.0 != "content-length");
    }
    let (text, content) = match String::from_utf8(memory) {
        Ok(text) => (text, vec![]),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), e.into_bytes()),
    };
    let mut parts = vec![head.status.to_string(), text, file.into()];
    parts.extend(head.headers.into_iter().flat_map(|(name, value)| [name, value]));
    Ok((parts, content))
}

lume_runtime::natives! {
    rt_n_http_request(c) {
        let headers = c.strs(3);
        let request = waiting(|| request(Request {
            verb: c.str(0), url: c.str(1), data: c.bytes(2), headers: &headers, timeout: f64::from_bits(c.int(4) as u64),
            path: c.str(5), upload: c.str(6), max: c.int(7),
        }));
        match request {
            Ok((parts, content)) => {
                c.ret_strs(parts.iter().map(|s| s.as_str()));
                let content = c.new_bytes(&content);
                c.set(1, content)
            }
            Err(e) => c.fail(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        let good = |s: &str| parse(s).map(|u| (u.secure, u.host, u.port, u.target)).unwrap();
        assert_eq!(good("https://a.com"), (true, "a.com".into(), 443, "/".into()));
        assert_eq!(good("HTTP://a.com:81?q=ñ#x"), (false, "a.com".into(), 81, "/?q=%C3%B1".into()));
        assert_eq!(good("http://[::1]:3000/a/b?c=/@"), (false, "::1".into(), 3000, "/a/b?c=/@".into()));
        for bad in ["a.com", "ftp://a.com", "http://", "http://a b/", "http://a/\r\nx: y", "http://u:p@a.com/", "http://a:99999/", "http://a:+1/", "http://a:/"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn bodies() {
        let read = |s: &str| {
            let mut from = s.as_bytes();
            let head = head(&mut from).map_err(why)?;
            let mut out = vec![];
            body(&mut from, &head, &mut out).map_err(why)?;
            Ok::<_, String>(String::from_utf8(out).unwrap())
        };
        assert_eq!(read("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nabc").unwrap(), "ab");
        assert_eq!(read("HTTP/1.0 200\n\nabc").unwrap(), "abc");
        assert_eq!(read("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=y\r\nabc\r\nA\r\n0123456789\r\n0\r\nt: 1\r\n\r\n").unwrap(), "abc0123456789");
        for bad in [
            "",
            "HTTP/2 200 OK\r\n\r\n",
            "HTTP/1.1 20 OK\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabc",
            "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nabc",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabcd\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\n\r\n",
        ] {
            assert!(read(bad).is_err(), "{bad:?}");
        }
    }
}
