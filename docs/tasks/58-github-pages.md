# 58. The website in GitHub Pages

Status: done

- [x] `lume run export` in `site/` saves each page as a file, under the path that
      GitHub gives to a project. A link to a page that does not exist fails.
- [x] A workflow publishes it when `site/` changes in `main`.
- [x] `tests/site.py` builds the files and checks them.
