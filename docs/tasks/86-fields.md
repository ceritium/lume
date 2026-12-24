# 86. The fields of a struct

Status: done

Lume has no macros. The case that needed them was code for any struct: a form, a table, a CSV.

- [x] `Note.fields` gives `{String => {type: String, optional: Bool}}`, in the order of the
  struct. The compiler writes it, so nothing looks at types while the program runs.
- [x] `note.to_row` is the inverse of `Note.from_row`. Both work with a `Record` of a generic function.
- [x] `web.Table` uses them, and no longer writes and reads JSON to know its columns. Enums now
  work as columns.

A block that runs once for each field, with a value of another type each time, was the other way.
It would be the only block that is compiled several times, so it is not here.
