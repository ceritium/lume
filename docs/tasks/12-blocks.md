# 12. Functions with blocks

Status: done

## Acceptance criteria

- [x] `&block: A, B -> C` in functions and methods, also in those that end in `!`.
- [x] They are checked and compiled once, and can call themselves.
- [x] Blocks modify variables around them. Tasks cannot use them.
- [x] A capital letter in a signature is a type that each call decides.
- [x] `db.transaction` and `http.logged` are written in Lume.
- [x] Random programs with these functions show no use of freed memory, and no
      value that changes through another name.
- [x] The general definition of done in `AGENTS.md`.

## Result

900 random programs, 646 of them with blocks, gave no differences. Without the
layout of the variables of a block, 367 of 950 did, and without the copy of the
arguments that a block changes, 3 of 800, so the test works.
