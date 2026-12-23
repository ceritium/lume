# 03. Optionals, enums and `case`

Status: done

## Why

Without them a program cannot say "there may be no value", so `pop!` on an empty
array ends the program and a search has nothing to return. They come before
hashes, whose lookup returns an optional. They also test the memory model with
values whose shape is only known at run time.

They are designed together because an optional is an enum with two cases, and
`case` is how both are taken apart.

## What it would look like

```ruby
def find(orders: [Order], id: Int) -> Order?
  orders.each { |o| return o if o.id == id }
  nil
end

order = find(orders, 7)
puts order.total              # error: order may be nil
if order
  puts order.total            # here it is an Order
end
total = find(orders, 7) || Order.new(0, 0.0)

enum Payment
  Cash
  Card(last4: String)
  Transfer(iban: String, days: Int)
end

payment = Payment.Card("4242")
text = case payment
when Cash then "cash"
when Card(last4) then "card #{last4}"
when Transfer(iban, _) then "transfer to #{iban}"
end

case code
when 200, 201 then puts "ok"
when 400..499 then puts "client error"
else puts "other"
end
```

## Rules

- `T?` is `T` or `nil`. A `T` is accepted where a `T?` is expected, never the
  other way round. There is no `T??`.
- `if x`, `if !x`, `x == nil` and `x != nil` narrow the type of a **local
  variable** in the branch, and after an early `return`. Assigning to it ends
  the narrowing, and a loop that assigns to it anywhere in its body never has
  it. Fields have to be stored in a local first.
- A `case` over an enum or an optional has to cover every variant or have an
  `else`; a missing one is a compile error that names it. Over other types,
  `else` is required when the value of the `case` is used.
- Conditions stay `Bool` or optional. `if 1` is still an error. For `Bool?`,
  `if` is an error too: it is unclear whether it asks for `nil` or `false`.
- Enums are values like structs: copied, never shared. They cannot contain
  themselves yet, as structs cannot.
- `nil`, `case`, `when` and `enum` become reserved words.

## Memory

A value takes one slot for the tag, followed by the slots of its variants.

- Variants share a slot only when it has the same kind in both: a number, a
  float, a string, or an array of the same type. The layout that `rt_evacuate`
  reads can then stay static, without looking at tags.
- Pointer slots that a variant does not use are zero. The runtime has to skip
  them: `string` already does by accident, `array` in `evacuate.rs` would crash.
- Copies and `puts` do depend on the tag. `copy` in `codegen.rs` must not follow
  a zero pointer.
- `effects` needs nothing new to be sound: wrapping a value allocates nothing.
  `borrows` has to see through wrapping and unwrapping, or arrays would alias.

## Decisions

Settled by Jose on 2026-12-22.

1. **Variants** are written `Payment.Card("4242")`: `.` is already how types are
   used.
2. **Patterns** use `when`, also for values. There is no `in`.
3. **Default value**: `x || default`. The right side only runs when needed.
4. **Forcing a value** is not possible for now; `case`, `if` and `||` cover it.
   `not_nil!` would clash with `!` meaning "modifies self".
5. **Optionals are returned** by the new `first`, `last` and `find`. `xs[i]` and
   `pop!` keep failing with a runtime error, so that loops do not have to unwrap
   every element.
6. **`order&.total`** is left for later. (Done in 61.)

## Order of work

Each step is a pull request that leaves the language usable:

1. (Done) Optionals: `T?`, `nil`, narrowing, `||`, `first`, `last` and `find`.
2. (Done) Enums and `case` over them, with the check that every variant is covered.
3. (Done) `case` over optionals, numbers, strings and ranges.

## Acceptance criteria

- [x] The programs above work in the console, in memory and as binaries.
- [x] `tests/errors.txt` covers using an optional without checking it, a
      variant that is not covered, and a narrowing lost by an assignment.
- [x] A loop that replaces an optional and an enum holding strings and arrays
      is in `tests/loop_memory.lume` and in `bench/leaks/`.
- [x] An optional or enum with arrays never aliases: modifying a copy leaves
      the original alone.
- [x] The general definition of done in `AGENTS.md`.

Out of scope: hashes, enums that contain themselves, methods on enums, nested
patterns and guards (`when Card(n) if ...`).

## Result

Measured on an Apple Silicon Mac; CI also runs the tests on x86-64 Linux.

- `bench/leaks/optional.lume` and `bench/leaks/enum.lume` stay at 6.0 MB, also
  with ten times as many iterations.
- Benchmarks before task 01 and after this one: `fib`
  0.246 s and 0.247 s, `orders` 0.062 s and 0.061 s, `requests` 0.594 s and
  0.570 s, `primes` on one thread 0.758 s and 0.757 s. Memory is within 2 %.
