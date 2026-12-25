# 120. Forms of a model

Status: done

The third step of `packages/mvc`, after its models (118) and the texts in several languages (119).

- [x] `mvc.form_for` puts what a visitor sent in a record, only in the fields that the program says,
  and checks it with the rules of the model.
- [x] What does not fit in its type is an error of its field, and the form shows it as it came.
- [x] `form.field`, `form.area` and `form.select` write the HTML of a field with its label and its
  error, and a screen reader knows that they go together.
- [x] The problems can be in the language of the visitor, with texts that the compiler checks.
- [x] The tests, in `tests/mvc`, pass with SQLite and PostgreSQL.

## Decisions

- `form.field` looks at the type of the field in the model. A text of several lines and a list are
  other methods, because their type does not say it.
- The name of a field is a text, so the compiler does not see a wrong one. It stops the request
  with an error that names it, and a test that opens the form finds it.
- `only` cannot have the id: the record that changes is the one that the program looked for.

The hidden `_method` for PATCH and DELETE comes with the routes, which are the ones that read it.
