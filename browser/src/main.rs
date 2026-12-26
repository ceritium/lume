//! Lume for a page: `run` and `fmt` take a program from the input. It has the same
//! compiler, but generates bytecode and interprets it.
#![allow(dead_code)]
#[path = "../../cli/src/check.rs"]
mod check;
#[path = "../../cli/src/codegen.rs"]
mod codegen;
#[path = "../../cli/src/fmt.rs"]
mod fmt;
#[path = "../../cli/src/hints.rs"]
mod hints;
#[path = "../../cli/src/html.rs"]
mod html;
#[path = "../../cli/src/load.rs"]
mod load;
#[path = "../../cli/src/natives.rs"]
mod natives;
#[path = "../../cli/src/package.rs"]
mod package;
#[path = "../../cli/src/program.rs"]
mod program;
#[path = "../../cli/src/syntax.rs"]
mod syntax;
#[path = "../../cli/src/texts.rs"]
mod texts;
mod pulley;

use std::path::Path;

fn main() {
    let src = std::io::read_to_string(std::io::stdin()).unwrap_or_default();
    let fail = |msg: String| -> ! {
        eprintln!("{msg}");
        std::process::exit(1)
    };
    if std::env::args().nth(1).as_deref() == Some("fmt") {
        return print!("{}", fmt::format(&src).unwrap_or_else(|e| fail(e.show(&[]))));
    }
    let file = Path::new("main.lume");
    let mut files = load::Loader::new(Default::default());
    let mut be = codegen::Backend::new(pulley::Pulley::new());
    let main = program::compile_file(&mut be, file, &src, &mut files).unwrap_or_else(|e| fail(program::show(file, &e, &files)));
    lume_runtime::set_files(files.names);
    std::process::exit(be.module.finish(main).run())
}
