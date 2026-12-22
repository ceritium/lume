# 06. Strings and arrays

Status: done

A server has to take requests apart and put pages together. Today strings can
only be measured, joined and compared.

- `cli/src/natives.rs` lists functions of the runtime with their types. All of
  them have the same signature, so adding one touches no other compiler code.
- `<<~HTML` starts a text of several lines, as in Ruby, without its indentation.
- `xs[1..3]`, `sort`, `sort_by`, `reverse`, `include?`, `join` and `+` for arrays.

## Acceptance criteria

- [x] Every method is in `tests/strings.lume` or `tests/arrays.lume`, with text
      that is not ASCII.
- [x] Arrays made from others never share the arrays inside of them.
- [x] The general definition of done in `AGENTS.md`.

## Result

The benchmarks take the same time and memory as before, within 3 %. The random
programs also use slices, sorting and sums of arrays, with no differences.
