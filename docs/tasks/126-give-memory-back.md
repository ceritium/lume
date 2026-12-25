# 126. Give the memory of large arenas back

Status: done

A web server on Linux grew with its traffic, although nothing was alive between requests: 118 MB
after 12,000 requests with 12 connections at once. Now it stays at 26 MB.

It was not a leak. When a large block is freed, glibc raises the size from which it asks the system
for memory apart, up to 32 MB. From then on the chunks of the arenas came from the heaps of glibc,
one for each thread, which hardly ever shrink.

- [x] The limit stays at 128 KB, its first value, so larger chunks go back when a request ends.
- [x] The benchmarks do not change. Fewer heaps (`M_ARENA_MAX`) also save memory, but `requests`
  took 1.76 s instead of 0.47 s.

Only Linux with glibc changes. The numbers are from Linux arm64 with 8 cores, in Docker.
