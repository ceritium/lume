# web

A small web framework for Lume, in the style of Sinatra: routes that are read from top to
bottom, SQL, templates, and what every site ends up writing.

It is not published yet. Inside of this repository, a project uses it by its path:

    [dependencies]
    web = { path = "../../packages/web" }

`examples/notes` is a whole program with it.

## A program

```ruby
import http
import sql
import web

def routes(c: web.Context) -> http.Response
  r = c.router
  return c.html(render("views/notes", c: c, notes: all_notes(c.db))) if r.match!("GET /")
  return create(c) if r.match!("POST /notes")
  c.not_found
end

def create(c: web.Context) -> http.Response
  form = c.form
  text = form.text!("text", max: 1000)
  return c.html(render("views/new", c: c, form: form), 422) if !form.ok?
  c.db.exec("insert into notes (text) values ($1)", text)
  c.redirect("/", notice: "Saved")
end

app = web.app(sql.open("sqlite:notes.db"), assets: http.embed("../public"), secret: env("SECRET"), https: true)
http.serve(3000) do |req|
  http.logged(req) { app.handle(req) { |c| routes(c) } }
end
```

## The context

| | |
| --- | --- |
| `c.req`, `c.db`, `c.router` | The request, the database and `http.router(req)` |
| `c.html(body, status)` | A page |
| `c.redirect(path, notice: "Saved")` | The next page has it in `c.notice`, once |
| `c.redirect(path, session: {"user" => "1"})` | Starts a session. `{}` ends it |
| `c.session["user"]` | What the session has, or nil |
| `c.asset("site.css")` | The address of a file, which browsers keep until it changes |
| `c.form` | The form, to check it |

## Forms

`text!`, `password!`, `int!` and `choice!` give the value of a field and write down what is
wrong with it. `form.wrong!(name, problem)` adds something else, such as a name that is
taken. Then `form.ok?` decides, and the template has `form.value(name)` and
`form.error(name)`.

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
