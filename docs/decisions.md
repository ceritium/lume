# Decisions on the way to a web page and packages

On 2026-12-23 Jose asked for everything a web page needs, then packages like
those of Cargo or RubyGems, and left the decisions to the agent. This file lists
them, so that he can overrule any of them.

## Order of work

One pull request each: hashes (05), strings and arrays (06), errors and files
(07), modules (08), HTTP server (09), packages (10).

## Hashes

- The type is `{String => Int}` and the literal `{"a" => 1}`. `=>` tells them
  apart from tuples. `{}` is an empty hash and needs a declared type.
- Keys are `Int` or `String`. Other types would need equality and hashing for
  every type, which nothing asks for yet.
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
