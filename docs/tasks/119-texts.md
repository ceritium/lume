# 119. Texts in several languages

Status: done

The second step of `packages/mvc`, which also works without it. Jose asked on 2026-12-25 for JSON
files that the compiler checks, and chose that it reads them itself.

- [x] `require "../locales" as Texts` makes a type of a folder with `es.json`, `en.json`...
- [x] It is an error to use a text that does not exist, to give it other values, and to have a text
  or a `%{name}` in a language and not in another. The error is in the line of the JSON.
- [x] `one` and `other`, for texts with a number.
- [x] It works in templates, the console, binaries and packages, and `lume fmt` knows it.
- [x] `packages/i18n` chooses the language of each visitor.

The programs of `bench` are the same binaries, byte by byte, as with `main`, so they were not timed.

Not there yet: the plurals of languages with more than two, and dates and numbers as each
language writes them.
