# Get started

Lume is a compiled language that reads like Ruby. This installs it in `~/.local`, on Linux and on Macs with Apple silicon:

```sh
curl -fsSL https://ceritium.github.io/lume/install.sh | sh
```

The same command updates it later. With nix, `nix run github:ceritium/lume` tries it, and the flake has the package. You can also build it from its source, with [Rust](https://rustup.rs) and a C compiler:

```sh
git clone https://github.com/ceritium/lume && cd lume
cargo build --release
ln -s "$PWD/target/release/lume" ~/.local/bin/   # or any folder of your PATH
```

> Lume is an experiment. Its syntax will change and there are parts missing. Do not use it for anything that matters.

## Hello

Write this in `hello.lume`:

```lume
name = "world"
puts "Hello, #{name}"
```

```output
Hello, world
```

And then:

```sh
lume run hello.lume        # compiles in memory and runs
lume build hello.lume      # creates hello, a program of its own
lume repl                  # opens the console
```

## A bigger one

Functions say the types of their parameters. The compiler finds out the rest.

```lume
struct Order
  customer: String
  total: Float
end

def best(orders: [Order]) -> Order?
  orders.max_by(&.total)
end

orders = [Order.new("Ana", 12.5), Order.new("Brais", 40.0)]
order = best(orders)
puts "#{order.customer} spent #{order.total}" if order
```

```output
Brais spent 40.0
```

`best` returns an `Order?`, because the list can be empty. Without the `if order`, this program does not compile.

Every example with a **Try it** button can be changed and run in the [playground](/play). It is the same compiler, inside of the page, but much slower than a program of your own.
