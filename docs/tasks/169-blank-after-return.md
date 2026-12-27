# 169. A blank line after a return

Status: done

What comes after `return nil if token == nil` only runs without it, and a blank line shows where that starts, as Ruby code usually does.

- [x] `lume fmt` leaves a blank line after a `return` in its own line. Before `end`, `else` or `when` there is none.
- [x] Several `return` in a row stay together, with the blank line after the last one.
- [x] If a comment follows, the blank line goes before it.
- [x] The code of the repository, the documentation and what `mvc` generates have it: 51 files of Lume with 185 lines more, all of them empty.
