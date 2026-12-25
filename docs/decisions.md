# Decisions on the way to a web page and packages

On 2026-12-23 Jose asked for everything a web page needs, then packages like
those of Cargo or RubyGems, and left the decisions to the agent. This file lists
them, so that he can overrule any of them.

## Order of work

One pull request each: hashes (05), strings and arrays (06), errors and files
(07), modules and HTTP server (08), packages (09).

## Hashes

- The type is `{String => Int}` and the literal `{"a" => 1}`. `=>` tells them
  apart from tuples. `{}` is an empty hash and needs a declared type.
- Keys are `Int` or `String`. Other types would need hashing for every type, which
  nothing asks for yet.
- `h[key]` is an optional. `h[key] = value` adds or replaces.
- They keep the order of insertion, as in Ruby.
- They are values: assigning one copies it.
- A value inside a hash cannot be modified in place, because it may not be
  there. It has to be read, changed and stored again.
- `delete!` keeps the order by moving the later entries, so it takes time
  proportional to the size.
- Strings are hashed with a random key per process, because a web server puts
  what strangers send in hashes.
- A block with several parameters takes a tuple apart, so `each { |k, v| }`
  works for hashes and for arrays of pairs.

## Strings and arrays

- Names follow Crystal where it is clearer than Ruby: `starts_with?`, not
  `start_with?`. `replace` changes every occurrence.
- `to_i` and `to_f` on a string return optionals. Ruby returns 0 for `"abc"`,
  which hides mistakes in what a visitor sends.
- Positions count characters, not bytes, so `s[i]` takes time proportional to
  the size.
- Slices such as `s[2..5]` and `xs[1..-1]` are cut to what exists. A single
  position out of bounds is an error, as it already was in arrays.
- Methods that change a string return a new one: strings are immutable.

## Errors and files

- `raise` takes a string and `rescue => e` gives it back. There are no classes,
  so there are no kinds of errors: a function that can fail in ways that the
  caller should tell apart returns an enum.
- `rescue` also catches runtime errors such as a division by zero.
- What the body of a `begin` had already changed stays changed, except that a
  method ending in `!` that fails may leave some fields of `self` as they were.
- `File.read` and the like raise an error when they fail. Text has to be UTF-8.
- `def self.name` defines a function of a type, called `Type.name(...)`.
- Enums can have methods, declared after their variants.

## Modules

- `require "./orders"` adds a file, as if it were part of the one that asks for
  it. Its path is relative to that file.
- `import http` makes a package available as `http.name`, and `import http as web`
  under another name. Unlike in Ruby, names of packages never mix with those of
  the program, so two packages can both define `Response`.
- Only the main file can have loose statements. Otherwise the order in which
  files load would change what a program does.
- Everything in a package is public for now.

## HTTP server

- It is a package that comes with the compiler. Its types and helpers are written
  in Lume, in `cli/std/http.lume`; reading and writing requests is in the runtime.
- It is written by hand, without new dependencies: HTTP/1.1 with connections
  that stay open, no TLS and no HTTP/2. In production it goes behind a proxy
  such as Caddy or nginx.
- Each connection has a thread and each request an arena. Tasks that can be
  suspended would allow many more connections, but nothing needs them yet.
- It listens on 127.0.0.1 unless `host:` says otherwise.
- The block cannot modify variables from outside, like that of `par_map`. Data
  that has to last goes to files for now.
- An error while answering is a 500 and a line on standard error, never the text
  of the error in the page.
- Limits: 1000 connections, 64 KB of headers, 100 files in a form, and 30 seconds
  to receive each MB of a request.
- `max_body` and `max_upload` say how many bytes a request can bring, 10 MB each
  unless the program says otherwise. They are two because a body or the fields of
  a form stay in memory, while files go to disk as they arrive: accepting videos
  must not let anybody fill the memory with text.
