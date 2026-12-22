# 04. Interfaces

Status: idea. Do not start: it needs a design after enums and `case` are done.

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

Proposed, not settled: the compiler makes a copy of the function for each type
it is called with, so that the size and pointers of every value stay known. An
array cannot mix types then; an enum covers that case.
