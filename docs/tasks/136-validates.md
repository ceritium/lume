# 136. Validations as in Rails

Status: done

`validates title, presence: true, length: 3..80` in the models of `packages/mvc`.

- [x] `presence`, `length`, `range`, `inclusion`, `email`, `uniqueness` and `with`, for an own rule.
  Any of them with `if:` and `message:`.
- [x] A wrong name of a field, or a rule that does not fit its type, does not compile.
- [x] `post.errors` has all the problems of each field: `{"title" => ["is missing"]}`.
- [x] `validate` is for what depends on several fields. `post.problems` has those of both.
- [x] `save` gives nil when the table refuses what another request took a moment before.
- [x] `web.Problem` has `NotEmail` and `Taken`, so a translation needs them: the compiler says so.
- [x] The generator writes `validates`.

There is no `format`: the language has no regular expressions. `with` takes any code.
