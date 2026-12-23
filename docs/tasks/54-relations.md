# 54. Resources that belong to a user or to another resource

Status: done

- [x] With `user:User`, each user only sees and changes their own rows. The generated test
      checks that another user gets a 404.
- [x] With `note:Note`, the pages are inside of those of a note, at any depth. The routes of
      the note find it first, so its rules also protect what belongs to it.
- [x] Foreign keys with an index, and deleting a row deletes what belongs to it.
- [x] The generated tests pass on SQLite and PostgreSQL.

Not there yet: belonging to several resources, or adding it to a table that exists.
