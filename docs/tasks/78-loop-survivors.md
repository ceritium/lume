# 78. What survives in a loop is not copied each time

Status: done

Between turns, a loop moves what is alive to new memory and frees the rest. One that fills a
list moved the whole list in each pass, so for a moment there were three: the one from before,
the garbage and the new one. Now what survived stays until there is twice as much, and a pass
only moves what is new. With less than 1 MB alive, nothing changes.

- [x] A list of 400,000 strings and a hash of 50,000 lists: 0.17 s in both, 156 MB before and
  112 MB now. A PNG of 12 megapixels: from 258 to 213 MB.
- [x] The benchmarks are the same, as they have little alive: `orders` 276 MB, `primes` 25 MB
  and `requests` 3 MB in both.
- [x] In debug mode the two kinds of pass take turns. No differences in the random programs,
  and `tests/survivors.lume` changes, keeps and drops megabytes.
