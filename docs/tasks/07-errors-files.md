# 07. Errors and files

Status: done

A server cannot stop because one request fails, and pages, styles and data live
in files.

```ruby
def load(path: String) -> String
  raise "no path" if path.empty?
  File.read(path)
end

text = begin
  load("notes.txt")
rescue => e
  "could not read it: #{e}"
end
```

It also adds functions of a type, `def self.name`, and methods to enums.

## Memory

An error leaves regions without closing them. The memory is freed by the region
or loop around the `begin`, so a `begin` always counts as allocating.

## Acceptance criteria

- [x] A loop that fails and recovers a million times stays flat in
      `bench/leaks/`.
- [x] A value being built when the error happens does not reach the output.
- [x] The general definition of done in `AGENTS.md`.

## Result

`bench/leaks/rescue.lume`, where half of the turns fail, stays at 6 MB with ten
times as many iterations. The random programs also raise and rescue, with no
differences.