- Files of a form (`multipart`) go to temporary files that only their owner can
  read, because a `String` is always UTF-8. They are deleted after the response:
  `req.file("photo")` and `file.save(path)` keep one. Its name never has folders,
  but the name and the type are what the client says.
- `http.compressed(req) { ... }` sends text with gzip, and a program has to ask for it. A
  page with a secret next to something that an attacker chooses can reveal it by its size,
  and a proxy often does this already.
- `http.static(folder, path)` never leaves the folder or shows hidden files.

## HTTP client

- TLS comes from `rustls`, written in Rust, with `aws-lc-rs` for the cryptography,
  its default. That one is C and assembly. `ring` is smaller, but `rustls` has
  deprecated it because it has no post-quantum algorithms.
- It trusts the authorities of the machine, which it updates, or those of the file
  in `SSL_CERT_FILE`. There is no way to skip the check of a certificate.
- It is a crate of its own, so that only programs that make requests grow, by 2.9 MB.
  This also needs that functions that nobody calls are checked but not compiled.
- It returns the same `Response` as the server. A status such as 404 is not an error.
- Redirects are not followed: a program that sends a token, or takes an address from
  its users, has to decide where it goes.
- `timeout` is for the whole request. Finding the address of a name is not in it.
- There is no limit on the size of a response. `download` writes it to disk as it
  arrives, and `res.bytes` has what is not text.
- It asks for gzip and undoes it, as those of Go and Ruby do, unless the program asks for a
  format itself. `max` is for what comes out, so a small answer cannot fill the memory.
- `res.content` is empty when the body is text, to not have everything twice.

## Packages

- A project has a `lume.toml`, in the format of Cargo, with `[package]` and
  `[dependencies]`. Programs start in `src/main.lume` and libraries in
  `src/lib.lume`.
- There is no server to run. A package is a git repository and its versions are
  tags such as `v1.2.0`, so publishing is pushing a tag.
- Names come from an index: a file for each package in the `packages` folder of
  this repository. It only says where the package lives. `LUME_INDEX` changes it.
- `"1.2"` means 1.2 or later without reaching 2.0, as in Cargo. Before 1.0, the
  second number is the one that may break things.
- Those who need compatible versions of a package share one, and the others get
  one each: 1.2 and 1.5 share, 1.2 and 2.0 do not. Types of two versions are
  different types, and errors show their versions. Packages only have
  definitions, so two copies cannot disagree about shared state.
- A project uses two versions at once by giving one another name in `lume.toml`:
  `words_old = { package = "words", version = "1.2" }`. Versions are never in the
  code, so changing one does not touch every file.
- `lume.lock` has the exact commit of each package. Only `lume update`, or a
  change in the manifest that needs it, moves to other versions. A tag that moves
  does not change what a project gets.
- Code can only import the packages that its own `lume.toml` names, not those
  that come with others.
- Packages run no code when they are installed.
- Fetched packages are kept in `~/.lume`, or in `LUME_HOME`. Lume uses the `git`
  program, so private repositories work with its credentials.
- `toml` is a new dependency of the compiler, not of the runtime.

## Structs and enums with types

- `struct Page[T]`, `enum Result[T]`, and `Page[Order]` as a type, as in RBS. Crystal
  uses parentheses, which in Lume always hold values.
- The letters are declared, unlike in functions, because `Pair[A, B]` needs an order.
  An interface works in the place of a letter: `struct Sorted[Ordered]`.
- `Page.new(orders)` finds the types in the arguments, or in the type that is expected
  there. When neither says it, `Page[Order].new([])` does.
- Each use is a type of its own, as with functions, so it costs nothing at run time.
- Methods can have more types than their struct: `def convert(&block: T -> U) -> Page[U]`.

## Default values

- `def list(page: Int = 1)`, and the same in the fields of structs and enums. Each
  value is a small function that is called when the argument is missing, so it is
  evaluated in each call, as in Ruby, and there are no shared arrays as in Python.
