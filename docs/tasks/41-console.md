# 41. Colors and completion in the console

Status: done

The console is where a person explores a program, and it did not help to find what a value
can do.

- [x] The code has colors while it is written, and so do results and errors. Only in a
      terminal, and not with `NO_COLOR`.
- [x] Tab completes variables, functions, types, packages, commands and files.
- [x] After a dot it offers the methods of that type. The checker says which one it is,
      without running anything, so it also works for the parameters of a block, inside of
      `#{...}` and in a function without its `end`.
- [x] The output for something that is not a terminal is the same as before.
- [x] No new dependency.

An optional value has no methods until something checks that it is not nil, so Tab offers
nothing after its dot.
