# Lume

> Lume is an experimental compiled language that reads like Ruby. It makes native code, has no garbage collector, runs tasks in parallel without data races and has a live console.

Lume is not Ruby. What works in Ruby and does not here, or is different:

- Parameters always have a type, and so does a result: `def total(orders: [Order]) -> Float`. The types of variables are inferred.
- There are no classes, modules, symbols or `method_missing`. `struct` has fields and methods, and `enum` has variants.
- An `if` has no `then`. In one line it is `x ? a : b`, with a space before the `?`, or `a if x`.
- There is no `**`, `<=>`, `++`, `for`, `until`, `ensure`, `'text'` nor regular expressions. For what Ruby has with another name, as `length` or `start_with?`, the error of the compiler says how it is here.
- An error is a text: `raise "no stock"`, and `rescue => e` gives that text.
- Values are copied. After `b = a`, changing `b` does not change `a`.
- Parameters are read-only. Only methods that end in `!` change `self`, and they write `self.name = value`.
- `String?` may be `nil`, and the compiler asks for a check: `if name`, `name || "none"`, `name ||= "none"` or `name&.size`. `if name = find(id)` keeps the value, only for what can be `nil` and with nothing after it, as in `while line = gets`.
- `xs[i]` ends in an error if there is no such position. `xs.first`, `xs.find` and `hash[key]` give an optional.
- A `String` is always UTF-8. Other data is `Bytes`: `File.read_bytes(path)`, `text.bytes`, `data.text`, which is optional, and `data.big_endian(at, size)` in place of `unpack`.
- `&`, `|`, `^`, `<<` and `>>` are not operators of numbers: use `n.bit_and(255)` and `n.shift_left(8)`.
- An empty list or hash needs a type: `names: [String] = []`, `counts: {String => Int} = {}`.
- A function in a variable is `double = ->(x: Int) { x * 2 }`, of type `(Int -> Int)`, and only `double.call(4)` runs it. It has copies of the variables around it, so it cannot change them. Blocks can.
- `7 / 2` is `3`, as in Ruby, and `7 / 2.0` is `3.5`.
- `import json` brings a standard package, and `require "./orders"` a file of the project. `require "../locales" as Texts` makes a type of the texts in `es.json`, `en.json`...: `Texts.new("es").posts.hello(name: "Ana")`.
- `lume run FILE` runs a program, `lume check FILE` only looks for errors, `lume fmt` formats, `lume expand FILE` shows the code that macros add, `lume touches FILE` lists the functions that reach files, the network and so on, and in a project `lume check` looks at all of it and `lume test` runs the tests.

## Documentation

