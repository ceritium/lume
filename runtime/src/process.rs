//! Runs other programs, for the `process` package.
use crate::stopped;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How often it looks at the program, and at Ctrl+C.
const STEP: Duration = Duration::from_millis(10);

pub(crate) struct Done {
    /// 128 and the number of the signal, if one ended it, as shells do.
    pub status: i64,
    pub output: String,
    pub errors: String,
}
fn read(mut from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut all = vec![];
        let _ = from.read_to_end(&mut all);
        let _ = send.send(all);
    });
    receive
}
/// The status of a program that has ended and closed its outputs.
fn wait(child: &mut Child, pipes: [Receiver<Vec<u8>>; 2], until: Instant) -> Result<Done, String> {
    let late = || if stopped() { Some("interrupted") } else { (Instant::now() >= until).then_some("it took too long") };
    let mut texts = vec![];
    for pipe in pipes {
        let bytes = loop {
            match pipe.recv_timeout(STEP) {
                Ok(bytes) => break bytes,
                Err(RecvTimeoutError::Timeout) => late().map_or(Ok(()), Err)?,
                Err(e) => return Err(e.to_string()),
            }
        };
        texts.push(String::from_utf8_lossy(&bytes).into_owned());
    }
    // It can close them and go on.
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        late().map_or(Ok(()), Err)?;
        std::thread::sleep(STEP);
    };
    let status = status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0));
    let (errors, output) = (texts.pop().unwrap(), texts.pop().unwrap());
    Ok(Done { status: status.into(), output, errors })
}

pub(crate) fn run(command: &[&str], input: &str, folder: &str, timeout: f64) -> Result<Done, String> {
    let Some((name, args)) = command.split_first() else { return Err("there is no program to run".into()) };
    let until = Duration::try_from_secs_f64(timeout).ok().and_then(|d| Instant::now().checked_add(d));
    let until = until.ok_or("this timeout is not valid")?;
    let mut command = Command::new(name);
    command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if !folder.is_empty() {
        if !std::path::Path::new(folder).is_dir() {
            return Err(format!("{folder}: not a folder"));
        }
        command.current_dir(folder);
    }
    let mut child = command.spawn().map_err(|e| match e.kind() {
        ErrorKind::NotFound => format!("{name}: there is no such program"),
        _ => format!("{name}: {e}"),
    })?;
    let pipes = [read(child.stdout.take().unwrap()), read(child.stderr.take().unwrap())];
    let (mut stdin, input) = (child.stdin.take().unwrap(), input.to_string());
    std::thread::spawn(move || {
        // A program that does not read its input must not end this one. Linux sends
        // the signal to this thread, and macOS to the whole process.
        unsafe {
            #[cfg(target_os = "macos")]
            libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&stdin), libc::F_SETNOSIGPIPE, 1);
            let mut set = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGPIPE);
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        }
        let _ = stdin.write_all(input.as_bytes());
    });
    wait(&mut child, pipes, until).map_err(|e| {
        let _ = child.kill();
        let _ = child.wait();
        format!("{name}: {e}")
    })
}