- It cannot use the other parameters, which Ruby allows. Nothing needed it yet.
- `from_json` does not use them: a field that is missing is still an error, or nil.
- There is no `**options`. A struct with default values does the same, and its names
  and types are checked.

## Tests

- `test "name" do ... end`, as Jose asked, and one `assert` for everything. It knows
  comparisons, so there is no `assert_equal` to learn.
- `assert` is part of the language because it needs to see both sides. `test` is a
  function of `cli/std/test.lume` that only `lume test` adds.
- An error ends its test and not the others. Each file is a program of its own.
- After `assert x`, an optional is known to have a value, as after an `if`.

## Databases

- `import sql` works with SQLite and PostgreSQL, and the address says which one.
  Values are written `$1`, `$2` in both, and never become part of the statement.
- It uses the libraries of the machine, SQLite and `libpq`, loaded when a program
  opens a database. Nothing is added to the runtime or to other programs, but the
  machine that runs the binary needs the library.
- Rows are `{String => String}`, as text. A column that is null is not in its
  row, because the values of a hash cannot be optional. `[Order].from_rows(rows)` makes
  structs of them, and reads columns with JSON when a field is not a simple value.
- A `Db` holds a number, so copying it is not aliasing: the connections are
  outside of the memory of the language, as files are. Up to 10 are shared by all
  the tasks, and a query waits 5 seconds for a free one.
- `db.transaction { |c| ... }` runs its block with a connection of its own, and an
  error undoes the changes. `db.connection` and `release` are the pieces of it.
- SQLite uses a write-ahead log and checks foreign keys.

## Any number of arguments

- `def f(*names: String)` gets the rest of the arguments as an array, and
  `f(*list)` passes one.
- If the type is an enum, an argument becomes the variant that has a single field
  of its type, and `nil` the one without fields. This only happens here, so that
  `db.query(text, 1, "a", nil)` works without conversions anywhere else.
- Errors in packages that come with the compiler show the line that called them.

## Functions with blocks

- A block is the last parameter of a function and has a type, like any other:
  `&block: Int, String -> Bool`. `yield` runs it. It cannot be kept in a variable.
- An earlier design copied the function in the place of each call. It needed no
  types, but these functions could not call themselves, were not checked unless
  somebody called them, and could return something different in each call. Now
  they are compiled once, and `yield` costs 0.2 ns more than the turn of an `each`.
- A block can change the variables around it. They travel with it, come back
  after the call, also after an error, and loops that free memory update them.
- So a task cannot use `yield`: two could change a variable at the same time.
  `par_map` and `http.serve` are still part of the compiler for that reason.
- `return` inside of a block is an error for now. It would skip the end of the
  function around it, such as the commit of a transaction.
- `next` ends any block, or a turn of a loop, with a value. The first `next` of a
  block whose type nothing decides, such as that of `map`, sets it.
- `break` only leaves `while` and `each`, which have no value. From another block
  it would have the same problem as `return`.
- The block of a method that ends in `!` cannot use the variable that the method
  is changing, because it would see it half done.
- They are the middleware of a web server. There is no list of layers as in Rack:
  `http.logged(req) { with_user(req) { |user| ... } }`.
- `raise` without a message, inside of a rescue, repeats the error with its line.

## Equality

- `==` compares the whole value, whatever its type: two arrays, structs, enums or
  hashes are equal when everything inside of them is. The order of the keys of a
  hash does not matter.
- Only values of the same type can be compared, except an optional with a value
  that is there: `xs.first == 3`.
- A `T` has it too, because every value does. There is no way to change it.

## Types that each call decides

- In the signature of a function, a capital letter that is not the name of a type
  stands for any type. The arguments decide it, and then what the block returns.
- The function is checked once for any type, so a `T` can only be stored, passed,
  returned, compared with `==` and shown. It is compiled once for each type that calls it, which keeps
  values without boxes, at the price of more code.
