# 66. Functions that are values

Status: done

- [x] `->(x: Int) { x * 2 }` in variables, parameters, fields, lists, hashes and optionals.
- [x] The types of the parameters can come from where it goes.
- [x] They keep copies of what they use, and changing it inside is an error of the compiler.
- [x] Loops that replace them free the old ones: 5 million in 11 MB.
- [x] `tests/fuzz.py` writes them. Without visiting what they keep, it finds differences.
