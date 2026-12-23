# web

A small web framework for Lume, in the style of Sinatra: routes that are read from top to
bottom, SQL, templates, and what every site ends up writing.

    lume new blog --web     # a new site
    lume add web            # in a project

[`examples/notes`](https://github.com/ceritium/lume/tree/main/examples/notes) is a whole
program with it. It is as experimental as [Lume](https://github.com/ceritium/lume), where its
code is, in `packages/web`: https://github.com/ceritium/lume-web has a copy of each version.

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

## Models

A table reads and writes the fields of a struct, which have the names of its columns:

```ruby
struct Note
  id: Int
  user_id: Int
  text: String
end

def notes(db: sql.Db) -> web.Table[Note]
  web.Table[Note].new(db, "notes")
end

saved = notes(c.db).insert(Note.new(0, user.id, text))      # with its new id
notes(c.db).find(3)                                         # a Note, or nil
notes(c.db).where("user_id = $1 order by id", user.id)      # [Note]
notes(c.db).update(saved)
notes(c.db).delete(saved.id)
```

There are also `all`, `first`, `count` and `insert_new`, which gives nil if a `unique` of the
table refuses the row. The conditions are SQL, and values go apart. Nothing asks the
database on its own: what belongs to a note is a function of yours with its query. A list
or a struct inside of another is a column of text with JSON.

`update` writes all the fields, so the last one to save wins.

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
