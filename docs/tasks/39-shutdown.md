# 39. Ending without cutting work short

Status: done

A new version of a server replaces the old one with SIGTERM, which used to cut the
requests that were being answered.

- [x] After SIGTERM, `http.serve` accepts nobody else, answers the requests it has with
      `connection: close` and returns.
- [x] `process.stopping?` says if someone asked, for loops such as that of a worker.
- [x] A second SIGTERM ends the program at once, and so does the first one in a program
      that uses neither.
- [x] The general definition of done in `AGENTS.md`.

There is no limit of time for a request that takes too long: what sent the signal has one.
