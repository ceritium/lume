//! Compiles a whole program.
use crate::check::{self, Program};
use crate::codegen::{Backend, Callee};
use crate::load::Loader;
use crate::syntax;
use cranelift_module::{FuncId, Module};
use std::path::Path;

/// Checks a whole file and compiles what it uses, with direct calls. Returns its
/// main function.
pub fn compile_file<M: Module>(be: &mut Backend<M>, path: &Path, src: &str, files: &mut Loader) -> syntax::Res<FuncId> {
    let mut prog = Program::default();
    let body = files.main(src, path.parent().unwrap_or(Path::new("")), &mut prog)?;
    let (funcs, main) = check::check(&prog, &body, &[], false)?;
    for (name, f) in funcs.iter().filter(|f| !f.1.sig.open()) {
        be.funcs.insert(name.clone(), (Callee::Direct(None), f.sig.clone()));
    }
    let id = be.declare("main", &main.sig);
    be.define(id, &main, &[]);
    while let Some((name, id)) = be.called.pop() {
        be.define(id, &funcs[&name], &[]);
    }
    Ok(id)
}

/// An error with the name of its file.
pub fn show(main: &Path, e: &syntax::Error, files: &Loader) -> String {
    let msg = e.show(&files.names);
    if syntax::file_of(e.line) == 0 { format!("{}: {msg}", main.display()) } else { msg }
}
