# Databases

The package `sql` works with SQLite and PostgreSQL.

```lume
import sql

struct Order
  name: String
  total: Float
end

db = sql.open("sqlite::memory:")
db.migrate(["create table orders (name text not null, total real not null)"])
db.exec("insert into orders values ($1, $2)", "book", 12.5)
db.exec("insert into orders values ($1, $2)", "lamp", 40.0)

orders = [Order].from_rows(db.query("select * from orders where total > $1", 5))
puts orders.map(&.name)
puts orders.sum(&.total)
```

```output
["book", "lamp"]
52.5
```

Values always go apart from the text of the query, as `$1`, `$2`, so nobody can inject anything.

| Address | Database |
| --- | --- |
| `sqlite:shop.db` | A file |
| `sqlite::memory:` | Only while the program runs |
| `postgres://user@host/shop` | A server |

`migrate` takes a list of steps and runs those that the database does not have yet. Add new ones at the end.

`query` gives every row and `first` one, or `nil`. A row is a hash of strings, and `from_rows` turns them into a type of yours.
