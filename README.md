# Lume (working name)

> [!WARNING]
> **Experimental.** This is a prototype to test an idea about memory and
> parallelism. The syntax will change, large parts of the language are missing
> and there are known memory problems. Do not use it for anything real.

An experiment: a Ruby-flavoured language with native code, a live console, one
memory arena per task and parallelism without data races.

## Build and use

    cargo build --release
    target/release/lume                              # console (:help)
    target/release/lume run examples/tour.lume       # compile in memory
    target/release/lume build examples/tour.lume -o tour   # standalone binary (needs cc)
    tests/run.sh                                     # tests
    cd bench && python3 run.py                       # benchmarks (needs go and ruby)

`LUME_THREADS=n` limits the number of cores.

## How memory works

- Structs and tuples are values and live in registers, on the stack or inline
  inside arrays. They are never allocated on their own.
- Strings and arrays live in the arena of the current task. There is no GC.
- A function, loop body or block that cannot leak anything it allocated frees
  it all when it finishes. The compiler works that out (`Region` in `check.rs`).
- Arrays are copied when stored somewhere else, so two variables never alias.
- `par_map` and `spawn` give each task its own arena. Memory that results point
  to moves to the caller without copying; the rest is freed.

## Not there yet

- `case`, enums, hashes, optionals (`Order?`), `rescue`, `break`, user-defined
  functions with blocks, generics, modules, channels.
- `parallel` blocks may only contain spawns.
- No IO beyond `puts`, so there is no HTTP server.
- A long loop that keeps replacing a string or array held outside the loop
  accumulates garbage until its function returns. This is the main open problem.
- The console never frees replaced functions or values of its variables.
- Blocking work in `spawn` would occupy a core: tasks are not suspendable.

## Contributing

Open work is in `docs/tasks/`. Agents should start with `AGENTS.md`.

## Source

- `cli/src/syntax.rs`: lexer and parser
- `cli/src/check.rs`: types, value semantics, race checks, regions
- `cli/src/codegen.rs`: Cranelift code generation, shared by JIT and binaries
- `cli/src/main.rs`: console, `run`, `build`
- `runtime/src/lib.rs`: arenas, scheduler, strings
