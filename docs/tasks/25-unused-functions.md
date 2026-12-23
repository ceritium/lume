# 25. Leave out functions that nobody calls

Status: done

`run` and `build` checked and compiled every function of a program and its packages.
A server had the TLS of the HTTP client without making requests.

## Acceptance criteria

- [x] Only `main` and what it reaches are compiled. Everything is still checked.
- [x] A server is as small as before the HTTP client.
- [x] The console still compiles every function, because the next line can call any.
- [x] The general definition of done in `AGENTS.md`.

## Measured on an Apple Silicon Mac

| Program | Before | After |
| --- | --- | --- |
| `puts 1` | 554 KB | 554 KB |
| A server | 1360 KB | 652 KB |
| `examples/notes` | 1541 KB | 832 KB |
| Makes requests | 3432 KB | 3432 KB |
