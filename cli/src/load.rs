//! Finds the files of a program: those that it requires and the packages that
//! it imports.
use crate::check::{def_key, Program};
use crate::package::Packages;
use crate::syntax::*;
use crate::texts::Language;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Packages that come with the compiler.
const STANDARD: &[(&str, &str)] = &[
    ("base64", include_str!("../std/base64.lume")),
    ("cache", include_str!("../std/cache.lume")),
    (CORE, include_str!("../std/core.lume")),
    ("crypto", include_str!("../std/crypto.lume")),
    ("http", include_str!("../std/http.lume")),
    ("json", include_str!("../std/json.lume")),
    ("markdown", include_str!("../std/markdown.lume")),
    ("net", include_str!("../std/net.lume")),
    ("png", include_str!("../std/png.lume")),
    ("process", include_str!("../std/process.lume")),
    ("sql", include_str!("../std/sql.lume")),
    ("time", include_str!("../std/time.lume")),
    ("test", include_str!("../std/test.lume")),
    ("xml", include_str!("../std/xml.lume")),
    ("zlib", include_str!("../std/zlib.lume")),
];

/// The package that every program has, without an import.
const CORE: &str = "core";

/// Embedded Lume: what the name of a template ends with, after `.html`.
const TEMPLATE: &str = ".elume";

const LOOSE: &str = "only the main file can have statements outside of a function";

pub fn is_standard(name: &str) -> bool {
    STANDARD.iter().any(|p| p.0 == name)
}

#[derive(Default)]
pub struct Loader {
    /// Names to show in errors. The first one is the main file or the console.
    pub names: Vec<String>,
    /// The main file, if others can require it too.
    pub entry: Option<PathBuf>,
    ids: HashMap<PathBuf, u32>,
    /// The file that each package starts with.
    loaded: HashMap<String, u32>,
    /// What the project can import, besides the standard packages.
    packages: Packages,
    /// Whether the main file can have a `test`.
    pub testing: bool,
}

/// Checks that a constant does not need itself.
fn ends<'a>(prog: &'a Program, value: &Expr, open: &mut Vec<&'a str>) -> Res<()> {
    match &value.kind {
        Kind::Neg(a) | Kind::Not(a) => ends(prog, a, open),
        Kind::Bin(_, a, b) => ends(prog, a, open).and_then(|_| ends(prog, b, open)),
        Kind::Const(n) => {
            let Some(c) = prog.constant(n, value.line) else { return err(value.line, format!("unknown constant {n}")) };
            if open.contains(&c.name.as_str()) {
                return err(value.line, format!("the value of {n} depends on itself"));
            }
            open.push(&c.name);
            ends(prog, &c.value, open)?;
            open.pop();
            Ok(())
        }
        _ => Ok(()),
    }
}
/// The methods with a body that some interfaces give to `to`, as `#save` or `.all`, and the
/// interface where each one is written.
fn given(prog: &Program, includes: &[Include], to: &str) -> Res<BTreeMap<String, String>> {
    let mut all: Vec<String> = vec![];
    for i in includes {
        let full = prog.full(&i.name, i.line);
        if !prog.interfaces.contains_key(&full) {
            return err(i.line, format!("include needs an interface, and {} is not one", i.name));
        }
        if all.contains(&full) {
            return err(i.line, format!("{} is already included", i.name));
        }
        if prog.chain(vec![full.clone()]).iter().any(|i| i == to) {
            return err(i.line, format!("{to} includes itself"));
        }
        all.push(full);
    }
    let mut have: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for i in prog.chain(all) {
        for (key, _) in ["#", "."].iter().flat_map(|mark| prog.methods(&i, mark)).filter(|d| d.1.body.is_some()) {
            have.entry(key[i.len()..].into()).or_default().push(i.clone());
        }
    }
    // What the type has of its own comes first.
    let field = |name: &str| prog.structs.get(to).is_some_and(|s| s.fields.iter().any(|f| Some(f.0.as_str()) == name.strip_prefix('#')));
    have.retain(|name, _| !prog.defs.contains_key(&format!("{to}{name}")) && !field(name));
    for (name, from) in &have {
        if let Some(other) = prog.clash(from) {
            let line = includes.iter().rev().find(|i| prog.chain(vec![prog.full(&i.name, i.line)]).contains(other)).unwrap().line;
            return err(line, format!("{} and {other} both have '{}': write one in {to}", from[0], &name[1..]));
        }
    }
    Ok(have.into_iter().map(|(name, from)| (name, from[0].clone())).collect())
}
/// Copies the methods of each interface to the types that include it. In the console any of
/// them can have changed, so it starts again.
fn include(prog: &mut Program) -> Res<()> {
    prog.defs.retain(|_, d| d.from.is_none());
    for (name, includes) in prog.parents.iter().filter(|p| prog.interfaces.contains_key(p.0)) {
        given(prog, includes, name)?;
    }
    let mut new: BTreeMap<String, Def> = BTreeMap::new();
    for s in prog.structs.values() {
        for (name, from) in given(prog, &s.includes, &s.name)? {
            // With the values of its parameters, which are functions too.
            let key = format!("{from}{name}");
            let values = format!("{key}(");
            for (key, d) in prog.defs.get_key_value(&key).into_iter().chain(prog.defs.range(values.clone()..).take_while(|d| d.0.starts_with(&values))) {
                let own = format!("{}{}", s.name, &key[from.len()..]);
                let copy = Def { name: if d.owner.is_some() { d.name.clone() } else { own.clone() }, owner: d.owner.as_ref().map(|_| s.name.clone()), from: Some(from.clone()), ..d.clone() };
                new.insert(own, copy);
            }
        }
        let mut near = prog.chain(s.includes.iter().map(|i| prog.full(&i.name, i.line)).collect());
        near.push(s.name.clone());
        if near.iter().any(|i| prog.added_types.contains(i)) {
            let (hash, dot) = (format!("{}#", s.name), format!("{}.", s.name));
            prog.added.extend(new.keys().filter(|k| k.starts_with(&hash) || k.starts_with(&dot)).cloned());
        }
    }
    prog.defs.append(&mut new);
    Ok(())
}

