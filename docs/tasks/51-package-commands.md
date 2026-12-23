# 51. Commands that packages bring

Status: done

`lume new --web` put the framework inside of the language. Now a package can bring a command.

- [x] `lume exec NAME [ARGS]` runs the `src/main.lume` of a package, in the version of the
      project or in the newest one. Outside of a project it leaves no files.
- [x] `lume check` and `lume publish` look at both the library and the command.
- [x] `lume exec web new NAME` replaces `lume new NAME --web`.
- [x] `lume exec web generate NAME FIELD:TYPE...` adds a table with its pages and its test,
      which pass on SQLite and PostgreSQL. It changes nothing if something does not fit.

A program has no way to end with an error of its own: the command uses `raise`, which adds a
line number that does not help who runs it.
