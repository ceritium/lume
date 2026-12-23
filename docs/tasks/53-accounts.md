# 53. Accounts for the sites of the web framework

Status: done

- [x] `lume exec web generate accounts` adds users, sessions and their pages. Every resource
      asks for an account, whether it was there before or comes later.
- [x] Sessions are in the database: logging out ends them, and the table has only their
      SHA-256.
- [x] The tests that were generated before still pass, on SQLite and PostgreSQL: they ask as a
      user through `tests/support/ask.lume`.

Not there yet: forgotten passwords, a limit of attempts and rows that belong to a user.