/// Adds to the structs what the macros that they use have. What a struct has of its own comes
/// first.
fn expand(file: &mut File, prog: &mut Program) -> Res<()> {
    // In the console an interface can be defined again, without those that it had.
    for (line, name) in &file.interfaces {
        let prefix = format!("{}.", prog.full(name.rsplit('.').next().unwrap(), *line));
        prog.macros.retain(|key, m| m.of.is_none() || !key.starts_with(&prefix));
    }
    prog.parents.extend(file.parents.iter().cloned());
    for m in &file.macros {
        let name = prog.macro_key(m);
        // The console can define it again.
        if prog.macros.get(&name).is_some_and(|old| old.line != m.line && file_of(m.line) != 0) {
            return err(m.line, format!("the macro '{}' is already defined", m.name));
        }
        prog.macros.insert(name, m.clone());
    }
    for s in &mut file.structs {
        let own = s.fields.len();
        let mut again: Vec<Def> = vec![];
        for u in &s.uses {
            let m = prog.used(s, u)?;
            let (fields, defs) = m.expand(u, &prog.full(&u.ty, u.line), &s.name, &s.params)?;
            let has = |s: &StructDef, file: &[Def], name: &str| s.fields.iter().any(|f| f.0 == name) || file.iter().any(|d| d.owner.as_ref() == Some(&s.name) && d.name == name);
            let mut skipped = vec![];
            for f in fields {
                if has(s, &file.defs, &f.0) {
                    skipped.push(default_key(&s.name, &f.0));
                } else {
                    let after = s.fields.len() - own;
                    s.fields.insert(u.at + after, f);
                }
            }
            again.extend(defs.iter().filter(|d| joins(d) && file.defs.iter().any(|o| joins(o) && o.owner == d.owner && o.name == d.name && o.params == d.params)).cloned());
            let new: Vec<Def> = defs.into_iter().filter(|d| !skipped.contains(&d.name) && (d.owner.is_none() || !has(s, &file.defs, &d.name))).collect();
            file.defs.extend(new);
        }
        for d in again {
            join(&mut file.defs, d);
        }
    }
    Ok(())
}

