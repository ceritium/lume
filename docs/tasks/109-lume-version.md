# 109. The version of Lume that a package needs

Status: done

A new version of a package that uses something new of Lume broke those who had an older one,
with an error inside of the code of the package.

- [x] `lume = "0.1.3"` in `[package]` is the first version that it works with. `lume new`
  writes the one that creates the project.
- [x] `lume add`, `lume update` and `lume exec` choose the newest version of a package that
  works with this Lume, and say which one they left out.
- [x] If none works, or the lock, a package by its path or the project itself need a newer
  Lume, the error says so.
- [x] The packages of this repository have it.

Lume 0.1.3 and before ignore it.
