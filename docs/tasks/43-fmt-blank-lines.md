# 43. A blank line between definitions

Status: done

`lume fmt` kept the blank lines of the author but never added one, so a `struct` right after
the `end` of another stayed there.

- [x] `lume fmt` leaves a blank line around each `def`, `struct`, `enum` and `interface` of
      several lines, except at the start and the end of what contains it. The comments right
      above a definition stay with it.
- [x] A test in `tests/untidy.txt`, and every program of this repository in the new style.
