## It reads like Ruby and runs like native code

No types inside of functions, blocks everywhere and nothing to write twice. The compiler works out the types and gives you a single binary of machine code.

```lume
struct Order
  customer: String
  total: Float
end

orders = [
  Order.new("Ana", 12.5),
  Order.new("Brais", 40.0),
  Order.new("Carme", 27.0),
]
big = orders.select { |o| o.total > 20.0 }
puts big.map(&.customer).join(" and ")
puts big.sum(&.total)
```

```output
Brais and Carme
67.0
```

---

## Mistakes appear before it runs

What can be missing has another type, and you cannot use it without a check. A `case` has to cover every variant. This program does not compile, and says why.

```lume
names = ["Ana", "Brais"]
found = names.find { |n| n.size > 10 }
puts found.upcase
```

```output
main.lume: line 3: this String? may be nil: use it inside of 'if found', or give another value with 'found || ...'
```

---

## All the cores, no data races

Tasks have their own memory. What they give back moves to you without a copy, and the compiler does not let two of them touch the same variable.

```lume
roots = (1..1_000_000).par_map { |n| n.sqrt }
puts roots.sum.to_i
```

```output
666667166
```

---

## A console, also in production

The console uses the same compiler as your programs. Open it with your own code loaded, look at real data and call your functions, with colors and completion.

```console
$ lume console src/console.lume
> recent = orders(db, limit: 3)
> recent.map(&.customer)
=> ["Ana", "Brais", "Carme"]
> recent.sum(&.total)
=> 79.5
```
