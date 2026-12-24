# 73. Bytes and gzip in HTTP

Status: done

- [x] `req.bytes`, `res.bytes`, `http.bytes(type, data)` and `content:` in requests, for what is not text.
- [x] The client asks for gzip and undoes it, with `max` for what comes out.
- [x] `http.compressed(req) { ... }` in the server, for text of 1000 bytes or more.
