# Sites with mvc

## A new site

```sh
lume exec mvc new blog && cd blog
lume run          # http://localhost:3000
```

[`mvc`](https://github.com/ceritium/lume/tree/main/packages/mvc) is a package in the style of Rails, and `lume exec` runs the command that it brings. It creates a site that already works, with models, controllers and forms:

| | |
| --- | --- |
| `src/routes.lume` | Which address does what |
| `src/models` | The rows of each table, and what is valid in them |
| `src/layout.html.elume` | What all the pages have |
| `src/migrations.lume` | The tables |
| `src/app.lume` | The database and the settings |
| `src/console.lume` | What `lume console` starts with |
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
task.steps.create(Step.new(name: "First")) if task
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

  def validate -> mvc.Errors
    e = mvc.Errors.new
    e.required!("title", title, max: 100)
    e.between!("stars", stars, 0, 5)
    e
  end
end

post = Post.new(title: "")
post.valid?      # false
post.errors      # {"title" => "is missing"}
post.save        # nil, and nothing is saved
```

## Routes and controllers

```ruby
struct Site
  include mvc.Routes

  resources posts: PostsController

  def draw(c: mvc.Context) -> http.Response
    posts(c) || c.not_found
  end
end
```

A controller has a method for each action, with the names of Rails: `index`, `new`, `create`, `show`, `edit`, `update` and `destroy`. The ones that it does not have are not found.

```ruby
struct PostsController
  include mvc.Controller

  c: mvc.Context

  def index -> http.Response
    c.html(render("index", c: c, posts: Post.all))
  end

  def create -> http.Response
    form = mvc.form_for(c, Post.new(title: ""), only: ["title", "stars"])
    post = form.save
    return c.html(render("form", c: c, form: form), 422) if post == nil
    c.redirect(Site.posts_path(post.id), notice: "Saved")
  end
end
```

`Site.posts_path` is a function, so an address that does not exist does not compile.

## Forms

```erb
<form method="post" action="<%= Site.posts_path(form.record.id) %>">
  <%== form.method_field %>
  <%== form.field("title", "Title") %>
  <%== form.field("stars", "Stars") %>
  <button>Save</button>
</form>
```

Each field has its label, what the visitor wrote and what is wrong with it. `only` has what a visitor can change: the rest of what they send does nothing.

[`examples/blog`](https://github.com/ceritium/lume/tree/main/examples/blog) is a whole site with it: a blog in two languages, with drafts and comments. The [README of the package](https://github.com/ceritium/lume/tree/main/packages/mvc) has all the details.
