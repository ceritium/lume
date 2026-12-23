# 04. Interfaces

Status: done

An interface lists the methods that a type must have, so that a function can
take any type that has them:

```ruby
interface Priced
  def price -> Float
end
def with_tax(x: Priced) -> Float
  x.price * 1.21
end
```

Settled by Jose on 2026-12-23: a struct satisfies an interface **by having its
methods**, without declaring it.

## Acceptance criteria

- [x] The function is checked once with only the methods of the interface.
- [x] The error of a call says which method is missing or different.
- [x] They work between packages and in the console.
- [x] The general definition of done in `AGENTS.md`.

## Result

They use what types that each call decides (12) already had: the function is
compiled for each type. An array cannot mix types then; an enum covers that case.
