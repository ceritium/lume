# Memory and parallel work

This is what Lume exists to test: **can a language have the memory use of Go and parallel work without data races, and still feel like Ruby?**

## One arena for each task

There is no garbage collector, and nothing to free by hand. Each task has a region of memory of its own, an arena. When the task ends, the whole region goes away at once.

Inside a task, the compiler works out which functions, loops and blocks cannot leak what they created, and frees it when they finish. A long loop that replaces values moves those that are alive to new memory from time to time and drops the rest.

In a web server each request is a task. Its memory disappears with the response.

## When there is no more memory

Lume has no limit of its own. When the machine, or the container, has no more memory to give, the program gets an error with its line, as with any other mistake:

```text
error: line 2: there is not enough memory
```

Only the task that asked for it fails. In a web server that request gets a 500, its memory goes away and the rest go on. `rescue` catches the error, and frees what the code that failed had made.

`LUME_MEMORY=500` is for a program that has to use less than what there is, in megabytes. It counts the values of the program, not the text that a `"#{…}"` is still building or what a library in C takes.

## Tasks

`spawn` starts one, and `parallel` waits for all of them.

```lume
def name_of(id: Int) -> String
  "user #{id}"
end

def orders_of(id: Int) -> [Int]
  (1..3).map { |i| id * 100 + i }
end

profile = parallel do
  {name: spawn name_of(7), orders: spawn orders_of(7)}
end
puts profile.name
puts profile.orders
```

```output
user 7
[701, 702, 703]
```

`par_map` spreads a list over all the cores:

```lume
def prime?(n: Int) -> Bool
  return false if n < 2
  i = 2
  while i * i <= n
    return false if n % i == 0
    i += 1
  end
  true
end

found = (1..200_000).par_map { |n| if prime?(n) then 1 else 0 end }
puts found.sum
```

```output
17984
```

A task that waits for the network, a database, another program or `sleep` leaves its core to others. So `urls.par_map { |url| http.get(url).status }` has up to 8 requests at the same time for each core, not one.

## No data races

A task cannot modify a variable from outside. It is an error when compiling, not a surprise in production:

```lume
total = 0
(1..10).par_map { |n| total += n }
```

```output
main.lume: line 2: 'total' is shared with other tasks here, so it cannot be modified
```

## In numbers

The same programs in the three languages, on an Apple M1. Best of three runs, one for Ruby.

| Program | Lume | Go | Ruby |
| --- | ---: | ---: | ---: |
| `fib` | 0.25 s, 1.9 MB | 0.13 s, 3.6 MB | 3.44 s, 17.4 MB |
| `orders` | 0.06 s, 270 MB | 0.05 s, 367 MB | 1.10 s, 312 MB |
| `requests` | 0.54 s, 3.2 MB | 0.43 s, 15.8 MB | 6.06 s, 18.0 MB |

In `requests`, Lume and Go use every core and Ruby one. They are small programs written for this comparison, in the `bench` folder of the repository. Yours can behave in another way.
