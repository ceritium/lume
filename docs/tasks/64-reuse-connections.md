# 64. Reuse the connections of the HTTP client

Status: done

- [x] Requests to the same server use the same connection, with and without TLS, from any task.
- [x] A connection is only kept if the response had a clear end and nothing after it.
- [x] If the server closes it, `GET`, `HEAD`, `PUT`, `DELETE` and `OPTIONS` go again in a new one.
      `POST` and `PATCH` never use an old one, so that nothing is done twice.

20 requests with TLS to a real server, one after another: 0.67 s, before 1.44 s.
