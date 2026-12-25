# 127. Controllers without `c` in every call

Status: done

`c.html(render("form", c: c, form: mvc.form_for(c, Post.new(title: ""))))` had `c` three times. The
pages only took it to give it to the layout, so now the controller puts the layout:
`page(render("form", form: form_for(Post.new(title: ""))))`. The language does not change.

- [x] `mvc.Controller` has `form_for`, `redirect` and `not_found`.
- [x] `lume exec mvc new` creates `src/application.lume`, whose `page` is of the site, and a
  controller for the home. The accounts have a controller too.
- [x] `examples/blog`, the README of `mvc` and its page in the site use it. That page explains the
  forms step by step.
- [x] What `mvc` 0.1.0 had still works: this is 0.2.0 because the generated sites change.

The field of a struct hides a method with its name, so nothing can belong to a resource called
`page`: the generator says it.
