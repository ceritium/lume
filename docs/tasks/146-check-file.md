# 146. No program ends the compiler

Status: done

64,000 programs with changes at random and a hundred extreme ones, each with `check`, `run`, `fmt` and the console.

- [x] A condition with many `||` or `&&` took twice as long with each one more: 29 took a second, and 40 would take
  half an hour. No published version has this.
- [x] Thousands of levels, one inside of another, ended the compiler and the console. Now more than 1,000 are an
  error with its line, and `lume` has the same stack as the console.
- [x] `"#{names.join("}")}"` did not compile, and `lume fmt` stopped with an internal error: the braces inside of a
  text counted.
- [x] A file that starts with the invisible mark that some editors write compiles.
- [x] `lume check FILE` compiles a file without running it. Before, only a project could.
- [x] An enum given to `sql` or `ar` says how to do it: `sql.Value cannot be made from Status: .to_json gives its text`.
- [x] An error inside of functions with types to decide only says those of the one where it is.
