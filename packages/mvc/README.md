# mvc

The start of a framework for Lume in the style of Rails, on top of
[`web`](https://github.com/ceritium/lume/tree/main/packages/web) and
[`ar`](https://github.com/ceritium/lume/tree/main/packages/ar). It has models that check
themselves before they are saved, their forms, routes and controllers, and a generator.

[`examples/blog`](https://github.com/ceritium/lume/tree/main/examples/blog) is a whole site with it: a
blog in two languages, with drafts and comments.

## A new site

```sh
lume exec mvc new blog && cd blog
lume dev          # http://localhost:3000, and again with each change
```

In its folder, this adds a table with pages to list, show, create, edit and delete its rows, and a
test:

```sh
lume exec mvc generate note title:String text:Text
```

The types are `String`, `Text` for a long one, `Int`, `Float` and `Bool`. It creates
`src/models/note.lume`, `tests/notes.lume` and the folder `src/notes`, with its `controller.lume` and
its pages, and adds the table to `src/migrations.lume` and the resource to `src/routes.lume`. From
then on it is your code.

The pages are next to their controller because `render` looks from the folder of the file that calls
it: `render("index", notes: Note.all)`.

**Anybody can use those pages** until the site has accounts:

```sh
lume exec mvc generate accounts
```

It adds pages to create an account, log in and log out, and asks for one in every resource, also in
those that come later. In `src/routes.lume`, only what goes after this line needs it:

```ruby
# From here on, only for those who logged in.
before ask_account
```

With accounts, rows can belong to a user, who is the only one that sees them. And they can belong to
another resource, whose page has a link to them:

```sh
lume exec mvc generate task name:String user:User
lume exec mvc generate step name:String task:Task
```

The steps of a task are in `/tasks/3/steps`, and only who can see the task arrives to them. They can
go on: `note text:Text step:Step`. Deleting a task deletes what belongs to it.

Each address can try to log in 10 times every 3 minutes, and the same to create accounts. Sessions
are rows of a table, so logging out ends them also for who copied the cookie. Not there yet: a page
for a forgotten password. Anybody can create an account: without `new` and `create` in `src/accounts/routes.lume`,
nobody can.

## Models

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
  #=> def self.comments_of(records: [Post]) -> {Int => [Comment]}

  validates title, presence: true, length: 3..100
  validates stars, range: 0..5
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
post.errors                    # {"title" => ["is missing"]}
post.save                      # nil, and nothing is saved
post.title = "Hello"
post.save!                     # now post.id has its number
post.comments.create(text: "First")
Post.create!(title: "Another")
```

## Saving

| | If it is valid | If it is not |
| --- | --- | --- |
| `post.save` | The post as it was saved | nil |
| `post.save!` | The same, and the variable changes too | An error with what is wrong |
| `Post.create(title: "a")`, `post.comments.create(text: "b")` | The row as it was saved | nil |
| `Post.create!(title: "a")`, `post.comments.create!(text: "b")` | The same | An error with what is wrong |
| `Tag.find_or_create_by(name: "a")` | The first with that name, or a new one | nil |
| `Tag.create_or_find_by(name: "a")` | The same, but it tries to create it first | nil |

- The compiler asks for a check before using what `save` gives. It says nothing if nobody uses it.
- `save!` changes its variable, so it needs one: `Post.new(title: "a").save!` does not compile.
- Saving a row that is not in the table any more is always an error.
- `post.write` saves without asking whether it is valid.
- `create` also takes a post that is already made: `Post.create(post)`.
- `find_or_create_by` and `create_or_find_by` give the default values to the rest of the fields, and with
  `!` they are an error if it is not valid. Without a `unique` in the table, two at once can make two rows.

## Rules

`validates title, presence: true, length: 3..100` has the name of a field and what it asks from it:

| | |
| --- | --- |
| `presence: true` | Something. Only spaces are nothing, and what is missing has no other problem |
| `length: 3..100` | The characters of a text |
| `range: 0..5` | An `Int` |
| `inclusion: ["text", "photo"]` | One of the list |
| `email: true` | It looks like an address |
| `uniqueness: true` | No other row has it. With `scope: Seat.where(room_id: room_id)`, no other of those |
| `with: shouting` | Anything else: a `String?` with what is wrong, or nil |
| `if: !draft` | Only then |
| `message: "who are you?"` | Instead of the text of any of them |

- A field that can be nil is right without a value, except for `presence`.
- The compiler knows the fields and their types: `validates titel` or the `length` of an `Int` do
  not compile.
- `uniqueness` asks the database. Another request can take the same value a moment later, so the
  table needs a `unique` too. If it refuses the row then, `save` gives nil. Inside of a transaction
  of PostgreSQL it is an error, because nothing more can be asked there.

`with` takes any expression, such as a method of the model:

```ruby
validates title, with: shouting

def shouting -> String?
  if title == title.upcase then "cannot shout" else nil end
end
```

For what depends on several fields, a model can also have a method `validate`:

```ruby
def validate -> mvc.Errors
  e = mvc.Errors.new
  e.wrong!("ends", "is before it starts") if ends < starts
  e
end
```

Or `e.problem!("ends", web.Problem.Missing)`, for one with a text that the site translates.

`post.errors` has the texts of each field in English. Except for those of `with`, `message` and
`wrong!`, they come from values of `web.Problem`, so the function that `web.app` takes also
translates them: `post.problems.texts(words)`.

## Forms

The `form_for` of a controller has a record, what a visitor sent for it and what is wrong with it.
Without `only` it reads nothing, to show the form for the first time. With it, it puts in the record
what the visitor sent and checks it with the rules of the model:

```ruby
def new -> http.Response
  page(render("form", form: form_for(Post.new(title: ""))))
end

def create -> http.Response
  form = form_for(Post.new(title: ""), only: ["title", "stars"])
  post = form.save
  return page(render("form", form: form), status: 422) if post == nil
  redirect(Site.posts_path(post.id), notice: "Saved")
end
```

```erb
<%# locals: (form: mvc.Form[Post]) %>
<form method="post" action="<%= Site.posts_path(form.record.id) %>">
  <%== form.method_field %>
  <%== form.field("title", "Title") %>
  <%== form.field("stars", "Stars") %>
  <button>Save</button>
</form>
```

The same template is good to change a post: give `form_for` the one of the table. Then
`form.method_field` is a hidden field that makes the form a PATCH, and in a new post it is nothing.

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
  nothing happens. One of `only` that does not come stays as it was, except a box to check, which a
  browser only sends with its check.
- What does not fit in its type, such as `abc` for an Int, is an error of its field, and the form
  shows it again as it came.
- A field that can be nil, such as `String?`, is nil when it is empty.
- A name that is not a field of the model stops the request with an error.
- The problems are in the language of the visitor, with the `words` of `mvc.context`.
- Outside of a controller it is `mvc.form_for(c, post)`.

## Routes and controllers

```ruby
import http
import mvc

# What all the controllers have.
interface Application
  include mvc.Controller

  # A page inside of the layout, which gets from here what it needs.
  def page(body: String, title: String = "Blog", status: Int = 200) -> http.Response
    c.html(render("layout", c: c, title: title, body: body), status)
  end
end

struct PostsController
  include Application

  c: mvc.Context

  def before(action: String) -> http.Response?
    return nil if action == "index" || c.session["user"] != nil
    redirect("/login")
  end

  def index -> http.Response
    page(render("index", posts: Post.all), title: "Posts")
  end

  def destroy(id: Int) -> http.Response
    post = Post.find(id)
    return not_found if post == nil
    post.delete
    redirect(Site.posts_path, notice: "Deleted")
  end
end

struct HomeController
  include Application

  c: mvc.Context

  def hello -> http.Response
    c.html("Hello, #{c.param("name")}")
  end
end

struct Site
  include mvc.Routes

  root index: PostsController
  #=> def self.root_path -> String
  resources posts: PostsController
  #=> def posts(c: Context) -> http.Response?
  #=> def self.posts_path(id: Int = 0) -> String
  #=> def self.new_posts_path -> String
  #=> def self.edit_posts_path(id: Int) -> String
  get hello: HomeController, path: "/hello/:name"
  #=> def self.hello_path(**parts: String) -> String
end
```

`Site.new.draw(c)` is the response to a request: that of the first line that matches, or a page that is
not found. `resources` has these:

| Request | Action |
| --- | --- |
| `GET /posts` | `index` |
| `GET /posts/new` | `new` |
| `POST /posts` | `create` |
| `GET /posts/3` | `show(id)` |
| `GET /posts/3/edit` | `edit(id)` |
| `PATCH /posts/3` | `update(id)` |
| `DELETE /posts/3` | `destroy(id)` |

- `mvc.Controller` has `c`, `form_for`, `redirect` and `not_found`. `page` is of the site, in
  `src/application.lume`: the pages do not know about the layout, and only it needs `c`.
- An action that is not in the controller is not found.
- `before` runs before each action, with its name. If it gives a response, the action does not run.
- The address is the name of the resource. With another one, `resources posts: PostsController, path: "/entradas"`.
- `get`, `post`, `patch` and `delete` are for the rest: the name of the action and its controller. Their
  address is the name of the action, or `path`. What it has as `:name` is in `c.param("name")`, and
  `*name` at the end is all the rest.
- Each line gives the function of its address: `Site.posts_path(3)`, `Site.hello_path(name: "Ana")`. A
  wrong one, such as `Site.post_path`, does not compile, and neither does a wrong action.
- Browsers only send GET and POST, so a form says the rest in a hidden field, which only counts in a
  POST. For a button that deletes:

```erb
<form method="post" action="<%= Site.posts_path(post.id) %>">
  <%== mvc.method_field("DELETE") %>
  <button>Delete</button>
</form>
```

The pages inside of those of one, such as `/posts/3/comments`, are in `inside` of its controller.
There the other controller can have more fields, such as its parent:

```ruby
def inside(id: Int) -> http.Response?
  post = Post.find(id)
  return nil if post == nil
  CommentsController.new(c, post).resources("#{Site.posts_path(id)}/comments")
end
```

`before` does not run for `inside`: each controller has its own.

## Routes in parts

Each part of a site can have its routes next to its controllers, and `src/routes.lume` mounts them:

```ruby
# src/routes.lume
struct Site
  include mvc.Routes

  resources posts: PostsController
  mount account: AccountRoutes
  mount admin: AdminRoutes
end

# src/admin/routes.lume
struct AdminRoutes
  include mvc.Routes

  scope admin

  # Nothing here can forget to ask for an account.
  before ask_account

  root index: AdminController
  resources posts: AdminPostsController
  resources users: AdminUsersController

  def ask_account(c: mvc.Context) -> http.Response?
    if current_user(c) then nil else c.redirect(AccountRoutes.login_path) end
  end
end
```

- `scope admin` puts all of them under `/admin`. With `path: "/en/admin"`, under that one, which is
  the whole address also when it is mounted in another part.
- The functions are those of each part: `AdminRoutes.posts_path(3)` is `/admin/posts/3`.
- `before` calls a method of the routes, and if it gives a response, the lines after it do not run.
  **Those above it stay open.** In a part with a `scope` it is only for the addresses under it.

What the controllers of a part share, such as their own layout, goes in an interface with
`include Application`.

## The context

The program makes the `mvc.Context` of each request from that of `web`, which is `c.base`:

```ruby
http.serve(3000) do |req|
  app.handle(req) { |c| Site.new.draw(mvc.context(c)) }
end
```

It can have the language of the visitor, with the package
[`i18n`](https://github.com/ceritium/lume/tree/main/packages/i18n). `words` writes the problems of
the forms, and without it the function of `web.app` does:

```ruby
language = i18n.language(c.req, Texts.languages, default: "en", chosen: c.session["language"])
t = Texts.new(language)
Site.new.draw(mvc.context(c, language: language, words: ->(p: web.Problem) { words(t, p) }))
```

Then a method of `Application`, `def t -> Texts` with `Texts.new(c.language)`, gives the texts to the
controllers.

## Rows

The rest is that of [`ar`](https://github.com/ceritium/lume/tree/main/packages/ar): `all`,
`find`, `where`, `first`, `count`, `query`, `delete`, `transaction`, the relations and the database.

To show many posts with their comments, one query brings those of all:

```ruby
comments = Post.comments_of(posts)    # {Int => [Comment]}, by the id of the post
posts.each { |post| puts "#{post.title}: #{(comments[post.id] || []).size}" }
```

## License

[MIT](LICENSE).
