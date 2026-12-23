# 44. A website with documentation and a playground

Status: done

`site/` is a Lume program that presents the language. Its pages, documentation and fonts are
inside of one binary.

- [x] A first page, documentation in Markdown (`site/docs`) and a playground with colors,
      formatting and links to share a program.
- [x] `tests/site.py` compiles every example and compares its output with the one shown.
- [x] `assets.read(path)`: the text of a file from `http.embed`.
- [x] The site runs the code of visitors with the program in `RUNNER`, and nothing without one.
      `site/run.sh` only limits time and output: it is for your own machine. The one for
      strangers is task 45.
