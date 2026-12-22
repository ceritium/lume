# 08. Modules and HTTP server

Status: done

The goal of tasks 05 to 08: a program in Lume that serves a web page. The design
is in `docs/decisions.md` and the page in `examples/web`.

## Acceptance criteria

- [x] `examples/web` has several pages, a form, styles and data that lasts.
- [x] `tests/http.py` sends requests that are wrong, cut short or that try to
      read other files, and the server goes on.
- [x] Memory stays flat while it serves requests.
- [x] The general definition of done in `AGENTS.md`.

## Result

On an Apple Silicon Mac with 8 cores, the front page of `examples/web`, with one
message read from a file each time, measured with `ab` on the same machine:

- 27,000 to 32,000 requests per second with 32 connections that stay open.
- 33,000 per second with 16 at a time and a new connection for each one.
- 2.1 MB at the start, 3.3 MB after 125,000 requests.
- The binary takes 675 KB.
