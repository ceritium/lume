# 01. Stop long loops from accumulating memory

Status: open

## Problem

A loop that replaces a heap value held outside the loop never frees the old one
until the function returns. `region` in `check.rs` correctly refuses to free the
loop body, because something it allocated escapes. A long-running process would
grow without limit, so this decides whether the memory model is viable.

Programs that show it are in `bench/leaks/`. Peak memory today:

| Program | Now | Target |
|---|---|---|
| `string.lume` | 193 MB | under 10 MB |
| `array.lume` | 161 MB | under 10 MB |
| `struct.lume` | 71 MB | under 10 MB |
| `queue.lume` | 25 MB | under 10 MB |
| `each.lume` | 25 MB | under 10 MB |

Memory must also stay flat when the iterations are multiplied by 10 (except in
`string.lume`, whose live string grows with them).

## Approaches

**Freeing the old value on assignment looks simplest, but is not enough.** Arrays
have one owner; strings do not. `t = s` shares the pointer, so freeing `s` would
leave `t` dangling. It would need strings to be copied or reference counted, and
an arena that can reuse individual blocks.

**Evacuation is the one to try first.** At the end of an iteration, once the
arena has grown past a threshold since the loop started, copy the values that
are still alive to fresh memory and free the rest:

- The compiler knows what is alive: the outer variables with heap types that the
  body modifies (what `region` calls `escapes`). Types give their exact layout.
- Memory older than the loop stays where it is.
- With a threshold such as `max(1 MB, 2 x live size)`, the copying cost is
  amortised, and short loops never pay for it.

Traps to check before writing code:

- An outer array may be older than the loop while its buffer or elements are
  newer. Its header must be updated in place.
- `xs.each { xs = ... }` iterates over a value that the body replaces. The
  iterated value, pending call arguments and enclosing block parameters are
  alive too, although no variable names them.
- Nested loops: an inner loop must not free what the outer one still needs.
- Methods ending in `!`: `self` is copied in and out through a stack slot.
- `par_map` and `parallel` add whole chunks to the parent's arena (`adopt`).
- Early `return` and runtime errors leave the loop without reaching its end.
- Copying a shared string twice is allowed, but must not make memory grow.

If evacuation fails, write down why before trying another approach.

## Acceptance criteria

- [ ] Every program in `bench/leaks/` meets its target and prints the same as before.
- [ ] New `tests/loop_memory.lume` covers each trap above, with enough iterations
      to trigger the freeing code. Check the values, not just the memory.
- [ ] A debug mode of the runtime fills freed memory with a pattern and frees at
      every opportunity. All tests pass with it, which exposes use-after-free.
- [ ] A script fails when a program in `bench/leaks/` exceeds its target.
- [ ] The general definition of done in `AGENTS.md`.

Out of scope: garbage kept by the console between lines.
