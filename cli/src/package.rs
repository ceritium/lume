//! Packages: reads `lume.toml`, chooses a version of each dependency, fetches
//! them with git and writes `lume.lock`.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub type Res<T> = Result<T, String>;
pub const MANIFEST: &str = "lume.toml";
const LOCK: &str = "lume.lock";
/// The repository whose `packages` folder says where each package lives.
const INDEX: &str = "https://github.com/ceritium/lume";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}
impl Version {
    /// Up to three numbers, and how many there were.
    fn parts(s: &str) -> Option<(Version, usize)> {
        let mut n = [0; 3];
        let parts: Vec<&str> = s.split('.').collect();
        for (i, p) in parts.iter().enumerate() {
            let plain = p.bytes().all(|b| b.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0'));
            *n.get_mut(i)? = p.parse().ok().filter(|_| plain)?;
        }
        Some((Version(n[0], n[1], n[2]), parts.len()))
    }
    fn parse(s: &str) -> Option<Version> {
        Version::parts(s).filter(|p| p.1 == 3).map(|p| p.0)
    }
    /// The first version that is compatible with this one, and the first that is
    /// not. The first number that is not zero is the one that may break things.
    fn line(self) -> (Version, Version) {
        match self {
            Version(0, 0, patch) => (self, Version(0, 0, patch + 1)),
            Version(0, minor, _) => (Version(0, minor, 0), Version(0, minor + 1, 0)),
            Version(major, ..) => (Version(major, 0, 0), Version(major + 1, 0, 0)),
        }
    }
}
/// The versions that a dependency accepts: from the first to before the second.
#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    text: String,
    from: Version,
    before: Version,
}
impl Wanted {
    fn parse(text: &str) -> Res<Wanted> {
        let max = Version(u64::MAX, 0, 0);
        let bad = || format!("'{text}' is not a version: use \"1.2\" for 1.2 or later without reaching 2.0, \"=1.2.3\" or \"*\"");
        let (from, before) = if text == "*" {
            (Version(0, 0, 0), max)
        } else if let Some(exact) = text.strip_prefix('=') {
            let v = Version::parse(exact.trim()).ok_or_else(bad)?;
            (v, Version(v.0, v.1, v.2 + 1))
        } else {
            let (v, given) = Version::parts(text).ok_or_else(bad)?;
            let before = match (v, given) {
                (Version(0, 0, 0), 1) => Version(1, 0, 0),
                (Version(0, 0, _), 2) => Version(0, 1, 0),
                _ => v.line().1,
            };
            (v, before)
        };
        Ok(Wanted { text: text.into(), from, before })
    }
    fn accepts(&self, v: Version) -> bool {
        self.from <= v && v < self.before
    }
    /// Where the only line of compatible versions that it accepts starts.
    /// `"*"` accepts several.
    fn line(&self) -> Option<Version> {
        let (first, next) = self.from.line();
        (self.before <= next).then_some(first)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Source {
    Index,
    Git(String),
    Path(PathBuf),
}
#[derive(Debug, Clone)]
struct Dependency {
    /// Different from the name in the code when a project uses two versions.
    package: String,
    wanted: Wanted,
    source: Source,
}
#[derive(Debug, Clone)]
pub struct Manifest {
    pub dir: PathBuf,
    pub name: String,
    version: Version,
    /// The first Lume that it works with.
    lume: Option<Version>,
    dependencies: BTreeMap<String, Dependency>,
}
/// The page has the way for each way of installing it.
const UPDATE_LUME: &str = "update Lume as in https://ceritium.github.io/lume/docs/start";

/// The version of this program.
fn this_lume() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap()
}
/// Names are used in code, so they have to be valid there.
fn check_name(name: &str) -> Res<()> {
    let fine = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && name.len() <= 64;
    if !fine {
        return Err(format!("'{name}' is not a name for a package: use lower case letters, digits and _"));
    }
    if crate::load::is_standard(name) {
        return Err(format!("the package {name} comes with Lume"));
    }
    if crate::syntax::KEYWORDS.contains(&name) {
        return Err(format!("'{name}' is a word of the language"));
    }
    Ok(())
}
/// `https://host/repository#packages/name` is a folder of a repository.
fn split_folder(address: &str) -> (&str, Option<&str>) {
    address.split_once('#').map_or((address, None), |(url, folder)| (url, Some(folder)))
}
/// How the tags with the versions of a package start: v1.2.3, or name-v1.2.3 in a folder.
fn tag_prefix(folder: Option<&str>) -> String {
    folder.map_or("v".into(), |f| format!("{}-v", f.rsplit('/').next().unwrap()))
}
/// Git runs programs for some kinds of address, and options start with a dash.
fn check_url(url: &str) -> Res<()> {
    let known = ["https://", "ssh://", "git@", "file:///"].iter().any(|p| url.starts_with(p));
    let plain = |part: &str| part.starts_with(|c: char| c.is_ascii_alphanumeric()) && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if !split_folder(url).1.is_none_or(|f| f.split('/').all(plain)) {
        return Err(format!("'{url}' has to end with the folder of a package, such as #packages/name"));
    }
    if known && !url.contains(char::is_whitespace) { Ok(()) } else { Err(format!("'{url}' is not an https, ssh or file address")) }
}
impl Manifest {
    fn read(dir: &Path) -> Res<Manifest> {
        let path = dir.join(MANIFEST);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Manifest::parse(&text, dir).map_err(|e| format!("{}: {e}", path.display()))
    }
    fn parse(text: &str, dir: &Path) -> Res<Manifest> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
        let package = table.get("package").and_then(|p| p.as_table()).ok_or("it needs a [package] section")?;
        let get = |key: &str| package.get(key).and_then(|v| v.as_str()).ok_or(format!("[package] needs a {key}"));
        let name = get("name")?.to_string();
        check_name(&name)?;
        let version = get("version")?;
        let version = Version::parse(version).ok_or(format!("'{version}' is not a version such as 1.2.3"))?;
        let lume = package.get("lume").map(|v| v.as_str().and_then(Version::parse).ok_or("lume needs a version such as \"1.2.3\""));
        let mut dependencies = BTreeMap::new();
        for (name, v) in table.get("dependencies").and_then(|d| d.as_table()).into_iter().flatten() {
            check_name(name)?;
            let field = |key: &str| v.get(key).and_then(|v| v.as_str());
            let wanted = Wanted::parse(v.as_str().or(field("version")).unwrap_or("*")).map_err(|e| format!("{name}: {e}"))?;
            if let Some(key) = v.as_table().into_iter().flatten().map(|f| f.0).find(|k| !["git", "path", "version", "package"].contains(&k.as_str())) {
                return Err(format!("{name}: unknown field '{key}'"));
            }
            let source = match (field("git"), field("path")) {
                (Some(_), Some(_)) => return Err(format!("{name} can come from git or from a path, not both")),
                (Some(url), None) => {
                    check_url(url)?;
                    Source::Git(url.into())
                }
                (None, Some(path)) => Source::Path(dir.join(path)),
                (None, None) => Source::Index,
            };
            let package = field("package").unwrap_or(name).to_string();
            check_name(&package)?;
            dependencies.insert(name.clone(), Dependency { package, wanted, source });
        }
        Ok(Manifest { dir: dir.into(), name, version, lume: lume.transpose().map_err(String::from)?, dependencies })
    }
    /// The project that `from` is in, if any.
    pub fn find(from: &Path) -> Res<Option<Manifest>> {
        let Ok(from) = from.canonicalize() else { return Ok(None) };
        let dir = from.ancestors().find(|d| d.join(MANIFEST).is_file());
        dir.map(Manifest::read).transpose()
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[derive(Debug, Clone, PartialEq)]
struct Locked {
    git: String,
    commit: String,
}
/// A name and a version. Two of the same name are never compatible.
type Id = (String, Version);
type Lock = BTreeMap<Id, Locked>;
fn read_lock(dir: &Path) -> Res<Lock> {
    let Ok(text) = std::fs::read_to_string(dir.join(LOCK)) else { return Ok(Lock::new()) };
    let bad = || format!("{LOCK} is damaged: delete it and run lume update");
    let table: toml::Table = text.parse().map_err(|_| bad())?;
    let mut lock = Lock::new();
    for p in table.get("package").and_then(|p| p.as_array()).into_iter().flatten() {
        let get = |key: &str| p.get(key).and_then(|v| v.as_str()).ok_or_else(bad);
        let (name, git, commit) = (get("name")?, get("git")?, get("commit")?);
        check_name(name)?;
        check_url(git)?;
        if commit.len() < 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let version = Version::parse(get("version")?).ok_or_else(bad)?;
        lock.insert((name.into(), version), Locked { git: git.into(), commit: commit.into() });
    }
    Ok(lock)
}
fn write_lock(dir: &Path, lock: &Lock) -> Res<()> {
    let path = dir.join(LOCK);
    let mut text = String::from("# Written by lume. Keep it in git, so that everybody gets the same versions.\n");
    for ((name, version), p) in lock {
        let git = quote(&p.git);
        text += &format!("\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\ngit = {git}\ncommit = \"{}\"\n", p.commit);
    }
    if lock.is_empty() && !path.exists() || std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

// ---- git ----

fn home() -> Res<PathBuf> {
    if let Some(dir) = std::env::var_os("LUME_HOME") {
        return std::path::absolute(dir).map_err(|e| format!("LUME_HOME: {e}"));
    }
    std::env::var_os("HOME").map(|h| Path::new(&h).join(".lume")).ok_or("set HOME or LUME_HOME".into())
}
fn git(dir: &Path, args: &[&str]) -> Res<String> {
    git_with(dir, args, &[])
}
fn git_with(dir: &Path, args: &[&str], env: &[(&str, &Path)]) -> Res<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        // Set when git itself runs lume, from a hook.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .envs(env.iter().copied())
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim_end().into());
    }
    Err(format!("git {}: {}", args[0], String::from_utf8_lossy(&out.stderr).trim()))
}
/// FNV-1a, for the names of folders.
fn short_hash(s: &str) -> String {
    let hash = s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}
