# 20. Equality of any value

Status: done

`==` only worked with numbers, strings and `Bool`.

## Acceptance criteria

- [x] `==` and `!=` compare arrays, hashes, structs, tuples, enums and optionals.
- [x] They work with a `T`, and so does `include?`.
- [x] A value with thousands of others inside does not fill the stack.
- [x] The general definition of done in `AGENTS.md`.

## Result

Comparing two arrays of 10,000,000 numbers takes 26 ms, and finding a struct with
two numbers among 3,000,000 takes 3 ms.
