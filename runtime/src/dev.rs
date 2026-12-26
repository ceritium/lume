//! The part of `lume dev` that is in the program: `lume dev` keeps the ports open from one
//! version of the program to the next, and pages ask here whether there is a new one.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, OnceLock};
pub use libc;

struct Dev {
    parent: Mutex<UnixStream>,
    version: String,
}
static DEV: OnceLock<Dev> = OnceLock::new();

/// Where pages ask for the version, and for the script that does it with `.js`.
pub const PATH: &str = "/lume-dev";
/// The page gives its version in the address of the script. Hidden pages do not ask.
pub const SCRIPT: &str = r#"(() => {
  const mine = new URL(document.currentScript.src).search.slice(1)
  const ask = async () => {
    if (!document.hidden) {
      try {
        const answer = await fetch("/lume-dev", { cache: "no-store" })
        if (answer.ok && (await answer.text()) !== mine) return location.reload()
      } catch {}
    }
    setTimeout(ask, 400)
  }
  setTimeout(ask, 400)
})()
"#;

/// `fd` is the socket that `lume dev` left open. The program ends with it.
pub fn join(fd: RawFd, version: String) {
    let parent = unsafe {
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        UnixStream::from_raw_fd(fd)
    };
    let _ = DEV.set(Dev { parent: Mutex::new(parent), version });
    // macOS only says that the other side closed to those who wait to read.
    std::thread::spawn(move || loop {
        let mut wait = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let peek = libc::MSG_PEEK | libc::MSG_DONTWAIT;
        if unsafe { libc::poll(&mut wait, 1, -1) > 0 && libc::recv(fd, [0u8].as_mut_ptr().cast(), 1, peek) == 0 } {
            std::process::exit(0);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    });
}
/// Signs the cookies of all the versions, so that sessions go on.
pub fn secret() -> Result<String, String> {
    crate::crypto::random::<32>().map(|b| crate::crypto::hex(&b))
}
/// A file, or a folder whose files the program uses.
pub fn watch(path: &str) {
    if let Some(dev) = DEV.get() {
        let _ = writeln!(dev.parent.lock().unwrap(), "watch {path}");
    }
}
pub(crate) fn listen(host: &str, port: u16) -> std::io::Result<TcpListener> {
    let Some(dev) = DEV.get() else { return TcpListener::bind((host, port)) };
    let mut parent = dev.parent.lock().unwrap();
    writeln!(parent, "listen {port} {host}")?;
    match receive(&parent)? {
        Some(fd) => Ok(fd.into()),
        None => {
            let mut size = [0];
            parent.read_exact(&mut size)?;
            let mut why = vec![0; size[0] as usize];
            parent.read_exact(&mut why)?;
            Err(std::io::Error::other(String::from_utf8_lossy(&why).into_owned()))
        }
    }
}
/// What to answer to a page that asks: its type and its text.
pub(crate) fn answer(target: &str) -> Option<(&'static str, &'static str)> {
    let dev = DEV.get()?;
    match target.split('?').next()?.strip_prefix(PATH)? {
        "" => Some(("text/plain", &dev.version)),
        ".js" => Some(("text/javascript", SCRIPT)),
        _ => None,
    }
}

/// One byte, with an open file or without it.
fn message(byte: &mut [u8; 1], space: &mut [u64; 8], act: impl Fn(*mut libc::msghdr) -> isize) -> std::io::Result<()> {
    let mut part = libc::iovec { iov_base: byte.as_mut_ptr().cast(), iov_len: 1 };
    let mut m: libc::msghdr = unsafe { std::mem::zeroed() };
    (m.msg_iov, m.msg_iovlen) = (&mut part, 1);
    m.msg_control = space.as_mut_ptr().cast();
    m.msg_controllen = unsafe { libc::CMSG_SPACE(size_of::<RawFd>() as u32) } as _;
    match act(&mut m) {
        1 => Ok(()),
        0 => Err(std::io::ErrorKind::UnexpectedEof.into()),
        _ => Err(std::io::Error::last_os_error()),
    }
}
pub fn send(to: &UnixStream, fd: RawFd) -> std::io::Result<()> {
    message(&mut [1], &mut [0; 8], |m| unsafe {
        let c = libc::CMSG_FIRSTHDR(m);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(size_of::<RawFd>() as u32) as _;
        libc::CMSG_DATA(c).cast::<RawFd>().write_unaligned(fd);
        libc::sendmsg(to.as_raw_fd(), m, 0)
    })
}
fn receive(from: &UnixStream) -> std::io::Result<Option<OwnedFd>> {
    let got = std::cell::Cell::new(None);
    message(&mut [0], &mut [0; 8], |m| unsafe {
        let n = libc::recvmsg(from.as_raw_fd(), m, 0);
        let c = libc::CMSG_FIRSTHDR(m);
        if n == 1 && !c.is_null() && (*c).cmsg_type == libc::SCM_RIGHTS {
            let fd = libc::CMSG_DATA(c).cast::<RawFd>().read_unaligned();
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            got.set(Some(OwnedFd::from_raw_fd(fd)));
        }
        n
    })?;
    Ok(got.into_inner())
}
