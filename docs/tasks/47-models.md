# 47. Models for the web framework

Status: done

`web.Table[Note]` reads and writes the rows of a table as values of a struct.

- [x] `Record`, an interface of the language like `Comparable` and `Key`: any struct that can
      be JSON. A generic function can use `from_row`, `from_rows`, `from_json` and `to_json` with it.
- [x] `find`, `where`, `first`, `all`, `count`, `insert`, `insert_new`, `update` and `delete`,
      with SQLite and PostgreSQL.
- [x] `examples/notes` uses them.

## Decisions

- Conditions are SQL. There is no language for queries to learn.
- Reading a field never asks the database, so relations are functions of the program.
- Checking what a visitor writes is a matter of the form.
- `insert` converts the struct to JSON and reads it back. It is not the fastest way, and
  it needs nothing new in the runtime.
