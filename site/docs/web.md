# Web

## A new site

```sh
lume exec mvc new blog && cd blog
lume run          # http://localhost:3000
```

[`mvc`](https://github.com/ceritium/lume/tree/main/packages/mvc) is a package in the style of Rails, and `lume exec` runs the command that it brings. It creates a site that already works, with models, controllers and forms:

| | |
| --- | --- |
| `src/routes.lume` | Which address does what |
| `src/controllers` | What each address answers |
| `src/models` | The rows of each table, and what is valid in them |
| `src/views` | The pages |
| `src/migrations.lume` | The tables |
| `src/app.lume` | The database and the settings |
| `src/console.lume` | What `lume console` starts with |
| `public` | Styles and images |
| `tests` | They ask for pages without a server |

This adds a table with pages to list, show, create, edit and delete its rows, and a test of them:

```sh
lume exec mvc generate note title:String text:Text
```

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

## A server

The package `http` is part of Lume. Each request runs in a task of its own, over all the cores.

```lume
import http

http.serve(3000) do |req|
  case req.path
  when "/" then http.html("<h1>Hello #{(req.query["name"] || "you").escape_html}</h1>")
  else http.static("public", req.path) || http.not_found
  end
end
```

`req` has `verb`, `path`, `query`, `form`, `headers`, `body`, `files`, `remote_ip` and `cookie(name)`. The server has no TLS, so on the internet it needs a proxy in front.

A response with a file, as those of `http.static`, answers to `Range`: a player can jump to any part of a video, and a download can go on where it was.

## Addresses with parts that change

```lume
import http

def handle(req: http.Request) -> http.Response
  r = http.router(req)
  return http.text("home") if r.match!("GET /")
  return http.text("article #{r.param("slug")}") if r.match!("GET /news/:slug")
  http.not_found
end

http.serve(3000) { |req| handle(req) }
```

## Templates

`hello.html.elume` is HTML with Lume inside, and becomes a function of the program:

```elume
<%# locals: (name: String, tags: [String] = []) %>
<h1>Hello <%= name %></h1>
<% tags.each do |tag| %>
  <a href="/tags/<%= tag %>"><%= tag %></a>
<% end %>
```

```ruby
http.html(render("views/hello", name: "Ana"))
```

A template is a file as any other, so it has its own packages: `<% import time %>`.

The compiler follows the HTML. A tag without its end, a local that is missing and a value that can be `nil` are errors with their line. It also escapes each value for the place where it is: text, attribute, address, `<script>` or `<style>`.

## Texts in several languages

A folder with a JSON file for each language, such as `locales/es.json` and `locales/en.json`, can be a type. Each text is a method, and each `%{name}` one of its values:

```json
{"posts": {
  "hello": "Hola %{name}",
  "count": {"one": "Un artículo", "other": "%{count} artículos"}
}}
```

```ruby
require "../locales" as Texts

t = Texts.new("es")
t.posts.hello(name: "Ana")    # Hola Ana
t.posts.count(3)              # 3 artículos
Texts.languages               # ["en", "es"]
```

In a template it is a local like any other: `<%= t.posts.hello(name: user.name) %>`.

- These do not compile: a text that does not exist, one that is in a language and not in another, and a `%{name}` that only some of them have. The error says the line of the JSON.
- The values are a `String`, so the program decides how to write a number or a date. They go in alphabetical order, or by name.
- A group with `other` is a text for each number of things. `one` is for 1, and a language that makes no difference can leave it out. Languages with more plurals, such as Polish, cannot be written well yet.
- The texts are inside of the binary, and only the methods that the program uses.

The package [`i18n`](https://github.com/ceritium/lume/tree/main/packages/i18n) finds which language to use, from what the visitor chose and what the browser asks for:

```ruby
language = i18n.language(req, Texts.languages, default: "es", chosen: req.cookie("language"))
```

## Sessions and forms

The package [`web`](https://github.com/ceritium/lume/tree/main/packages/web) is a small framework on top of this, in the style of Sinatra. It has signed sessions, forms with an error for each field, and protection from other sites. `lume add web` adds it to a project.

```ruby
def create(c: web.Context) -> http.Response
  form = c.form
  text = form.text!("text", max: 1000)
  return c.html(render("views/new", c: c, form: form), 422) if !form.ok?
  Note.new(text: text).save
  c.redirect("/", notice: "Saved")
end
```

## Files inside of the program

`http.embed` puts a folder in the binary, so a site is a single file:

```ruby
assets = http.embed("../public")
assets.file(req.path) || http.not_found
```

The path of a request cannot leave that folder. Everything in it is public, except for the files that start with a dot, so do not keep secrets there.

## JSON

Types convert to JSON and from it.

```lume
import json

struct Order
  name: String
  total: Float
end

order = Order.from_json("{\"name\": \"book\", \"total\": 12.5}")
puts order.name
puts [order].to_json

data = json.parse("{\"user\": {\"tags\": [\"new\"]}}")
puts data.get("user").get("tags").at(0).text || "none"
```

```output
book
[{"name":"book","total":12.5}]
new
```

## Asking others

```lume
import http

res = http.get("https://example.com/", timeout: 5.0)
puts res.status
puts res.body if res.ok?
```

`res.bytes` has a body that is not text, such as an image, and `http.download` puts it in a file.

A status such as 404 is not an error. No answer, or a certificate that is not valid, is.