- A block without a value makes its `T` nothing, so `db.transaction { ... }` works
  with and without a result.
- Only functions have them. Structs need more design.

## Interfaces

- An interface is a `T` that has some methods: in each call it is one type, and the
  function is compiled for it. So calling a method costs the same as with the type
  itself, and there are no values whose type is only known while running.
- An array cannot mix types because of that. An enum covers it.
- Types do not declare that they satisfy one. It is checked where they are used,
  by calling each method with values of the types it asks for. So fields, methods
  of the language and any type that Lume accepts there are good.
- Inside of an interface, its name is the type that satisfies it:
  `def before?(other: Ordered) -> Bool`.
- They have no methods with a body. A function that takes the interface does it.

## JSON

- Every value has `to_json`, and types have `from_json`: `Order.from_json(text)`,
  `[Order].from_json(text)`. There is nothing to import or to declare, because the
  compiler knows the fields.
- Reading checks everything: a missing field, another type or an `Int` that does
  not fit are errors that say where, such as `items[1].price`. Only optional
  fields can be missing. Fields that the struct does not have are ignored.
- A variant with fields is an object with its name in `type`, and one without
  them is its name as a string.
- `<` is written as `\u003c`, so JSON can go inside of a page.
- When the shape is not known, `import json` has `json.Value`, an enum with a
  variant for each kind of value. It is written without `type`. Its methods return
  `Null` for what is not there, so they can go one after another.

## Accounts and cookies

- `import crypto` has what a site with accounts needs: password hashes, random
  tokens, signatures and a comparison that takes the same time for any mistake.
- Passwords use PBKDF2 with SHA-256 and 600,000 rounds, as OWASP recommends.
  Argon2 resists better, but it is much more code to write without dependencies.
  Stored hashes say how they were made, so this can change later.
- SHA-256 is written by hand and tested with published examples. Nothing is
  encrypted: that needs a reviewed library.
- `sign` and `verify` protect a text that the browser keeps. The examples prefer a
  session in the database, because it can be closed.
- A response can set several cookies. They are `HttpOnly` and `SameSite=Lax`, so
  forms of other sites do not carry them.

## Types that contain themselves

- A type can contain itself inside of an array or a hash: `children: [Tree]`.
  Directly it is an error, because values are stored one inside of the other.
- A tree is a value like the rest: assigning it copies it, and cycles cannot
  exist. A graph needs a hash of nodes by name.
- Copying these values and freeing the memory of loops use a list of what is left
  instead of recursion, so a very deep value cannot fill the stack.
- JSON has a limit of 100 lists inside of others. Text shows `...` from there.

## Dates

- `import time` has one type, `time.Time`: seconds since 1970 and the zone that its
  parts are in. Fractions of a second are read and forgotten.
- The rules of the zones are read from `/usr/share/zoneinfo`, so the system updates
  them. A container without `tzdata` only has UTC, and the error says so.
- Nothing uses the zone of the machine: a program that needs one names it.
- `add` works with the calendar for years, months and days, and with real time for the
  rest: a day later is the same hour, also when the clocks change.
- An hour that happens twice is the first one, and one that does not exist moves as
  much as the clocks.
- Formats are those of `strftime`, with names in English.
- A date that does not exist is an error in `date`, and nil in `parse`, whose text can
  come from anywhere.

## Methods written in Lume

- New methods of arrays, hashes and strings go in `cli/std/core.lume`. Only those that
  need the compiler or have to be faster are elsewhere. Every program loads them, and
  only those that it calls are compiled.
- `Comparable` and `Key` are interfaces that basic types satisfy, for functions that
  compare or that keep values in a hash. A type of the program can use those names.
- `max`, `min`, `index` and similar give nil when there is nothing.
- `round`, `floor` and `ceil` give an Int, and `fixed(2)` a text with two decimals.

## Other programs and bytes

- `process.run` takes a list, never a line for a shell, so text from outside cannot
  become a command. It waits for the program to end and to close its outputs.
