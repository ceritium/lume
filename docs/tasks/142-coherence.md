# 142. The same things with the same names in every package

Status: done

- [x] `where` gives an `ar.Query` in a model, in `post.comments`, in a table and in another query. Before,
  the first three gave a list, and `query.where` was the way to go on. The order goes only in `order`.
- [x] `first`, `find` and `count` of a query take conditions, as those of a model.
- [x] One way to check a model: `validates`, or `validate` with `wrong!` and `problem!`. `required!`, `size!`,
  `between!`, `option!` and `Model.by` are gone.
- [x] `Post.create` in `mvc`, and `c.under?`, `c.limited?` and `c.too_many_requests` without `c.base`.
- [x] `redis` needs `tls: true` or `insecure: true` with another machine, as `mail` and `ftp`.
- [x] `host, port, user, password` in the three of them. Many commands at once are `pipeline` in `redis`, and
  any other one is `command` in `redis` and `ftp`.
- [x] Each README says how to add its package.

`ar` is 0.3.0, `redis` and `ftp` are 0.2.0, and `mail`, `image`, `zip` and `i18n` 0.1.1. They are not
published. Before that, `lume` in `ftp` and `mail` has to be the version that has `address` in `net`.
