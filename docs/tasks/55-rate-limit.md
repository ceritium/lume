# 55. Limits of requests

Status: done

- [x] `c.limited?(to:, within:, by:, scope:, name:)` in `web`, with the logic of `rate_limit`
      in Rails: the count starts with the first request and includes those that were refused.
- [x] `cache.increment(key, expires_in, by:)`, a new standard package, keeps the counts in the
      memory of the program. Those that ended are removed as others come.
- [x] `req.remote_ip`, with the rules of Rails, except that `X-Forwarded-For` only counts when
      the connection comes from a private network. In Rails, without a proxy, anybody can use
      it to look like another.
- [x] Accounts: 10 attempts every 3 minutes, as in the generator of Rails.
- [x] The playground: 20 programs a minute for each address.
