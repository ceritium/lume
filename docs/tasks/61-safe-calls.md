# 61. `value&.name`

Status: done

- [x] `value&.name(...)` is `nil` when the value is, as in Ruby. The value is evaluated once,
      and the arguments only when there is a value. The result is never twice optional.
- [x] Each call needs its own: `a&.b.c` is an error when `b` may be nil, so it says `a&.b&.c`.
- [x] It is an error where the value is never nil, because the check would say something false.
- [x] Methods that end in `!` need a variable before the `&.`: otherwise the change is lost.
- [x] The error of a value that may be nil says what to do, with the name of the variable if it
      has one.
