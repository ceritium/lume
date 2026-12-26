# 158. The names of Rails to create rows

Status: done

`create_new` was a name of its own for something that Rails does in other ways, and nobody who knows Rails would look for it.

- [x] `create_new` is gone.
- [x] `Post.create!` and `post.comments.create!` in `mvc`: an error with what is wrong, where `create` gives nil. In `ar` nothing is checked, so `create` is already an error if the database refuses the row.
- [x] `find_or_create_by` and `create_or_find_by` in `ar`, `mvc` and the rows of another, and with `!` in `mvc`. The fields that nobody gives have the default values of the struct.
- [x] A field that is missing or that does not exist is an error also when the row is there already.
- [x] Signing up says that the email is unique in the model, and uses `create`. Two at once make one account.

Not as in Rails: a block does not fill in the rest of the fields, because Lume would need a struct without them. For that, `User.first(email: email) || User.create!(email: email, name: "Ana")`.
