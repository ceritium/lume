# 16. Forms with files

Status: done

## Acceptance criteria

- [x] `req.file(name)` and `req.files` have the files of a form, of any content.
- [x] No temporary file is left after the response, also after an error.
- [x] Wrong or cut bodies are a 400 and never stop the server.
- [x] The general definition of done in `AGENTS.md`.

## Result

Tried with `curl` and with WebKit, with two files in one field and a name that is
not ASCII.
