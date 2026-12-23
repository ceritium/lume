# 29. `n.times`

Status: done

`100.times { |i| ... }` is `(0...100).each { |i| ... }`. Without a block it is the
range, so `5.times.map { |i| i * 2 }` works too.

## Acceptance criteria

- [x] With and without a block, `next`, `break`, zero and negative numbers.
- [x] No new code in the code generator or the runtime.
- [x] The general definition of done in `AGENTS.md`.
