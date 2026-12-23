# 11. Databases

Status: done

## Acceptance criteria

- [x] The same program works with SQLite and PostgreSQL.
- [x] Values cannot change the statement.
- [x] Many tasks can use a database at once, and transactions are possible.
- [x] `examples/web` keeps its messages in a database.
- [x] The general definition of done in `AGENTS.md`.

## Result

`tests/databases.py` starts a PostgreSQL server of its own. On an Apple Silicon Mac
with 8 cores, `examples/web` with SQLite and `ab` on the same machine:

- 31,000 to 32,000 requests per second that read three messages.
- 18,000 per second that write one.
- 5.9 MB after 85,000 requests.