/// `lume dev` tries again when it appears or changes.
pub fn wait_for(path: &Path) {
    path.to_str().into_iter().for_each(lume_runtime::dev::watch);
}
/// Whether another use of a macro can add more to it: it gives nothing back.
fn joins(d: &Def) -> bool {
    d.at.is_some() && d.owner.is_some() && !d.on_type && d.ret.as_ref().is_none_or(|r| *r == TypeAst::Name("Nil".into())) && !d.is_default() && !d.params.iter().any(|p| p.0.starts_with('*'))
}
/// Several uses of a macro can have the same method: it runs what each one has, in their order.
fn join(defs: &mut Vec<Def>, mut d: Def) {
    // The mark of `add!` stays at the end.
    let part = |name: &str, n: usize| format!("{n} {name}");
    let call = |d: &Def, n: usize| {
        let name = |name: &str| Expr { line: d.line, kind: Kind::Name(name.into()) };
        let block = d.params.iter().find_map(|(_, ty)| if let TypeAst::Block(types, _) = ty { Some(types.len()) } else { None });
        let block = block.map(|count| {
            let params: Vec<String> = (0..count).map(|i| format!("(value {i})")).collect();
            let args = params.iter().map(|p| (None, name(p))).collect();
            Block { params, body: vec![Expr { line: d.line, kind: Kind::Call { recv: None, name: "yield".into(), args, block: None } }] }
        });
        let args = d.params.iter().filter(|p| !matches!(p.1, TypeAst::Block(..))).map(|p| (None, name(&p.0))).collect();
        Expr { line: d.line, kind: Kind::Call { recv: Some(Box::new(name("self"))), name: part(&d.name, n), args, block } }
    };
    let i = defs.iter().position(|o| o.owner == d.owner && o.name == d.name).unwrap();
    let first = part(&d.name, 1);
    if !defs.iter().any(|o| o.owner == d.owner && o.name == first) {
        let all = Def { body: Some(vec![call(&d, 1)]), ..defs[i].clone() };
        let one = std::mem::replace(&mut defs[i], all);
        defs.push(Def { name: first, ..one });
    }
    let calls = defs[i].body.as_mut().unwrap();
    calls.push(call(&d, calls.len() + 1));
    d.name = part(&d.name, calls.len());
    defs.push(d);
}

