# 35. Markdown

Status: done

- [x] `import markdown` and `markdown.html(text)`, written in Lume.
- [x] CommonMark: 567 of the 580 examples of its specification without HTML give the same
      as goldmark 1.8.5. Of the other 13, 4 are tags that are not well written, 4 are
      unknown entities, or entities inside of addresses and names of languages, 3 are
      about strange spaces and capital letters in links, and 2 are spaces before a line
      break.
- [x] Tables, task lists, strikethrough and links without marks, as in GitHub.
- [x] No text can add tags or addresses that run something: 40,000 random ones, read with
      an HTML parser.
- [x] Texts of 5 to 100 KB made to be slow take less than 0.1 s.
- [x] The general definition of done in `AGENTS.md`.
