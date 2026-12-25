# 122. The generator of mvc

Status: done

The fifth step of `packages/mvc`, after its routes and controllers (121). Jose decided on 2026-12-25
that the one of `web` goes away once this one works.

- [x] `lume exec mvc new blog` creates a site that works, with its test.
- [x] `lume exec mvc generate post title:String` adds a model with its rules, a controller, its
  pages, a table and a test.
- [x] `lume exec mvc generate accounts`, and rows that belong to a user or to another resource, as
  `web` had.
- [x] `web` 0.3.0 has no commands and is only a library, which works as before.
- [x] The tests of the sites that it creates pass with SQLite and PostgreSQL.

## Decisions

- `inside(id)` in a controller answers what is inside of the pages of one, so a resource and those
  in it are in the same place. In 121 the site did it with a method of its own.
- `paths tasks: TasksController` only gives the addresses. A controller that needs more than `c`,
  such as the user, cannot come from `resources`, because a macro does not know what else it needs.
- The site is in one language. The texts in several (119) need a Lume that is not published yet.
- `errors`, `validate` and `write` join the names that a field cannot have.

To publish it, in this order: `ar` 0.2.2, `web` 0.3.0 and `mvc` 0.1.0. Until then `lume exec mvc`
does not find it, and `lume exec web` still creates the sites of before.
