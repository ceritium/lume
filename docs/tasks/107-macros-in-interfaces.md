# 107. Macros in interfaces

Status: done

`include ar.Model` already says where a model comes from, so `ar.` before each relation was
noise. Now `include` brings everything that the interface has: methods, those of the type and
macros.

- [x] An interface can have macros, only for the structs that include it. Its name is the struct
  in them, as in its methods.
- [x] Two that a struct could use with the same name are an error, and one without its `include`
  says which one is missing.
- [x] `lume fmt`, `lume expand` and the console know them.
- [x] `ar` 0.2 has `has_many`, `has_one` and `belongs_to` in `ar.Model`, and `generate` uses them.
- [x] `Self?` works in a macro, and `Self.name` with a struct that has types of its own.
