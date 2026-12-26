# 163. Files that stay open

Status: done

Files were only read and written whole. A program could not change a part of one, keep others out while it did, or know that the data was in the disk.

- [x] `File.open(path, write: true) { |f| … }`, as in Ruby, which always closes it.
- [x] `read_at` and `write_at` say where. There is no position that two tasks could move at the same time.
- [x] `lock`, also between tasks that use the same open file, where the lock of the system lets both in. It has a timeout, as the connections of `net`.
- [x] `fsync`, which for a new file writes its folder too: without that, a power cut can lose the name.
- [x] `File` is a type of `core`, so that a function can take one. A program with a `File` of its own keeps it.

Four programs that count to 500 in the same file give 2000. Without `lock`, 1187, 1598 and 1622.

Not tested: that the data survives a power cut. It trusts `fsync`, and `F_FULLFSYNC` in macOS.
