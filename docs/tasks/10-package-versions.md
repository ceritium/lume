# 10. Several versions of a package

Status: done

Two packages that need incompatible versions of a third one could not be in the
same program. Now each gets its own.

## Acceptance criteria

- [x] Compatible versions are still shared, and `lume.lock` can have several.
- [x] A project can import two versions under different names.
- [x] Errors say which version a type or a file belongs to.
- [x] The general definition of done in `AGENTS.md`.
