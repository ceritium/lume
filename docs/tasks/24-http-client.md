# 24. HTTP client

Status: done

## Acceptance criteria

- [x] `http.get`, `post`, `put`, `patch`, `delete` and `request`, with HTTPS.
- [x] Certificates that are expired, for another name or from an unknown authority are errors.
- [x] A response that is wrong or cut short is an error, never part of a body.
- [x] `timeout` limits the whole request once the address is known.
- [x] `http.download` saves files of any kind, and leaves none half done.
- [x] Programs that do not import `http` are not larger.
- [x] The general definition of done in `AGENTS.md`.

## Measured on an Apple M-series Mac

| Program | Before | After |
| --- | --- | --- |
| `puts 1` | 554 KB | 554 KB |
| A server | 652 KB | 1360 KB |
| Makes requests | - | 3432 KB |
