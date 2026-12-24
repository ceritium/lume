# redis

A client of Redis and Valkey, for Lume.

```ruby
import redis

redis.open("localhost", password: "secret") do |r|
  r.set("greeting", "hello", seconds: 60)
  puts r.get("greeting") || "nothing"
  puts r.increment("visits")

  r.push("jobs", "1")
  job = r.shift("jobs", seconds: 5)           # waits for one

  r.command("ZADD", "scores", "10", "ana")    # any other command
  r.ask([["INCR", "a"], ["INCR", "b"]])       # many, without waiting for each one
  r.transaction([["INCR", "a"], ["INCR", "b"]])
end
```

- Each connection is for one task. To use Redis in several, open it in each.
- `tls: true` for a server in another machine: without it, anybody in the middle reads the
  password and the data.
- `get_bytes` and `set_bytes` are for what is not text.
