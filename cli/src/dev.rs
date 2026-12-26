//! `lume dev`: runs the program again when its files change. The ports are of this process, so
//! requests wait for the new version, and when there is none they get the error.
use lume_runtime::dev::{libc, send, PATH, SCRIPT};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const TICK: Duration = Duration::from_millis(100);
/// How long an old version has to finish its requests.
const FINISH: Duration = Duration::from_secs(3);
/// After this long without asking for more, a version already has all its ports.
const SETTLED: Duration = Duration::from_secs(1);
/// The end of what the program wrote, for the page with the error.
const KEPT: usize = 16 * 1024;

pub const SOCKET: &str = "LUME_DEV_SOCKET";
/// The version, which `web` looks at to add the script to its pages.
pub const VERSION: &str = "LUME_DEV";

type Files = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

struct Running {
    child: Child,
    parent: UnixStream,
    /// What it has asked and is not a whole line yet.
    asked: Vec<u8>,
    said: Arc<Mutex<Vec<u8>>>,
    reader: std::thread::JoinHandle<()>,
    /// The ports of this version, and when it asked for the last one.
    open: BTreeSet<String>,
    since: Instant,
}

pub fn run(args: &[&str]) -> Result<(), String> {
    let place = args.first().filter(|a| a.ends_with(".lume")).and_then(|f| Path::new(f).parent()).unwrap_or(Path::new("")).to_path_buf();
    let place = Path::new(".").join(place).canonicalize().map_err(|e| e.to_string())?;
    let secret = lume_runtime::dev::secret()?;
    // Of this moment, so that a page of another `lume dev` also sees that it is old.
    let mut version = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut ports: BTreeMap<String, TcpListener> = BTreeMap::new();
    let mut used = BTreeSet::new();
    loop {
        version += 1;
        let mut seen = files(&place, &used);
        let mut now = start(args, version, &secret).map_err(|e| e.to_string())?;
        let mut ended = None;
        let mut looked = Instant::now();
        loop {
            match &ended {
                None => {
                    listen(&mut now, &mut ports, &mut used, &mut seen);
                    if !now.open.is_empty() && now.since.elapsed() > SETTLED {
                        ports.retain(|address, _| now.open.contains(address));
                    }
                    if let Some(status) = now.child.try_wait().map_err(|e| e.to_string())? {
                        while listen(&mut now, &mut ports, &mut used, &mut seen) {}
                        // Something that it started can still have its output open.
                        let until = Instant::now() + TICK;
                        while !now.reader.is_finished() && Instant::now() < until {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        println!("{}, waiting for changes", if status.success() { "The program ended" } else { "It does not work" });
                        let said = String::from_utf8_lossy(&now.said.lock().unwrap()).into_owned();
                        ended = Some(page(&said, status.success(), version));
                    }
                }
                Some(page) => explain(&ports, page, version),
            }
            if looked.elapsed() < TICK {
                continue;
            }
            let mut after = files(&place, &used);
            looked = Instant::now();
            let Some(first) = changed(&seen, &after) else { continue };
            println!("{} changed", first.strip_prefix(std::env::current_dir().unwrap_or_default()).unwrap_or(&first).display());
            // An editor or git can still be writing.
            loop {
                std::thread::sleep(Duration::from_millis(50));
                let last = files(&place, &used);
                if last == after {
                    break;
                }
                after = last;
            }
            break;
        }
        if ended.is_none() {
            stop(&mut now.child);
        }
    }
}

fn start(args: &[&str], version: u128, secret: &str) -> std::io::Result<Running> {
    let (parent, theirs) = UnixStream::pair()?;
    let fd = theirs.as_raw_fd();
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("run").args(args).env(SOCKET, fd.to_string()).env(VERSION, version.to_string()).env("LUME_DEV_SECRET", secret).stderr(Stdio::piped());
    unsafe {
        command.pre_exec(move || if libc::fcntl(fd, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    let mut child = command.spawn()?;
    let mut errors = child.stderr.take().unwrap();
    let said = Arc::new(Mutex::new(vec![]));
    let keep = said.clone();
    let reader = std::thread::spawn(move || {
        let mut part = [0; 4096];
        while let Ok(n @ 1..) = errors.read(&mut part) {
            let _ = std::io::stderr().write_all(&part[..n]);
            let mut keep = keep.lock().unwrap();
            keep.extend(&part[..n]);
            let extra = keep.len().saturating_sub(KEPT);
            keep.drain(..extra);
        }
    });
    Ok(Running { child, parent, asked: vec![], said, reader, open: BTreeSet::new(), since: Instant::now() })
}
fn stop(child: &mut Child) {
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let until = Instant::now() + FINISH;
    while Instant::now() < until {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Waits a moment for what the program asks, and says whether there was something.
fn listen(now: &mut Running, ports: &mut BTreeMap<String, TcpListener>, used: &mut BTreeSet<PathBuf>, seen: &mut Files) -> bool {
    if !ready(&[now.parent.as_raw_fd()]) {
        return false;
    }
    let mut part = [0; 4096];
    match now.parent.read(&mut part) {
        Ok(n @ 1..) => now.asked.extend(&part[..n]),
        // It has closed, so it is about to end.
        _ => {
            std::thread::sleep(Duration::from_millis(5));
            return false;
        }
    }
    while let Some(end) = now.asked.iter().position(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(&now.asked.drain(..=end).collect::<Vec<_>>()).trim_end().to_string();
        if let Some(path) = line.strip_prefix("watch ") {
            let path = Path::new(path).canonicalize().unwrap_or(path.into());
            if used.insert(path.clone()) {
                in_use(&path, seen);
            }
        } else if let Some(address) = line.strip_prefix("listen ") {
            let (port, host) = address.split_once(' ').unwrap_or((address, ""));
            // Another host of the same port could not open next to the one of before.
            ports.retain(|old, _| old == address || now.open.contains(old) || old.split(' ').next() != Some(port));
            (now.since, _) = (Instant::now(), now.open.insert(address.into()));
            let open = match ports.get(address) {
                Some(l) => Ok(l),
                None => TcpListener::bind((host, port.parse().unwrap_or(0))).map(|l| &*ports.entry(address.into()).or_insert(l)),
            };
            let _ = match open {
                Ok(l) => send(&now.parent, l.as_raw_fd()),
                Err(e) => {
                    let why = e.to_string();
                    let why = &why.as_bytes()[..why.len().min(255)];
                    now.parent.write_all(&[&[0, why.len() as u8], why].concat())
                }
            };
        }
    }
    true
}
fn ready(fds: &[RawFd]) -> bool {
    let mut wait: Vec<_> = fds.iter().map(|fd| libc::pollfd { fd: *fd, events: libc::POLLIN, revents: 0 }).collect();
    unsafe { libc::poll(wait.as_mut_ptr(), wait.len() as _, TICK.as_millis() as i32) > 0 }
}

/// Answers with the error to those who arrive when there is no program.
fn explain(ports: &BTreeMap<String, TcpListener>, page: &str, version: u128) {
    if !ready(&ports.values().map(|l| l.as_raw_fd()).collect::<Vec<_>>()) {
        return;
    }
    for port in ports.values() {
        // Another one may have taken the visitor.
        let _ = port.set_nonblocking(true);
        if let Ok((stream, _)) = port.accept() {
            let page = page.to_string();
            std::thread::spawn(move || reply(stream, &page, version));
        }
    }
}
fn reply(mut stream: TcpStream, page: &str, version: u128) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let (mut head, mut part) = (vec![], [0; 4096]);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 64 * 1024 {
        match stream.read(&mut part)? {
            0 => return Ok(()),
            n => head.extend(&part[..n]),
        }
    }
    let head = String::from_utf8_lossy(&head);
    let target = head.split(' ').nth(1).unwrap_or("").split('?').next().unwrap_or("");
    let version = version.to_string();
    let (status, kind, body) = match target.strip_prefix(PATH) {
        Some("") => ("200 OK", "text/plain", version.as_str()),
        Some(".js") => ("200 OK", "text/javascript", SCRIPT),
        _ => ("500 Internal Server Error", "text/html", page),
    };
    write!(stream, "HTTP/1.1 {status}\r\ncontent-type: {kind}; charset=utf-8\r\ncache-control: no-store\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len())?;
    if !head.starts_with("HEAD ") {
        stream.write_all(body.as_bytes())?;
    }
    // Closing with unread data, as that of a form, would discard the answer on its way.
    stream.shutdown(std::net::Shutdown::Write)?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    while !matches!(stream.read(&mut part), Ok(0) | Err(_)) {}
    Ok(())
}
fn page(said: &str, fine: bool, version: u128) -> String {
    let title = if fine { "The program ended" } else { "The program does not work" };
    let said = said.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>{title}</title>
<style>body {{ font: 16px system-ui; max-width: 60rem; margin: 3rem auto; padding: 0 1rem; color: #222; background: #fff }} pre {{ font-size: 15px; line-height: 1.5; padding: 1rem; background: #fdf0ef; border-left: 4px solid #c0392b; white-space: pre-wrap; overflow-wrap: anywhere }}</style>
<h1>{title}</h1><pre>{said}</pre><p>This page reloads on its own when a file changes.</p><script src="{PATH}.js?{version}"></script></html>
"#
    )
}

/// The code of the project, where a new file can be what was missing, and what the program uses.
fn files(place: &Path, used: &BTreeSet<PathBuf>) -> Files {
    let mut out = Files::new();
    let code = |p: &Path| p.extension().is_some_and(|e| e == "lume" || e == "elume") || p.ends_with("lume.toml");
    if let Some(dir) = place.ancestors().find(|d| d.join("lume.toml").is_file()) {
        all(dir, &code, &mut out);
    }
    used.iter().for_each(|p| in_use(p, &mut out));
    out
}
/// A file, or a folder with all that it has. It can be missing, and an empty one is not.
fn in_use(path: &Path, out: &mut Files) {
    if path.is_dir() {
        out.insert(path.into(), (None, 0));
    }
    all(path, &|_| true, out);
}
fn all(dir: &Path, wanted: &dyn Fn(&Path) -> bool, out: &mut Files) {
    let add = |path: PathBuf, out: &mut Files| {
        if let Ok(m) = path.metadata() {
            out.insert(path, (m.modified().ok(), m.len()));
        }
    };
    if dir.is_file() {
        return add(dir.into(), out);
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if entry.file_name().to_string_lossy().starts_with('.') {
        } else if kind.is_dir() {
            all(&path, wanted, out);
        } else if wanted(&path) {
            add(path, out);
        }
    }
}
fn changed(before: &Files, after: &Files) -> Option<PathBuf> {
    let other = |a: &Files, b: &Files| a.iter().find(|(p, m)| b.get(*p) != Some(m)).map(|(p, _)| p.clone());
    other(after, before).or_else(|| other(before, after))
}
