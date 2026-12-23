# 15. Types that contain themselves

Status: done

## Acceptance criteria

- [x] Structs and enums can contain themselves inside of arrays and hashes, also
      through other types.
- [x] They are copied, shown, freed in loops and converted to JSON.
- [x] `json.Value` reads JSON of any shape.
- [x] The general definition of done in `AGENTS.md`.

## Result

6,000 random documents gave the same values as Python's `json`, also in arena debug
mode. On an Apple Silicon Mac, `json.parse` reads 60 MB/s.
