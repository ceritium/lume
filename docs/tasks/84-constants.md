# 84. Constants

Status: done

`MAX = 3` outside of the functions, in any file. Before, not even the functions of the main
file could see such a value, so limits became functions without parameters.

- [x] The value goes where the name is, so it costs nothing and has no order: it can be used
  before its line, and by other constants, default values and `when`.
- [x] Numbers, texts, `true`, `false` and operations with them. A list would take memory each
  time that it is used, so it is an error that says to write a function.
- [x] `shop.MAX` from another package. In the console, a new value reaches the functions that use it.
