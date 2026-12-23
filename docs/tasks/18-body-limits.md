# 18. Limits that the program decides

Status: done

## Acceptance criteria

- [x] `http.serve` accepts `max_body` and `max_upload`, and more than that is a 413.
- [x] Files go to disk as they arrive, so their size does not change the memory.
- [x] No temporary file is left after refusing a request.
- [x] The general definition of done in `AGENTS.md`.

## Result

The server used 7.3 MB of memory after receiving a file of 1 GB, and 7.2 MB before.
