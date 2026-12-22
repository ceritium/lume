# Decisions on the way to a web page and packages

On 2026-12-23 Jose asked for everything a web page needs, then packages like
those of Cargo or RubyGems, and left the decisions to the agent. This file lists
them, so that he can overrule any of them.

## Order of work

One pull request each: hashes (05), strings and arrays (06), errors (07), files
(08), modules (09), HTTP server (10), packages (11).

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
