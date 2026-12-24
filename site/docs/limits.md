# What is missing

Lume is an experiment, and these are the parts that you would miss first:

- There are no channels between tasks, and tasks cannot share data that changes. A server keeps it in a database.
- Each task that waits has a thread, so tens of thousands at the same time are too many.
- An interface can be the type of a parameter, but not of a field or a list that mixes types.
- The server has no TLS, and the HTTP client has no HTTP/2.
- The console never frees functions that you replace.
- The [index of packages](https://github.com/ceritium/lume/tree/main/packages) only has a few, all from this project.
- It runs on Linux and macOS. Nobody has tried it on Windows.

And there are surely mistakes that nobody has found. If you find one, [tell us](https://github.com/ceritium/lume/issues).
