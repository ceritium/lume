# 121. Routes and controllers

Status: done

The fourth step of `packages/mvc`, after its forms (120).

- [x] `mvc.Controller` has the seven actions of Rails, with their names, and `before`.
- [x] `resources posts: PostsController` gives the routes and `Site.posts_path`, which the compiler
  checks.
- [x] Forms change and delete with PATCH and DELETE, in a hidden `_method` that only counts in a POST
  that comes from this site.
- [x] `mvc.Context` has the language of the visitor and the texts of the problems.
- [x] A resource can be inside of another one.
- [x] The tests, in `tests/mvc`, pass with SQLite and PostgreSQL.

## Decisions

- `before` takes the name of the action, which the plan did not have. Otherwise a site whose posts
  anyone can read, but not change, needs two controllers.
- `mvc.form_for` takes an `mvc.Context`, so `words` is in one place and not in each form.
- A macro takes one name and one type, so a resource inside of another one is a method that the
  program writes, and not a line.
