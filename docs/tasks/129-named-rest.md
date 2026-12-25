# 129. Any number of values with a name

Status: done

A function could take any number of values, `*values: Int`, but not with names that it does not know,
such as `tag("a", href: "/")`.

- [x] `**attributes: String` as the last parameter takes them, as a `{String => String}`. It can
  come after `*values`.
- [x] `**hash` in a call passes a hash, so that a function can give another one what it received.
- [x] Among values of an enum, such as `**fields: sql.Value`, each one becomes its variant, as with `*`.

A name of another parameter goes to that parameter. A mistake in the name of an optional one is then
one more value, and not an error of the compiler: that is the cost of a function that asks for it.
