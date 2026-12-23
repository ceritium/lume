# Lists and hashes

## Lists

```lume
prices = [12, 5, 30]
prices.push!(8)
puts prices.size
puts prices.sort
puts prices.sum
puts prices.map { |p| p * 2 }
puts prices.select { |p| p > 10 }
puts prices[0..1]
puts prices.include?(5)
```

```output
4
[5, 8, 12, 30]
55
[24, 10, 60, 16]
[12, 30]
[12, 5]
true
```

Only methods that end in `!` change the list. An empty list needs a type: `names: [String] = []`.

`first`, `last` and `find` return an optional, because there may be nothing. `list[9]` stops with an error if there is no such position.

## Lists are values

Two variables never share a list. After `b = a`, changing one leaves the other as it was:

```lume
a = [1, 2, 3]
b = a
b.push!(4)
puts a
puts b
```

```output
[1, 2, 3]
[1, 2, 3, 4]
```

## Hashes

Keys are `Int` or `String`, and they keep the order of insertion.

```lume
ages = {"ana" => 31}
ages["brais"] = 28
ages["ana"] = (ages["ana"] || 0) + 1
ages.each { |name, age| puts "#{name} is #{age}" }
puts "nobody knows" if ages["carme"] == nil
```

```output
ana is 32
brais is 28
nobody knows
```

## Blocks

A function can take a block and run it with `yield`.

```lume
def twice(&block: Int -> Int) -> Int
  yield(1) + yield(2)
end

puts twice { |x| x * 10 }

words = ["fire", "ember", "ash"]
puts words.sort_by(&.size)
puts words.map(&.upcase).join(" ")
```

```output
30
["ash", "fire", "ember"]
FIRE EMBER ASH
```

`&.size` is short for `{ |word| word.size }`. Inside a block, `next` ends that turn with a value.

## Functions in a variable

A block goes with a call. To keep code in a variable, a list or a field, write a function with `->` and run it with `call`:

```lume
double = ->(x: Int) { x * 2 }
puts double.call(4)

def adder(n: Int) -> (Int -> Int)
  ->(x) { x + n }
end

steps = [double, adder(10)]
puts steps.reduce(1) { |n, step| step.call(n) }
```

```output
8
12
```

`(Int -> Int)` is its type: what it takes and what it gives. When the type is known, as in `adder`, the parameters do not need theirs.

A function keeps a copy of the variables that it uses. It cannot change those outside, and what happens to them later does not change it:

```lume
name = "Ana"
greet = -> { "Hello, #{name}" }
name = "Brais"
puts greet.call
```

```output
Hello, Ana
```
