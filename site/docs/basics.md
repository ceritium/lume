# The basics

## Values

There are `Int`, `Float`, `String`, `Bool` and `nil`. A variable gets its type from its first value and keeps it.

```lume
count = 3
price = 2.5
puts count * 2
puts 7 / 2
puts price * count.to_f
puts 1_000_000
puts count > 2 && price < 3.0
```

```output
6
3
7.5
1000000
true
```

`puts` with several values writes each one on its line: `puts 1, "a"`.

## Constants

A name with all its letters in capitals is a constant. Any function of any file sees it, and other packages write `shop.MAX_SIZE`.

```lume
MAX_SIZE = 10 * 1024
NAME = "lume"

def fits?(bytes: Int) -> Bool
  bytes <= MAX_SIZE
end

puts fits?(2000)
puts NAME.upcase
```

```output
true
LUME
```

Its value is a number, a text, `true` or `false`, or operations with them. For a list, write a function.

## Strings

They are immutable: methods return a new one. `#{ }` puts a value inside.

```lume
city = "  Santiago  ".strip
puts "#{city} has #{city.size} letters"
puts city.upcase
puts city[0..2]
puts "a,b,c".split(",")
puts "42".to_i || 0
puts <<~TEXT
  A longer text,
    with its lines.
TEXT
```

```output
Santiago has 8 letters
SANTIAGO
San
["a", "b", "c"]
42
A longer text,
  with its lines.

```

`to_i` and `to_f` return `nil` for a text that is not a number, so you have to say what happens then.

## Data that is not text

A `String` is always text. An image or a zip file are `Bytes`, which are immutable too. Each one is a number from 0 to 255.

```lume
data = "Olá".bytes
puts data
puts data[0]
puts data[0..1].text || "not text"
puts [80, 75].to_bytes + 1030.big_endian(4)
puts (data + "!".bytes).text || ""
```

```output
Bytes(4: 4f 6c c3 a1)
79
Ol
Bytes(6: 50 4b 00 00 04 06)
Olá!
```

`File.read_bytes`, `File.write_bytes` and `File.append_bytes` are for files. `list.join` makes one of many, which is faster than adding them one by one. For their bits, numbers can be written as `0xff` or `0b1010`, and have `bit_and`, `bit_or`, `bit_xor`, `shift_left` and `shift_right`.

## Functions

The last expression is the result. Parameters can have a value for when nobody gives one, and arguments go in order or by name.

```lume
def greet(name: String, greeting: String = "Hello") -> String
  "#{greeting}, #{name}"
end

puts greet("Ana")
puts greet("Ana", greeting: "Good morning")
```

```output
Hello, Ana
Good morning, Ana
```

Parameters are read-only.

When the last one is a struct, its fields can go in the call:

```lume
struct Options
  host: String = "localhost"
  port: Int = 80
end

def connect(name: String, options: Options)
  puts "#{name}: #{options.host}:#{options.port}"
end

connect("web", port: 3000) # as connect("web", Options.new(port: 3000))
```

```output
web: localhost:3000
```

With `*` the last parameter takes any number of values, as a list. With `**` it takes those with a name, as a hash, and then the others go by position:

```lume
def tag(name: String, *classes: String, **attributes: String) -> String
  all = attributes.map { |key, value| " #{key}=\"#{value}\"" }.join("")
  "<#{name} class=\"#{classes.join(" ")}\"#{all}>"
end

puts tag("a", "big", "red", href: "/", title: "Home")
```

```output
<a class="big red" href="/" title="Home">
```

`*list` and `**hash` in a call pass a list or a hash that you already have.

## Conditions

`if` and `case` are expressions: they have a value. The `if` of one line is `x ? a : b`, or `a if x` when there is nothing else to do.

```lume
def about(code: Int) -> String
  case code
  when 200, 201 then "ok"
  when 400..499 then "client error"
  else "other"
  end
end

puts about(404)
size = 12
kind = size > 10 ? "large" : "small"
puts kind
puts "even" if size % 2 == 0
```

```output
client error
large
even
```

## Loops

```lume
3.times { |i| puts i }
n = 100
while n > 10
  n = n / 2
end
puts n
(1..10).each do |i|
  next if i % 2 == 0
  break if i > 5
  puts "odd #{i}"
end
```

```output
0
1
2
6
odd 1
odd 3
odd 5
```

A range is a value too: `(1..10).include?(n)`, `.first`, `.last`, `.size` and what loops use, such as `map`. As text it ends with its last number: `3...10` prints `3..9`.
