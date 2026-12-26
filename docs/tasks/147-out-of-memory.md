# 147. An error when there is no more memory

Status: done

A function that called itself without end while its texts grew took all the memory. The system ended the program, or the
machine stopped answering.

- [x] `error: line 2: there is not enough memory`, in `run`, in binaries, in the console and in tasks. A request that does it
  gets a 500 and the server goes on.
- [x] The language sets no limit: it asks the machine, or the container, how much is left. `LUME_MEMORY=500` sets one by hand,
  in megabytes. Only a program that uses more than 32 MB asks, and again after 256 MB more at most.
- [x] What takes more than 4 MB and does not fit is not made. What is smaller goes on, and the next call or turn of a loop
  gives the error. It uses the check of the stack, which was already there.
- [x] `rescue`, and the console after an error, free what the code that failed had made.
- [x] `Array.new` and other large lists start their block of memory, so that loops do not copy them.
- [x] `tests/recursive.lume` took more than 5 GB to fill the stack. Now, 335 MB. The whole suite took more than 8 GB, and now 814 MB.
- [x] `tests/memory`: nine ways to fill the memory, which also end on their own if the limit stops working.
- [x] Nearly 8,000 runs of the tests and of random programs, with memory missing at random moments, half of them with the
  memory checks on: none crashes nor reads what is not there.

Time against the version before, on an Apple M1, best of 7:

| | before | after | memory |
| --- | ---: | ---: | ---: |
| `fib` | 0.248 s | 0.248 s | 1.5 MB, the same |
| `orders` | 0.064 s | 0.063 s | 269 MB, the same |
| `primes` | 0.161 s | 0.163 s | 24.6 MB, the same |
| `requests` | 0.552 s | 0.562 s | 2.9 MB, 3.0 MB |
| 20 million `begin` | 0.126 s | 0.159 s | 1.5 MB, 1.6 MB |

Not covered: the text that a `"#{…}"` is building and what `replace` or `join` make are outside of the arenas until they end,
so a single huge one can still take more than there is. Groups of version 1 of cgroups are not read.
