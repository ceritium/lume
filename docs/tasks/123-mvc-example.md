# 123. An example of mvc, and its page in the site

Status: done

The sixth and last step of the plan of `packages/mvc`, after its generator (122).

- [x] `examples/blog` is a site made with the generator and then changed: posts with drafts, comments
  that anybody can write, one author, and all of it in English and in Spanish.
- [x] It uses each part of `mvc`: rules, forms with a list and a box, `before`, `inside`, `by`, and the
  texts of `i18n` with those of the problems.
- [x] Its tests pass with SQLite and PostgreSQL.
- [x] The site has a page about `mvc`, which starts with the generator.

Nothing of `mvc` had to change for it.

Out of the plan for now: callbacks of models, a language of queries, many to many, work in the
background, mail and WebSockets. The generator makes sites in one language.
