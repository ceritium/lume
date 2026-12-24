# Why it is like this

Lume starts from one question: can a language that reads like Ruby have the memory use of Go, and parallel work without data races, and keep a live console? And from one idea of who uses it: agents write most of the code, and people read it, review it and look for what fails. Almost everything here comes from those two.

Every decision costs something, so each one says what.

## Values, not objects

Lists, hashes and structs are values: after `b = a`, changing `b` does not change `a`. This is what makes the rest possible. If nobody else can change what you have, tasks cannot get in each other's way, and the memory of a task can go away at once when it ends. It is also [why there are no classes](/docs/types).

**It costs** copies. The compiler avoids those that nobody would notice, but not all of them. And tasks cannot share something that changes: that is the job of a database.

## No garbage collector

Each task has a [region of memory](/docs/memory) that is freed whole. Nothing stops all the tasks to look for garbage, and programs use little memory. Freeing by hand, or saying who owns each value as in Rust, would be better for some programs, but then everybody who reads the code has to think about it.

**It costs** a compiler that works out what can be freed, and long tasks that use more memory than those that free each thing.

## Types in functions, not inside of them

Parameters always have a type, and variables never need one. The first line of a function says how to call it without reading the rest, and an error stays in the function that has it instead of appearing three calls away.

**It costs** writing the types of the parameters, which Ruby does not ask for.

## Parameters are read-only

A function cannot change what you give it. Only methods that end in `!` change something, and it is always what is before the dot:

```lume
struct Cart
  items: [String]

  def add!(item: String)
    self.items.push!(item)
  end
end

cart = Cart.new(["bread"])
cart.add!("milk")
puts cart.items
```

```output
["bread", "milk"]
```

So whoever reviews a change can look for the `!`. In Ruby it is a custom. Here the compiler checks it.

**It costs** returning the new value when a function is not a method.

## What can be missing is a type

`String?` is another type, and the compiler asks for a check before using it. So the `undefined method for nil` that everybody who writes Ruby knows cannot happen. There is no way to force it, because that would be the first thing that anybody in a hurry writes.

Reading a position that does not exist, as in `xs[9]`, is an error and not a `nil`. Otherwise each loop would have to check every element.

## Errors are raised, not returned

`raise` and `rescue`, as in Ruby. In Go each call has its check, and most of them only pass the error on, which hides what the function does. When the caller has to tell several cases apart, an [enum](/docs/types) says which ones there are, and the compiler asks for all of them.

**It costs** not seeing in the signature that a function can fail.

## Enums and interfaces, not inheritance

To know what a method does in a class with parents, you have to read the parents. An enum has all its variants together, and adding one shows every place that has to change. An interface only says which methods are needed, and a type has it without saying so.

Types that share methods `include` an interface that has them written. An interface can include others, and what it writes comes before what they give. It is a copy: a struct has no parents, there is no `super`, and no fields come from another place. If it has macros, each one is used in its own line of the struct.

An interface is one known type in each call, so calling its methods costs nothing more. **It costs** that a list cannot mix types with the same interface: for that there is an enum.

## Macros that you can read

Some lines repeat in every struct, such as those of a relation between two tables. A macro writes them, but it is only a template with two words to fill in: it cannot run anything while the program compiles. And `lume fmt` writes in the struct what each one adds, because code that is nowhere cannot be found, neither by a person nor by an agent.

**It costs** those comments in each struct, and that what needs a condition or a loop has to be a function, or code that you write.

## Blocks are part of the call

A block goes with a call and cannot be kept in a variable. So it can change the variables around it without them living longer than their function, and it needs no memory of its own.

What can be kept is a [function](/docs/collections), `->(x: Int) { x * 2 }`. It has a copy of the variables around it, like any other value, so it can go to another task or live longer than what made it.

**It costs** two ways to write something similar, and that a function cannot count or collect in a variable outside, as in Ruby. A block can.

## Parallel work has to be asked for

`parallel` with its `spawn`, and `par_map`, start tasks and wait for their results. No task is left alone, and an error in one arrives to who started it. The compiler does not let two of them change the same variable. A web server gives a task to each request, so your code needs nothing special.

**It costs** not having channels, nor work that goes on after the function that started it.

## One compiler, for the console too

What you write in the console is compiled as in a program, so it gives the same results, with the same errors. This is why it can be used in production: it is not an imitation of the language.

**It costs** memory that the console does not give back, because the code of old functions stays.

## One style

`lume fmt` has no options. Changes only show what changed, whoever or whatever wrote them, and nobody discusses spaces.

## A small language and packages

What is a matter of taste stays out of the language. The [web framework](/docs/web) is a package written in Lume, and so are its commands: `lume` only knows how to run what a package brings. Packages are git repositories, and they run nothing when they are installed.

The standard library does have HTTP, databases, JSON and templates, because almost every program needs them, and because fewer dependencies mean less code of others to trust.

**It costs** that the choices of the library are the same for everybody.

## Why it looks like Ruby

Because it is easy to read out loud, and reading is what people will do most. Where Ruby has several ways to say the same, Lume tries to have one.
