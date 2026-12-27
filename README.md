# Lume (working name)

> [!WARNING]
> **Experimental.** This is a prototype to test an idea about memory and
> parallelism. The syntax will change, large parts of the language are missing
> and there are known memory problems. Do not use it for anything real.

**Written by agents, readable by you.** Lume is a compiled language that reads like Ruby:
native code, no garbage collector, parallel work without data races, and a console to look
inside while it runs.

**[Website and documentation](https://ceritium.github.io/lume/)**

```ruby
enum Shape
  Circle(radius: Float)
  Square(side: Float)

  def area -> Float
    case self
    when Circle(r) then 3.14 * r * r
    when Square(s) then s * s
    end
  end
end

shapes = [Shape.Circle(1.0), Shape.Square(3.0)]
areas = shapes.par_map(&.area)      # on all the cores
puts "Total: #{areas.sum}"          # Total: 12.14
```

- **Close to the speed of Go, with less memory.** Each task has its own memory, which goes
  away at once when it ends.
- **A live console, also in production.** It uses the same compiler as the programs, and
  opens with your own code loaded: `lume repl FILE`.
- **Mistakes appear before it runs.** What can be `nil` has to be checked, a `case` has to
  cover every variant, and two tasks cannot modify the same variable.
- **A web is a single binary.** HTTP, SQLite, PostgreSQL, JSON and templates that know HTML
  come with it, and pages and images go inside.

| Program | Lume | Go | Ruby |
| --- | ---: | ---: | ---: |
| `fib`: calls | 0.25 s, 1.9 MB | 0.13 s, 3.6 MB | 3.44 s, 17.4 MB |
| `orders`: large arrays | 0.06 s, 270 MB | 0.05 s, 367 MB | 1.10 s, 312 MB |
| `requests`: 50,000 tasks that build HTML | 0.54 s, 3.2 MB | 0.43 s, 15.8 MB | 6.06 s, 18.0 MB |

Time and peak memory on an Apple M1, best of three runs, one for Ruby. In `requests`, Lume
and Go use every core and Ruby one. They are small programs written for this comparison, in
`bench`. The documentation is in [`site/docs`](site/docs/start.md).

## Install

```sh
curl -fsSL https://ceritium.github.io/lume/install.sh | sh   # in ~/.local
nix run github:ceritium/lume                                 # or with nix
```

There are packages for Linux (x86-64 and ARM) and for Macs with Apple silicon. `lume build`
also needs a C compiler.

## Build and use

```sh
cargo build --release
ln -s "$PWD/target/release/lume" ~/.local/bin/   # or any folder of your PATH
target/release/lume repl                         # console (:help, Ctrl+C stops running code)
target/release/lume repl FILE                    # the console, with what a file defines
target/release/lume run examples/tour.lume       # compile in memory
target/release/lume build examples/tour.lume -o tour   # standalone binary (needs cc)
tests/run.sh                                     # tests (needs python3)
cd bench && python3 run.py                       # benchmarks (needs go and ruby)
python3 bench/leaks.py                           # memory limits of long loops
```

The console colors the code and its results, and Tab completes names: those of the
methods that a value has, also inside of a block or a function that is not finished.
`NO_COLOR=1` turns the colors off, and there are none outside of a terminal. In one, a list
that is too long for a line goes in several, one for each item.

`LUME_THREADS=n` limits the number of cores, and `LUME_MEMORY=n` the memory of the arenas,
in megabytes: by default, what the machine or the container has. `LUME_ARENA_DEBUG=1` overwrites
freed memory and makes loops free theirs on every turn, to expose bugs.

## How memory works

- Structs and tuples are values and live in registers, on the stack or inline
  inside arrays. They are never allocated on their own.
- Strings and arrays live in the arena of the current task. There is no GC.
- A function, loop body or block that cannot leak anything it allocated frees
  it all when it finishes. The compiler works that out (`Region` in `check.rs`).
- A loop that replaces values held outside of it frees its garbage between
  turns: after 1 MB, or as much as is alive, the live values move to new memory
  and the rest is dropped (`runtime/src/evacuate.rs`). The results of a `map`
  move only once, because all of them live until it ends.
- Arrays are copied when stored somewhere else, so two variables never alias.
  They are also copied when a block modifies the array it iterates over, or an
  argument modifies an earlier one.
- What a `memo def` gives is kept in a copy, which is freed when its struct is, or when it
  changes (`runtime/src/memo.rs`).
- This is why there are no classes: an object that several parts of a program can change
  would need a garbage collector, and tasks could get in each other's way.
  [`site/docs/design.md`](site/docs/design.md) has the reasons of the rest of the design.
- Without memory left there is an error with its line, before the system ends the program
  (`runtime/src/room.rs`). What is large does not start, and the rest stops at the next call or
  turn of a loop. `rescue` frees what the code that failed had made.
- `par_map` and `spawn` give each task its own arena. Memory that results point
  to moves to the caller without copying; the rest is freed.

## Optionals

`Order?` is an `Order` or `nil`. It has to be checked before use, and the compiler
follows the checks:

```ruby
if order = orders.find { |o| o.id == 7 }
  puts order.total
end
name = user.nickname || "none"
counts[word] ||= 0
counts[word] += 1
```

It follows variables, their fields and what is in a list or a hash. The result of a method has to be
stored in a variable first, unless it is `memo def`: those run once for each value of their struct, and
again when it changes ([`site/docs/types.md`](site/docs/types.md)).
`order&.total` is `nil` when `order` is. `first`, `last` and `find` return optionals; `xs[i]` and `pop!` stop with an error.

## Enums

A value of an enum is always one of its variants, which can carry fields. `case`
has to cover all of them or have an `else`:

```ruby
enum Payment
  Cash
  Card(last4: String)
end
payment = Payment.Card("4242")
puts case payment
when Cash then "cash"
when Card(last4) then "card #{last4}"
end
```

`case` also takes optionals, numbers, strings and `Bool`, with values and ranges:

```ruby
case code
when 200, 201 then puts "ok"
when 400..499 then puts "client error"
else puts "other"
end
```

An `if` also has a value. In one line it is `size > 10 ? "large" : "small"`, or
`puts "even" if size % 2 == 0`.

`100.times { |i| puts i }` repeats a block, and `5.times.map { |i| i * 2 }` starts
from the same numbers, the range `0..4`.

## Hashes

```ruby
ages = {"ana" => 31}
ages["bob"] = (ages["bob"] || 0) + 1
ages.each { |name, age| puts "#{name} is #{age}" }
ages.delete!("ana")
```

Keys are `Int` or `String`, and looking one up returns an optional. An empty hash
needs a type: `ages: {String => Int} = {}`. They keep the order of insertion.

## Strings and arrays

`==` compares the whole value, also of arrays, hashes, structs and enums.

```ruby
page = <<~HTML
  <h1>#{title.escape_html}</h1>
HTML
"a=1&b=2".split("&").map { |pair| pair.split("=")[0] }
"42".to_i || 0
orders.sort_by(&.total)[0..9]
```

Methods that change a string or an array return a new one, except those that end
in `!`. `cli/src/natives.rs` lists those of strings.

## Errors and files

```ruby
def load(path: String) -> String
  raise "no path" if path.empty?
  File.read(path)
end
text = begin
  load("notes.txt")
rescue => e
  "could not read it: #{e}"
end
```

`File` has `read`, `write`, `append`, `delete`, `exists?` and `list`, and `hex` for the first
bytes of one that is not text. `File.open(path, write: true) { |f| … }` is for a part of a file,
with `read_at`, `write_at`, `lock` for the other tasks and programs, and `fsync`. There are also `gets`, `env`, `arguments`, `now`, `random`
and `sleep`. `exit(3)` ends the program with that status, and `abort("no such file")` with 1
after writing the message to the error output.

## Files, packages and the web

`require "./orders"` adds a file to the program. `import http` makes a package
available, and its functions and types are used as `http.name`:

```ruby
import http
http.serve(3000) do |req|
  case req.path
  when "/" then http.html("<h1>Hello #{(req.query["name"] || "you").escape_html}</h1>")
  else http.static("public", req.path) || http.not_found
  end
end
```

`http.static` reads a folder of the machine. `http.embed` puts one inside of the binary,
so that a site is a single file:

```ruby
assets = http.embed("../public")   # from the folder of this file
assets.file(req.path) || http.not_found
assets.digest("site.css")          # for addresses that change with the file
assets.read("about.md")            # its text, or nil

import sql
db = sql.open("sqlite:shop.db")     # or postgres://user@host/shop
db.exec("insert into orders (name, total) values ($1, $2)", "Ana", 12.5)
db.query("select * from orders where total > $1", 10).each { |row| puts row["name"] }
```

`sql.connect(address)` opens the database of the program when it starts, and `sql.main` gives it
anywhere, so it does not have to be a parameter. `sql.shared(address)` does the same for others, and
what a function does inside of `db.transaction` goes through the transaction, whoever opened it.

Types convert to JSON and from it, and also from the rows of a query:

```ruby
struct Order
  name: String
  total: Float
end
orders = [Order].from_rows(db.query("select name, total from orders"))
http.json(orders.to_json)
Order.from_json(req.body)
```

Types can contain themselves inside of an array or a hash. `json.Value`, for JSON
of unknown shape, is an enum of the standard library that does it:

```ruby
import json
data = json.parse(text)
data.get("user").get("tags").at(0).text      # a String?
```

Functions can take a block, which is also how to wrap requests:

```ruby
def with_user(req: http.Request, db: sql.Db, &block: {String => String} -> http.Response) -> http.Response
  user = db.first("select * from users where token = $1", req.cookie("token"))
  user ? yield(user) : http.redirect("/login")
end
http.serve(3000) do |req|
  http.logged(req) { with_user(req, db) { |user| home(user) } }
end
```

The files of a form with `enctype="multipart/form-data"` are temporary until the
program saves them:

```ruby
photo = req.file("photo")
photo.save("photos/#{user.id}") if photo      # also photo.name, .type and .size
```

A request can bring 10 MB in memory and 10 MB of files, which go to disk as they
arrive. A server can change both:

```ruby
http.serve(3000, max_body: 100_000, max_upload: 2_000_000_000) { |req| ... }
```

`http.bytes("image/png", data)` answers with what is not text, `req.bytes` receives it, and
`http.compressed(req) { ... }` sends text with gzip to those who can read it.

The same package makes requests, also with HTTPS:

```ruby
res = http.get("https://api.example.com/orders", {"accept" => "application/json"})
puts res.body if res.ok?
http.post(url, order.to_json, {"content-type" => "application/json"}, timeout: 5.0)
http.download("https://example.com/photo.png", "photo.png", max: 5_000_000)
http.upload("https://example.com/files/photo.png", "photo.png")      # with PUT
logo = http.get("https://example.com/logo.png").bytes
```

`max` is the largest body that it accepts, in bytes. `http.sniff("photo.png")` is what a
file is by its first bytes, such as `image/png`: what others say of their files can be false.

A status such as 404 is not an error. No answer, a certificate that is not valid or a
response that is cut short are.

`import time` has dates and time zones:

```ruby
t = time.now("Europe/Madrid")
t.format("%d/%m/%Y %H:%M")
t.add(months: 1, days: -1).midnight            # keeps the hour when the clocks change
time.parse("23/12/2026", "%d/%m/%Y")           # a time.Time, or nil
time.parse_iso("2026-12-23T10:30:00Z", "Europe/Madrid")
```

`import process` runs other programs, without a shell in between:

```ruby
res = process.run(["python3", "extract.py", url], timeout: 30.0)
puts res.output if res.ok?
```

`import png` writes an image from the color of each pixel, row by row:

```ruby
red = png.rgb(255, 0, 0)
white = png.rgb(255, 255, 255)
png.write("flag.png", 2, [red, white, red, white])      # 2 x 2
```

When something asks the program to end (SIGTERM), `http.serve` answers the requests it
has and returns, and the program goes on after it. A program with a loop of its own can
ask `process.stopping?` in it. The rest end at once, as before.

Arguments go in order or by name, and parameters and fields can have a value for when
nobody gives one:

```ruby
struct Options
  color: String = "red"
  size: Int? = nil
end
def list(page: Int = 1, per_page: Int = 20) -> [Order]
list(per_page: 50)
Options.new(size: 3)
```

When the last parameter is a struct, its fields can go in the call:

```ruby
def paint(shape: String, options: Options)
paint("circle", size: 3)           # paint("circle", Options.new(size: 3))
```

A capital letter in the parameters is a type that each call decides:

```ruby
def convert(list: [T], &block: T -> U) -> [U]
  out: [U] = []
  list.each { |x| out.push!(yield x) }
  out
end
convert(["a", "bcd"], &.size)      # => [1, 3]
```

A block goes with its call. A function that is a value can be in a variable, a list or a
field. It keeps copies of the variables that it uses, so it cannot change them:

```ruby
double = ->(x: Int) { x * 2 }
double.call(4)                     # => 8
def adder(n: Int) -> (Int -> Int)
  ->(x) { x + n }
end
```

Structs and enums can have such types too, and each use decides them:

```ruby
struct Page[T]
  items: [T]
  number: Int = 1
  def convert(&block: T -> U) -> Page[U]
    Page.new(items.map { |x| yield x }, number)
  end
end
page = Page.new(orders)            # a Page[Order]
empty = Page[Order].new([])        # nothing else says it here
```

An interface says what such a type can do. A type satisfies it by having the
methods, or fields with those names, and does not declare it:

```ruby
interface Priced
  def price -> Float
end
def dearest(list: [Priced]) -> Priced
  list.reduce(list[0]) { |best, x| x.price > best.price ? x : best }
end
```

It can also have methods with a body, for the structs and enums that include it. They are
copied to each one, so there are no parents. What a type has of its own comes first:

```ruby
interface Priced
  def price -> Float

  def with_tax(rate: Float = 0.21) -> Float
    price * (1.0 + rate)
  end
end

struct Book
  include Priced
  title: String
  price: Float
end

Book.new("Emma", 10.0).with_tax    # => 12.1
```

With `def self.`, an interface gives methods of the type, where its own name is the type that
includes it. That is how `include ar.Model`, of `packages/ar`, gives `Post.all` and `post.save`.
An interface can include others, and what it writes comes before what they give.

A macro is a template of fields and methods, with a name and a type to fill in. In an interface
it is for the structs that include it, and on its own for any. `lume fmt` writes below each use
what it adds, and `lume expand FILE` shows its code. It can have options, as in
`validates title, length: 3..80`. This is in `packages/ar`:

```ruby
interface Model
  macro has_many(rows: Row)
    def rows -> Many[Row]
      Row.many(key_of(Model.name), id)
    end
  end
end

struct Post
  include ar.Model

  id: Int = 0
  title: String

  has_many comments: Comment
  #=> def comments -> ar.Many[Comment]
end
```

`Comparable` is there for what `<` can compare, which is Int, Float and String, and `Key`
for what can be the key of a hash: Int and String. `Record` is any struct that can be JSON,
so a function can read it from a row, `Record.from_row(row)`, and write it, `x.to_json`.

`Note.fields` says what a struct has, and `note.to_row` gives its values as text, without those
that are nil. So a function can write a form or a table for any `Record`:

```ruby
def lines(record: Record) -> [String]
  row = record.to_row
  Record.fields.map { |name, f| "#{name} (#{f.type}): #{row[name] || "nothing"}" }
end
```

`Note.defaults` is a row with what `new` puts when nobody gives a value.

A constant has its whole name in capitals, and any function of any file sees it. Its value is
a number, a text, `true` or `false`, or operations with them:

```ruby
MAX_SIZE = 10 * 1024 * 1024
```

`next` ends a block, or a turn of a loop, with a value if it has one. `break` leaves
a `while` or an `each`:

```ruby
prices = orders.map do |o|
  next 0 if o.free
  o.total
end
```

For addresses with parts that change, `http.router` is plain Lume in `cli/std/http.lume`:

```ruby
r = http.router(req)
return home(db) if r.match!("GET /")
return article(db, r.param("slug")) if r.match!("GET /news/:slug")
return http.ask_password("Admin") if !req.login?("admin", password)
```

Every request has its own arena. `examples/web` is a guestbook with a form that
uses a database. [`packages/web`](packages/web/README.md) is a small framework on top of
this, with sessions, forms and protection from other sites, and `examples/notes` uses it
for accounts with passwords and a JSON API. [`packages/mvc`](packages/mvc/README.md) is one in the
style of Rails, and `examples/blog` a blog in two languages with it. `cli/std/sql.lume` and `cli/std/http.lume` have the types and functions of these packages. The server has no
TLS: to be on the internet it needs a proxy in front.

## Templates

`show.html.elume` is HTML with Lume inside, and becomes a function of the program:

```erb
<%# locals: (article: Article, related: [Article] = []) %>
<%= render "../layout", title: article.title do %>
  <h1 class="<% if article.featured %>featured<% end %>"><%= article.title %></h1>
  <% article.tags.each do |tag| %>
    <a href="/tags/<%= tag %>"><%= tag %></a>
  <% end %>
  <%= render "list", articles: related %>
<% end %>

http.html(render("views/articles/show", article: article))
```

The path starts from the folder of the file with the `render`, and is plain text: the
templates are inside of the binary. `yield` in a layout is what its block gives.

The compiler follows the HTML, so these are errors with their line: a tag without its
end, an attribute twice, an `if` that opens a `<div>` and does not close it, a local
that is missing or has another type, and a value that can be nil. It also knows how to
write each value: `<%= %>` is escaped as text, as an attribute, as part of an address
(`javascript:` goes nowhere, also in two pieces), as JSON in a `<script>` or as a colour
or size in a `<style>`. `<%== %>` is for what already is HTML. `lume fmt` does not change templates.

A folder with a JSON file for each language can be a type, whose methods are the texts:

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

A text that does not exist, that a language does not have or whose values are others does not
compile. [`packages/i18n`](packages/i18n/README.md) chooses the language of each visitor.

`import cache` has counts that all the requests share: `cache.increment(req.remote_ip, 60.0) > 100`
is whether an address made more than 100 in a minute.

`import markdown` turns Markdown into HTML that is safe for text from anybody, with the
tables, task lists and links of GitHub: `<%== markdown.html(comment.body) %>`.

`import xml` reads XML that has data, such as a feed:

```ruby
feed = xml.parse(http.get("https://example.com/feed.xml").body)
feed.all("item").each { |item| puts item.value("title") || "" }
feed.all("media:content").map { |image| image.attributes["url"] || "" }
```

## Projects

```sh
lume new shop && cd shop
lume add words                  # by its name in the index
lume add greet --git https://github.com/you/greet
lume exec mvc new blog          # runs the command that a package brings
lume run
lume dev                        # runs it again each time that a file changes
lume test
lume build                      # creates build/shop
```

`lume test` runs the files of the folder `tests`:

```ruby
test "adds the prices" do
  assert total(orders) == 12.5
end
```

When a comparison fails it shows both values. `assert` works in any program, where
it stops with an error. The tests of a library import it by its name, and those of a
program `require` its files.

`lume.toml` says which packages a project uses and `lume.lock` the exact commit of
each one. A package is a git repository with a `src/lib.lume`, created with `lume
new NAME --lib` and published with `lume publish`, which pushes a version tag.
Versions that are not compatible can live in the same program: `lume add words
--version 1.2 --as words_old` gives one of them another name.
Several packages can share a repository: `--git https://github.com/you/many#packages/greet`,
whose versions are tags such as `greet-v1.0.0`.
`lume = "0.1.3"` in its `lume.toml` is the first version of Lume that it works with. Those
that need a newer one than yours are left out.
`packages/README.md` explains how to give a package a name in the index. `lume add web` brings the web framework.

A package can also bring a command, which is its `src/main.lume`. `lume exec NAME` runs it
in the version that the project uses, or the newest one outside of a project that has it.
`lume exec mvc new blog` creates a site that already works, and in it `lume exec mvc
generate note title:String text:Text` adds a table with its pages and its test.

`lume repl` in a project starts with `src/console.lume`, if there is one.

## One style

```sh
lume fmt              # writes every .lume file of this folder in the only style
lume fmt --check      # lists those that are not, for continuous integration
lume fmt - < a.lume   # for editors, without updating the comments of macros
```

`lume touches` lists the functions that reach outside of the program, with the first call that
leads there, and what each package can reach. The rest only compute:

```text
src/routes.lume:59  add  databases (ar.Table.insert), files (notes)
package ar  databases, environment
package web  files
```

There are no options. As in gofmt, you decide where lines end, and the rest is
decided: indentation, spaces, a blank line around each definition and after a `return`
or several together, comments side by side, `&&` instead of `and`, and blocks with braces
in one line and `do ... end` in several. It compares the program before and after, and never writes a file that would do something else.

## Website

`site/` has the documentation and a playground, and is a Lume program: `cd site && lume run`
serves it on port 3000. `lume run export FOLDER` saves it as files, and a workflow publishes
them in GitHub Pages.

The playground has no server. `browser/` is the same compiler in WebAssembly, which generates
the bytecode of [Pulley](https://docs.rs/pulley-interpreter), from Cranelift, and interprets it
in the page. `site/wasm` builds it, and `node tests/browser.mjs` checks that programs give the
same there. It is much slower than native code, tasks run one after another, and there are no
files, databases, network or time zones.

## Not there yet

- Channels, interfaces outside of parameters.
- The HTTP client has no HTTP/2, and text that is not UTF-8 is only bytes.
- `parallel` blocks may only contain spawns.
- Tasks cannot share data that changes, so a server keeps it in a database.
- The console never frees replaced functions or values of its variables.

## Contributing

Open work is in `docs/tasks/`. Agents should start with `AGENTS.md`.

## Source

- `cli/src/syntax.rs`: lexer and parser
- `cli/src/load.rs`: files and packages of a program
- `cli/src/texts.rs`: the JSON files with texts in several languages
- `cli/src/package.rs`: `lume.toml`, versions and fetching packages
- `cli/src/check.rs`: types, value semantics, race checks, regions
- `cli/src/codegen.rs`: Cranelift code generation, shared by JIT and binaries
- `cli/src/main.rs`: console, `run`, `build`
- `browser/src/pulley.rs`: a Cranelift module with bytecode, and the machine that runs it in a page
- `cli/src/editor.rs`: colors and completion of the console
- `runtime/src/lib.rs`: arenas, strings
- `runtime/src/tasks.rs`: runs the tasks
- `runtime/src/memo.rs`: the results of `memo def`
- `cli/src/natives.rs`, `runtime/src/natives.rs`: functions for programs
- `runtime/src/hash.rs`: hashes
- `runtime/src/shape.rs`: descriptions of types for the runtime
- `client/src/lib.rs`: HTTP client. Its static library, with the runtime, is what programs link
- `runtime/src/time.rs`, `cli/std/time.lume`: dates and time zones
- `cli/std/core.lume`: methods of arrays, hashes and strings that are written in Lume
- `runtime/src/process.rs`, `cli/std/process.lume`: running other programs
- `runtime/src/deflate.rs`, `cli/std/zlib.lume`: compression
- `runtime/src/png.rs`, `cli/std/png.lume`: writes PNG images
- `runtime/src/multipart.rs`: forms with files
- `runtime/src/json.rs`, `cli/std/json.lume`: JSON and rows of a database
- `runtime/src/http.rs`, `cli/std/http.lume`: HTTP server
- `runtime/src/embed.rs`: folders inside of a binary
- `runtime/src/entities.rs`: the entities of HTML
- `cli/std/markdown.lume`: Markdown to HTML
- `cli/std/xml.lume`: reads XML
- `runtime/src/sql.rs`, `cli/std/sql.lume`: SQLite and PostgreSQL
- `client/src/net.rs`, `cli/std/net.lume`: connections with TCP and TLS
- `runtime/src/crypto.rs`, `cli/std/crypto.lume`: passwords, tokens and signatures
- `runtime/src/evacuate.rs`: frees the garbage of long loops
- `runtime/src/room.rs`: how much memory is left

## License

[MIT](LICENSE). The font of the website has its own, in `site/public`.
