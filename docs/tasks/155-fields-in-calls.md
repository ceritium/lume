# 155. The fields of a struct in a call

Status: done

`Post.create(Post.new(title: "Hello"))` says `Post` twice. As Ruby lets the last hash go without its braces, a last parameter that is a struct takes its fields in the call: `Post.create(title: "Hello")`.

- [x] The names that no parameter has are its fields, with their types and default values. Those of a parameter are of the parameter.
- [x] For any function or method, also when the struct is the type of an interface or of a generic one, such as `post.comments.create(text: "First")`.
- [x] A value that is already made goes as before, and `new` itself does not do it: `Line.new(x: 1)` does not look inside of its last field.
- [x] A wrong name says which one could be.

Not for a `Page[T]` whose `T` this call would have to decide: there the struct is written.

The cost: `connect("web", port: 3000)` does not say that there is an `Options`.
