# 13. JSON

Status: done

## Acceptance criteria

- [x] Structs, enums, arrays, hashes, tuples and optionals go to JSON and back.
- [x] Errors say which value is wrong.
- [x] Rows of a database become structs.
- [x] The general definition of done in `AGENTS.md`.

## Result

4,000 random documents gave the same values as Python's `json`, also in arena debug
mode. On an Apple Silicon Mac, structs are read at about 100 MB/s.
