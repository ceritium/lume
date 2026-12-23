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

If you forget the check, the program does not compile. Take the `if name` out in the playground and look at the message.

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