- There is no type for bytes. Functions that need them take and give hexadecimal, and
  `base64` converts it. Files that are not text are copied, downloaded or hashed by path.
- MD5 is only there because other formats ask for it.

## One style

- `lume fmt` has no options, so there is nothing to discuss. It works on words and
  not on the syntax tree, which has no comments and forgets how things were written.
- The parsed program has to be the same before and after, without its line numbers.
  So a mistake in the formatter is an error and never a changed program.
- The author decides where lines end. There is no maximum width, as in gofmt.
- `foo do ... end` is a block for `foo`, so that both ways to write a block mean the
  same. In `test name do`, it is for `test`. When changing the braces would give the
  block to another call, as in `puts twice { ... }`, they stay.
- `;` is only for several statements in a block of one line.
- The programs in `tests/` have the style too. `tests/untidy.txt` keeps the rest of the
  ways to write things.

## Templates

- A template is translated to Lume and compiled with the program, by the same parser
  and checker. Nothing is read or interpreted for each request.
- `.lume` is Lume, and `.elume` is embedded Lume: `show.html.elume` gives HTML.
- Every way through an `if`, a `case` or a loop has to leave the HTML where it was. It is
  stricter than needed, but then each place of a template has one meaning, which is what
  makes escaping by context possible. Attributes and values can have an `if` inside.
- There is no type for safe HTML. `render` and `yield` are not escaped because of how they
  are written, and anything else needs `<%== %>`, which is easy to look for.
- Values are not allowed where no way to write them is safe: outside of quotes in a tag,
  in `onclick` and in `srcdoc`.
- `return`, `begin` and definitions are not for templates. `next` is, when no tag is open.
- `render` is a reserved name, as `yield` is.

## Texts in several languages

- The compiler reads the JSON files, as it does with templates, so there is no file that somebody
  has to generate again. Jose decided it on 2026-12-25.
- They become a struct for each group, with a method for each text. So the errors of the
  compiler and the completion of the console know them without anything else.
- All the languages have the same texts. Rails uses another language when one is missing, and
  then nobody sees it until a visitor does.
- Values are only `String`. With any type, a value that is nil would be written as "nil".
- They are in alphabetical order and not as in the text, which is another one in each language.
- JSON and not YAML, because of its rules: in YAML, `no` is a language and also false.

## Routes

- The router is a struct of the `http` package. The language knows nothing about routes,
  and `case` on the verb and the path is still enough for addresses that do not change.
- Each route is a line that returns, tried in order, so the first one that matches wins.
- `param` with a name that is not in the route is an error of the request, not of the
  compiler: the price of keeping it out of the language.
- `login?` compares the whole "name:password" in the same time however much is right.

## Folders inside of the binary

- `http.embed` is a function of the `http` package. The compiler only finds the folder,
  from the file with the call, and gives the function its name in the program.
- `lume run` and the console read the same folder from disk each time, so that changing a
  style does not need a restart. `lume build` keeps it as it was then.
- What is served is the same in both: no hidden files and no links that lead outside.
- Only folders that the program uses go inside, and without the paths of the machine that
  built it.
- Files are sent from the memory of the binary, without copies.

## Markdown

- The package is written in Lume, with nothing in the runtime.
- The tags in the text are left out, and what is between them stays. CommonMark lets them
  through, and then every program needs something else to clean them. Text such as
  `List<String>` needs to be code. Addresses such as `javascript:` are left empty.
- An `&entity;` stays as it is for the browser, without a table of 2,000 names.
- Quotes and lists have at most 50 levels, and no text takes a time that grows much faster
  than its size, because it can come from a stranger.

## XML

- `xml.parse` gives a tree of elements, for data. The text of an element is all together,
  so it is not for documents where text and tags are mixed.
- Names keep the prefix that is written, such as `media:content`. Nobody has to know the
  addresses of the namespaces, and feeds always use the same prefixes.
