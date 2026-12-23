# 58. The website in GitHub Pages

Status: done

- [x] `site/pages.py` starts the site, follows its links and saves each page as a file, under
      the path that GitHub gives to a project. A link to a page that does not exist fails.
- [x] A workflow publishes it when `site/` changes in `main`.
- [x] Without `RUNNER`, the site has no playground: no links to it, and the first page shows a
      program and its output instead of the editor.
- [x] `tests/site.py` builds the files and checks them.

The playground runs code of strangers, so it still needs a server of its own
(`site/deploy/README.md`).
