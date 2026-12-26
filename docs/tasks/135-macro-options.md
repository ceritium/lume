# 135. Macros with options

Status: done

`validates title, length: 3..80` can be a macro of a package.

- [x] A macro can take only a name, and then options: `macro validates(field, length, if: condition)`.
- [x] `:field` is the name of the field as a text.
- [x] `given?(length)` is decided when the program compiles, and only the branch that stays is checked.
- [x] Several uses with the same method, which gives nothing back, run all of them in their order.
- [x] Errors in an option are in its line, and those of the macro in the line that uses it.
- [x] `lume fmt`, `lume expand` and the console know about them. Methods that an interface already has
  are not in the comments with `#=>`.
- [x] Ranges have `first`, `last` and `include?`.

The language knows nothing about validations. Those are in `packages/mvc`.