- It is an error if the tags do not match, because a feed cut in the middle would lose
  news without a word. Smaller errors are read: an `&` alone, or an unknown `&entity;`.
- There are at most 64 elements inside of others, because each copy of an element copies
  what it has inside, and the text can come from a stranger.
- What a DOCTYPE declares is ignored, so a text cannot grow or read files with it.
- `unescape_html` knows the entities of western languages and of punctuation, not the
  2,000 names of HTML.

## Playground

- Programs run in the page of who writes them. A server would need a sandbox for code of
  strangers, limits and somebody to look after it.
- Cranelift does not generate WebAssembly, but it does generate the bytecode of Pulley, and
  its interpreter works in a page. So the one code generator stays, and only the module that
  links the code is new.
- Structures that generated code reads have 64-bit words also where pointers have 32.
- Checks of overflow, which Pulley does not have, become other instructions just before.
- A page does not try to have files, databases or network. The program gets an error.

## Safe calls

- `value&.name` is nil when the value is. As in Ruby, it does not skip the calls after it,
  so `a&.b.c` does not compile and `a&.b&.c` does. Where nil comes from is always visible.
- Unlike in Ruby, it is an error if the value is never nil: whoever reads `&.` can trust it.

## Connections of the HTTP client

- They stay open for 4 seconds after a response, up to 64 for all the tasks. There is nothing
  to configure, open or close in a program.
- `POST` and `PATCH` always open a new one. A server can close a connection while a request
  goes, and then nobody knows if it was done. The others are sent again, as HTTP allows.

## Functions that are values

- `->(x: Int) { x * 2 }`, of type `(Int -> Int)`, and `f.call(2)`: Ruby has the first and the
  last, and Crystal almost the second. `f.(2)` and `f[2]` would be other ways to do the same.
- They have copies of the variables around them and cannot change them, as tasks. So they
  are values: they can go to another task and live longer than the function that made them.
- In memory they are immutable, as strings, so nobody copies them.
- They cannot be compared, printed as code or written as JSON.
- Blocks stay as they were. They change variables around them, so they cannot be kept.

## Tasks that wait

- As many tasks run as cores, without counting those that wait for the network, PostgreSQL,
  another program or `sleep`: `waiting` in `tasks.rs` says when. Another thread takes the core.
- Tasks are not suspended, so each one that waits keeps its thread. It is simpler, and only
  matters with thousands of them. `par_map` makes 8 pieces for each core.
- This needs a scheduler of its own, because rayon has a fixed number of threads. Who starts
  tasks also runs them, so a program never depends on a free thread.
- Threads share the groups that are not deep and keep the rest, or recursive programs with
  small tasks would only fight for the lock.

## Bytes

- `Bytes` is a type of its own and not a list of numbers, which would need 8 bytes for each.
  In memory it is as a string, so it is immutable and nobody copies it.
- `String` stays UTF-8 always, so `data.text` gives nil if it is not.
- `big_endian` and `little_endian` read and write numbers. Ruby has `pack` and `unpack`, whose
  letters nobody remembers.
- Bits have methods and not operators. They are rare, `|` and `&` already have meanings with
  blocks, and `<<` adds to a list. They compile to one instruction.

## Connections

- `net` has only what a client of a protocol needs. Protocols are packages written in Lume.
- A `net.Connection` is a number, as a `sql.Db`, so it has to be closed. `net.open` with a
  block does it.
- Checking the certificate is part of connecting, and cannot be turned off.
- What arrives in plain text before changing to TLS is an error: somebody in the middle could
  have added it.
- There are no servers: a block for each connection would need the same as `http.serve`.

## Compression

- DEFLATE is in the runtime because it is slow in a language that checks each index, and PNG
  already needed half of it. It is written by hand, as SHA-256, and tested with Python.
- What comes out always has a maximum: 1 MB of zeros takes 1 KB.
- Zip files are a package written in Lume, `packages/zip`.
