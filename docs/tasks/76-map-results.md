# 76. The results of a map whose type contains itself

Status: done

A `map` moves its results out of the memory of the loop when there is more than 1 MB. For a type
that contains itself, such as `json.Value`, it took each result for one word, so the program
could crash or read freed memory.

- [x] It asks for the size as the rest of the runtime does. `tests/recursive_map.lume` crashed in
  both modes.
- [x] The random programs build trees with a `map`: 24 of 1600 failed before, and none of 2500 now.
