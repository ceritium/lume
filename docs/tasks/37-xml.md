# 37. XML

Status: done

- [x] `import xml` and `xml.parse(text)`, written in Lume, with `child`, `all`, `value`,
      `attributes` and `text`. Errors say the line.
- [x] `String.unescape_html`, the contrary of `escape_html`.
- [x] 11 feeds of real sites (1.3 MB) and 24,000 random texts, most of them broken, compared
      with `expat`: when both read a text the result is the same, and there is none that
      only `expat` reads.
- [x] Texts of up to 500 KB made to be slow are read in less than 0.1 s. The worst for `all`
      is 60,000 elements inside of 64 others: 1.2 s.
- [x] The general definition of done in `AGENTS.md`.
