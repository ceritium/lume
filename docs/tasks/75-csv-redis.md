# 75. CSV and Redis

Status: done

- [x] `packages/csv`: 20,000 random rows are the same as with Python in both directions, and half a
  million rows take 0.24 s, as in Python, whose module is in C.
- [x] `packages/redis`, on top of `net`, tested with Redis 8.10. The test is skipped without a server.
