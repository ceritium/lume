# 145. Giving a value to what is nil

Status: done

Three things that everybody who knows Ruby writes, and that needed two or three lines here.

- [x] `x ||= v` gives a value to a variable, a field, or a place of a hash or a list only if it is `nil` (or `false`, for a
  `Bool`). Without that, `v` does not run and nothing is copied. For what is never `nil`, it is an error.
- [x] The compiler knows that there is a value after storing one: `x = 3`, `h[k] ||= 0` and `self.age ||= 0` need no
  check later. A `Bool?` is left out, because `||` is another thing with a `Bool`.
- [x] `if x = value`, with `elsif` and `while`, keeps what it asks for. Only for what can be `nil`, so that a `==` with a
  missing `=` is still an error, and only as the whole condition. A new variable is only for the inside.
- [x] Asking again for what is already known (`x || 0`, `if x`, `x == nil`, `x&.size`) is not an error any more. If it
  were, code that compiled before would not.
- [x] `split` without a separator gives the words, and `join` puts the texts together.
- [x] `xs[next!] += 1` ran `next!` twice.
- [x] `if a`, `wipe!`, `a.size`: a method that changes `self` without `self.` before did not make the compiler
  forget its fields, and the program read what was not there. Version 0.1.6 does not have this.
- [x] `tests/assign.lume`, and what must not compile in `tests/errors.txt`. 1,638 random programs about optionals, with 5,298
  uses that the compiler allows, give the same with the memory checks on.