impl Loader {
    pub fn new(packages: Packages) -> Self {
        Loader { packages, ..Default::default() }
    }
    /// What the main file can import.
    /// The files that it has read, also if there is an error in one.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        // The key of a folder of texts has more after it.
        self.ids.keys().map(|p| if p.is_file() { p } else { p.parent().unwrap_or(p) })
    }
    pub fn importable(&self) -> BTreeSet<String> {
        let own = self.packages.get("").into_iter().flat_map(|p| p.dependencies.keys().map(String::as_str));
        STANDARD.iter().map(|p| p.0).filter(|n| *n != CORE).chain(own).map(String::from).collect()
    }
    /// Adds a source file and everything it needs to `prog`. Returns its loose
    /// statements. `dir` is where its `require`s start from.
    pub fn main(&mut self, src: &str, dir: &Path, prog: &mut Program) -> Res<Body> {
        if self.names.is_empty() {
            self.names.push(String::new());
        }
        self.ids.clear();
        self.ids.extend(self.entry.iter().filter_map(|p| Some((p.canonicalize().ok()?, 0))));
        prog.added.clear();
        prog.added_types.clear();
        let mut file = parse(src, 0, &dir.display().to_string())?;
        self.requires(&file, dir, "", prog)?;
        self.package(CORE, 0, "", prog)?;
        if self.testing {
            self.package("test", 0, "", prog)?;
        }
        let scope = prog.files.entry(0).or_default();
        scope.imports.extend(self.imports(&file, ""));
        // What the console loaded still needs its folder in the lines after it.
        if !dir.as_os_str().is_empty() {
            scope.dir = dir.display().to_string();
        }
        expand(&mut file, prog)?;
        self.add(&file, prog)?;
        include(prog)?;
        prog.constants.values().try_for_each(|c| ends(prog, &c.value, &mut vec![&c.name]))?;
        Ok(file.main)
    }
    /// The main file of a package, to check it on its own.
    pub fn library(&mut self, src: &str, dir: &Path, prog: &mut Program) -> Res<()> {
        let body = self.main(src, dir, prog)?;
        body.first().map_or(Ok(()), |e| err(e.line, LOOSE))
    }
    /// The file at `path`, once.
    fn file(&mut self, path: &Path, line: u32, package: &str, prog: &mut Program) -> Res<()> {
        let read = |p: &Path| Ok::<_, std::io::Error>((p.canonicalize()?, std::fs::read_to_string(p)?));
        let (real, src) = read(path).or_else(|e| {
            wait_for(path);
            err(line, format!("cannot read {}: {e}", path.display()))
        })?;
        if self.ids.contains_key(&real) {
            return Ok(());
        }
        // Without the folder of the cache, which is private and differs elsewhere.
        let inside = self.packages.get(package).filter(|_| !package.is_empty()).and_then(|p| path.strip_prefix(&p.dir).ok());
        let name = inside.map_or(path.display().to_string(), |p| format!("{package}/{}", p.display()));
        let id = self.id(&name, line)?;
        self.ids.insert(real, id);
        let dir = path.parent().unwrap_or(Path::new(""));
        let place = dir.display().to_string();
        let file = match path.to_str().and_then(|p| p.strip_suffix(TEMPLATE)) {
            Some(name) => crate::html::template(&src, id, &place, name),
            None => parse(&src, id, &place),
        };
        let file = file.map_err(|mut e| {
            if let Some(why) = self.packages.get(package).and_then(|p| p.outdated()) {
                e.msg += &format!(". {why}");
            }
            e
        })?;
        self.source(file, id, dir, package, prog)
    }
    /// The type `name`, with the texts of the JSON files of a folder, once.
    fn texts(&mut self, folder: &Path, line: u32, name: &str, package: &str, prog: &mut Program) -> Res<()> {
        let cannot = |e: std::io::Error| Error { line, msg: format!("cannot read {}: {e}", folder.display()), incomplete: false };
        // Also if it fails, as the next one can be the right one.
        wait_for(folder);
        let key = folder.canonicalize().map_err(cannot)?.join(format!("{package} as {name}"));
        if self.ids.contains_key(&key) {
            return Ok(());
        }
        let mut paths = vec![];
        for entry in std::fs::read_dir(folder).map_err(cannot)? {
            paths.push(entry.map_err(cannot)?.path());
        }
        paths.retain(|p| p.extension().is_some_and(|e| e == "json"));
        paths.sort();
        let mut languages = vec![];
        for path in &paths {
            let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("").to_string();
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return err(line, format!("{} has to be called as its language, such as es.json or pt-BR.json", path.display()));
            }
            let src = std::fs::read_to_string(path).map_err(cannot)?;
            languages.push(Language { name, id: self.id(&path.display().to_string(), line)?, src });
        }
        let Some(first) = languages.first() else {
            return err(line, format!("{} has no texts: it needs a file for each language, such as es.json", folder.display()));
        };
        let id = first.id;
        self.ids.insert(key, id);
        self.source(crate::texts::file(name, &languages)?, id, folder, package, prog)
    }
    fn id(&mut self, name: &str, line: u32) -> Res<u32> {
        let known = self.names.iter().position(|n| n == name);
        let id = known.unwrap_or(self.names.len());
        if id >= MAX_FILES {
            return err(line, format!("a program can have up to {MAX_FILES} files"));
        }
        if known.is_none() {
            self.names.push(name.into());
        }
        Ok(id as u32)
    }
    fn source(&mut self, mut file: File, id: u32, dir: &Path, package: &str, prog: &mut Program) -> Res<()> {
        if let Some(e) = file.main.first() {
            return err(e.line, LOOSE);
        }
        self.requires(&file, dir, package, prog)?;
        let imports = self.imports(&file, package);
        prog.files.insert(id, Scope { package: package.into(), imports, dir: dir.display().to_string() });
        if !package.is_empty() {
            file.structs.iter_mut().for_each(|s| s.name = format!("{package}.{}", s.name));
            file.constants.iter_mut().for_each(|c| c.name = format!("{package}.{}", c.name));
            file.interfaces.iter_mut().for_each(|i| i.1 = format!("{package}.{}", i.1));
            file.records.iter_mut().for_each(|n| *n = format!("{package}.{n}"));
            file.parents.iter_mut().for_each(|p| p.0 = format!("{package}.{}", p.0));
            for d in file.defs.iter_mut().filter(|d| !d.name.starts_with(RENDER)) {
                match &mut d.owner {
                    Some(o) => *o = format!("{package}.{o}"),
                    None => d.name = format!("{package}.{}", d.name),
                }
            }
        }
        expand(&mut file, prog)?;
        self.add(&file, prog)
    }
    fn add(&self, file: &File, prog: &mut Program) -> Res<()> {
        let again = |key: &str, line: u32, old: u32| {
            let same = file_of(old) == file_of(line);
            let place = if same { "above".into() } else { format!("in {}", self.names[file_of(old) as usize]) };
            err(line, format!("'{key}' is already defined {place}"))
        };
        for (line, name) in &file.interfaces {
            if prog.added_types.contains(name) {
                return again(name, *line, prog.interfaces[name]);
            }
            prog.added_types.push(name.clone());
            prog.interfaces.insert(name.clone(), *line);
            // The console can define it again with other methods.
            prog.defs.retain(|key, _| !["#", "."].iter().any(|mark| key.starts_with(&format!("{name}{mark}"))));
            prog.records.remove(name);
        }
        prog.records.extend(file.records.iter().cloned());
        // A new definition may have other default values.
        let keys = file.defs.iter().map(def_key).chain(file.structs.iter().flat_map(|s| {
            let variants = s.variants.iter().map(|v| format!("{}.{}", s.name, v.0));
            variants.chain([s.name.clone()])
        }));
        let changed: Vec<String> = keys.map(|k| default_key(&k, "").trim_end_matches(')').into()).collect();
        prog.defs.retain(|key, _| !changed.iter().any(|k| key.starts_with(k.as_str())));
        for s in &file.structs {
            if prog.added_types.contains(&s.name) {
                let old = prog.structs.get(&s.name).map(|o| o.line).unwrap_or_else(|| prog.interfaces[&s.name]);
                return again(&s.name, s.line, old);
            }
            prog.added_types.push(s.name.clone());
            prog.structs.insert(s.name.clone(), s.clone());
        }
        for d in &file.defs {
            let key = def_key(d);
            if prog.added.contains(&key) {
                return again(&key, d.line, prog.defs[&key].line);
            }
            prog.added.push(key.clone());
            prog.defs.insert(key, d.clone());
        }
        for c in &file.constants {
            if prog.added_types.contains(&c.name) {
                let old = prog.constants.get(&c.name).map(|c| c.line).or(prog.structs.get(&c.name).map(|s| s.line));
                return again(&c.name, c.line, old.unwrap_or_else(|| prog.interfaces[&c.name]));
            }
            prog.added_types.push(c.name.clone());
            prog.constants.insert(c.name.clone(), c.clone());
        }
        if let Some((name, c)) = prog.constants.iter().find(|c| prog.structs.contains_key(c.0) || prog.interfaces.contains_key(c.0)) {
            return err(c.line, format!("{name} is already a type or an interface"));
        }
        if let Some((name, line)) = prog.interfaces.iter().find(|i| prog.structs.contains_key(i.0)) {
            return err(*line.max(&prog.structs[name].line), format!("{name} is already a type or an interface"));
        }
        Ok(())
    }
    fn requires(&mut self, file: &File, dir: &Path, package: &str, prog: &mut Program) -> Res<()> {
        let paths = file.requires.iter().map(|(line, path)| (line, path)).chain(file.texts.iter().map(|(line, path, _)| (line, path)));
        for (line, path) in paths {
            if !path.starts_with("./") && !path.starts_with("../") {
                return err(*line, format!("the path of a file starts with ./ or ../, and packages use import: import {path}"));
            }
        }
        for (line, path, name) in &file.texts {
            self.texts(&dir.join(path.strip_prefix("./").unwrap_or(path)), *line, name, package, prog)?;
        }
        for (line, path) in &file.requires {
            let path = path.strip_prefix("./").unwrap_or(path);
            self.file(&dir.join(format!("{}.lume", path.trim_end_matches(".lume"))), *line, package, prog)?;
        }
        for (line, path) in &file.templates {
            self.file(&PathBuf::from(format!("{path}{TEMPLATE}")), *line, package, prog)?;
        }
        for i in &file.imports {
            self.package(&i.name, i.line, package, prog)?;
        }
        Ok(())
    }
    /// What each name that a file of the package `by` imports means.
    fn imports(&self, file: &File, by: &str) -> HashMap<String, String> {
        let real = |name: &String| self.packages.get(by).and_then(|p| p.dependencies.get(name)).unwrap_or(name).clone();
        file.imports.iter().map(|i| (i.alias.clone(), real(&i.name))).collect()
    }
    /// Loads the package that `by` imports as `name`.
    fn package(&mut self, name: &str, line: u32, by: &str, prog: &mut Program) -> Res<()> {
        let declared = self.packages.get(by).and_then(|p| p.dependencies.get(name)).cloned();
        let Some(name) = declared.or(is_standard(name).then(|| name.to_string())) else {
            return err(line, format!("unknown package '{name}': add it with lume add {name}"));
        };
        let name = name.as_str();
        if self.loaded.get(name).is_some_and(|id| prog.files.contains_key(id)) {
            return Ok(());
        }
        let Some((_, src)) = STANDARD.iter().find(|p| p.0 == name) else {
            let path = self.packages[name].dir.join("src/lib.lume");
            // Before its files, because packages may import each other.
            let id = self.id(&format!("{name}/src/lib.lume"), line)?;
            self.loaded.insert(name.into(), id);
            prog.files.insert(id, Scope { package: name.into(), ..Default::default() });
            return self.file(&path, line, name, prog);
        };
        let id = self.id(&format!("{name} package"), line)?;
        self.loaded.insert(name.into(), id);
        self.source(parse(src, id, "")?, id, Path::new(""), name, prog)
    }
}
