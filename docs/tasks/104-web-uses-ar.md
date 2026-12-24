# 104. New sites use `ar`

Status: done

A new site had `web.Table` and passed `db` everywhere, while `ar` already had models.

- [x] `sql.connect(address)` says which is the database of the program, and `sql.main` gives it.
  Without `connect` it is the one of `DATABASE_URL`. `ar.connect` and `ar.database` are these.
- [x] `generate` writes models with `ar.Model`, `ar.belongs_to` and `ar.has_many`, also in the
  model of the parent. The routes use `Note.find`, `user.notes` and `note.comments`.
- [x] `web` 0.2 has no tables nor `c.db`, and `web.app` does not receive a database.
- [x] `ar` 0.1.1 has `create_new`, and `all` with an order.
- [x] `lume fmt` updates `#=>` in files that require each other.
- [x] The console no longer ends when it loads an interface with a method of the type that does
  not mention the type, such as `count` of `ar.Model`.
