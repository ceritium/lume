# 117. Models that check themselves

Status: done

The first step of `packages/mvc`, a framework in the style of Rails on top of `web` and `ar`.
Jose decided on 2026-12-25 that it is a package of its own, its name, and that there are both
`save` and `save!`.

- [x] `mvc.Model` has `validate`, `errors`, `valid?`, `save`, which gives nil if the values are
  not valid, and `save!`, which stops with an error and puts the new id in the variable.
- [x] What is wrong is a `web.Problem` and not a text, so it can be translated.
- [x] `has_many` gives a `mvc.Many`, whose `create` does not save what is not valid.
- [x] `Comment.by("post_id", ids)` brings the rows of many in one query.
- [x] The tests, in `tests/mvc`, pass with SQLite and PostgreSQL.

## Decisions

- An interface cannot change what a method of the one that it includes returns, so `mvc.Model`
  cannot include `ar.Model`. `ar` 0.2.1 has the part that both share in `ar.Stored`. Its models
  work as before.
- Rules are calls in a method and not lines such as `validates`: a macro only takes a name and a type.
- The tests are not in the package, because a package that is published cannot have dependencies by
  path, and they have to use the `ar` and `web` of this repository.

To publish it, `ar` 0.2.1 goes first.

Next: texts in several languages that the compiler checks, forms of a model, routes and
controllers, and a generator that takes the place of `web generate`.
