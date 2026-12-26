# Projects and packages

```sh
lume new shop && cd shop
lume run
lume dev          # runs it again each time that you save a file
lume test
lume build        # creates build/shop
lume console      # runs src/console.lume, if there is one, and opens a console
```

`lume.toml` says which packages a project uses, and `lume.lock` the exact commit of each one.

## While you write

`lume dev` runs the project and, when one of its files changes, stops it and runs the new version. That takes about as long as compiling it, a moment. It looks at the code, at the templates and texts, at the folders of `http.embed`, and at the packages that come from a path.

If the new version does not compile, it shows the error and waits for the next change. It also keeps the port of a server open, so a browser that asks in the middle waits instead of failing, and gets a page with the error if there is one. With the package `web`, pages reload on their own, and sessions go on.

What the program had in memory is lost with each change. `lume dev FILE` does the same with a single file.

## Several files

`require "./orders"` adds another file, from the folder of the one that asks for it. It is as if its code were there.

## Tests

`lume test` runs the files of the folder `tests`:

```ruby
require "../src/orders"

test "adds the prices" do
  assert total(orders) == 12.5
end
```

When a comparison fails, it shows both values.

## Packages

A package is a git repository with a `src/lib.lume`.

```sh
lume add greet --git https://github.com/you/greet
lume new words --lib       # to write yours
lume publish               # pushes a tag with its version
```

`import greet` then gives you `greet.name`. Names of packages never mix with yours, and versions that are not compatible can live in the same program.

A package can bring a command too, which is its `src/main.lume`:

```sh
lume exec mvc new blog
```

In a project that uses the package, it is the command of that same version. Anywhere else, of the newest one.

`lume = "0.1.3"` in the `[package]` of its `lume.toml` is the first version of Lume that it works with, and `lume new` writes yours. `lume add` and `lume exec` leave out the versions of a package that need a newer Lume.

`lume add web`, only with the name, looks in the [index](https://github.com/ceritium/lume/tree/main/packages).

A repository can have several packages, each in its folder: `https://github.com/you/many#packages/greet`. `lume publish` in that folder pushes the tag `greet-v0.1.0`.

## One style

`lume fmt` writes all your files in the only style there is. It has no options, so there is nothing to discuss. `lume fmt --check` is for continuous integration.

`lume touches` lists the functions that reach files, the network, databases, other programs or the environment, and the call that leads there. The ones that are not in the list only compute. It also says what each package can reach, even in functions that you do not call, so you know what you add:

```
src/routes.lume:59  add  databases (ar.Table.insert), files (notes)
package ar  databases, environment
package web  files
```
