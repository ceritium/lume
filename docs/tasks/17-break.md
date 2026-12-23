# 17. `break` and `next`

Status: done

## Acceptance criteria

- [x] `next` ends a turn of a loop or any block, with a value where there is one.
- [x] `break` leaves `while` and `each`, and is an error anywhere else.
- [x] Loops that use them do not keep garbage (`bench/leaks/jump.lume`).
- [x] The random programs of `tests/fuzz.py` use both.
- [x] The general definition of done in `AGENTS.md`.

## Result

| benchmark | before | after |
|---|---|---|
| fib | 0.245 s, 1.9 MB | 0.245 s, 1.9 MB |
| orders | 0.054 s, 269.7 MB | 0.055 s, 269.7 MB |
| requests | 0.477 s, 3.2 MB | 0.487 s, 3.2 MB |
| primes, 2 threads | 0.412 s, 24.6 MB | 0.412 s, 24.6 MB |

Measured on Apple Silicon. "Before" is the same build that the earlier tasks compare with, from before #1.
