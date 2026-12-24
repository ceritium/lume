# 79. Files are in memory only once

Status: done

`File.read` and `File.read_bytes` read to a buffer and copied it to the arena, so for a moment
a file was there twice. Now it goes to the arena.

- [x] A file of 25.7 MB: from 52 to 27 MB, in the same time.
- [x] The same errors for a folder, a missing file and what is not text. Files that do not say
  their size, such as `/dev/null` and a pipe, are read to the end.
