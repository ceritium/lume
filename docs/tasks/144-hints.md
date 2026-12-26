# 144. Errors that say how to write it

Status: done

Agents and people who know Ruby write Ruby. Of 190 small habits of Ruby, 130 do not compile here, and most of
the errors only said that a name is not there or that a character was not expected.

- [x] `cli/src/hints.rs` has what Ruby says in another way: `[Int] has no method 'length': here it is size`,
  `there is no ||=, so write y = x || other`. Only an error reads it, so no program compiles because of it or stops
  doing so.
- [x] A name that is almost right gets the one that exists: `did you mean 'starts_with?'?`, for methods, fields,
  functions, variables, types and variants. It is the same list of names that Tab uses in the console.
- [x] `class`, `module`, `for`, `until`, `ensure` and `private` point to their line, and not to the `end` that is left over.
- [x] A field that hides the method of an interface says so. Before, it asked to include what was already included.
- [x] `return 3` outside of a function stopped the compiler, and also the console, with an internal error.
- [x] `tests/hints.lume` runs what the hints recommend.
