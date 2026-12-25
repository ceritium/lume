# ar

Active Record for Lume: structs that know how to find and save their rows, in SQLite and
PostgreSQL. It does not need a web.

```ruby
import ar

struct Post
  include ar.Model

  id: Int = 0
  title: String

  has_many comments: Comment
  #=> def comments -> ar.Many[Comment]
  #=> def self.comments_of(records: [Post], condition: String = "1 = 1", *values: sql.Value) -> {Int => [Comment]}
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

post = Post.new(title: "Hello").save              # with its new id
post.comments.create(Comment.new(text: "First"))  # puts post_id itself
post.comments.count
Post.where("title like $1 order by id", "H%")     # [Post]
post.delete
```

- **The database** is the one of `DATABASE_URL`, such as `sqlite:blog.db` or
  `postgres://user@host/blog`, or that of `ar.connect("sqlite:blog.db")` when the program
  starts. A model in another one says it with `def self.database -> sql.Db`.
- **The table** of `BlogPost` is `blog_posts`. With another name, `def self.table_name -> String`.
- **The type** has `all`, `find`, `first`, `where`, `count`, `create`, `transaction` and
  `create_new`, which gives nil if a `unique` of the table refuses the row. The
  conditions are SQL, and values go apart.
- **Each value** has `save`, which gives it back as it was saved, and `delete`. `save` writes all
  the fields, so the last one to save wins.
- **`has_many`**, **`has_one`** and **`belongs_to`** are macros of `ar.Model`. `lume fmt` writes below
  them what they add, and `lume expand FILE` shows its code. The column is the name of the
  other struct with `_id`. With another one, write the method:
  `def comments -> ar.Many[Comment]` with `Comment.many("author_id", id)` inside. For those of many,
  `Comment.grouped_by("author_id", ids)`.
- **To show many posts with their comments**, `Post.comments_of(posts)` brings those of all with one
  query, as `{Int => [Comment]}` by the id of the post. `has_many` adds it, and it takes a condition
  too: `Post.comments_of(posts, "text <> $1", "")`. With `post.comments` in a loop, each post asks
  the database.
- **`ar.Many`** has `all`, `find`, `first`, `where`, `count`, `empty?`, `create`, `delete_all`,
  `each` and `map`, and never reaches the rows of others. Each call asks the database.
- A list or a struct inside of another is a column of text with JSON.

A package with its own way to save starts from `ar.Stored`, which is `ar.Model` without `save`,
`create` and `create_new`. That is what [`mvc`](https://github.com/ceritium/lume/tree/main/packages/mvc)
does, for models that check themselves.

What all the models of a program share goes in an interface that includes `ar.Model`, which
needs Lume 0.1.4. What it writes comes before what `ar.Model` has:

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
  post = Post.new(title: "Both").save
  post.comments.create(Comment.new(text: "or none"))
end
```

An error undoes everything that the block did. One transaction inside of another only undoes
what is its own.

`ar.Table[Post].new(db, "posts")` does the same for a database that you give it, also with
structs that are not models: `insert`, `update`, `delete`, `find`, `where`, and `insert_new`,
which gives nil if a `unique` of the table refuses the row.
