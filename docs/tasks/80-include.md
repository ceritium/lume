# 80. Methods that several types share

Status: done

An interface can have methods with a body, and a struct or an enum gets them with
`include`. Settled by Jose on 2026-12-24. There is still no inheritance.

- [x] The body is checked once with only the methods of the interface, and then in each type,
  where it is a method as any other: a direct call, in the console and in binaries.
- [x] What the type has of its own comes first. Two interfaces with the same method are an error.
- [x] A type that does not have what the interface asks for is an error in the `include`.
- [x] It works with types that each use decides, between packages, with default values and
  with methods that change `self`. The console can define the interface again.

A type that has all the methods still satisfies an interface without `include`. If it lacks
one that has a body, the error says to include it.
