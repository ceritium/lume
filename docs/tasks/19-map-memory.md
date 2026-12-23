# 19. The memory of `map`

Status: done

A `map` whose block returns strings or arrays kept the temporary values of the
block until its function returned.

## Acceptance criteria

- [x] Only the results stay in memory (`bench/leaks/map.lume`).
- [x] A `map` without temporary values is as fast as before.
- [x] The general definition of done in `AGENTS.md`.

## Result

Moving all the results each time, as other loops do, made a `map` without garbage
up to 3 times slower and needed twice the memory. Now each result moves only once,
to memory apart, and blocks where everything is part of the result skip it.

| `map` that returns | before | after |
|---|---|---|
| 3,000,000 strings, with temporary values | 0.389 s, 347 MB | 0.395 s, 72 MB |
| 3,000,000 strings, without them | 0.349 s, 117 MB | 0.348 s, 117 MB |
| 1,000,000 arrays, without them | 0.011 s, 56 MB | 0.011 s, 56 MB |
| 500,000 arrays, with a small one | 0.059 s, 48 MB | 0.090 s, 42 MB |

The last one is the worst case: almost everything has to move.
