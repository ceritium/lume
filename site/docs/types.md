# Types of your own

## Structs

A struct is a value, like a number. There are no classes and no inheritance.

```lume
struct Order
  id: Int
  total: Float
  paid: Bool = false

  def discount!(part: Float)
    self.total = total * (1 - part)
  end
end

order = Order.new(1, 80.0)
sale = order
sale.discount!(0.5)
puts order.total
puts sale.total
```

```output
80.0
40.0
```

`sale` is a copy, so the original does not change. A method that modifies its struct has to end in `!`, and to be called on a variable, where the change stays. One that ends in `!` and changes nothing, such as `post.comments.create!(text: "First")`, can be called on any value.

A function with `self.` in its name belongs to the type, like a class method in Ruby. It is how to have other ways to create one, because `new` always takes the fields:

```lume
struct Order
  id: Int
  total: Float
  paid: Bool = false

  def self.gift(id: Int) -> Order
    Order.new(id, 0.0, true)
  end
end

puts Order.gift(7)
puts Order.gift(7) == Order.new(7, 0.0, true)
```

```output
Order(id: 7, total: 0.0, paid: true)
true
```

Two orders with the same fields are equal.

## Methods that keep their result

With `memo`, a method without parameters runs once for each value, and the next times it gives the same result.

```lume
struct Cart
  prices: [Int]

  memo def total -> Int
    puts "adding"
    prices.sum
  end
end

cart = Cart.new([3, 4])
puts cart.total
puts cart.total
cart.prices.push!(5)
puts cart.total
```

```output
adding
7
7
adding
12
```

- It runs again when a field changes, also if the change is inside of a list. A copy has the same result until one of the two changes.
- The compiler knows that the result stays, so `if user.team` lets the code inside use `user.team`. With any other method you have to put what it gives in a variable.
- What it reads outside of its fields, such as a database, can change without it noticing.
- The result goes away with its struct: long loops free those of the values that they no longer use.
- Each task has its own results, and an error is not one.
- The result is not a field: `==`, `to_json` and `puts` do not see it.

## Why there are no classes

An object of a class is something shared: whoever has it can change it for the others. A struct is not, and that gives:

- **Parallel work without surprises.** Two tasks cannot get in each other's way if they cannot share something that changes.
- **Memory without a garbage collector.** Nothing outside of a task points to what is inside, so all of its memory goes away at once when it ends.
- **Code that says what it does.** After calling a function with `order`, your `order` is the same. What changes something has a `!`.

What you lose is an object that several parts of a program change at the same time. Here a function returns the new value and you keep it, or it lives in the database. Interfaces and enums take the place of inheritance.

## Enums

A value is always one of the variants, which can have fields. `case` has to cover them all: add a variant, and the compiler shows every place that forgot about it.

```lume
enum Payment
  Cash
  Card(last4: String)
  Transfer(iban: String)
end

def about(payment: Payment) -> String
  case payment
  when Cash then "cash"
  when Card(last4) then "card ending in #{last4}"
  when Transfer(iban) then "transfer from #{iban}"
  end
end

puts about(Payment.Card("4242"))
puts about(Payment.Cash)
```

```output
card ending in 4242
cash
```

There is no `Int | String`: a parameter or a result that can be one type or another is an enum too, and each variant says what it means.

```lume
enum Key
  Number(value: Int)
  Name(value: String)
end

def look_for(key: Key) -> String
  case key
  when Number(n) then "the one with id #{n}"
  when Name(text) then "those called #{text}"
  end
end

puts look_for(Key.Number(3))
puts look_for(Key.Name("Ana"))
```

```output
the one with id 3
those called Ana
```

## Interfaces

An interface says what a value can do. A type has it by having the methods, without declaring it.

```lume
interface Priced
  def price -> Float
end

struct Book
  price: Float
end

struct Menu
  dishes: Int

  def price -> Float
    dishes * 9.5
  end
end

def label(item: Priced) -> String
  "#{item.price} euros"
end

puts label(Book.new(20.0))
puts label(Menu.new(2))
```

```output
20.0 euros
19.0 euros
```

## Methods that several types share

An interface can also give methods, written with the ones that it asks for. A struct or an enum gets them with `include`.

```lume
interface Priced
  def price -> Float

  def with_tax(rate: Float = 0.21) -> Float
    price * (1.0 + rate)
  end
end

struct Book
  include Priced
  title: String
  price: Float
end

struct Ticket
  include Priced
  child: Bool

  def price -> Float
    if child then 5.0 else 10.0 end
  end
end

puts Book.new("Emma", 20.0).with_tax
puts Ticket.new(true).with_tax(0.1)
```

