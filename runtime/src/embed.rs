//! The folders of http.embed: inside of a binary, or on disk when the program
//! runs in memory.
use crate::crypto::{hex, sha256};
use crate::natives::within;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What the names of the folders inside of a binary start with, before a number.
pub const NAME: &str = "embedded ";

struct Embedded {
    data: &'static [u8],
    digest: &'static str,
}
static FILES: OnceLock<HashMap<&'static str, Embedded>> = OnceLock::new();

/// An index with a line for each file, and the contents of all of them.
pub fn pack(folders: &[String]) -> Result<(String, Vec<u8>), String> {
    let (mut index, mut data) = (String::new(), vec![]);
    for (i, folder) in folders.iter().enumerate() {
        let mut names = vec![];
        list(Path::new(folder), "", &mut vec![], &mut names)?;
        names.sort();
        for name in names {
            // The same rules as on disk, for example about links.
            let Some(file) = within(folder, &name) else { continue };
            let bytes = std::fs::read(&file).map_err(|e| format!("{file}: {e}"))?;
            index += &format!("{} {} {NAME}{i}/{name}\n", bytes.len(), hex(&sha256(&bytes)));
            data.extend(bytes);
        }
    }
    Ok((index, data))
}
/// `open` has the folders around this one, because a link can lead back to them.
fn list(folder: &Path, prefix: &str, open: &mut Vec<PathBuf>, out: &mut Vec<String>) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", folder.display());
    let real = folder.canonicalize().map_err(fail)?;
    if open.contains(&real) {
        return Ok(());
    }
    open.push(real);
    for entry in std::fs::read_dir(folder).map_err(fail)? {
        let path = entry.map_err(fail)?.path();
        let name = path.file_name().and_then(|n| n.to_str()).filter(|n| !n.contains('\n'));
        let name = name.ok_or_else(|| format!("{} has a name that cannot go in a program", path.display()))?;
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            list(&path, &format!("{prefix}{name}/"), open, out)?;
        } else {
            out.push(format!("{prefix}{name}"));
        }
    }
    open.pop();
    Ok(())
}

/// What `pack` gave, which a binary carries.
#[no_mangle]
pub unsafe extern "C" fn rt_embed(index: *const usize, data: *const usize) {
    let index: &'static str = crate::str_ref(index);
    let mut data: &'static [u8] = std::slice::from_raw_parts((data as *const u64).add(1) as *const u8, *data);
    let files = index.lines().map(|line| {
        let mut parts = line.splitn(3, ' ');
        let mut next = || parts.next().unwrap();
        let (size, digest, name) = (next().parse().unwrap(), next(), next());
        let (file, rest) = data.split_at(size);
        data = rest;
        (name, Embedded { data: file, digest })
    });
    let _ = FILES.set(files.collect());
}
fn get(file: &str) -> Option<&'static Embedded> {
    file.starts_with(NAME).then(|| FILES.get()?.get(file))?
}
#[cfg(not(target_family = "wasm"))]
pub(crate) fn contents(file: &str) -> Option<&'static [u8]> {
    get(file).map(|f| f.data)
}
/// The name of a file, if the folder has it.
pub(crate) fn find(folder: &str, path: &str) -> Option<String> {
    if !folder.starts_with(NAME) {
        return within(folder, path);
    }
    let parts = path.split('/').filter(|p| !p.is_empty());
    let name = parts.fold(folder.to_string(), |name, p| name + "/" + p);
    [name.clone(), name + "/index.html"].into_iter().find(|n| get(n).is_some())
}
pub(crate) fn digest(file: &str) -> std::io::Result<String> {
    match get(file) {
        Some(f) => Ok(f.digest.into()),
        None => Ok(hex(&sha256(&std::fs::read(file)?))),
    }
}
pub(crate) fn text(file: &str) -> std::io::Result<String> {
    match get(file) {
        Some(f) => String::from_utf8(f.data.into()).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "not text in UTF-8")),
        None => std::fs::read_to_string(file),
    }
}
