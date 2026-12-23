# 52. Programs that end on their own

Status: done

- [x] `exit(status)` ends the program, with 0 if nothing is said, and `abort(message)` writes
      the message to the error output and ends with 1. Neither gives a value, so
      `text.to_i || abort("not a number")` is an `Int`.
- [x] With `lume test` they are errors, because the end of the program would hide the tests
      that are left.
- [x] The errors of `lume exec web` no longer have a line number.
