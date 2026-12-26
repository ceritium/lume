# The console

`lume` without arguments opens a console with the same compiler as your programs. It colors the code, and Tab completes names, also inside of a function that is not finished.

```console
> prices = [12, 5, 30]
=> [12, 5, 30]
> prices.sum
=> 47
> def double(n: Int) -> Int
.   n * 2
. end
=> double(n: Int) -> Int
> double(prices[0])
=> 24
```

In a terminal, a list or a struct that is too long for one line goes in several, one for each item. Of a long list you see the first 20 items, and how many there are.

Errors never close it, and Ctrl+C stops the code that is running. `:help` lists its commands.

## With your program

```sh
lume repl
```

In a project it runs `src/console.lume` and leaves you with its variables, functions and types. `lume repl FILE` does it with any other. Put there what you need to look at your data:

```ruby
require "./model"
import sql
db = sql.open("sqlite:shop.db")
```

This also works in production, next to a program that is running. For SQLite, `db.exec("pragma query_only = on")` in a connection keeps you from changing anything by accident.
