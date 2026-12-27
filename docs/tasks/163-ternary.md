# 163. x ? a : b

Status: done

The `if` of one line was `if new then "Create" else "Enter" end`. In Ruby almost everybody writes `new ? "Create" : "Enter"`, which here was an error. Two ways to say the same are one too many, so the old one is gone.

- [x] `x ? a : b` is the same `if`: the same checks of types and of `nil`, and the same code.
- [x] An `if` and an `elsif` have no `then`, and nothing goes after the condition in its line. The error says what to write. `when 200 then "ok"` stays, as it has no other form.
- [x] `lume fmt` knows the `?` of a type from this one, and `x ?1:2` becomes `x ? 1 : 2`.
- [x] The standard library, the packages, the examples and the docs use it. The trees of the programs are the same before and after.

The cost: a program with the old form does not compile, and neither do the versions of the packages that use it. Names can end in `?`, so `new? 1 : 2` is the name `new?`. The compiler says that a space is missing.
