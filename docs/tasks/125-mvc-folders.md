# 125. Pages next to their controller

Status: done

`render("../views/posts/index", ...)` was long. `render` looks from the folder of the file that calls
it, so the language needs no change: the folders of the sites do.

- [x] `lume exec mvc generate note` creates `src/notes`, with `controller.lume` and its pages, which
  the controller calls `render("index", ...)`. The accounts too.
- [x] `src/layout.html.elume` and `src/home.html.elume` are for the whole site.
- [x] `examples/blog`, the README of `mvc` and its page in the site use the same folders.
- [x] A resource cannot be called `model`, because its folder would be that of the models.
