//! Whether the machine has more memory, to say in the program that there is none before the
//! system ends it, or the machine stops. Only a program that uses a lot gets to ask.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const MB: usize = 1024 * 1024;
/// What all the arenas have.
static USED: AtomicUsize = AtomicUsize::new(0);
/// How much they could have the last time that somebody asked.
static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);
/// When to ask again.
static ASK: AtomicUsize = AtomicUsize::new(32 * MB);

/// Whether there is room for `size` more bytes, which count from now on in any case.
pub fn take(size: usize) -> bool {
    let before = USED.fetch_add(size, Relaxed);
    let now = before.saturating_add(size);
    now <= ASK.load(Relaxed) || ask(before, now)
}
pub fn give(size: usize) {
    USED.fetch_sub(size, Relaxed);
}
/// What is left, as it was the last time.
pub fn left() -> usize {
    LIMIT.load(Relaxed).saturating_sub(USED.load(Relaxed))
}
#[cold]
fn ask(before: usize, now: usize) -> bool {
    // Never from `now`: what does not fit would raise the limit.
    let limit = before.saturating_add(free(before));
    LIMIT.store(limit, Relaxed);
    ASK.store(limit.min(now.saturating_add((limit.saturating_sub(now) / 2).min(256 * MB))), Relaxed);
    now <= limit
}

/// `LUME_MEMORY` is the most that the arenas can have, in megabytes.
fn free(used: usize) -> usize {
    static MOST: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    let most = *MOST.get_or_init(|| std::env::var("LUME_MEMORY").ok()?.parse::<usize>().ok()?.checked_mul(MB));
    machine(used).min(most.map_or(usize::MAX, |m| m.saturating_sub(used)))
}
/// Something stays for what is not in the arenas.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
fn without_margin(total: usize, free: usize) -> usize {
    free.saturating_sub((total / 16).min(256 * MB))
}

#[cfg(target_os = "linux")]
fn machine(_used: usize) -> usize {
    linux(|path| std::fs::read_to_string(path).unwrap_or_default())
}
#[cfg(any(target_os = "linux", test))]
fn linux(read: impl Fn(&str) -> String) -> usize {
    let field = |text: &str, name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<usize>().ok());
    let info = read("/proc/meminfo");
    let kb = |name| field(&info, name).unwrap_or(0) * 1024;
    let Some(available) = field(&info, "MemAvailable:") else { return usize::MAX };
    let swap = kb("SwapFree:");
    let mut least = without_margin(kb("MemTotal:"), available * 1024 + swap);
    // A container or a service can have less, and so can any of the groups around it.
    let groups = read("/proc/self/cgroup");
    let mut group = groups.lines().find_map(|l| l.strip_prefix("0::")).map(|p| p.trim_end_matches('/'));
    while let Some(path) = group {
        let number = |name: &str| read(&format!("/sys/fs/cgroup{path}/memory.{name}")).trim().parse::<usize>().ok();
        if let Some(most) = number("max") {
            let swap = number("swap.max").map_or(swap, |s| swap.min(s.saturating_sub(number("swap.current").unwrap_or(0))));
            // The system takes these back when it needs them.
            let files = field(&read(&format!("/sys/fs/cgroup{path}/memory.stat")), "inactive_file ").unwrap_or(0);
            least = least.min(without_margin(most, (most + files + swap).saturating_sub(number("current").unwrap_or(0))));
        }
        group = path.rfind('/').map(|i| &path[..i]);
    }
    least
}
/// macOS makes room by moving other programs to the disk, until it says that it cannot. From
/// then on only a small program can have more.
#[cfg(not(any(target_os = "linux", target_family = "wasm")))]
fn machine(used: usize) -> usize {
    let total = unsafe { libc::sysconf(libc::_SC_PHYS_PAGES).max(0) as usize * libc::sysconf(libc::_SC_PAGESIZE).max(0) as usize };
    match total {
        0 => usize::MAX,
        _ if critical() => (total / 16).saturating_sub(used),
        _ => without_margin(total, total.saturating_sub(used)),
    }
}
#[cfg(target_os = "macos")]
fn critical() -> bool {
    let (mut level, mut size) = (0i32, size_of::<i32>());
    let name = c"kern.memorystatus_vm_pressure_level";
    unsafe { libc::sysctlbyname(name.as_ptr(), (&raw mut level).cast(), &mut size, std::ptr::null_mut(), 0) == 0 && level >= 4 }
}
#[cfg(not(any(target_os = "linux", target_os = "macos", target_family = "wasm")))]
fn critical() -> bool {
    false
}
#[cfg(target_family = "wasm")]
fn machine(used: usize) -> usize {
    (1024 * MB).saturating_sub(used)
}

#[cfg(test)]
mod tests {
    use super::*;
    const INFO: (&str, &str) = ("/proc/meminfo", "MemTotal: 16384000 kB\nMemFree: 1 kB\nMemAvailable: 8192000 kB\nSwapTotal: 9 kB\nSwapFree: 1024000 kB\n");
    fn free_in(files: &[(&str, &str)]) -> usize {
        linux(|path| files.iter().find(|f| f.0 == path).map_or(String::new(), |f| f.1.to_string())) / MB
    }
    #[test]
    fn a_whole_machine() {
        assert_eq!(free_in(&[INFO]), 8000 + 1000 - 256);
        assert_eq!(free_in(&[INFO, ("/proc/self/cgroup", "0::/user.slice\n"), ("/sys/fs/cgroup/user.slice/memory.max", "max\n")]), 8744);
        assert_eq!(linux(|_| String::new()), usize::MAX);
    }
    #[test]
    fn a_container() {
        let inside = [INFO, ("/proc/self/cgroup", "0::/\n"), ("/sys/fs/cgroup/memory.max", "536870912\n"), ("/sys/fs/cgroup/memory.current", "209715200\n")];
        let with = |more: &[(&'static str, &'static str)]| free_in(&[&inside[..], more].concat());
        assert_eq!(with(&[("/sys/fs/cgroup/memory.swap.max", "0\n")]), 512 - 200 - 32);
        assert_eq!(with(&[("/sys/fs/cgroup/memory.swap.max", "0\n"), ("/sys/fs/cgroup/memory.stat", "anon 5\ninactive_file 104857600\n")]), 512 - 200 + 100 - 32);
        assert_eq!(with(&[("/sys/fs/cgroup/memory.swap.max", "max\n")]), 512 - 200 + 1000 - 32);
    }
    /// The limit of a service around the one of the program.
    #[test]
    fn a_group_inside_of_another() {
        let files = [
            INFO,
            ("/proc/self/cgroup", "1:name=systemd:/x\n0::/web.slice/app.service\n"),
            ("/sys/fs/cgroup/web.slice/app.service/memory.max", "max\n"),
            ("/sys/fs/cgroup/web.slice/memory.max", "1073741824\n"),
            ("/sys/fs/cgroup/web.slice/memory.current", "1048576000\n"),
            ("/sys/fs/cgroup/web.slice/memory.swap.max", "0\n"),
        ];
        assert_eq!(free_in(&files), 0);
    }
}
