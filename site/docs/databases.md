# Databases

The package `sql` works with SQLite and PostgreSQL. SQLite goes inside of the programs that import `sql`, so they need nothing else. For PostgreSQL the machine needs its library, `libpq`.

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

One inside of another only undoes what is its own. In PostgreSQL a query that fails ends the transaction, also if you rescue its error: put it in a transaction of its own to go on with the rest.

## Models

The package [ar](https://github.com/ceritium/lume/tree/main/packages/ar) is Active Record. `lume add ar`, and a struct with `include ar.Model` knows how to find and save itself:

```ruby
import ar

struct Post
  include ar.Model

  id: Int = 0
  title: String

  has_many comments: Comment
  #=> def comments -> ar.Many[Comment]
  #=> def self.comments_of(records: [Post]) -> {Int => [Comment]}
end

struct Comment
  include ar.Model

  id: Int = 0
  text: String

  belongs_to post: Post
  #=> post_id: Int = 0
  #=> def post -> Post?
end

ar.connect("sqlite:blog.db")
ar.migrate([
  "create table posts (id #{ar.id}, title text not null)",
  "create table comments (id #{ar.id}, text text not null, post_id bigint not null references posts (id))",
])

post = Post.create(title: "Hello")
post.comments.create(text: "First")
puts Post.all(order: "id desc")
puts post.comments.count
```

- `has_many`, `has_one` and `belongs_to` are [macros](/docs/types). `lume fmt` writes the lines with `#=>`, which say what each one adds.
- In a loop, `post.comments` asks the database once for each post. `Post.comments_of(posts)` brings those of all with one query, as `{Int => [Comment]}` by the id of the post.
- Without `ar.connect`, the database is the one of `DATABASE_URL`.

`where`, `first` and `count` take conditions by the names of the columns, or in SQL with the values apart:

```ruby
Comment.where(post_id: [1, 2], text: "First").to_a
Comment.where("text like ?", "F%").count
Comment.where("text = :q or post_id = :post", q: "First", post: 1).each { |c| puts c.text }
```

`where` gives a query, which goes on with `order` and `limit`, and does not ask the database until something needs the rows. `query` is that of all of them. A model can give names to its own:

```ruby
struct Comment
  include ar.Model
  # ...
  def self.recent -> ar.Query[Comment]
    Comment.query.order("id desc")
  end
end

Comment.recent.where(post_id: 1).limit(5).each { |c| puts c.text }
Comment.where("text = ?", "").delete_all    # how many there were
```

### Dates

A `time.Time` is a number in its column, its seconds since 1970. The zone goes once, when the program connects, and the times that come from the database have its clocks:

```ruby
struct Post
  include ar.Model

  id: Int = 0
  title: String
  created: time.Time = time.now
end

ar.connect("sqlite:blog.db", zone: "Europe/Madrid")
ar.migrate(["create table posts (id #{ar.id}, title text not null, created bigint not null)"])

post = Post.create(title: "Hello")
puts post.created.format("%d/%m/%Y")
Post.where("created > ?", time.now.add(days: -7)).count
```

It is the same without `ar`: `sql.connect` takes the zone, and `query`, `from_rows` and `to_row` know what a time is. A column `timestamp` of PostgreSQL is not a number: read it with `extract(epoch from created)::bigint as created`.

### An interface for all of them

What all your models share goes in an interface of yours that includes `ar.Model`:

```ruby
interface Model
  include ar.Model
  def id -> Int            # asks for what its methods use

  def saved? -> Bool
    id > 0
  end
end

struct Post
  include Model

  id: Int = 0
  title: String
end
```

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

To change a field by its name, change the row and read it: `Note.from_row(row)`. `Note.defaults` is a row with what `new` puts when nobody gives a value, for those that only have some of the columns. `true` is `"1"`, as in the rows of SQLite, and lists and structs are JSON.
