# 09. Packages

Status: done

Share code between programs, as Cargo and RubyGems do. The design is in
`docs/decisions.md`.

## Acceptance criteria

- [x] `lume new`, `add`, `remove`, `update`, `packages`, `check` and `publish`,
      and `lume run` and `lume build` without a file inside a project.
- [x] A package can use others, and everybody gets the same versions.
- [x] Once fetched, a project compiles without the network.
- [x] A change that fails leaves `lume.toml` and `lume.lock` as they were.
- [x] The general definition of done in `AGENTS.md`.

## Result

`tests/packages.py` does all of it with git repositories on the same machine. The
index is still empty, so nothing has been fetched from GitHub by name yet.
