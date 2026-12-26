# 138. `delete_all` in the queries of `ar`

Status: done

`post.comments` had it, and the queries did not, so deleting old rows needed SQL by hand.

- [x] `Session.query.where("expires < ?", now).delete_all` deletes in the database and returns how many.
- [x] With `limit` and `order` it deletes only those. PostgreSQL has no `limit` in a `delete`, so they go
  in a query inside.
- [x] Tests with SQLite and PostgreSQL.
