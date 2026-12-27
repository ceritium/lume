# ar

Active Record for Lume: structs that know how to find and save their rows, in SQLite and
PostgreSQL. It does not need a web.

```sh
lume add ar
```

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

ar.migrate([
  "create table posts (id #{ar.id}, title text not null)",
  "create table comments (id #{ar.id}, post_id bigint not null references posts (id) on delete cascade, text text not null)",
])

post = Post.create(title: "Hello")                # with its new id
post.comments.create(text: "First")               # puts post_id itself
post.comments.count
Post.where(title: "Hello").to_a                   # [Post]
Post.where("title like ?", "H%").order("title").each { |p| puts p.title }
post.delete
```

- **The database** is the one of `DATABASE_URL`, such as `sqlite:blog.db` or
  `postgres://user@host/blog`, or that of `ar.connect("sqlite:blog.db")` when the program
  starts. A model in another one says it with `def self.database -> sql.Db`.
- **The table** of `BlogPost` is `blog_posts`. With another name, `def self.table_name -> String`.
- **The type** has `all`, `find`, `first`, `where`, `count`, `create`, `transaction`,
  `find_or_create_by` and `create_or_find_by`. See the conditions below.
- **`Tag.find_or_create_by(name: "new")`** gives the first with that name, or a new one with the
  default values in the rest. `create_or_find_by` tries to create it first, for those that are almost
  always new. Without a `unique` in the table, two at once can make two rows. With fields that are not
  for the search: `User.first(email: email) || User.create(email: email, name: "Ana")`.
- **Each value** has `save`, which gives it back as it was saved, and `delete`. `save` writes all
  the fields, so the last one to save wins.
- **`has_many`**, **`has_one`** and **`belongs_to`** are macros of `ar.Model`. `lume fmt` writes below
  them what they add, and `lume expand FILE` shows its code. The column is the name of the
  other struct with `_id`. With another one, write the method:
  `def comments -> ar.Many[Comment]` with `Comment.many("author_id", id)` inside. For those of many,
  `Comment.grouped_by("author_id", ids)`.
- **To show many posts with their comments**, `Post.comments_of(posts)` brings those of all with one
  query, as `{Int => [Comment]}` by the id of the post. `has_many` adds it. With `post.comments` in a
  loop, each post asks the database.
- **`ar.Many`** has `all`, `find`, `first`, `where`, `count`, `query`, `empty?`, `create`, `delete_all`,
  `find_or_create_by`, `create_or_find_by`, `each` and `map`, and never reaches the rows of others. Each call asks the database.
- **A `time.Time`** is a column with a number, its seconds since 1970, so `bigint` in PostgreSQL. It
  comes back with the clocks of `ar.connect(address, zone: "Europe/Madrid")`, or in UTC.
- A list or another struct inside of a row is a column of text with JSON.

## Conditions

```ruby
Comment.where(approved: true, post_id: [1, 2])     # approved = true and post_id in (1, 2)
Comment.where(note: nil)                           # note is null
Comment.where("stars > ?", 3)
Comment.where("name = :q or text = :q", q: "Ana")
```

`where`, `first` and `count` take them, also in `post.comments`. The names are columns if there is no
text, and the values of the text if there is. A list goes with a name, `"id in (:ids)"`. An enum is
`where(status: Status.Draft.to_json)`, whose name the compiler checks, or only the name, `"Draft"`: one
that does not exist finds nothing. The values never become SQL. The names of the columns are
checked when it runs, not by the compiler. `$1` works too, as in PostgreSQL.

## Queries in parts

`where` gives an `ar.Query`, also in `post.comments`. It is not a list, and does not ask the database
until something needs the rows: `to_a`, `each`, `map`, `first`, `find`, `count`, `empty?` or
`group_by`. Without `order`, they go by id. So a model can give names to its conditions:

```ruby
struct Comment
  include ar.Model
  # ...
  def self.approved -> ar.Query[Comment]
    Comment.where(approved: true)
  end
end

Comment.approved.where("stars > ?", 3).order("id desc").limit(5).each { |c| puts c.text }
Comment.approved.where(post_id: posts.map(&.id)).group_by(&.post_id)    # {Int => [Comment]}
Comment.approved.count(post_id: 3)
post.comments.query.merge(Comment.approved)                             # the approved of a post
```

Each step gives another query, and the one before does not change. `query` has all the rows, to go on
without a condition: `Post.query.order("title").limit(10)`. The order goes in `order`, and not in the
text of a condition, which goes between parentheses.

`delete_all` deletes its rows in the database, without reading them, and returns how many there were:

```ruby
Session.where("expires < ?", time.now).delete_all
```

## Models of your own

A package with its own way to save starts from `ar.Stored`, which is `ar.Model` without `save`,
`create` and those that use it. That is what [`mvc`](https://github.com/ceritium/lume/tree/main/packages/mvc)
does, for models that check themselves.

What all the models of a program share goes in an interface that includes `ar.Model`.
What it writes comes before what `ar.Model` has:

```ruby
interface Model
  include ar.Model
  def id -> Int            # asks for what its methods use

  def self.database -> sql.Db
    sql.shared("sqlite:blog.db")
  end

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

```ruby
Post.transaction do
  post = Post.create(title: "Both")
  post.comments.create(text: "or none")
end
```

An error undoes everything that the block did. One transaction inside of another only undoes
what is its own.

`ar.Table[Post].new(db, "posts")` does the same for a database that you give it, also with
structs that are not models: `insert`, `update`, `delete`, `find`, `where`, `find_or_create_by`, and
`insert_new`, which gives nil if a `unique` of the table refuses the row.
