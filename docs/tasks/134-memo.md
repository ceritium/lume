# 134. Methods that keep their result

Status: done

`memo def total -> Int` runs once for each value of its struct.

- [x] Only methods of a struct without parameters, also those of an interface or a macro.
- [x] Any change of the struct, or of what is inside of it, makes it run again.
- [x] The compiler lets `if user.team` use `user.team` inside, as with a field. Not in another task,
  which runs the method again.
- [x] Nobody can change the result that is kept, and loops do not free it.
- [x] `==`, JSON, rows, `fields` and `puts` do not see anything new.

- [x] Results are freed with their struct: `bench/leaks/memo.lume` takes 13 MB, with ten times as many
  turns too.

## How

A struct with these methods has one more slot, with a number that no other one has. What writes in a
place of the struct gives it a new number before. The results are in the arena of the task, and a
table has where each one is, by that number.

- Numbers only grow, so those after the mark of a region or a loop were made inside.
- When a region ends, the results of its own structs go away and those of older ones are copied out.
- When a loop frees its garbage, `m` in the layout says where the numbers are. A result stays if it
  finds its number, or if it is from before the loop.
- For the compiler that slot is memory, so a struct that leaves a region is never taken as a number.

A task that asks for a result that is not there computes it again. The compiler only relies on it from
an `if` to the code inside, in the same turn and the same task.

Reading a result takes about 30 ns, and keeping a new one about 150 ns. Structs without `memo` have no
new code.
