# mvc

The start of a framework for Lume in the style of Rails, on top of
[`web`](https://github.com/ceritium/lume/tree/main/packages/web) and
[`ar`](https://github.com/ceritium/lume/tree/main/packages/ar). For now it has models that
check themselves before they are saved, and their forms.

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

## Forms

`mvc.form_for` puts in a record what a visitor sent, and checks it with the rules of the model:

```ruby
def new_post(c: web.Context) -> http.Response
  c.html(render("views/new", form: mvc.form_for(c, Post.new(title: ""))))
end

def create_post(c: web.Context) -> http.Response
  form = mvc.form_for(c, Post.new(title: ""), only: ["title", "stars"])
  post = form.save
  return c.html(render("views/new", form: form), 422) if post == nil
  c.redirect("/posts/#{post.id}", notice: "Saved")
end
```

```erb
<%# locals: (form: mvc.Form[Post]) %>
<% import mvc %>
<form method="post" action="/posts">
  <%== form.field("title", "Title") %>
  <%== form.field("stars", "Stars") %>
  <button>Save</button>
</form>
```

To change a post, give `form_for` the one of the table instead of a new one.

| | |
| --- | --- |
| `form.field("title", "Title")` | A text, a number or a box to check: the type in the model decides |
| `form.field("email", "Email", type: "email")` | Another type of HTML. That of a password never shows what was sent |
| `form.area("text", "Text")` | A text of several lines |
| `form.select("cover", "Cover", {"Hard" => "Hard cover"})` | One of a list, such as the names of an enum |
| `form.record`, `form.ok?`, `form.errors` | The record with what was sent, and what is wrong with it |
| `form.value("title")`, `form.error("title")` | What was sent and its error, to write the HTML of a field by hand |
| `form.wrong!("title", "is taken")` | What the model does not know. Then `form.save` gives nil |

- `only` has the fields that this form changes. The visitor can send others, such as an `admin`, and
  nothing happens. All the ones in `only` have to be in the form: one that does not come is empty.
- What does not fit in its type, such as `abc` for an Int, is an error of its field, and the form
  shows it again as it came.
- A field that can be nil, such as `String?`, is nil when it is empty.
- A name that is not a field of the model stops the request with an error.
- The problems are in the language of `words`, that of `web.app` if it is not there. With
  [texts in several languages](https://github.com/ceritium/lume/tree/main/packages/i18n), it can be the one of the visitor:
  `mvc.form_for(c, post, only: ["title"], words: ->(p: web.Problem) { words(t, p) })`.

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
