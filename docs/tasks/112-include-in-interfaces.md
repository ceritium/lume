# 112. Interfaces that include others

Status: done

An interface could only include `Record`. That was an exception, and what all the models of a
program share had to be written in each one.

- [x] An interface can include others, and has their methods, those of the type and their macros.
- [x] Each interface comes before those that it includes, also when one comes by two ways. Two
  that do not include each other and have the same method are still an error, until the type or
  the interface writes its own.
- [x] An interface that includes itself is an error.
- [x] In its own methods, an interface can use what the ones that it includes ask for and give,
  and its values go where those are asked for.
- [x] It works with packages and in the console, where an interface can change.
