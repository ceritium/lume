# 150. Routes of mvc that are only declared

Status: done

`draw` had to be written by hand, with each resource twice, and the routes of the accounts were in their controller. Now
`src/routes.lume` says all of them, as in Rails, and each part of a site can have its own.

- [x] `root`, `get`, `post`, `patch`, `delete` and `resources`, each with the function of its address. The first that matches wins.
- [x] `mount` brings the routes of a part, and `scope` is what goes before its addresses.
- [x] `before` calls a method, whose response takes the place of all the lines after it.
- [x] What an address has as `:name` is `c.param("name")`.
- [x] The generator writes them, and `accounts` has its own file. Controllers of what belongs to a user take it from
  `user`, of `src/application.lume`, so all of them only need `c`.
- [x] `paths` goes away: it was for the controllers that needed the user.
- [x] The address of a resource comes from its name, and not from that of its controller.

It needs nothing new from the language: several macros with the same method run one after the other.
