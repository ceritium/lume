# 165. SQLite inside of the programs that use it

Status: done

Lume used the SQLite of the machine. Without it, a program failed when it opened its database, and each machine had another version.

- [x] The runtime has it from `libsqlite3-sys`, and the linker leaves it out of the programs without `sql`. A test looks for it in both.
- [x] It is in all those with `sql`, because the address, which says if it is SQLite or PostgreSQL, comes when the program runs.
- [x] The Nix package does not change it for the one of nixpkgs.
- [x] Binaries of macOS go without the names of their functions, as those of Linux.

| macOS, Apple Silicon | Before | Now |
| --- | --- | --- |
| `puts "hola"` | 507 KB | 483 KB |
| With `sql` | 637 KB | 1,695 KB |
| `lume` | 9.4 MB | 10.6 MB |

Built for size, it takes the time of the library of macOS: 257 ms instead of 263 to insert 200,000 rows, 89 instead of 107 to find 60,000 by their id, and 279 instead of 269 to group them 15 times. For speed it was 6% faster and 650 KB larger.

The cost: a fix of SQLite only reaches a program when it is built again with a Lume that has it.
