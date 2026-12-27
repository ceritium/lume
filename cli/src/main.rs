mod check;
mod codegen;
mod dev;
mod editor;
mod fmt;
mod hints;
mod html;
mod load;
mod natives;
mod package;
mod program;
mod syntax;
mod texts;
mod touches;

use check::*;
use codegen::*;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{default_libcall_names, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use load::Loader;
use program::{compile_file, show};
use lume_runtime as rt;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

type Entry = unsafe extern "C" fn(*mut rt::Ctx) -> i64;

fn isa(pic: bool) -> Arc<dyn cranelift_codegen::isa::TargetIsa> {
    let mut f = settings::builder();
    f.set("opt_level", "speed").unwrap();
    f.set("is_pic", if pic { "true" } else { "false" }).unwrap();
    f.set("use_colocated_libcalls", "false").unwrap();
    cranelift_native::builder().expect("unsupported processor").finish(settings::Flags::new(f)).unwrap()
}

fn jit() -> Backend<JITModule> {
    let mut b = JITBuilder::with_isa(isa(false), default_libcall_names());
    macro_rules! export { ($($f:ident)*) => { $(b.symbol(stringify!($f), rt::$f as *const u8);)* } }
    export!(rt_mark rt_reset rt_loop rt_evacuate rt_harvest rt_memo rt_memo_id rt_memo_keep rt_copy rt_buf_value rt_alloc rt_array_new rt_array_try rt_array_grow rt_array_copy rt_hash_new rt_hash_find rt_hash_entry
        rt_hash_remove rt_hash_copy rt_str_concat rt_str_eq rt_str_cmp rt_str_size
        rt_array_slice rt_array_concat rt_array_reverse rt_array_sort
        rt_buf_start rt_buf_int rt_buf_float rt_buf_bool rt_buf_str rt_buf_finish rt_buf_print rt_buf_show rt_equal rt_clock
        rt_error rt_raise rt_blame rt_error_line rt_buf_depth rt_rescue rt_to_json rt_to_row rt_from_json rt_from_rows rt_serve rt_parallel);
    rt::NATIVES.iter().chain(lume_client::NATIVES).chain(lume_client::net::NATIVES).for_each(|(name, f)| _ = b.symbol(*name, *f as *const u8));
    Backend::new(JITModule::new(b))
}

fn build(path: &Path, src: &str, out: &Path, files: &mut Loader) -> Result<(), String> {
    let builder = ObjectBuilder::new(isa(true), "lume", default_libcall_names()).map_err(|e| e.to_string())?;
    let mut be = Backend::new(ObjectModule::new(builder));
    be.folders = Some(vec![]);
    let main = compile_file(&mut be, path, src, files).map_err(|e| show(path, &e, files))?;
    let (index, contents) = rt::embed::pack(&be.folders.take().unwrap())?;
    // int main() { rt_files(names); rt_embed(index, contents); return rt_run_main(lume_main); }
    {
        use cranelift_codegen::ir::{types::*, AbiParam, InstBuilder};
        let mut sig = be.module.make_signature();
        sig.returns.push(AbiParam::new(I32));
        let c_main = be.module.declare_function("main", Linkage::Export, &sig).unwrap();
        let mut run_sig = sig.clone();
        run_sig.params.push(AbiParam::new(I64));
        let run = be.module.declare_function("rt_run_main", Linkage::Import, &run_sig).unwrap();
        let mut ctx = be.module.make_context();
        ctx.func.signature = sig;
        let mut fctx = cranelift_frontend::FunctionBuilderContext::new();
        let mut b = cranelift_frontend::FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let block = b.create_block();
        b.switch_to_block(block);
        let names = be.literal(&files.names.join("\n"));
        let mut start = vec![("rt_files", vec![names])];
        if !index.is_empty() {
            start.push(("rt_embed", vec![be.literal(&index), be.bytes(&contents)]));
        }
        for (name, args) in start {
            let mut sig = be.module.make_signature();
            sig.params = vec![AbiParam::new(I64); args.len()];
            let f = be.module.declare_function(name, Linkage::Import, &sig).unwrap();
            let f = be.module.declare_func_in_func(f, b.func);
            let args: Vec<_> = args.iter().map(|a| {
                let data = be.module.declare_data_in_func(*a, b.func);
                b.ins().symbol_value(I64, data)
            }).collect();
            b.ins().call(f, &args);
        }
        let entry = be.module.declare_func_in_func(main, b.func);
        let entry = b.ins().func_addr(I64, entry);
        let run = be.module.declare_func_in_func(run, b.func);
        let call = b.ins().call(run, &[entry]);
        let code = b.inst_results(call)[0];
        b.ins().return_(&[code]);
        b.seal_all_blocks();
        let config = be.module.target_config();
        b.finalize(config);
        be.module.define_function(c_main, &mut ctx).unwrap();
    }
    let obj = out.with_extension("o");
    std::fs::write(&obj, be.module.finish().emit().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let lib = std::env::var("LUME_RUNTIME").map(Into::into).unwrap_or_else(|_| {
        // Through links, such as one in a folder of the PATH.
        let near = std::env::current_exe().and_then(|lume| lume.canonicalize()).unwrap().with_file_name("liblume_client.a");
        // Installed, it is in lib, next to the folder bin.
        if near.exists() { near } else { near.parent().unwrap().with_file_name("lib").join("liblume_client.a") }
    });
    let flags: &[&str] = if cfg!(target_os = "macos") {
        &["-Wl,-dead_strip", "-Wl,-x", "-lpthread", "-lm"]
    } else {
        &["-Wl,--gc-sections", "-s", "-lpthread", "-ldl", "-lm"]
    };
    let status = std::process::Command::new("cc")
        .args([obj.as_path(), &lib])
        .args(["-o".as_ref(), out.as_os_str()])
        .args(flags)
        .status()
        .map_err(|e| format!("cannot run cc: {e}"))?;
    let _ = std::fs::remove_file(&obj);
    if status.success() { Ok(()) } else { Err("linking failed".into()) }
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

// ---- console ----

struct Global {
    ty: Ty,
    cell: usize,
}
struct Console {
    be: Backend<JITModule>,
    prog: Program,
    files: Loader,
    globals: BTreeMap<String, Global>,
    ctx: rt::Ctx,
    /// Whether it hides the signatures of what it loads.
    quiet: bool,
}

impl Console {
    fn new(files: Loader) -> Self {
        rt::catch_interrupts();
        let mut be = jit();
        be.interrupt = Some(rt::INTERRUPTED.as_ptr() as usize);
        Console { be, prog: Program::default(), files, globals: BTreeMap::new(), ctx: rt::Ctx::new(), quiet: false }
    }
    /// `dir` is where the `require`s of the code start from.
    fn eval(&mut self, src: &str, dir: &Path) -> syntax::Res<()> {
        let mut prog = self.prog.clone();
        let body = self.files.main(src, dir, &mut prog)?;
        rt::set_files(self.files.names.clone());
        for (name, s) in &prog.structs {
            let changed = self.prog.structs.get(name).is_some_and(|old| old.params != s.params || old.fields != s.fields || old.variants != s.variants || self.prog.has_memo(name) != prog.has_memo(name));
            if changed {
                return syntax::err(s.line, format!("{} already exists with other fields; restart the console to change them", s.name));
            }
        }
        // Nothing is installed unless the whole program still type checks.
        let globals: Vec<(String, Ty)> = self.globals.iter().map(|(n, g)| (n.clone(), g.ty.clone())).collect();
        let (all, main) = check::check(&prog, &body, &globals, true)?;
        let funcs: BTreeMap<_, _> = all.iter().filter(|f| !f.1.open).collect();
        // Their values are inside of the functions that use them.
        let constant_changed = prog.constants.iter().any(|(n, c)| self.prog.constants.get(n).is_some_and(|old| old != c));
        let signature_changed = constant_changed
            || funcs.iter().any(|(n, f)| self.be.funcs.get(*n).is_some_and(|(_, old)| *old != f.sig));
        let defined = prog.added.clone();
        // Versions for some types that nothing uses now would be out of date later.
        self.be.funcs.retain(|n, _| funcs.contains_key(n) || !n.split_once('<').is_some_and(|(d, _)| defined.iter().any(|x| x == d)));
        let mut fresh = vec![];
        for (name, f) in &funcs {
            let known = self.be.funcs.get(*name);
            if signature_changed || known.is_none() || defined.contains(&f.def) {
                fresh.push((*name, *f));
            }
            let cell = match known {
                Some((Callee::Cell(c), _)) => *c,
                _ => Box::leak(Box::new(0usize)) as *mut usize as usize,
            };
            self.be.funcs.insert(name.to_string(), (Callee::Cell(cell), f.sig.clone()));
        }
        let mut compiled = vec![];
        for (name, f) in fresh {
            let id = self.be.declare(name, &f.sig);
            self.be.define(id, f, &[]);
            compiled.push((name, id));
        }
        self.prog = prog;
        let mut cells: Vec<(Var, usize)> = self.globals.values().enumerate().map(|(i, g)| (i, g.cell)).collect();
        let mut created = vec![];
        for (name, var) in Checker::top_level_names(&main) {
            let ty = main.vars[var].ty.clone();
            let cell = Box::leak(vec![0u64; ty.slots().max(1)].into_boxed_slice()).as_ptr() as usize;
            cells.push((var, cell));
            created.push((name, Global { ty, cell }));
        }
        let entry = self.be.declare("line", &main.sig);
        self.be.define(entry, &main, &cells);
        self.be.module.finalize_definitions().unwrap();
        for (name, id) in compiled {
            let Callee::Cell(cell) = self.be.funcs[name].0 else { unreachable!() };
            // Publishing the new version is a single atomic store.
            let code = self.be.module.get_finalized_function(id) as usize;
            unsafe { (*(cell as *const std::sync::atomic::AtomicUsize)).store(code, std::sync::atomic::Ordering::Release) };
        }
        for name in defined.iter().filter(|n| !self.quiet && !self.prog.defs[*n].is_default() && !n.contains(' ') && self.prog.files[&syntax::file_of(self.prog.defs[*n].line)].package.is_empty()) {
            // Of a function with many versions, the one for any type.
            let mine = || all.values().filter(|f| f.def == *name);
            if let Some(f) = mine().find(|f| f.open).or(mine().next()) {
                say(format!("=> {}", describe(name, &f.sig)));
            }
        }
        let entry: Entry = unsafe { std::mem::transmute(self.be.module.get_finalized_function(entry)) };
        rt::INTERRUPTED.store(false, std::sync::atomic::Ordering::Relaxed);
        self.ctx.forget();
        if unsafe { entry(&mut self.ctx) } != 0 {
            self.ctx.clear_buffers();
            say(format!("error: {}", self.ctx.error.take().map_or(String::new(), |e| e.to_string())));
        } else {
            self.globals.extend(created);
        }
        Ok(())
    }
    fn type_of(&self, src: &str) -> syntax::Res<Ty> {
        let file = syntax::parse(&format!("({src})"), 0, "")?;
        let globals: Vec<(String, Ty)> = self.globals.iter().map(|(n, g)| (n.clone(), g.ty.clone())).collect();
        let f = Checker::new(&self.prog)?.main(&file.main, &globals, true)?;
        let mut ty = Ty::Nil;
        scan(&f.body, &mut |e| {
            if let (TKind::Show(v), Ty::Nil) = (&e.kind, &ty) {
                ty = v.ty.clone();
            }
        });
        Ok(ty)
    }
    fn command(&mut self, line: &str) -> bool {
        let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
        match cmd {
            ":quit" | ":q" => return false,
            ":mem" => println!("=> {} KB in the console arena", self.ctx.arena_bytes() / 1024),
            ":type" => match self.type_of(arg) {
                Ok(t) => say(format!("=> {t}")),
                Err(e) => say(format!("error: {}", e.show(&self.files.names))),
            },
            ":load" => self.load(arg.trim()),
            _ => println!(":type EXPR   show a type without running it\n:load FILE   run a file here\n:mem         memory held by the console\n:quit        leave"),
        }
        true
    }
    fn load(&mut self, file: &str) {
        match std::fs::read_to_string(file) {
            Ok(src) => {
                let dir = Path::new(file).parent().unwrap_or(Path::new("")).to_path_buf();
                self.eval(&src, &dir).unwrap_or_else(|e| say(format!("error: {}", e.show(&self.files.names))))
            }
            Err(e) => say(format!("error: {file}: {e}")),
        }
    }
    /// What follows the cursor in code that ends there.
    fn cursor(&mut self, src: &str) -> Option<Cursor> {
        let mut prog = self.prog.clone();
        let body = self.files.main(src, Path::new(""), &mut prog).ok()?;
        let globals: Vec<(String, Ty)> = self.globals.iter().map(|(n, g)| (n.clone(), g.ty.clone())).collect();
        check::cursor(&prog, &body, &globals)
    }
    fn run(mut self, file: Option<&str>) {
        let color = editor::has_color();
        if editor::is_terminal() {
            let _ = rt::SHOW.set(editor::show);
        }
        if let Some(file) = file {
            self.quiet = true;
            self.load(file);
            self.quiet = false;
        }
        let config = rustyline::Config::builder().completion_type(rustyline::CompletionType::List).build();
        let mut rl = rustyline::Editor::with_config(config).unwrap();
        rl.set_helper(Some(editor::Helper { console: self.into(), pending: String::new(), color }));
        loop {
            let first = rl.helper().unwrap().pending.is_empty();
            let line = rl.readline(if first { "lume> " } else { "  ... " });
            let helper = rl.helper_mut().unwrap();
            let console = helper.console.get_mut();
            let line = match line {
                Ok(l) => l,
                Err(rustyline::error::ReadlineError::Interrupted) => {
                    helper.pending.clear();
                    continue;
                }
                Err(_) => return,
            };
            if first && line.trim_start().starts_with(':') {
                let go_on = console.command(line.trim());
                let _ = rl.add_history_entry(&line);
                if !go_on {
                    return;
                }
                continue;
            }
            helper.pending.push_str(&line);
            helper.pending.push('\n');
            match console.eval(&helper.pending, Path::new("")) {
                Err(e) if e.incomplete => continue,
                Err(e) => say(format!("error: {}", e.show(&console.files.names))),
                Ok(()) => {}
            }
            let entry = std::mem::take(&mut helper.pending);
            let _ = rl.add_history_entry(entry.trim_end());
        }
    }
}
fn say(text: String) {
    println!("{}", if editor::has_color() { editor::paint_message(&text) } else { text });
}
fn describe(name: &str, sig: &Sig) -> String {
    let skip = usize::from(name.contains('#'));
    let params: Vec<String> = sig.params[skip..].iter().map(|(n, t)| format!("{n}: {t}")).collect();
    format!("{name}({}) -> {}", params.join(", "), sig.ret)
}

const USAGE: &str = "usage: lume repl                  open the console
       lume --version             say which one this is
       lume repl FILE             open it after running a file, with its variables and functions
       lume run FILE [ARGS...]    compile in memory and run
       lume dev FILE [ARGS...]    run it again each time that its files change
       lume build FILE [-o OUT]   create a standalone binary
       lume fmt [FILES...]        write them in the only style, or all those in this folder:
                                  [--check] only lists them, - goes from the input to the output
       lume expand FILE           show the code that macros add to its structs
       lume check FILE            look for errors without running it
       lume touches FILE          list the functions that reach files, the network and so on

in a project, which has a lume.toml:
       lume new NAME [--lib]      create one, for a program or a library
       lume run [ARGS...]         run src/main.lume
       lume dev [ARGS...]         run it again each time that its files change
       lume repl                  open it after running src/console.lume, if there is one
       lume build                 create build/NAME
       lume test [FILE]           run the tests in the folder tests
       lume check                 look for errors in the project
       lume touches               what its functions and its packages reach outside of it
       lume add NAME              use a package: [--version 1.2] [--as OTHER_NAME] [--git URL | --path DIR]
       lume exec NAME [ARGS...]   run the command that a package brings
       lume remove NAME           stop using it
       lume update [NAME...]      move to newer versions
       lume packages              list the versions in use
       lume publish               tag this version of a library";

fn main() {
    // The compiler calls itself for each level of a program.
    rt::with_big_stack(command)
}
fn command() {
    if let Some(fd) = std::env::var(dev::SOCKET).ok().and_then(|fd| fd.parse().ok()) {
        // What this program starts is not part of it.
        unsafe { std::env::remove_var(dev::SOCKET) };
        rt::dev::join(fd, std::env::var(dev::VERSION).unwrap_or_default());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let read = |p: &str| {
        std::fs::read_to_string(p).unwrap_or_else(|e| {
            eprintln!("cannot read {p}: {e}");
            std::process::exit(2)
        })
    };
    let fail = |msg: String| -> ! {
        eprintln!("{msg}");
        std::process::exit(1)
    };
    // Code in a project can import its packages.
    let packages = |dir: &Path| package::packages_for(dir).unwrap_or_else(|e| fail(format!("error: {e}")));
    let folder = |file: &str| Path::new(file).parent().unwrap_or(Path::new("")).to_path_buf();
    let run_with = |packages: package::Packages, file: &str, rest: &[&str], testing: bool| -> ! {
        let _ = rt::ARGUMENTS.set(rest.iter().map(|s| s.to_string()).collect());
        let mut files = Loader::new(packages);
        files.testing = testing;
        rt::natives::TESTING.store(testing, std::sync::atomic::Ordering::Relaxed);
        let mut be = jit();
        rt::dev::watch(file);
        let compiled = compile_file(&mut be, Path::new(file), &read(file), &mut files);
        files.paths().filter_map(|p| p.to_str()).for_each(rt::dev::watch);
        let id = compiled
            .unwrap_or_else(|e| fail(show(Path::new(file), &e, &files)));
        rt::set_files(files.names);
        be.module.finalize_definitions().unwrap();
        let entry: Entry = unsafe { std::mem::transmute(be.module.get_finalized_function(id)) };
        std::process::exit(rt::run_main(entry))
    };
    let run = |file: &str, rest: &[&str], testing: bool| -> ! { run_with(packages(&folder(file)), file, rest, testing) };
    let compile = |file: &str, out: &Path| {
        let mut files = Loader::new(packages(&folder(file)));
        build(Path::new(file), &read(file), out, &mut files).unwrap_or_else(|e| fail(e));
    };
    // Checks a library by importing it as a program would.
    let check = |m: &package::Manifest, file: &Path| {
        let mut files = Loader::new(packages(&m.dir));
        let mut prog = Program::default();
        let checked = if file.ends_with("src/lib.lume") {
            files.library(&read(&file.display().to_string()), &folder(&file.display().to_string()), &mut prog).and_then(|_| check::check(&prog, &vec![], &[], false).map(|_| ()))
        } else {
            compile_file(&mut jit(), file, &read(&file.display().to_string()), &mut files).map(|_| ())
        };
        checked.unwrap_or_else(|e| fail(show(file, &e, &files)));
    };
    let entries = || package::entries().unwrap_or_else(|e| fail(format!("error: {e}")));
    let project = || {
        let (m, mut files) = entries();
        (m, files.remove(0))
    };
    let done = |r: package::Res<()>| r.unwrap_or_else(|e| fail(format!("error: {e}")));
    match args[..] {
        [] | ["help" | "--help" | "-h"] => println!("{USAGE}"),
        // `console` is its name until 0.1.6.
        ["repl" | "console"] | ["repl" | "console", _] => {
            let own = if args.len() == 1 { package::console() } else { None };
            let file = args.get(1).copied().or(own.as_ref().and_then(|f| f.to_str()));
            let files = Loader::new(packages(&file.map_or(Path::new("").into(), folder)));
            rt::with_big_stack(|| {
                println!("Lume {VERSION} console. Type :help for commands, :quit to leave.");
                Console::new(files).run(file)
            });
        }
        ["run", file, ref rest @ ..] if file.ends_with(".lume") => run(file, rest, false),
        ["dev", ref rest @ ..] => done(dev::run(rest)),
        ["test", file] => run(file, &[], true),
        ["test"] => {
            let (dir, files) = package::tests().unwrap_or_else(|e| fail(format!("error: {e}")));
            let mut failed = 0;
            for file in &files {
                println!("{file}");
                // Each one is a program, so an error only ends its own tests.
                let ran = std::env::current_exe().and_then(|lume| std::process::Command::new(lume).args(["test", file]).current_dir(&dir).status());
                failed += usize::from(!ran.unwrap_or_else(|e| fail(format!("error: {e}"))).success());
            }
            if failed > 0 {
                fail(format!("{failed} of {} files failed", files.len()));
            }
        }
        ["run", ref rest @ ..] => {
            let (_, file) = project();
            if !file.ends_with("src/main.lume") {
                fail("error: this package is a library: use lume check, or lume run FILE".into());
            }
            run(&file.display().to_string(), rest, false)
        }
        ["--version"] => println!("lume {VERSION}"),
        ["build"] => {
            let (m, file) = project();
            if !file.ends_with("src/main.lume") {
                fail("error: this package is a library, so there is nothing to build: use lume check".into());
            }
            let out = m.dir.join("build");
            std::fs::create_dir_all(&out).unwrap_or_else(|e| fail(format!("error: {}: {e}", out.display())));
            compile(&file.display().to_string(), &out.join(&m.name));
            println!("Built build/{}", m.name);
        }
        ["build", file] => compile(file, &Path::new(file).with_extension("")),
        ["build", file, "-o", out] => compile(file, Path::new(out)),
        ["fmt", "-"] => {
            let src = std::io::read_to_string(std::io::stdin()).unwrap_or_else(|e| fail(format!("error: {e}")));
            print!("{}", fmt::format(&src).unwrap_or_else(|e| fail(e.show(&[]))));
        }
        ["fmt", ref paths @ ..] => {
            let check = paths.contains(&"--check");
            let paths: Vec<&str> = paths.iter().copied().filter(|p| *p != "--check").collect();
            if let Some(p) = paths.iter().find(|p| p.starts_with('-')) {
                fail(format!("error: lume fmt has no option {p}"));
            }
            let mut files = vec![];
            for p in if paths.is_empty() { vec!["."] } else { paths } {
                fmt::find(Path::new(p), &mut files).unwrap_or_else(|e| fail(format!("error: {p}: {e}")));
            }
            let mut bad = false;
            for file in files {
                let name = file.strip_prefix(".").unwrap_or(&file).display().to_string();
                let src = read(&name);
                let done = fmt::file(&src, &file);
                if let Ok((_, Some(why))) = &done {
                    eprintln!("{name}: the comments with what its macros add stay as they are: {why}");
                }
                match done.map(|d| d.0) {
                    Ok(out) if out == src => {}
                    Ok(out) => {
                        println!("{name}");
                        bad |= check;
                        if !check {
                            std::fs::write(&file, out).unwrap_or_else(|e| fail(format!("error: {name}: {e}")));
                        }
                    }
                    Err(e) => {
                        eprintln!("{name}: {}", e.show(&[]));
                        bad = true;
                    }
                }
            }
            if bad {
                std::process::exit(1);
            }
        }
        ["expand", file] => {
            for (used, lines) in fmt::added(&read(file), Path::new(file), true).unwrap_or_else(|e| fail(format!("error: {file}: {e}"))) {
                println!("# {used}\n{}\n", lines.join("\n"));
            }
        }
        ["check", file] if file.ends_with(".lume") => {
            let mut files = Loader::new(packages(&folder(file)));
            compile_file(&mut jit(), Path::new(file), &read(file), &mut files).unwrap_or_else(|e| fail(show(Path::new(file), &e, &files)));
        }
        ["check"] => {
            let (m, files) = entries();
            files.iter().for_each(|file| check(&m, file));
        }
        ["touches", file] => touches::show(Path::new(file), &read(file), Loader::new(packages(&folder(file)))).unwrap_or_else(|e| fail(e)),
        ["touches"] => {
            let (m, files) = entries();
            for file in files {
                touches::show(&file, &read(&file.display().to_string()), Loader::new(packages(&m.dir))).unwrap_or_else(|e| fail(e));
            }
        }
        ["new", name] => done(package::new(name, false)),
        ["new", name, "--lib"] | ["new", "--lib", name] => done(package::new(name, true)),
        ["add", name, ref options @ ..] => done(package::add(name, options)),
        ["exec", name, ref rest @ ..] => {
            let (packages, file) = package::command(name).unwrap_or_else(|e| fail(format!("error: {e}")));
            run_with(packages, &file.display().to_string(), rest, false)
        }
        ["remove", name] => done(package::remove(name)),
        ["update", ref names @ ..] => done(package::update(names)),
        ["packages"] => done(package::list()),
        ["publish"] => {
            let (m, files) = entries();
            files.iter().for_each(|file| check(&m, file));
            done(package::publish(&m));
        }
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}
