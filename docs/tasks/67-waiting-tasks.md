# 67. Tasks that wait leave their core

Status: done

- [x] HTTP requests, PostgreSQL, `process` and `sleep` let another task run.
- [x] It works inside of nested tasks, and with one core.
- [x] rayon is no longer needed.
- [x] 1200 runs with 1, 2, 3, 8 and 20 threads, some with `LUME_ARENA_DEBUG=1`, give the same.

On an Apple M1, before and after:

| | before | after |
|---|---|---|
| 64 waits of 0.1 s, 1 core | 7.0 s | 1.1 s |
| 64 waits of 0.1 s, 8 cores | 1.0 s | 0.3 s |
| 100,000 `par_map` of 16 numbers | 1.6 s | 0.6 s |
| a task for each call of `fib(27)` | 0.19 s | 0.23 s |
