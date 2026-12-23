# 36. Types defined twice

Status: done

- [x] A struct, an enum or an interface with the name of another one of the program is an
      error that says where the first one is, as with functions. Before, the last one won,
      and the errors were about the code that used the other.
- [x] A field twice in a struct is an error too.
- [x] The console can still define a type again, with the same fields as before.
- [x] The general definition of done in `AGENTS.md`.
