# 141. What a review found in `ar`, `mvc`, `web` and `i18n`

Status: done

- [x] `post.comments.create` checked the comment before it belonged to the post: it saved some that were
  not valid, and refused others that were.
- [x] `Accept-Language: es,`, `Accept-Encoding: br,` and an empty `Origin` were an error 500.
- [x] Several programs that started at once with a new PostgreSQL database could not migrate it.
- [x] The generator made sites that did not compile or did not pass their tests with names such as
  `error`, `rule`, `note_2` or `redirect`. Now it refuses them, and `mvc new` those of other packages.
- [x] `create_new` gives nil also for what `uniqueness` finds, and `inclusion` works with a `Bool`.
- [x] `where(cover: "Hard")` finds the rows with that value of an enum.
- [x] `web`: a header with capitals does not go twice, `asset` accepts any name, a request for a test can
  have a query, and a zero in what a visitor sent is a 400.
- [x] `i18n`: `zh-Hant-TW` is `zh-Hant` before `zh-Hans`.
