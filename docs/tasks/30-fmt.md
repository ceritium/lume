# 30. `lume fmt`

Status: done

One style for all the code in Lume, without options, as gofmt.

## Acceptance criteria

- [x] `lume fmt`, with files or folders, `--check` and `-`.
- [x] The formatted program parses to the same tree, and comments stay.
- [x] Formatting twice changes nothing, and code without its indentation and spaces gets
      the same style back (`tests/fmt.py`).
- [x] The standard packages, the examples, the benchmarks and the tests have the style.
- [x] The general definition of done in `AGENTS.md`.
