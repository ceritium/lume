# 31. Templates that know HTML

Status: done

`views/show.html.elume`, with `<% %>`, `<%= %>`, `<%== %>` and typed locals.

## Acceptance criteria

- [x] `render` from programs, templates and the console, with layouts and `yield`.
- [x] Values are escaped for text, attributes, addresses, `<style>` and `<script>`.
- [x] Tags, attributes, locals and types are checked, with the file and the line
      (`tests/templates.txt`).
- [x] Templates are part of the binary.
- [x] `examples/web` uses them.
- [x] Not slower than building the text by hand: a page of 1,000 rows takes 0.16 ms
      instead of 0.30 ms.
- [x] The general definition of done in `AGENTS.md`.

Not done: `lume fmt` for templates.
