# redis

A client of Redis and Valkey, for Lume.

```sh
lume add redis
```

```ruby
import redis

redis.open("localhost", password: "secret") do |r|
  r.set("greeting", "hello", seconds: 60)
  puts r.get("greeting") || "nothing"
  puts r.increment("visits")

  r.push("jobs", "1")
  job = r.shift("jobs", seconds: 5)           # waits for one

  r.command("ZADD", "scores", "10", "ana")    # any other command
  r.pipeline([["INCR", "a"], ["INCR", "b"]])       # many, without waiting for each one
  r.transaction([["INCR", "a"], ["INCR", "b"]])
end
```

- Each connection is for one task. To use Redis in several, open it in each.
- A server in another machine needs `tls: true`. For one that does not have it, `insecure: true`
  says that anybody in the middle can read the password and the data.
- `get_bytes` and `set_bytes` are for what is not text.
- An error of Redis, such as a command that does not exist, leaves the connection as it was.
  After one of the network, such as a wait that was too long, it is closed.
- In a transaction, a command that fails does not undo the others.