fn same_place(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.trim_end_matches('/').trim_end_matches(".git").to_string();
    let ((a, folder), (b, other)) = (split_folder(a), split_folder(b));
    plain(a) == plain(b) && folder == other
}

/// Remembers what this run has fetched.
struct Fetcher {
    home: PathBuf,
    fetched: HashSet<String>,
}
impl Fetcher {
    fn new() -> Res<Self> {
        Ok(Fetcher { home: home()?, fetched: HashSet::new() })
    }
    /// A local copy of the repository, without files.
    fn repository(&mut self, address: &str, what: &str) -> Res<PathBuf> {
        let url = split_folder(address).0;
        let dir = self.home.join("git").join(short_hash(url));
        if !dir.join("HEAD").exists() {
            std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            git(&dir, &["init", "-q", "--bare"])?;
        }
        if self.fetched.insert(format!("{url} {what}")) {
            eprintln!("Fetching {url}");
            let depth: &[&str] = if what.starts_with("+HEAD") { &["--depth", "1"] } else { &[] };
            git(&dir, &[&["fetch", "-q", "--no-tags", "--force"], depth, &["--", url, what]].concat())?;
        }
        Ok(dir)
    }
    /// Versions and their commits, the newest one last.
    fn versions(&mut self, url: &str) -> Res<Vec<(Version, String)>> {
        let dir = self.repository(url, "+refs/tags/*:refs/tags/*")?;
        let prefix = tag_prefix(split_folder(url).1);
        let tags = git(&dir, &["for-each-ref", "--format=%(refname:lstrip=2) %(objectname) %(*objectname)", "refs/tags"])?;
        let mut out = vec![];
        for tag in tags.lines() {
            let mut parts = tag.split(' ');
            let version = parts.next().and_then(|n| n.strip_prefix(&prefix)).and_then(Version::parse);
            // An annotated tag also has the commit that it points to.
            if let (Some(v), Some(commit)) = (version, parts.rfind(|p| !p.is_empty())) {
                out.push((v, commit.to_string()));
            }
        }
        out.sort();
        Ok(out)
    }
    /// The Lume that a version needs, if it is newer than this one.
    fn needs(&mut self, url: &str, commit: &str) -> Res<Option<Version>> {
        let dir = self.repository(url, "+refs/tags/*:refs/tags/*")?;
        let folder = split_folder(url).1.map_or(String::new(), |f| format!("{f}/"));
        // Whatever is wrong with it is an error only if someone uses this version.
        let table: toml::Table = git(&dir, &["show", &format!("{commit}:{folder}{MANIFEST}")]).ok().and_then(|t| t.parse().ok()).unwrap_or_default();
        let lume = table.get("package").and_then(|p| p.get("lume")).and_then(|v| v.as_str()).and_then(Version::parse);
        Ok(lume.filter(|v| *v > this_lume()))
    }
    /// The folder with the files of a package.
    fn files(&mut self, (name, version): &Id, p: &Locked) -> Res<PathBuf> {
        let dir = self.home.join("packages").join(format!("{name}-{version}-{}", p.commit));
        let (url, folder) = split_folder(&p.git);
        let inside = dir.join(folder.unwrap_or(""));
        if dir.exists() {
            return Ok(inside);
        }
        let repository = self.home.join("git").join(short_hash(url));
        let commit = format!("{}^{{commit}}", p.commit);
        if git(&repository, &["cat-file", "-e", &commit]).is_err() {
            let repository = self.repository(&p.git, "+refs/tags/*:refs/tags/*")?;
            git(&repository, &["cat-file", "-e", &commit])
                .map_err(|_| format!("{name} {version}: {} no longer has the commit {}", p.git, p.commit))?;
        }
        // Another process may be doing the same: only a finished folder gets the name.
        let draft = self.home.join("packages").join(format!(".{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&draft);
        std::fs::create_dir_all(&draft).map_err(|e| format!("cannot create {}: {e}", draft.display()))?;
        let index = draft.with_extension("index");
        let work_tree = format!("--work-tree={}", draft.display());
        let done = git_with(&repository, &[&work_tree, "checkout", "-q", "--force", &p.commit, "--", folder.unwrap_or(".")], &[("GIT_INDEX_FILE", &index)]);
        let _ = std::fs::remove_file(&index);
        done?;
        if std::fs::rename(&draft, &dir).is_err() && !dir.exists() {
            return Err(format!("cannot create {}", dir.display()));
        }
        let _ = std::fs::remove_dir_all(&draft);
        Ok(inside)
    }
    fn find_in_index(&mut self, name: &str) -> Res<String> {
        let index = std::env::var("LUME_INDEX").unwrap_or(INDEX.into());
        check_url(&index)?;
        let dir = self.repository(&index, "+HEAD:refs/lume/index")?;
        let entry = git(&dir, &["show", &format!("refs/lume/index:packages/{name}.toml")])
            .map_err(|_| format!("there is no package '{name}' in the index, {index}"))?;
        let table: toml::Table = entry.parse().map_err(|_| format!("the entry of {name} in the index is damaged"))?;
        let url = table.get("git").and_then(|g| g.as_str()).ok_or(format!("the entry of {name} in the index has no address"))?;
        check_url(url)?;
        Ok(url.into())
    }
}

// ---- resolution ----

#[derive(Clone)]
pub struct Package {
    pub dir: PathBuf,
    /// The names that its code uses, and the packages that they mean.
    pub dependencies: BTreeMap<String, String>,
    name: String,
    version: Version,
    from: String,
}
impl Package {
    /// Why its code cannot be read, if it was downloaded: it was right for the Lume of that time.
    pub fn outdated(&self) -> Option<String> {
        let downloaded = !self.from.is_empty() && self.from != self.dir.display().to_string();
        downloaded.then(|| format!("{} {} does not work with Lume {}: try lume update", self.name, self.version, this_lume()))
    }
}
/// The program, with an empty name, and every package that it needs. Those with
/// several versions have them in their names, which types show in errors.
pub type Packages = BTreeMap<String, Package>;

struct Want {
    by: String,
    wanted: Wanted,
    source: Source,
}
/// Chooses the newest version of each package that everybody accepts, and
/// prefers those of the lock except for `update`: some names, or all if empty.
/// Those who want versions that are not compatible get one each.
fn resolve(root: &Manifest, update: Option<&[String]>) -> Res<Packages> {
    let mut lock = read_lock(&root.dir)?;
    if let Some(names) = update {
        lock.retain(|(name, _), _| !names.is_empty() && !names.contains(name));
    }
    let mut fetcher = Fetcher::new()?;
    let mut chosen = Lock::new();
    // Packages by path. Others use them too if they accept their version.
    let mut local: BTreeMap<Id, Manifest> = BTreeMap::new();
    let mut addresses: HashMap<String, String> = HashMap::new();
    for _ in 0..100 {
        // Walk the dependencies with what has been chosen so far.
        let known_local = local.len();
        let mut found: BTreeMap<Id, (Manifest, BTreeMap<String, Id>)> = BTreeMap::new();
        let mut wants: BTreeMap<String, Vec<Want>> = BTreeMap::new();
        let top = (String::new(), root.version);
        let mut queue = VecDeque::from([(top.clone(), root.clone())]);
        while let Some((id, manifest)) = queue.pop_front() {
            if found.contains_key(&id) {
                continue;
            }
            if let Some(lume) = manifest.lume.filter(|v| *v > this_lume()) {
                let or = if chosen.contains_key(&id) { format!(", or try lume update {}", manifest.name) } else { String::new() };
                return Err(format!("{} {} needs Lume {lume}, and this is {}: {UPDATE_LUME}{or}", manifest.name, manifest.version, this_lume()));
            }
            let mut names = BTreeMap::new();
            for (alias, Dependency { package, wanted, source }) in &manifest.dependencies {
                if *package == root.name {
                    return Err(format!("{} needs {package}, which is this same package", manifest.name));
                }
                let fits = |id: &&Id| id.0 == *package && wanted.accepts(id.1);
                let dep = if let Source::Path(path) = source {
                    if id != top && !local.contains_key(&id) {
                        return Err(format!("{} asks for {package} by its path, which only works in a program", manifest.name));
                    }
                    let m = Manifest::read(path)?;
                    if m.name != *package {
                        return Err(format!("the package in {} is {}, not {package}", path.display(), m.name));
                    }
                    if !wanted.accepts(m.version) {
                        return Err(format!("{} wants {package} {}, and {} has {}", manifest.name, wanted.text, path.display(), m.version));
                    }
                    let id = (m.name.clone(), m.version);
                    if let Some(other) = local.get(&id).filter(|o| o.dir.canonicalize().ok() != m.dir.canonicalize().ok()) {
                        return Err(format!("{package} comes from two places: {} and {}", other.dir.display(), m.dir.display()));
                    }
                    local.entry(id.clone()).or_insert(m);
                    id
                } else if let Some(id) = local.keys().rfind(fits) {
                    id.clone()
                } else {
                    let want = Want { by: manifest.name.clone(), wanted: wanted.clone(), source: source.clone() };
                    wants.entry(package.clone()).or_default().push(want);
                    let Some(id) = chosen.keys().rfind(fits) else { continue };
                    id.clone()
                };
                let m = match (local.get(&dep), chosen.get(&dep)) {
                    (Some(m), _) => m.clone(),
                    (None, Some(p)) => {
                        let m = Manifest::read(&fetcher.files(&dep, p)?)?;
                        if (&m.name, m.version) != (&dep.0, dep.1) {
                            return Err(format!("the tag {}{} of {} has the package {} {}", tag_prefix(split_folder(&p.git).1), dep.1, p.git, m.name, m.version));
                        }
                        m
                    }
                    _ => unreachable!(),
                };
                names.insert(alias.clone(), dep.clone());
                queue.push_back((dep, m));
            }
            found.insert(id, (manifest, names));
        }
        // Then choose again, now that all the needs of those versions are known.
        let mut next = Lock::new();
        for (name, wants) in &wants {
            choose(name, wants, &lock, &mut addresses, &mut fetcher, &mut next)?;
        }
        if next == chosen && local.len() == known_local {
            if !root.name.is_empty() {
                write_lock(&root.dir, &chosen)?;
            }
            return Ok(name_packages(found, &top, &chosen));
        }
        chosen = next;
    }
    Err("the dependencies ask for versions that change each other without end: fix one with \"=1.2.3\"".into())
}
/// Adds to `next` the versions of a package that its users need.
fn choose(
    name: &String,
    wants: &[Want],
    lock: &Lock,
    addresses: &mut HashMap<String, String>,
    fetcher: &mut Fetcher,
    next: &mut Lock,
) -> Res<()> {
    let mut place: Option<String> = None;
    for w in wants {
        let url = match &w.source {
            Source::Git(url) => url.clone(),
            _ => match (lock.iter().find(|p| p.0 .0 == *name), addresses.get(name)) {
                (Some((_, p)), _) => p.git.clone(),
                (None, Some(url)) => url.clone(),
                _ => {
                    let url = fetcher.find_in_index(name)?;
                    addresses.insert(name.clone(), url.clone());
                    url
                }
            },
        };
        if let Some(other) = place.as_ref().filter(|p| !same_place(p, &url)) {
            return Err(format!("{name} comes from two places: {other} and, for {}, {url}", w.by));
        }
        place.get_or_insert(url);
    }
    let Some(place) = place else { return Ok(()) };
    let mut lines: BTreeMap<Version, Vec<&Want>> = BTreeMap::new();
    let mut open = vec![];
    for w in wants {
        match w.wanted.line() {
            Some(line) => lines.entry(line).or_default().push(w),
            None => open.push(w),
        }
    }
    // Those who accept anything come last, to share what others need.
    let groups = lines.into_values().chain(open.into_iter().map(|w| vec![w]));
    for (i, group) in groups.enumerate() {
        let fits = |id: &&Id| id.0 == *name && group.iter().all(|w| w.wanted.accepts(id.1));
        if i > 0 && group[0].wanted.line().is_none() && next.keys().any(|id| fits(&id)) {
            continue;
        }
        if let Some((id, p)) = lock.iter().rfind(|(id, p)| fits(id) && same_place(&p.git, &place)) {
            next.insert(id.clone(), p.clone());
            continue;
        }
        let versions = fetcher.versions(&place)?;
        let (mut found, mut newer) = (None, None);
        for (v, commit) in versions.iter().rev().filter(|v| group.iter().all(|w| w.wanted.accepts(v.0))) {
            let Some(lume) = fetcher.needs(&place, commit)? else {
                found = Some((v, commit));
                break;
            };
            newer.get_or_insert(format!("{name} {v} needs Lume {lume}, and this is {}", this_lume()));
        }
        if let (Some(why), None) = (&newer, found) {
            return Err(format!("{why}: {UPDATE_LUME}"));
        }
        let Some((version, commit)) = found else {
            let who: Vec<String> = group.iter().map(|w| format!("{} wants {}", w.by, w.wanted.text)).collect();
            let there: Vec<String> = versions.iter().map(|v| v.0.to_string()).collect();
            let there = if there.is_empty() { "none, which are tags such as v1.0.0".into() } else { there.join(", ") };
            return Err(format!("no version of {name} fits: {}. There are: {there}", who.join(", ")));
        };
        if let Some(why) = newer.filter(|why| fetcher.fetched.insert(why.clone())) {
            eprintln!("{why}: using {name} {version}");
        }
        next.insert((name.clone(), *version), Locked { git: place.clone(), commit: commit.clone() });
    }
    Ok(())
}
fn name_packages(found: BTreeMap<Id, (Manifest, BTreeMap<String, Id>)>, top: &Id, chosen: &Lock) -> Packages {
    let ids: Vec<Id> = found.keys().cloned().collect();
    let key = |id: &Id| {
        let several = ids.iter().filter(|other| other.0 == id.0).count() > 1;
        if several && id != top { format!("{} {}", id.0, id.1) } else { id.0.clone() }
    };
    let package = |(id, (m, names)): (Id, (Manifest, BTreeMap<String, Id>))| {
        let from = chosen.get(&id).map_or(m.dir.display().to_string(), |p| p.git.clone());
        let dependencies = names.iter().map(|(alias, id)| (alias.clone(), key(id))).collect();
        (key(&id), Package { dir: m.dir, dependencies, name: m.name, version: m.version, from })
    };
    found.into_iter().map(package).collect()
}
/// The packages that code in `dir` can import.
pub fn packages_for(dir: &Path) -> Res<Packages> {
    let dir = if dir == Path::new("") { Path::new(".") } else { dir };
    let Some(m) = Manifest::find(dir)? else { return Ok(Packages::new()) };
    let mut packages = resolve(&m, None)?;
    // The tests of a library import it by its name, like any other program.
    let outside = dir.canonicalize().is_ok_and(|d| m.dir.canonicalize().is_ok_and(|top| d != top && !d.starts_with(top.join("src"))));
    if outside && m.dir.join("src/lib.lume").is_file() && !packages.contains_key(&m.name) {
        let top = packages.get_mut("").unwrap();
        top.dependencies.insert(m.name.clone(), m.name.clone());
        let me = Package { dir: m.dir.clone(), dependencies: top.dependencies.clone(), name: m.name.clone(), version: m.version, from: String::new() };
        packages.insert(m.name, me);
    }
    Ok(packages)
}
/// The command that a package brings, as the program of its own packages. The version is that
/// of the project if it uses the package, and the newest one if not.
pub fn command(name: &str) -> Res<(Packages, PathBuf)> {
    let here = Manifest::find(Path::new("."))?.filter(|m| m.dependencies.contains_key(name));
    let mut packages = if let Some(m) = here {
        resolve(&m, None)?
    } else {
        check_name(name)?;
        let any = Dependency { package: name.into(), wanted: Wanted::parse("*")?, source: Source::Index };
        // Without a name, it leaves no lock.
        let nobody = Manifest { dir: home()?, name: String::new(), version: Version(0, 0, 0), lume: None, dependencies: BTreeMap::from([(name.into(), any)]) };
        resolve(&nobody, Some(&[]))?
    };
    let package = packages[&packages[""].dependencies[name]].clone();
    let file = package.dir.join("src/main.lume");
    if !file.is_file() {
        return Err(format!("the package {name} has no command, which would be its src/main.lume"));
    }
    packages.insert(String::new(), package);
    Ok((packages, file))
}
/// The folder of the project and its files with tests.
pub fn tests() -> Res<(PathBuf, Vec<String>)> {
    let m = project()?;
    let found = std::fs::read_dir(m.dir.join("tests")).map_err(|_| "there is no folder tests here".to_string())?;
    let names = found.filter_map(|f| f.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".lume"));
    let mut files: Vec<String> = names.map(|n| format!("tests/{n}")).collect();
    files.sort();
    if files.is_empty() { Err("the folder tests has no files that end in .lume".into()) } else { Ok((m.dir, files)) }
}

// ---- commands ----

fn project() -> Res<Manifest> {
    Manifest::find(Path::new("."))?.ok_or(format!("there is no {MANIFEST} here: create a project with lume new NAME"))
}
pub fn new(name: &str, lib: bool) -> Res<()> {
    check_name(name)?;
    let dir = Path::new(name);
    if dir.exists() {
        return Err(format!("{name} already exists"));
    }
    let (file, code) = if lib {
        ("lib.lume", "def hello(name: String) -> String\n  \"Hello #{name}\"\nend\n")
    } else {
        ("main.lume", "puts \"Hello\"\n")
    };
    let write = |path: &str, text: &str| {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| std::fs::write(&path, text))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    write(MANIFEST, &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nlume = \"{}\"\n\n[dependencies]\n", this_lume()))?;
    write(&format!("src/{file}"), code)?;
    if lib {
        let test = format!("import {name}\n\ntest \"says hello\" do\n  assert {name}.hello(\"Ana\") == \"Hello Ana\"\nend\n");
        write(&format!("tests/{name}.lume"), &test)?;
    }
    write(".gitignore", "/build\n")?;
    println!("Created {name}. Next: cd {name} && {}", if lib { "lume test" } else { "lume run" });
    Ok(())
}
/// What `lume repl` opens in a project.
pub fn console() -> Option<PathBuf> {
    let m = project().ok()?;
    Some(m.dir.join("src/console.lume")).filter(|f| f.is_file())
}
/// Changes the manifest, and puts it back if the dependencies no longer work.
fn edit(m: &Manifest, change: impl Fn(&mut Vec<String>) -> Res<()>) -> Res<Packages> {
    let path = m.dir.join(MANIFEST);
    let old = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = old.lines().map(String::from).collect();
    change(&mut lines)?;
    let text = lines.join("\n") + "\n";
    let next = Manifest::parse(&text, &m.dir)?;
    let packages = resolve(&next, None)?;
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(packages)
}
/// The lines of the manifest with dependencies, after the name of the section.
fn section(lines: &[String]) -> Option<std::ops::Range<usize>> {
    let start = lines.iter().position(|l| l.trim() == "[dependencies]")? + 1;
    let len = lines[start..].iter().position(|l| l.trim_start().starts_with('['));
    Some(start..len.map_or(lines.len(), |n| start + n))
}
fn is_line_of(line: &str, name: &str) -> bool {
    line.split_once('=').is_some_and(|(key, _)| key.trim() == name)
}
pub fn add(name: &str, options: &[&str]) -> Res<()> {
    check_name(name)?;
    let m = project()?;
    let (mut place, mut version, mut alias) = (None, None, name);
    for pair in options.chunks(2) {
        match pair {
            ["--as", value] => {
                check_name(value)?;
                alias = value;
            }
            [key @ ("--git" | "--path"), value] if place.is_none() => place = Some((&key[2..], *value)),
            ["--version", value] => version = Some(*value),
            _ => return Err("usage: lume add NAME [--version 1.2] [--as OTHER_NAME] [--git URL | --path DIR]".into()),
        }
    }
    let line = |version: Option<&str>| {
        if let (None, true) = (place, alias == name) {
            return format!("{name} = {}", quote(version.unwrap_or("*")));
        }
        let package = Some(("package", name)).filter(|_| alias != name);
        let version = version.or(if place.is_none() { Some("*") } else { None }).map(|v| ("version", v));
        let fields: Vec<String> = [package, place, version].iter().flatten().map(|(k, v)| format!("{k} = {}", quote(v))).collect();
        format!("{alias} = {{ {} }}", fields.join(", "))
    };
    let put = |text: String| {
        move |lines: &mut Vec<String>| {
            if section(lines).is_none() {
                lines.extend(["".into(), "[dependencies]".into()]);
            }
            let range = section(lines).unwrap();
            match range.clone().find(|i| is_line_of(&lines[*i], alias)) {
                Some(i) => lines[i] = text.clone(),
                None => {
                    let end = range.clone().rev().find(|i| !lines[*i].trim().is_empty()).map_or(range.start, |i| i + 1);
                    lines.insert(end, text.clone());
                }
            }
            Ok(())
        }
    };
    let packages = edit(&m, put(line(version)))?;
    let found = packages[&packages[""].dependencies[alias]].version;
    if version.is_none() && !matches!(place, Some(("path", _))) {
        // Later versions that may break something need a decision.
        edit(&m, put(line(Some(&format!("{}.{}", found.0, found.1)))))?;
    }
    println!("Added {name} {found}");
    Ok(())
}
pub fn remove(name: &str) -> Res<()> {
    let m = project()?;
    let change = |lines: &mut Vec<String>| {
        let i = section(lines).and_then(|mut r| r.find(|i| is_line_of(&lines[*i], name)));
        lines.remove(i.ok_or(format!("{name} is not in the [dependencies] of {MANIFEST}"))?);
        Ok(())
    };
    edit(&m, change)?;
    println!("Removed {name}");
    Ok(())
}
pub fn update(names: &[&str]) -> Res<()> {
    let m = project()?;
    let old = read_lock(&m.dir)?;
    if let Some(n) = names.iter().find(|n| !old.keys().any(|id| id.0 == ***n)) {
        return Err(format!("{n} is not in {LOCK}"));
    }
    resolve(&m, Some(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>()))?;
    let new = read_lock(&m.dir)?;
    let mut changed = false;
    for name in old.keys().chain(new.keys()).map(|id| &id.0).collect::<BTreeSet<_>>() {
        let show = |lock: &Lock| {
            let versions: Vec<String> = lock.keys().filter(|id| id.0 == *name).map(|id| id.1.to_string()).collect();
            if versions.is_empty() { "nothing".into() } else { versions.join(" and ") }
        };
        if show(&old) != show(&new) {
            println!("{name}: {} -> {}", show(&old), show(&new));
            changed = true;
        }
    }
    if !changed {
        println!("Everything is up to date");
    }
    Ok(())
}
pub fn list() -> Res<()> {
    let packages = resolve(&project()?, None)?;
    for (_, p) in packages.iter().filter(|p| !p.0.is_empty()) {
        println!("{} {} ({})", p.name, p.version, p.from);
    }
    Ok(())
}
/// The files where the project starts: its program, its library or both, in this order.
pub fn entries() -> Res<(Manifest, Vec<PathBuf>)> {
    let m = project()?;
    // Shorter in errors.
    let here = std::env::current_dir().and_then(|d| d.canonicalize()).unwrap_or_default();
    let short = |file: PathBuf| file.strip_prefix(&here).map(Path::to_path_buf).unwrap_or(file);
    let files: Vec<PathBuf> = ["src/main.lume", "src/lib.lume"].iter().map(|f| m.dir.join(f)).filter(|f| f.is_file()).map(short).collect();
    if files.is_empty() { Err(format!("{} has no src/main.lume or src/lib.lume", m.name)) } else { Ok((m, files)) }
}
/// Tags the current version, which is all that publishing needs.
pub fn publish(m: &Manifest) -> Res<()> {
    if !m.dir.join("src/lib.lume").is_file() {
        return Err("only packages with a src/lib.lume can be published".into());
    }
    if let Some((name, _)) = m.dependencies.iter().find(|d| matches!(d.1.source, Source::Path(_))) {
        return Err(format!("{name} is a dependency by path, which others do not have"));
    }
    if !git(&m.dir, &["status", "--porcelain", "--", "."])?.is_empty() {
        return Err("there are changes that are not in git yet".into());
    }
    // Where it is in its repository, which ends with a / if it is not at the top.
    let prefix = git(&m.dir, &["rev-parse", "--show-prefix"])?;
    let folder = Some(prefix.trim_end_matches('/')).filter(|f| !f.is_empty());
    let tag = format!("{}{}", tag_prefix(folder), m.version);
    if !git(&m.dir, &["ls-remote", "--tags", "origin", &format!("refs/tags/{tag}")])?.is_empty() {
        return Err(format!("{tag} is already published: change the version in {MANIFEST}"));
    }
    if git(&m.dir, &["rev-parse", "-q", "--verify", &format!("refs/tags/{tag}")]).is_err() {
        git(&m.dir, &["tag", &tag])?;
    }
    git(&m.dir, &["push", "-q", "origin", &format!("refs/tags/{tag}")])?;
    let mut url = git(&m.dir, &["remote", "get-url", "origin"])?;
    if let Some(folder) = folder {
        url += &format!("#{folder}");
    }
    println!("Published {} {} at {url}", m.name, m.version);
    println!("To use it by name, add packages/{}.toml to {INDEX}. Until then: lume add {} --git {url}", m.name, m.name);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        let v = |s| Version::parse(s).unwrap();
        let fits = |w, s| Wanted::parse(w).unwrap().accepts(v(s));
        for (w, yes, no) in [
            ("1.2", ["1.2.0", "1.9.3"], ["1.1.9", "2.0.0"]),
            ("1", ["1.0.0", "1.9.9"], ["0.9.9", "2.0.0"]),
            ("0.3", ["0.3.0", "0.3.9"], ["0.2.9", "0.4.0"]),
            ("0.0", ["0.0.0", "0.0.9"], ["0.1.0", "1.0.0"]),
            ("0", ["0.0.1", "0.9.0"], ["1.0.0", "2.0.0"]),
            ("=1.2.3", ["1.2.3", "1.2.3"], ["1.2.2", "1.2.4"]),
        ] {
            assert!(yes.iter().all(|s| fits(w, s)) && !no.iter().any(|s| fits(w, s)), "{w}");
        }
        assert!(fits("*", "9.9.9") && v("1.10.0") > v("1.9.0"));
        for bad in ["", "1.", "a", "1.2.3.4", "=1.2", "^1", "01.2", "1.2-beta", "+1"] {
            assert!(Wanted::parse(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn manifests() {
        let parse = |s: &str| Manifest::parse(&format!("[package]\nname=\"a\"\nversion=\"1.0.0\"\n[dependencies]\n{s}"), Path::new("/x"));
        assert!(parse("b = \"1.0\"\nc = { git = \"https://x/y\", version = \"2\" }").is_ok());
        for bad in ["B = \"1\"", "http = \"1\"", "end = \"1\"", "b = { gti = \"https://x\" }", "b = { git = \"ext::sh -c x\" }", "b = { git = \"--upload-pack=x\" }"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let lume = |v: &str| Manifest::parse(&format!("[package]\nname=\"a\"\nversion=\"1.0.0\"\nlume={v}"), Path::new("/x")).map(|m| m.lume);
        assert!(lume("\"0.1.3\"") == Ok(Some(Version(0, 1, 3))) && lume("\"0.1\"").is_err() && lume("1").is_err());
    }
}
