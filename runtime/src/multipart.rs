//! Forms with files: `multipart/form-data`, from RFC 7578.
use crate::crypto::{hex, random};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const MAX_FIELDS: usize = 1000;
const MAX_FILES: usize = 100;

pub(crate) struct Upload {
    pub field: String,
    pub name: String,
    pub kind: String,
    pub size: usize,
    /// It is deleted with this value.
    pub path: PathBuf,
}
impl Drop for Upload {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
#[derive(Default)]
pub(crate) struct Form {
    pub fields: Vec<(String, String)>,
    pub files: Vec<Upload>,
}
pub(crate) enum Bad {
    Request,
    Disk(String),
}

/// `form-data; name="a"; filename="b.png"`: the first value, in lower case, and
/// the parameters.
fn parameters(header: &str) -> (String, Vec<(String, String)>) {
    let (kind, mut rest) = header.split_once(';').unwrap_or((header, ""));
    let mut found = vec![];
    while let Some((name, after)) = rest.split_once('=') {
        let mut value = String::new();
        rest = if let Some(quoted) = after.trim_start().strip_prefix('"') {
            let mut chars = quoted.char_indices();
            let mut end = quoted.len();
            while let Some((i, c)) = chars.next() {
                match c {
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    '\\' if quoted[i + 1..].starts_with(['"', '\\']) => value.extend(chars.next().map(|c| c.1)),
                    c => value.push(c),
                }
            }
            quoted[end..].split_once(';').map_or("", |r| r.1)
        } else {
            let (v, rest) = after.split_once(';').unwrap_or((after, ""));
            value.push_str(v.trim());
            rest
        };
        found.push((name.trim().to_ascii_lowercase(), value));
    }
    (kind.trim().to_ascii_lowercase(), found)
}
fn take(parameters: &mut Vec<(String, String)>, name: &str) -> Option<String> {
    let at = parameters.iter().position(|p| p.0 == name)?;
    Some(parameters.swap_remove(at).1)
}
/// The boundary between the parts, if the body is one of these forms.
pub(crate) fn boundary(content_type: &str) -> Option<Result<String, Bad>> {
    let (kind, mut parameters) = parameters(content_type);
    (kind == "multipart/form-data").then(|| take(&mut parameters, "boundary").filter(|b| (1..=70).contains(&b.len())).ok_or(Bad::Request))
}

/// Without the folders that some clients send, so that it is safe to show and
/// cannot name a file somewhere else.
fn base_name(name: &str) -> String {
    let name: String = name.rsplit(['/', '\\']).next().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
    if matches!(name.as_str(), "" | "." | "..") { "file".into() } else { name }
}
fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    let mut at = 0;
    loop {
        at += data[at..].iter().position(|b| *b == what[0])?;
        if data[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
}
fn store(data: &[u8]) -> Result<PathBuf, String> {
    let path = std::env::temp_dir().join(format!("lume-{}", hex(&random::<16>()?)));
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path);
    file.and_then(|mut f| f.write_all(data)).map_err(|e| {
        let _ = std::fs::remove_file(&path);
        format!("{}: {e}", path.display())
    })?;
    Ok(path)
}

pub(crate) fn parse(body: &[u8], boundary: &str) -> Result<Form, Bad> {
    let mark = format!("\r\n--{boundary}").into_bytes();
    let mut form = Form::default();
    // The first one can be at the start, without a line before.
    let mut rest = match body.strip_prefix(&mark[2..]) {
        Some(rest) => rest,
        None => &body[find(body, &mark).ok_or(Bad::Request)? + mark.len()..],
    };
    while !rest.starts_with(b"--") {
        let line = find(rest, b"\r\n").filter(|n| rest[..*n].iter().all(|b| b" \t".contains(b))).ok_or(Bad::Request)?;
        let part = &rest[line..];
        let end = find(part, &mark).ok_or(Bad::Request)?;
        rest = &part[end + mark.len()..];
        let head = find(&part[..end], b"\r\n\r\n").ok_or(Bad::Request)?;
        let data = &part[head + 4..end];
        let head = String::from_utf8_lossy(&part[..head]);
        let header = |name: &str| {
            let mut lines = head.split("\r\n").filter_map(|l| l.split_once(':'));
            lines.find(|l| l.0.eq_ignore_ascii_case(name)).map(|l| l.1.trim())
        };
        let (kind, mut about) = parameters(header("content-disposition").ok_or(Bad::Request)?);
        let field = take(&mut about, "name").filter(|_| kind == "form-data").ok_or(Bad::Request)?;
        match take(&mut about, "filename") {
            None => form.fields.push((field, String::from_utf8_lossy(data).into_owned())),
            // What browsers send when no file was chosen.
            Some(name) if name.is_empty() && data.is_empty() => {}
            Some(name) => {
                let kind = header("content-type").unwrap_or("application/octet-stream").to_string();
                let path = store(data).map_err(Bad::Disk)?;
                form.files.push(Upload { field, name: base_name(&name), kind, size: data.len(), path });
            }
        }
        if form.fields.len() > MAX_FIELDS || form.files.len() > MAX_FILES {
            return Err(Bad::Request);
        }
    }
    Ok(form)
}

/// The same file twice would be empty after opening it to write.
pub(crate) fn copy(from: &str, to: &str) -> std::io::Result<()> {
    let mut source = std::fs::File::open(from)?;
    if Path::new(to).canonicalize().is_ok_and(|to| Path::new(from).canonicalize().is_ok_and(|from| from == to)) {
        return Ok(());
    }
    // Not fs::copy, which also copies who can read the file.
    std::io::copy(&mut source, &mut std::fs::File::create(to)?).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headers() {
        let get = |s: &str| parameters(s).1.into_iter().map(|p| p.1).collect::<Vec<_>>().join("|");
        assert_eq!(get(r#"form-data; name="a;b=c"; FileName="x \"y\".png""#), r#"a;b=c|x "y".png"#);
        assert_eq!(get("form-data; name=a ; filename=b"), "a|b");
        assert_eq!(get(r#"form-data; name="open"#), "open");
        assert_eq!(get(r#"form-data; name="C:\dir\ñ"#), r"C:\dir\ñ");
        assert_eq!(get("form-data; nothing"), "");
        assert_eq!(base_name(r"C:\dir\a.png") + &base_name("../..") + &base_name("/etc/pass\nwd"), "a.pngfilepasswd");
    }
    /// Wrong bodies are refused and never panic.
    #[test]
    fn damaged() {
        let good = b"--X\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--X\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n\r\n2\r\n\r\n--X--\r\n";
        let form = parse(good, "X").ok().unwrap();
        assert_eq!(form.fields, [("a".into(), "1".into()), ("b".into(), "\r\n2\r\n".into())]);
        for end in 0..good.len() - 4 {
            assert!(parse(&good[..end], "X").is_err(), "{end}");
        }
        for at in 0..good.len() {
            for byte in *b"\r\n-\";=X\xff" {
                let mut bad = good.to_vec();
                bad[at] = byte;
                let _ = parse(&bad, "X");
            }
        }
    }
}
