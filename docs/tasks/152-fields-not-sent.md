# 152. A field that does not come stays as it was

Status: done

`form_for(post, only: ["title", "text"])` made `text` empty when the request did not have it, so a page that forgot a field
of `only` erased it from the record. Rails leaves it as it was, and now `mvc` too.

- [x] What does not come keeps the value of the record, and is shown again with it.
- [x] Except a `Bool`: a browser does not send a box without its check.
- [x] A new record still says what is missing, since its rules look at the whole record.
- [x] The tests that the generator writes, and those of `examples/blog`, send an empty field to see its error, as a browser does.
