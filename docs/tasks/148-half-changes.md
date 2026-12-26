# 148. What a method changed before it failed

Status: done

When a method that ends in `!` failed halfway, what it had put in its lists stayed, and what it had given to its fields did
not: `count` and `names` could say different things.

- [x] All the changes until the error stay, as in Ruby, also those of the methods that it called and in the console.
- [x] A `memo def` gives a new result after it, without the number that each call had to ask for in case of an error.
- [x] Loops do not keep alive the value from before the call, which was only for that case. It is less code in the compiler.
- [x] `tests/half_changes.lume`.

Time against `main`, on an Apple M1: `fib`, `orders` and `primes` within 1 %, `requests` 3 % more, 50 million calls to a method
that changes two fields 1 % more. Memory is the same.
