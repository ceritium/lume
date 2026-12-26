# 156. The default values of a struct

Status: done

`Note.from_row(row)` needs all the columns, and it has to: a row that is saved again without some of them would lose what they had. But to make a new record from a few values, as `Tag.find_or_create_by(name: "new")` does, the rest is what `new` would put.

- [x] `Note.defaults` gives it as a row, `{String => String}`, without the fields that need a value and those that are nil.
- [x] It works with a `Record` of a generic function, with enums, lists and structs inside, and gives way to a `def self.defaults` of the program.
