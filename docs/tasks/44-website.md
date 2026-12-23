# 44. A website with documentation and a playground

Status: in progress

`site/` is a Lume program that presents the language. Its pages, documentation and fonts are
inside of one binary.

- [x] A first page, documentation in Markdown (`site/docs`) and a playground with colors,
      formatting and links to share a program.
- [x] `tests/site.py` compiles every example and compares its output with the one shown.
- [x] `assets.read(path)`: the text of a file from `http.embed`.
- [ ] A runner that isolates the code of visitors. The site takes it from `RUNNER`, and runs
      nothing without one. `site/run.sh` only limits time and output: it is for your own machine.
- [ ] Publish it.
