# 137. Fixes from a review of 130 to 136

Status: done

None of this was in a release.

- [x] What a task checks with `if` about a `memo def` is only known inside of that `if` and of that
  task. Before, code after it could read a nil as if it had a value, and crash.
- [x] JSON with a key `(memo)` is ignored as any other, instead of ending the program.
- [x] Results of `memo def` stay while their struct does, also in a long `map` and inside of functions
  that are values.
- [x] With `**fields`, names never go to another parameter, as in Ruby. A column called `condition`
  was the SQL of the query.
- [x] A condition with names cannot have `?` or `$1` too, and the first of `limit(0)` is nil.
- [x] `presence` refuses empty lists and hashes, and `message` is also instead of the text of `with`.
- [x] `save` in a transaction of PostgreSQL gives the error that happened, not the one after it.
- [x] In a macro, `if given?(option)` without `else` can be the value of an optional.
- [x] `lume dev` closes the ports that a new version does not use, and notices when a file or a folder
  that was missing appears.
