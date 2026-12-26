# 130. Conditions with names, and queries in parts

Status: done

`ar` only had conditions in SQL with `$1`, and `where` asks the database at once, so a model could not
give a name to a condition to use it with others.

- [x] `where`, `first` and `count` take columns: `Comment.where(approved: true, post_id: ids)`, with
  lists and nil.
- [x] In SQL, the values go as `?`, as `:name` or, as before, `$1`.
- [x] `query` gives an `ar.Query`, which does not ask until something needs the rows. `where`, `order`,
  `limit` and `merge` give another one.
- [x] `Post.comments_of(posts)` has no condition: `Comment.approved.where(post_id: ids)` does that.
- [x] `mvc`, its generator, the examples and the documentation use it.

`where` still gives a list, because a query in its place would break the sites that there are, and
their conditions that end with an order. `post.comments.approved` is not possible: `ar.Query` does not
know the functions of each model, so it is `post.comments.query.merge(Comment.approved)`.

It needs `**` in parameters (129), so before publishing `ar` 0.2.3 and `mvc` 0.2.1 their `lume` has to
be the first version with it.
