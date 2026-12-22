# 02. Let Ctrl+C stop running code in the console

Status: done

## Problem

`while true` in the console can only be stopped by killing the process. Ctrl+C
already works while typing, because rustyline handles it there.

## Suggested approach

- Install a SIGINT handler that only sets a global atomic flag, and only in the
  console. Programs started with `lume run` and binaries keep dying as usual.
- When compiling for the console, check the flag at the end of each loop turn
  (`TKind::While` and `count` in `codegen.rs`) and at the start of functions, so
  recursion stops too. Report it with a new kind in `rt_error`, reusing the
  normal error path.
- Tasks on other threads have to stop as well. `rt_parallel` already cancels
  pieces that have not started; those running will see the global flag.
- Clear the flag before each line.

## Acceptance criteria

- [x] In a real terminal, Ctrl+C stops each of these within a second, prints
      `error: line N: interrupted`, and the console keeps working with its
      variables intact:
      an empty `while true` loop, a long `each`, deep but slow recursion
      (`fib(60)`) and a `par_map` whose block never ends.
- [x] An automated test does this through a pseudo-terminal.
- [x] Standalone binaries contain no such checks: `bench/run.py` is unchanged.
- [x] The general definition of done in `AGENTS.md`.

## Result

Measured on an Apple Silicon Mac: every case stops in about a millisecond or
less (`tests/interrupt.py`). Binaries of the 16 programs in `bench/`,
`bench/leaks/` and `tests/` are byte for byte the same as before when linked
with the same runtime.
