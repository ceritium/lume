# 151. Ranges print with their last number

Status: done

`puts 3..10` printed `3...11`, which is how a range is stored. Now it prints `3..10`, and so do the messages that have one.

- [x] The same text in memory, in a binary, inside of other values and in the debug mode.
- [x] `3...10` prints `3..9`: they are the same value, and an empty one such as `0...0` prints `0..-1`.
