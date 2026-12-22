//! Finds the files of a program: those that it requires and the packages that
//! it imports.
use crate::check::{def_key, Program};
use crate::syntax::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Packages that come with the compiler.
const STANDARD: &[(&str, &str)] = &[("http", include_str!("../std/http.lume"))];

#[derive(Default, Clone)]
pub struct Loader {
    /// Names to show in errors. The first one is the main file or the console.
    pub names: Vec<String>,
    ids: HashMap<PathBuf, u32>,
    packages: HashMap<String, u32>,
}

impl Loader {
    /// Adds a source file and everything it needs to `prog`. Returns its loose
    /// statements. `dir` is where its `require`s start from.
    pub fn main(&mut self, src: &str, dir: &Path, prog: &mut Program) -> Res<Body> {
        if self.names.is_empty() {
            self.names.push(String::new());
        }
        self.ids.clear();
        prog.added.clear();
        let file = parse(src, 0)?;
        self.requires(&file, dir, "", prog)?;
        let scope = prog.files.entry(0).or_default();
        scope.imports.extend(file.imports.iter().map(|i| (i.alias.clone(), i.name.clone())));
        self.add(&file, prog)?;
        Ok(file.main)
    }
    /// The file at `path`, once.
    fn file(&mut self, path: &Path, line: u32, package: &str, prog: &mut Program) -> Res<()> {
        let read = |p: &Path| Ok::<_, std::io::Error>((p.canonicalize()?, std::fs::read_to_string(p)?));
        let (real, src) = read(path).or_else(|e| err(line, format!("cannot read {}: {e}", path.display())))?;
        if self.ids.contains_key(&real) {
            return Ok(());
        }
        let id = self.id(&path.display().to_string(), line)?;
        self.ids.insert(real, id);
        self.source(&src, id, path.parent().unwrap_or(Path::new("")), package, prog)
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
    fn source(&mut self, src: &str, id: u32, dir: &Path, package: &str, prog: &mut Program) -> Res<()> {
        let mut file = parse(src, id)?;
        if let Some(e) = file.main.first() {
            return err(e.line, "only the main file can have statements outside of a function");
        }
        self.requires(&file, dir, package, prog)?;
        let imports = file.imports.iter().map(|i| (i.alias.clone(), i.name.clone())).collect();
        prog.files.insert(id, Scope { package: package.into(), imports });
        if !package.is_empty() {
            file.structs.iter_mut().for_each(|s| s.name = format!("{package}.{}", s.name));
            for d in &mut file.defs {
                match &mut d.owner {
                    Some(o) => *o = format!("{package}.{o}"),
                    None => d.name = format!("{package}.{}", d.name),
                }
            }
        }
        self.add(&file, prog)
    }
    fn add(&self, file: &File, prog: &mut Program) -> Res<()> {
        let old = |line: u32| self.names[file_of(line) as usize].as_str();
        for s in &file.structs {
            prog.structs.insert(s.name.clone(), s.clone());
        }
        for d in &file.defs {
            let key = def_key(d);
            if prog.added.contains(&key) {
                let line = prog.defs[&key].line;
                let place = if file_of(line) == file_of(d.line) { "above".into() } else { format!("in {}", old(line)) };
                return err(d.line, format!("'{key}' is already defined {place}"));
            }
            prog.added.push(key.clone());
            prog.defs.insert(key, d.clone());
        }
        Ok(())
    }
    fn requires(&mut self, file: &File, dir: &Path, package: &str, prog: &mut Program) -> Res<()> {
        for (line, path) in &file.requires {
            if !path.starts_with("./") && !path.starts_with("../") {
                return err(*line, format!("the path of a file starts with ./ or ../, and packages use import: import {path}"));
            }
            let path = path.strip_prefix("./").unwrap_or(path);
            self.file(&dir.join(format!("{}.lume", path.trim_end_matches(".lume"))), *line, package, prog)?;
        }
        for i in &file.imports {
            self.package(&i.name, i.line, prog)?;
        }
        Ok(())
    }
    fn package(&mut self, name: &str, line: u32, prog: &mut Program) -> Res<()> {
        if self.packages.get(name).is_some_and(|id| prog.files.contains_key(id)) {
            return Ok(());
        }
        let Some((_, src)) = STANDARD.iter().find(|p| p.0 == name) else {
            return err(line, format!("unknown package '{name}'"));
        };
        let id = self.id(&format!("{name} package"), line)?;
        self.packages.insert(name.into(), id);
        self.source(src, id, Path::new(""), name, prog)
    }
}
