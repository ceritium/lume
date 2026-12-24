# web

A small web framework for Lume, in the style of Sinatra: routes that are read from top to
bottom, templates, and what every site ends up writing.

```sh
lume exec web new blog      # a new site
lume add web                # in a project that exists
```

[`examples/notes`](https://github.com/ceritium/lume/tree/main/examples/notes) is a whole
program with it. It is as experimental as [Lume](https://github.com/ceritium/lume). Up to 0.2.0
its versions are in https://github.com/ceritium/lume-web, and `lume update web` brings the new ones.

## A program

```ruby
import http
import web

def routes(c: web.Context) -> http.Response
  r = c.router
  return c.html(render("views/notes", c: c, notes: Note.all)) if r.match!("GET /")
  return create(c) if r.match!("POST /notes")
  c.not_found
end

def create(c: web.Context) -> http.Response
  form = c.form
  text = form.text!("text", max: 1000)
  return c.html(render("views/new", c: c, form: form), 422) if !form.ok?
  Note.new(text: text).save
  c.redirect("/", notice: "Saved")
end

app = web.app(assets: http.embed("../public"), secret: env("SECRET"), https: true)
http.serve(3000) do |req|
  http.logged(req) { app.handle(req) { |c| routes(c) } }
end
```

## Resources

In the folder of a site, this adds a table with pages to list, show, create, edit and delete
its rows, and a test:

```sh
lume exec web generate note title:String text:Text
```

The types are `String`, `Text` for a long one, `Int`, `Float` and `Bool`. It creates
`src/models/note.lume`, `src/routes/notes.lume`, `src/views/notes` and `tests/notes.lume`, and
adds the table to `src/migrations.lume` and a line to `src/routes.lume`. From then on it is
your code.

**Anybody can use those pages** until the site has accounts:

```sh
lume exec web generate accounts
```

It adds pages to create an account, log in and log out, and asks for one in every resource,
also in those that come later. In `src/routes.lume` it is a line, and what goes before it
stays open to everybody:

```ruby
return account_routes(c) if c.under?("/account")
user = current_user(c)
# From here on, only for those who logged in.
return c.redirect("/account/login") if user == nil
return note_routes(c) if c.under?("/notes")
```

With accounts, rows can belong to a user, who is the only one that sees them. And they can
belong to another resource, whose page has a link to them:

```sh
lume exec web generate note title:String text:Text user:User
lume exec web generate comment text:Text note:Note
```

The comments of a note are in `/notes/3/comments`, and only who can see the note arrives to
them, because its routes are the ones that give way to those of the comments. They can go
on: `reply text:Text comment:Comment`. Deleting a note deletes what belongs to it.

Each address can try to log in 10 times every 3 minutes, and the same to create accounts.

Sessions are rows of a table, so logging out ends them also for who copied the cookie. Not
there yet: a page for a forgotten password. Anybody can
create an account: without the two routes of `/account/new`, nobody can.

## The context

| | |
| --- | --- |
| `c.req`, `c.router` | The request and `http.router(req)` |
| `c.html(body, status)` | A page |
| `c.redirect(path, notice: "Saved")` | The next page has it in `c.notice`, once |
| `c.redirect(path, session: {"user" => "1"})` | Starts a session. `{}` ends it |
| `c.session["user"]` | What the session has, or nil |
| `c.under?("/notes")` | Whether the path is that one or is inside of it |
| `c.parent("/notes", "comments")` | The 3 of `/notes/3/comments`, or 0 |
| `c.limited?(to: 10, within: 60)` | Whether there are too many requests in those seconds |
| `c.asset("site.css")` | The address of a file, which browsers keep until it changes |
| `c.form` | The form, to check it |

## Forms

`text!`, `password!`, `int!`, `float!` and `choice!` give the value of a field and write down what is
wrong with it. `form.wrong!(name, problem)` adds something else, such as a name that is
taken. Then `form.ok?` decides, and the template has `form.value(name)` and
`form.error(name)`.

The problems are in English unless `web.app` receives a function that writes them. `web.Problem`
is an enum, so the compiler says which ones a translation forgets:

```ruby
def spanish(problem: web.Problem) -> String
  case problem
  when Missing then "falta"
  when Short(min) then "necesita #{min} caracteres o más"
  when Long(max) then "puede tener #{max} caracteres como mucho"
  when NotNumber then "tiene que ser un número"
  when Small(min) then "tiene que ser #{min} o más"
  when Large(max) then "tiene que ser #{max} o menos"
  when NotOption then "no es una de las opciones"
  end
end

app = web.app(words: ->(p: web.Problem) { spanish(p) })
```

A site with several languages can give each form its own: `web.Form.new(c.req.form, words)`.

## Tables

They are not part of this package. A new site has them with
[`ar`](https://github.com/ceritium/lume/tree/main/packages/ar), and `generate` writes models
such as this one:

```ruby
struct Note
  include ar.Model

  id: Int = 0
  text: String

  belongs_to user: User
  has_many comments: Comment
end

Note.all(order: "id desc")
note = Note.new(user_id: user.id, text: text).save
note.comments.create(Comment.new(text: "First"))
user.notes.find(3)          # a Note of that user, or nil
```

`web` knows nothing about them, so a site can also use `sql` alone, or no database.

Up to 0.1 this package had `web.Table`, `web.id` and `c.db`, and `web.app` received the
database first. `ar.Table` and `ar.id` are the same, and `ar.database` is the database.

## Limits

`c.limited?` is the `rate_limit` of Rails: whether an address asked for a path more times
than those allowed, in a time that starts with the first one.

```ruby
return c.too_many_requests if c.limited?(to: 10, within: 60)
return c.too_many_requests if c.limited?(to: 1000, within: 3600, by: user.id.to_s, scope: "api")
```

The count is in the memory of the program, so each copy of it has its own, and starting it
again forgets them. The address is `c.req.remote_ip`. Behind a proxy it is the one in
`X-Forwarded-For`, but only if the proxy connects from a private network: from anywhere else
that header is a lie that anybody can tell.

## Tests

They need no server:

```ruby
res = app.handle(app.request("POST", "/notes", form: {"text" => "milk"}, session: {"user" => "1"})) { |c| routes(c) }
assert res.status == 303
```

## What it does on its own

- A `POST`, `PUT`, `PATCH` or `DELETE` that a browser sends from another site gets a 403.
  Forms need no tokens.
- Cookies are signed, so visitors can read their session but not change it: do not keep
  secrets there. A session lasts 30 days, and it cannot be taken back from the server: for
  that, keep a token of your own in it and look for it in the database.
- Pages say that only this site can bring scripts and styles (`policy` changes it), and that
  nobody keeps a copy.
- An error is a line in the output and a page with status 500 that tells nothing.
- Without `secret`, sessions end when the program does.

## License

[MIT](LICENSE).
