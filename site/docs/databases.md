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

Structs that find and save their own rows, such as `Post.all` and `post.comments`, are in the package [`ar`](https://github.com/ceritium/lume/tree/main/packages/ar).

## Transactions

An error undoes what a transaction did. Everything that its block does with that database goes through it, also in the functions that it calls and in the tasks that it starts. `sql.connect` opens the database of the program and `sql.main` gives it anywhere, so nobody has to pass it around:

```lume
import sql

def add(name: String)
  sql.main.exec("insert into names values ($1)", name)
end

database = sql.connect("sqlite::memory:")
database.script("create table names (name text not null)")
begin
  database.transaction do |t|
    add("Ana")
    raise "not today"
  end
rescue => e
  puts e
end
puts database.query("select * from names").size
```

```output
not today
0
```

One inside of another only undoes what is its own.

## Models

The package [ar](https://github.com/ceritium/lume/tree/main/packages/ar) is Active Record: with `include ar.Model`, a struct has `Post.all`, `Post.find(3)` and `post.save`, and with `ar.has_many comments: Comment`, `post.comments`.

## The fields of a struct

`to_row` is the other way: the values of a struct as text, without those that are `nil`. `fields` says which ones a type has, by their names. With both, a function can write the form, the table or the CSV of any struct, which is a `Record`:

```lume
struct Note
  id: Int
  text: String
  price: Float?
end

def lines(record: Record) -> [String]
  row = record.to_row
  Record.fields.map { |name, f| "#{name} (#{f.type}): #{row[name] || "nothing"}" }
end

puts Note.fields["price"]
puts lines(Note.new(3, "milk", nil))
```

```output
{type: "Float", optional: true}
["id (Int): 3", "text (String): milk", "price (Float): nothing"]
```

To change a field by its name, change the row and read it: `Note.from_row(row)`. `true` is `"1"`, as in the rows of SQLite, and lists and structs are JSON.
