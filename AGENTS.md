# Instructions for agents

Lume is an experimental compiled language that looks like Ruby. It exists to
test one idea: **can per-task arenas plus value semantics give Go-like memory
use and race-free parallelism, while keeping a live console?** Every change
should help answer that. Read `README.md` first for the memory model and the
source map.

## Your job

1. Take the first open task in `docs/tasks/`, in numeric order.
2. Do that task only, on a branch named after its file.
3. Meet every acceptance criterion, or stop and explain which one fails and why.
   A measured "this approach does not work" is a useful result.
4. Set the task's status to `done`, with the numbers you measured, and open a
   pull request. Do not merge it and do not push to `main`.

## Commands

    cargo build --release
    target/release/lume fmt            # the only style for Lume code
    tests/run.sh                       # must end without any FAIL line
    python3 tests/fuzz.py 30           # random programs against the debug mode
    cd bench && python3 run.py         # needs go and ruby

Always rebuild before running the tests: they use `target/release/lume`.

## Definition of done

- `tests/run.sh` passes and the build has no warnings.
- New behaviour has a test. Programs go in `tests/NAME.lume` with their output
  in `tests/NAME.out`, and run both in memory and as a binary. Errors go in
  `tests/errors.txt` (`code~expected message`); console sessions in
  `tests/console.txt` and `tests/console.out`.
- For changes to the runtime, tasks or arenas, `tests/parallel.lume` also passes
  20 times in a row with `LUME_THREADS=8`.
- `bench/run.py` is not more than 10% worse in time or memory than on `main`,
  measured on the same machine. Report both sets of numbers.
- `README.md` still tells the truth, including its "Not there yet" list.

## Rules that must not break

- **No aliasing.** Two variables never share a mutable array. `consume` in
  `check.rs` inserts the copies. Strings are immutable and *are* shared.
- **No data races.** Tasks cannot modify captured variables, and this is a
  compile error, not a runtime check.
- **Regions are sound.** Memory may only be freed when nothing can reach it. If
  you add a `TKind` that allocates or stores a heap value, update `region` and
  `scan` in `check.rs`. Forgetting this causes use-after-free, not a test error.
- **Runtime errors never kill the console.** Every generated function returns a
  status, and callers check it. Do not panic or unwind through generated code.
- **One code generator.** The JIT and standalone binaries share it.
- `stack_limit` stays the first field of `Ctx`: generated code reads it there.

## Settled design: ask Jose before changing it

- Syntax follows Ruby and Crystal. Tuples are `{a, b}`, named tuples `{x: 1}`.
- Structs are values. There are no classes and no inheritance.
- Parameters are read-only and always typed. Only methods ending in `!` modify
  `self`. Types are inferred per function, never across the whole program.
- `parallel` is an ordinary block that returns its last expression.
- No tracing garbage collector.

Also ask before adding a dependency to the runtime, renaming the project or
choosing a license. Decide anything smaller yourself and mention it in the pull
request.

## Practical notes

- Code, comments, messages and documentation are in English. Talk to Jose in
  Spanish.
- Cranelift is pinned to 0.138 because 0.139 needs a newer Rust than 1.97.
- Do not measure memory by starting a program from Python directly: Linux
  counts the parent's memory too. Use `bench/measure.c`, as `run.py` does.
- The project has only been run on x86-64 Linux with 2 cores. It type checks for
  Apple Silicon but has never run there. Do not claim more than you tested.
- Keep it small. Prefer deleting code to adding options.
