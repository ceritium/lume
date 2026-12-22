# 05. Hashes

Status: done

Headers, parameters and forms are hashes, so a web server needs them first. The
design is in `docs/decisions.md`.

```ruby
ages: {String => Int} = {}
ages["ana"] = 31
ages["bob"] = (ages["bob"] || 0) + 1
ages.each { |name, age| puts "#{name} #{age}" }
ages.delete!("ana")
puts ages.key?("ana")
```

## Memory

A hash starts with the same three words as an array, whose elements are the
entries in order of insertion. That lets iteration, `size` and evacuation share
code. More than eight entries also get an index with open addressing.

## Acceptance criteria

- [x] Copies never alias, including arrays inside of a hash.
- [x] A loop that replaces entries is in `bench/leaks/` and in the tests.
- [x] The general definition of done in `AGENTS.md`.

## Result

`bench/leaks/hash.lume` stays at 6 MB with ten times as many iterations. The
benchmarks take the same time and memory as before, within 3 %.
