//! What each function reaches outside of the program: `lume touches`.
use crate::check::{self, scan, Program, TFunc, TKind};
use crate::load::{is_standard, Loader};
use crate::syntax::file_of;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Each kind, with the first call that leads to it.
pub type Touches = BTreeMap<&'static str, String>;

/// Empty if it only computes. A test asks for an answer for each function of the runtime.
fn kind(symbol: &str) -> Option<&'static str> {
    let name = symbol.strip_prefix("rt_n_").unwrap_or(symbol);
    let is = |starts: &[&str]| starts.iter().any(|s| name.starts_with(s));
    Some(match name {
        "env" => "environment",
        _ if is(&["file_", "png_write", "crypto_file", "http_find", "http_digest", "http_read"]) => "files",
        _ if is(&["net_", "http_request"]) => "network",
        _ if is(&["sql_"]) => "databases",
        "process_run" => "programs",
        // The time, chance and what goes through the terminal are not here.
        "gets" | "arguments" | "sleep" | "random" | "now" | "exit" | "abort" | "process_stopping" | "http_printable" => "",
        _ if is(&["crypto_", "base64_", "zlib_", "time_", "cache_", "test_"]) => "",
        _ => return None,
    })
}

pub fn of(funcs: &BTreeMap<String, TFunc>) -> BTreeMap<&str, Touches> {
    let mut all: BTreeMap<&str, Touches> = BTreeMap::new();
    // Functions can call each other, so until nothing changes.
    loop {
        let mut changed = false;
        for (key, f) in funcs {
            let mut mine = all.get(key.as_str()).cloned().unwrap_or_default();
            let before = mine.len();
            scan(&f.body, &mut |e| match &e.kind {
                TKind::Native(symbol, _) => {
                    if let Some(k) = kind(symbol).filter(|k| !k.is_empty()) {
                        mine.entry(k).or_insert_with(|| native(symbol));
                    }
                }
                TKind::Serve(..) => _ = mine.entry("network").or_insert_with(|| "http.serve".into()),
                TKind::Call(to, _) | TKind::CallBang(to, ..) => {
                    let name = funcs.get(to).map_or(to, |f| &f.def);
                    for k in all.get(to.as_str()).into_iter().flat_map(|t| t.keys()) {
                        mine.entry(k).or_insert_with(|| name.strip_prefix(check::CORE).unwrap_or(name).replace('#', "."));
                    }
                }
                _ => {}
            });
            changed |= mine.len() > before;
            all.insert(key, mine);
        }
        if !changed {
            return all;
        }
    }
}
fn native(symbol: &str) -> String {
    let n = crate::natives::NATIVES.iter().find(|n| n.symbol == symbol);
    n.map_or(symbol.into(), |n| if n.on.is_empty() { n.name.into() } else { format!("{}.{}", n.on, n.name) })
}

pub fn show(path: &Path, src: &str, mut files: Loader) -> Result<(), String> {
    let mut prog = Program::default();
    let mut checked = || {
        let main = files.main(src, path.parent().unwrap_or(Path::new("")), &mut prog)?;
        let (mut funcs, main) = check::check(&prog, &main, &[], false)?;
        funcs.insert("main".into(), main);
        Ok(funcs)
    };
    let funcs = checked().map_err(|e| crate::program::show(path, &e, &files))?;
    let mut own: BTreeMap<(u32, u32), (String, Touches)> = BTreeMap::new();
    let mut packages: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (key, touches) in of(&funcs) {
        let name = &funcs[key].def;
        let line = prog.defs.get(name).map_or(0, |d| d.line);
        let package = prog.files.get(&file_of(line)).map_or("", |f| &f.package);
        if !package.is_empty() {
            // With the types of the program it can call functions of the program.
            if !is_standard(package) && (key == name || funcs[key].open) {
                packages.entry(package).or_default().extend(touches.keys());
            }
            continue;
        }
        if touches.is_empty() {
            continue;
        }
        // With other types it can call other functions.
        own.entry((file_of(line), line & ((1 << lume_runtime::LINE_BITS) - 1))).or_insert((name.replace('#', "."), Touches::new())).1.extend(touches);
    }
    for ((file, line), (name, touches)) in own {
        let file = if file == 0 { path.display().to_string() } else { files.names[file as usize].clone() };
        let place = if line == 0 { file } else { format!("{file}:{line}") };
        let all: Vec<String> = touches.iter().map(|(k, via)| format!("{k} ({via})")).collect();
        let name = if name.is_empty() { "the program" } else { &name };
        println!("{place}  {name}  {}", all.join(", "));
    }
    for (name, kinds) in packages {
        let kinds: Vec<&str> = kinds.into_iter().collect();
        println!("package {name}  {}", if kinds.is_empty() { "nothing".into() } else { kinds.join(", ") });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_have_a_kind() {
        for n in crate::natives::NATIVES.iter().filter(|n| ["File", "Runtime", ""].contains(&n.on) && !n.name.contains(' ')) {
            assert!(super::kind(n.symbol).is_some(), "{} needs a kind", n.symbol);
        }
    }
}
