//! Forms with files: `multipart/form-data`, from RFC 7578.
use crate::crypto::{hex, random};
use crate::http::{Limits, Stop};
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const MAX_FIELDS: usize = 1000;
const MAX_FILES: usize = 100;
const MAX_HEAD: usize = 64 * 1024;
const BAD: Stop = Stop::Refuse(400);

#[derive(Debug)]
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
#[derive(Default, Debug)]
pub(crate) struct Form {
    pub fields: Vec<(String, String)>,
    pub files: Vec<Upload>,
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
pub(crate) fn boundary(content_type: &str) -> Option<Result<String, Stop>> {
    let (kind, mut parameters) = parameters(content_type);
    (kind == "multipart/form-data").then(|| take(&mut parameters, "boundary").filter(|b| (1..=70).contains(&b.len())).ok_or(BAD))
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
fn create() -> Result<(PathBuf, File), String> {
    let path = std::env::temp_dir().join(format!("lume-{}", hex(&random::<16>()?)));
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path);
    file.map(|f| (path.clone(), f)).map_err(|e| format!("{}: {e}", path.display()))
}
fn disk(why: impl std::fmt::Display) -> Stop {
    eprintln!("error: cannot store a file of a form: {why}");
    Stop::Refuse(500)
}

/// Adds what comes next to the end, or returns false when there is nothing else.
type More<'a> = &'a mut dyn FnMut(&mut Vec<u8>) -> Result<bool, Stop>;
struct Reader<'a> {
    data: Vec<u8>,
    at: usize,
    more: More<'a>,
}
impl Reader<'_> {
    fn grow(&mut self) -> Result<(), Stop> {
        self.data.drain(..self.at);
        self.at = 0;
        if (self.more)(&mut self.data)? { Ok(()) } else { Err(BAD) }
    }
    /// Gives `out` everything before `mark`, in pieces, and skips the mark.
    fn until(&mut self, mark: &[u8], mut out: impl FnMut(&[u8]) -> Result<(), Stop>) -> Result<(), Stop> {
        loop {
            let rest = &self.data[self.at..];
            if let Some(i) = find(rest, mark) {
                out(&rest[..i])?;
                self.at += i + mark.len();
                return Ok(());
            }
            // The mark may have started already.
            let safe = rest.len().saturating_sub(mark.len() - 1);
            out(&rest[..safe])?;
            self.at += safe;
            self.grow()?;
        }
    }
    fn starts_with(&mut self, what: &[u8]) -> Result<bool, Stop> {
        while self.data.len() < self.at + what.len() {
            self.grow()?;
        }
        Ok(self.data[self.at..].starts_with(what))
    }
}
fn spend(left: &mut usize, n: usize) -> Result<(), Stop> {
    *left = left.checked_sub(n).ok_or(Stop::Refuse(413))?;
    Ok(())
}

