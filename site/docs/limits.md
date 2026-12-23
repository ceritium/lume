# What is missing

Lume is an experiment, and these are the parts that you would miss first:

- There are no channels between tasks, and tasks cannot share data that changes. A server keeps it in a database.
- Work that waits inside of `spawn` occupies a core, because tasks cannot be suspended.
- Interfaces are only for parameters.
- There are no anonymous functions: blocks go with a call.
- The server has no TLS, and the HTTP client opens a connection for each request.
- The console never frees functions that you replace.
- The index of packages has only one, `web`.
- It runs on Linux and macOS. Nobody has tried it on Windows.

And there are surely mistakes that nobody has found. If you find one, [tell us](https://github.com/ceritium/lume/issues).
