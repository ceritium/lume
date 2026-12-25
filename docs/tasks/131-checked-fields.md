# 131. Remember that a field is not nil

Status: done

`if page.text` did not let the code inside use `page.text`: only variables were remembered, so it
needed `text = page.text` first, or `page.text || ""`.

- [x] The checks that work with variables also do with their fields, `site.page.text`, and with what
  is in a list or a hash, `ages["Ana"]` and `ages[name]`.
- [x] What changes the variable, or a part of it, makes the compiler forget them.
- [x] A method is not remembered, because it can give something else the second time. The error says so.
- [x] `notice` is a field of the context of `mvc`, so a page can say `<% if c.notice %><%= c.notice %><% end %>`.

Asking again about what is already known, `page.text || ""`, is not an error, as it is with a variable:
there were programs with it.
