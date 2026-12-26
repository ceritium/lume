# Nothing and errors

## Optionals

`String?` is a `String` or `nil`. You have to check it before using it, and the compiler follows the checks.

```lume
def nickname(user: String) -> String?
  return "Moncho" if user == "Ramón"
  nil
end

name = nickname("Ramón")
puts name.upcase if name
puts nickname("Ana") || "no nickname"
```

```output
MONCHO
no nickname
```

The compiler remembers what cannot change after the check: a variable, its fields, `if order.note`, and what is in a hash, `if ages["Ana"]`. It also knows that there is a value after `name = "Ana"`. It forgets all of this when something changes the variable. A method can give something else the second time, so put what it gives in a variable, as `name` above. Unless it is a [`memo` method](/docs/types), which keeps its result.

If you forget the check, the program does not compile. Take the `if name` out and look at the message.

`if`, `elsif` and `while` can also keep what they ask for. The variable is only for what is inside. And `||=` gives a value to what is `nil`, and does nothing if there is one:

```lume
def nickname(user: String) -> String?
  if user == "Ramón" then "Moncho" else nil end
end

if name = nickname("Ramón")
  puts "#{name}, with #{name.size} letters"
end

counts: {String => Int} = {}
"a b a".split.each do |letter|
  counts[letter] ||= 0
  counts[letter] += 1
end
puts counts
```

```output
Moncho, with 6 letters
{"a" => 2, "b" => 1}
```

They only take what can be `nil`, so `if x = 3` does not compile when you wanted to write `==`.

`&.` calls a method only if there is a value. If not, the result is `nil`, and the arguments are not evaluated.

```lume
struct Order
  customer: String
  note: String?
end

orders = [Order.new("Ana", "fragile"), Order.new("Brais", nil)]
found = orders.find { |o| o.customer == "Ana" }
puts found&.note&.upcase
puts orders.find { |o| o.customer == "Uxía" }&.customer || "nobody"
```

```output
FRAGILE
nobody
```

## Errors

`raise` stops what is going on, and `rescue` catches it. It also catches what goes wrong on its own, such as a division by zero.

```lume
def share(total: Int, people: Int) -> Int
  raise "a negative number of people" if people < 0
  total / people
end

[4, 0, -1].each do |people|
  text = begin
    "#{share(100, people)} each"
  rescue => e
    "it was not possible: #{e}"
  end
  puts text
end
```

```output
25 each
it was not possible: division by zero
it was not possible: a negative number of people
```

What the code changed before the error stays changed, also in the `self` of a method that failed halfway.

In a command, `abort` ends the program with a message for whoever runs it and the status 1, and `exit(3)` with the status that you say. Nothing catches them, except for `lume test`, where they are errors like any other.

```lume
def number(text: String) -> Int
  text.to_i || abort("'#{text}' is not a number")
end

puts number("12") + 1
```

```output
13
```

When the caller should tell several problems apart, return an [enum](/docs/types) instead.
