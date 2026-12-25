# mvc

The start of a framework for Lume in the style of Rails, on top of
[`web`](https://github.com/ceritium/lume/tree/main/packages/web) and
[`ar`](https://github.com/ceritium/lume/tree/main/packages/ar). For now it only has models that
check themselves before they are saved.

```ruby
import ar
import mvc

struct Post
  include mvc.Model

  id: Int = 0
  title: String
  stars: Int = 0

  has_many comments: Comment
  #=> def comments -> mvc.Many[Comment]

  def validate -> mvc.Errors
    e = mvc.Errors.new
    e.required!("title", title, max: 100)
    e.between!("stars", stars, 0, 5)
    e
  end
end

struct Comment
  include mvc.Model

  id: Int = 0
  text: String

  belongs_to post: Post
  #=> post_id: Int = 0
  #=> def post -> Post?
end

post = Post.new(title: "")
post.valid?                    # false
post.errors                    # {"title" => "is missing"}
post.save                      # nil, and nothing is saved
post.title = "Hello"
post.save!                     # now post.id has its number
post.comments.create(Comment.new(text: "First"))
```

## Saving

| | If it is valid | If it is not |
| --- | --- | --- |
| `post.save` | The post as it was saved | nil |
| `post.save!` | The same, and the variable changes too | An error with what is wrong |
| `post.comments.create(comment)` | The comment as it was saved | nil |
| `Post.create_new(post)` | The post, or nil if a `unique` of the table refuses it | An error |

- The compiler asks for a check before using what `save` gives. It says nothing if nobody uses it.
- `save!` changes its variable, so it needs one: `Post.new(title: "a").save!` does not compile.
- Saving a row that is not in the table any more is always an error.
- `post.write` saves without asking whether it is valid.
- Whether something is taken is a question for a `unique` of the table and `create_new`. Looking
  for it before leaves time for another request to take it.

## Rules

| | |
| --- | --- |
| `e.required!("title", title, min: 1, max: 255)` | A text, or nil. Only spaces are nothing |
| `e.size!("notes", notes, min: 0, max: 255)` | A text that can be empty |
| `e.between!("stars", stars, 0, 5)` | An Int |
| `e.option!("kind", kind, ["text", "photo"])` | One of the list |
| `e.wrong!("title", "cannot shout")` | Anything else, inside of an `if` |

Only the first problem of each field stays. `post.errors` has them in English. Except those of
`wrong!`, they are values of `web.Problem`, so the function that `web.app` takes also translates
them: `post.validate.texts(words)`.

## Rows

The rest is that of [`ar`](https://github.com/ceritium/lume/tree/main/packages/ar): `all`,
`find`, `where`, `first`, `count`, `delete`, `transaction`, the relations and the database.

To show many posts with their comments, one query brings those of all:

```ruby
comments = Comment.by("post_id", posts.map(&.id))    # {Int => [Comment]}
posts.each { |post| puts "#{post.title}: #{(comments[post.id] || []).size}" }
```

## License

[MIT](LICENSE).
