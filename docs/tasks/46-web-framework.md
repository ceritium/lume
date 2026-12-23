# 46. A small web framework

Status: done

What every site writes again, as a package and not as part of the language. It starts in the
style of Sinatra. Models, generators and folders with a meaning can come later, on top.

- [x] `packages/web`: a context for each request, signed sessions, notices, forms with
      errors, files that browsers keep, headers, and protection from other sites.
- [x] Requests without a server, for tests.
- [x] `examples/notes` uses it, and has tests.

## Decisions

- The program calls `http.serve` itself. `app.serve { |c| ... }` cannot exist: each request is
  a task, and a task cannot use the block of the function around it.
- No tokens in forms: browsers say where a request comes from (`Sec-Fetch-Site`, `Origin`).
- The session is in the cookie, so it needs no table.
- To be installed with `lume add`, it needs a repository of its own.
