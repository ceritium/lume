# 42. A console with the code of a program

Status: done

To look at the data of a program, its console needs its functions and its database. `:load`
printed the signature of everything that the file requires: hundreds of lines.

- [x] `lume console FILE` runs the file without those lines, and then opens the console with
      its variables, functions, types and imports. An error in the file leaves the console open.
- [x] A test in `tests/run.sh`.