```output
24.2
5.5
```

- `include` never adds fields: what a struct keeps is always written in it, or in the line of a macro.
- If the type has a method with that name, its own is the one that counts.
- Two interfaces that give the same method are an error, until the type writes its own.
- Without `price`, the error is in the line of the `include`.

With `def self.`, it gives methods of the type. In them, the name of the interface is the type that includes it. `include Record` asks for a struct that can be JSON, so that its fields can be read:

```lume
interface Listed
  include Record

  def self.title -> String
    "#{Listed.name}: #{Listed.fields.keys.join(", ")}"
  end
end

struct Song
  include Listed
  name: String
  year: Int
end

puts Song.title
```

```output
Song: name, year
```

An interface can include others, to add to them or to change what they give:

```lume
interface Named
  def name -> String

  def label -> String
    "a #{name}"
  end

  def greeting -> String
    "I am #{label}"
  end
end

interface Loud
  include Named

  def label -> String
    name.upcase
  end
end

struct Dog
  include Loud
  name: String
end

puts Dog.new("poodle").greeting
```

```output
I am POODLE
```

What the struct writes comes first, then the interface that it includes, and then those that this one includes. The macros come too.

## Macros

A macro has fields and methods for the structs that use it, with two words to fill in: one stands for a name, also inside of others such as `add_row`, and the other for a type. `Self` is the struct.

```lume
macro counted(row: Row)
  row_count: Int = 0

  def add_row(value: Row) -> Self
    copy = self
    copy.row_count += 1
    copy
  end
end

struct Coin
  value: Int
end

struct Purse
  counted coin: Coin
  #=> coin_count: Int = 0
  #=> def add_coin(value: Coin) -> Purse
end

puts Purse.new.add_coin(Coin.new(5))
```

```output
Purse(coin_count: 1)
```

- `lume fmt` writes the lines with `#=>` and keeps them up to date, so whoever reads the struct, or looks for `add_coin`, finds it there. `lume fmt --check` fails if they are old.
- `lume expand FILE` shows all the code.
- They are only a template: nothing runs while it compiles.
- What the struct has of its own comes first, and an error is in the line that uses the macro.
- An interface can have macros too, for the structs that include it. In them its name is also the struct, as in its methods. This is how `include ar.Model` brings `has_many comments: Comment`.
- One on its own in a package goes with the name of the package: `words.counted coin: Coin`.

### Options

A macro can take only a name, without a type, and options after it. Whoever uses it writes those that they want.

```lume
macro validates(field, presence, length, if: condition)
  def rules(&found: String, String -> Nil)
    return if given?(condition) && !condition
    yield :field, "is missing" if given?(presence) && field.empty?
    if given?(length)
      yield :field, "is too short or too long" if !length.include?(field.size)
    end
  end
end

struct Post
  title: String
  text: String
  draft: Bool = false

  validates title, presence: true, length: 3..80
  #=> def rules(&found: String, String -> Nil)
  validates text, presence: true, if: !draft
  #=> def rules(&found: String, String -> Nil)
end

Post.new("Hi", "").rules { |name, problem| puts "#{name} #{problem}" }
```

```output
title is too short or too long
text is missing
```

- `field` is what the struct has in it, and `:field` is its name, `"title"`.
- An option is the code that they wrote, such as `3..80` or `!draft`. An error in it is in its line.
- `given?(length)` says if it is there: `false` and `nil` are as leaving it out. An `if` on it is decided when the program compiles, so what nobody asks for does not need to fit the type of the field.
- `if: condition` is an option called `if` for them, and `condition` in the macro, because `if` is a word of the language.
- When several uses have the same method and it gives nothing back, as `rules`, it runs what all of them have, in their order.

## Types that each use decides

A capital letter stands for any type.

```lume
struct Page[T]
  items: [T]
  number: Int = 1
end

def last_of(page: Page[T]) -> T?
  page.items.last
end

puts last_of(Page.new(["a", "b"])) || "empty"
puts last_of(Page.new([1, 2, 3])) || 0
```

```output
b
3
```

## Tuples

For a few values together without giving them a name.

```lume
point = {x: 3, y: 4}
puts point.x + point.y
pair = {"ana", 31}
puts pair[0]
```

```output
7
ana
```
