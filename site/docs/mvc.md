# Sites with mvc

## A new site

```sh
lume exec mvc new blog && cd blog
lume dev          # http://localhost:3000
```

Pages change on their own when you save a file, and [show the error](/docs/projects) if it does not compile. `lume run` starts the site without that.

[`mvc`](https://github.com/ceritium/lume/tree/main/packages/mvc) is a package in the style of Rails, and `lume exec` runs the command that it brings. It creates a site that already works, with models, controllers and forms:

| | |
| --- | --- |
| `src/routes.lume` | Which address does what |
| `src/models` | The rows of each table, and what is valid in them |
| `src/layout.html.elume` | What all the pages have |
| `src/application.lume` | What all the controllers have |
| `src/migrations.lume` | The tables |
| `src/app.lume` | The database and the settings |
| `src/console.lume` | What `lume repl` starts with |
| `public` | Styles and images |
| `tests` | They ask for pages without a server |

This adds a table with pages to list, show, create, edit and delete its rows, and a test of them:

```sh
lume exec mvc generate note title:String text:Text
```

It creates the model `src/models/note.lume` and the folder `src/notes`, with its `controller.lume` and its pages. They are together because `render("index")` looks for the page in the folder of the file that calls it.

The types are `String`, `Text`, `Int`, `Float` and `Bool`. Everything it writes is code of yours, to read and to change. Anybody can use those pages until the site has accounts:

```sh
lume exec mvc generate accounts
```

It adds pages to create one, log in and log out. From then on, every resource asks for it, and rows can belong to a user or to another resource:

```sh
lume exec mvc generate task name:String user:User      # each user only sees their own
lume exec mvc generate step name:String task:Task      # in the page of its task
```

The models know each other, and nothing asks for the database:

```ruby
user.tasks.all
task = Task.find(3)
task.steps.create(name: "First") if task
```

## Models

A model says what is valid. `save` gives nil if it is not, and `save!` is an error:

```ruby
struct Post
  include mvc.Model

  id: Int = 0
  title: String
  stars: Int = 0

  has_many comments: Comment

  validates title, presence: true, length: 3..100
  validates stars, range: 0..5
end

post = Post.new(title: "")
post.valid?      # false
post.errors      # {"title" => ["is missing"]}
post.save        # nil, and nothing is saved
```

With the same difference, as in Rails:

```ruby
Post.create(title: "Hello")                # the post, or nil if it is not valid
Post.create!(title: "Hello")               # the post, or an error with what is wrong
post.comments.create!(text: "First")
Tag.find_or_create_by(name: "new")         # the first with that name, or a new one
Tag.create_or_find_by(name: "new")         # for those that are almost always new
```

The last two need a `unique` in the table, so that two at once do not make two rows.

### Rules

`validates` has the name of a field and what it asks from it:

| | |
| --- | --- |
| `presence: true` | Something. Only spaces are nothing, and what is missing has no other problem |
| `length: 3..100` | The characters of a text |
| `range: 0..5` | An `Int` |
| `inclusion: ["text", "photo"]` | One of the list |
| `email: true` | It looks like an address |
| `uniqueness: true` | No other row has it |
| `with: shouting` | Anything else: a `String?` with what is wrong, or nil |
| `if: !draft` | Only then |
| `message: "who are you?"` | Instead of the text of any of them |

- A field that can be nil is right without a value, except for `presence`.
- The compiler knows the fields and their types: `validates titel` or the `length` of an `Int` do not compile.
- `uniqueness` asks the database. Another request can take the same value a moment later, so the table needs a `unique` too. If it refuses the row then, `save` gives nil. Inside of a transaction of PostgreSQL it is an error, because nothing more can be asked there.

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

## Routes and controllers

```ruby
struct Site
  include mvc.Routes

  root index: PostsController
  resources posts: PostsController
  get about: HomeController
  post speak: HomeController, path: "/language/:name"
  mount admin: AdminRoutes
end
```

The first line that matches gives the response. `resources` has the usual actions of some rows, and `get`, `post`, `patch` and `delete` are for any other: the name of the action, its controller and, if it is not the same as the action, the address. There, `c.param("name")` is what came as `:name`.

Each part of a site can have its own routes, next to its controllers:

```ruby
struct AdminRoutes
  include mvc.Routes

  scope admin

  before ask_account

  root index: AdminController
  resources posts: AdminPostsController

  def ask_account(c: mvc.Context) -> http.Response?
    if current_user(c) then nil else c.redirect(AccountRoutes.login_path) end
  end
end
```

All of them are under `/admin`, and nobody without an account arrives to the lines after `before`.

Each line gives a function with its address: `Site.posts_path(3)` is `/posts/3`, `AdminRoutes.posts_path` is `/admin/posts` and `Site.speak_path(name: "es")` is `/language/es`. A wrong one does not compile.

A controller has a method for each action, with the names of Rails: `index`, `new`, `create`, `show`, `edit`, `update` and `destroy`. The ones that it does not have are not found.

```ruby
struct PostsController
  include Application

  c: mvc.Context

  def index -> http.Response
    page(render("index", posts: Post.all), title: "Posts")
  end

  def show(id: Int) -> http.Response
    post = Post.find(id)
    return not_found if post == nil
    page(render("show", post: post), title: post.title)
  end
end
```

`c` has the request, the session and the rest of what an action needs. `page` puts a page inside of the layout. It is in `src/application.lume`, which is of your site, so you decide what the layout gets and the title of the pages without one:

```ruby
interface Application
  include mvc.Controller

  def page(body: String, title: String = "Blog", status: Int = 200) -> http.Response
    c.html(render("layout", c: c, title: title, body: body), status)
  end
end
```

## Forms

A form has a record, what the visitor wrote and what is wrong with it. These are the actions of a new post:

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

- Without `only`, `form_for` shows the record as it is.
- With it, `form_for` reads those fields from the request, and checks them with the rules of the model. The rest of what a visitor sends does nothing, such as an `admin`. One that does not come stays as it was, except a `Bool`: a box without a check is not sent.
- `save` gives nil if something is wrong, and the page shows the form again with what they wrote. After that line, the compiler knows that there is a post.

And this is the page, `src/posts/form.html.elume`:

```erb
<%# locals: (form: mvc.Form[Post]) %>
<form method="post" action="<%= Site.posts_path(form.record.id) %>">
  <%== form.method_field %>
  <%== form.field("title", "Title") %>
  <%== form.field("stars", "Stars") %>
  <button>Save</button>
</form>
```

Each field has its label, its value and its error, and its type comes from the model. The same page is good to change a post:

```ruby
def edit(id: Int) -> http.Response
  post = Post.find(id)
  return not_found if post == nil
  page(render("form", form: form_for(post)))
end
```

Then the form goes to the address of that post, and `method_field` makes it a PATCH, which is the action `update`.

[`examples/blog`](https://github.com/ceritium/lume/tree/main/examples/blog) is a whole site with it: a blog in two languages, with drafts and comments. The [README of the package](https://github.com/ceritium/lume/tree/main/packages/mvc) has all the details.
