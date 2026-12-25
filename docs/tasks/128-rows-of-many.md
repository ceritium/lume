# 128. The rows of many at once, in `ar`

Status: done

`Comment.by("post_id", posts.map(&.id))` was in `mvc`, although it only reads rows, and its name did
not say that it groups them. Whoever uses `ar` alone also needs it, to not ask once for each post.

- [x] `has_many comments: Comment` in a Post adds `Post.comments_of(posts)`, in `ar` and in `mvc`:
  `{Int => [Comment]}` by the id of the post, with one query. It takes a condition with its values.
- [x] `grouped_by` in `ar` does the work, for columns with other names. `by` of `mvc` calls it: the
  same name in both would not let `mvc` 0.2.0 work with this `ar`.
- [x] The generator writes its line, and `examples/blog` and the documentation use it.
- [x] `/docs` in the published site is its first page, and not a 404.