/// Files go to disk while they arrive, so only the fields need memory.
pub(crate) fn parse(boundary: &str, mut limits: Limits, more: More) -> Result<Form, Stop> {
    let mark = format!("\r\n--{boundary}").into_bytes();
    let mut form = Form::default();
    // The first mark can be at the start, without a line before.
    let mut r = Reader { data: b"\r\n".to_vec(), at: 0, more };
    r.until(&mark, |_| Ok(()))?;
    while !r.starts_with(b"--")? {
        r.until(b"\r\n", |s| if s.iter().all(|b| b" \t".contains(b)) { Ok(()) } else { Err(BAD) })?;
        // A part without headers has the end of this line and an empty one.
        r.at -= 2;
        let mut head = vec![];
        r.until(b"\r\n\r\n", |s| {
            head.extend(s);
            if head.len() > MAX_HEAD { Err(BAD) } else { spend(&mut limits.body, s.len()) }
        })?;
        let head = String::from_utf8_lossy(&head);
        let header = |name: &str| {
            let mut lines = head.split("\r\n").filter_map(|l| l.split_once(':'));
            lines.find(|l| l.0.eq_ignore_ascii_case(name)).map(|l| l.1.trim())
        };
        let (kind, mut about) = parameters(header("content-disposition").ok_or(BAD)?);
        let field = take(&mut about, "name").filter(|_| kind == "form-data").ok_or(BAD)?;
        let Some(name) = take(&mut about, "filename") else {
            let mut text = vec![];
            r.until(&mark, |s| {
                text.extend(s);
                spend(&mut limits.body, s.len())
            })?;
            form.fields.push((field, String::from_utf8_lossy(&text).into_owned()));
            if form.fields.len() > MAX_FIELDS {
                return Err(BAD);
            }
            continue;
        };
        if form.files.len() == MAX_FILES {
            return Err(BAD);
        }
        let kind = header("content-type").unwrap_or("application/octet-stream").to_string();
        let (path, mut file) = create().map_err(disk)?;
        let mut upload = Upload { field, name: base_name(&name), kind, size: 0, path };
        r.until(&mark, |s| {
            upload.size += s.len();
            spend(&mut limits.upload, s.len())?;
            file.write_all(s).map_err(disk)
        })?;
        // What browsers send when no file was chosen.
        if !name.is_empty() || upload.size > 0 {
            form.files.push(upload);
        }
    }
    r.data.clear();
    while (r.more)(&mut r.data)? {
        r.data.clear();
    }
    Ok(form)
}

/// The same file twice would be empty after opening it to write.
pub(crate) fn copy(from: &str, to: &str) -> std::io::Result<()> {
    let mut source = File::open(from)?;
    if Path::new(to).canonicalize().is_ok_and(|to| Path::new(from).canonicalize().is_ok_and(|from| from == to)) {
        return Ok(());
    }
    // Not fs::copy, which also copies who can read the file.
    std::io::copy(&mut source, &mut File::create(to)?).map(|_| ())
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
    /// What arrives in pieces of `size`.
    fn parse(body: &[u8], size: usize, limits: Limits) -> Result<Form, Stop> {
        let mut pieces = body.chunks(size);
        super::parse("X", limits, &mut |out| Ok(pieces.next().map(|p| out.extend(p)).is_some()))
    }
    const LIMITS: Limits = Limits { body: 1000, upload: 1000 };
    #[test]
    fn pieces() {
        let body = b"before\r\n--X \r\nContent-Disposition: form-data; name=a; filename=f\r\n\r\n\r\n--\r\n--Y\r\r\n--X\r\nContent-Disposition: form-data; name=b\r\n\r\nxyz\r\n--X--after";
        for size in 1..body.len() {
            let form = parse(body, size, LIMITS).unwrap();
            assert_eq!(std::fs::read(&form.files[0].path).unwrap(), b"\r\n--\r\n--Y\r");
            assert_eq!((form.files[0].size, form.fields), (10, vec![("b".into(), "xyz".into())]));
            let refused = |body, upload| matches!(parse(body_of(), size, Limits { body, upload }), Err(Stop::Refuse(413)));
            fn body_of() -> &'static [u8] {
                b"--X\r\nContent-Disposition: form-data; name=a; filename=f\r\n\r\n12345\r\n--X--"
            }
            assert!(refused(1000, 4) && refused(20, 5) && !refused(1000, 5), "{size}");
        }
    }
    /// Wrong bodies are refused and never panic.
    #[test]
    fn damaged() {
        let good = b"--X\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--X\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n\r\n2\r\n\r\n--X--\r\n";
        let form = parse(good, 7, LIMITS).unwrap();
        assert_eq!(form.fields, [("a".into(), "1".into()), ("b".into(), "\r\n2\r\n".into())]);
        for end in 0..good.len() - 4 {
            assert!(parse(&good[..end], 7, LIMITS).is_err(), "{end}");
        }
        for at in 0..good.len() {
            for byte in *b"\r\n-\";=X\xff" {
                let mut bad = good.to_vec();
                bad[at] = byte;
                let _ = parse(&bad, 7, LIMITS);
            }
        }
    }
}
