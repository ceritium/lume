# Standard library

Each package needs its `import`.

| Package | What it does |
| --- | --- |
| `http` | [Server and client](/docs/web) |
| `sql` | [SQLite and PostgreSQL](/docs/databases) |
| `json` | JSON of unknown shape |
| `time` | Dates and time zones |
| `crypto` | Passwords, tokens and signatures |
| `markdown` | Markdown to safe HTML |
| `xml` | Reads XML with data, such as feeds |
| `process` | Runs other programs |
| `net` | Connections with TCP and TLS |
| `zlib` | Compresses, also as gzip |
| `base64` | Base64 and hexadecimal |
| `cache` | Counts that all the requests share, in memory |
| `png` | Writes images |

Without an import there are `File`, `puts`, `gets`, `env`, `arguments`, `now`, `clock`, `random`, `sleep`, `exit` and `abort`.

## Packages to add

These do not come with Lume. `lume add csv` puts one in your [project](/docs/projects), and then it is `import csv`.

| Package | What it does |
| --- | --- |
| [`web`](https://github.com/ceritium/lume/tree/main/packages/web) | A small framework for websites |
| [`ar`](https://github.com/ceritium/lume/tree/main/packages/ar) | Structs as rows of a database, as Active Record |
| [`mvc`](https://github.com/ceritium/lume/tree/main/packages/mvc) | A framework in the style of Rails, on top of `ar` and `web`, with a generator of sites |
| [`i18n`](https://github.com/ceritium/lume/tree/main/packages/i18n) | The language of each visitor of a website |
| [`mail`](https://github.com/ceritium/lume/tree/main/packages/mail) | Sends emails |
| [`image`](https://github.com/ceritium/lume/tree/main/packages/image) | Reads, changes and writes PNG and JPEG |
| [`csv`](https://github.com/ceritium/lume/tree/main/packages/csv) | Reads and writes CSV |
| [`zip`](https://github.com/ceritium/lume/tree/main/packages/zip) | Reads and writes zip files |
| [`redis`](https://github.com/ceritium/lume/tree/main/packages/redis) | A client of Redis and Valkey |
| [`ftp`](https://github.com/ceritium/lume/tree/main/packages/ftp) | Files in an FTP server, with TLS |

## Dates

```lume
import time

day = time.parse("23/12/2026", "%d/%m/%Y")
if day
  puts day.add(months: 1, days: -1).format("%d/%m/%Y")
end
```

```output
22/01/2027
```

## Markdown

```lume
import markdown

puts markdown.html("Some *text* with a [link](https://example.com).")
```

```output
<p>Some <em>text</em> with a <a href="https://example.com">link</a>.</p>

```

It is safe with text from anybody. This documentation is Markdown that a Lume program shows with it.

## Files

```lume
File.write("notes.txt", "one\ntwo\n")
File.append("notes.txt", "three\n")
puts File.read("notes.txt").strip.split("\n").size
File.delete("notes.txt")
puts File.exists?("notes.txt")
```

```output
3
false
```

`File.open` is for a part of a large file, or for one that several change. It closes the file when the block ends:

```lume
File.open("scores.bin", write: true) do |f|
  f.lock do
    f.write_at(0, "Ana  10".bytes)
    f.write_at(5, "12".bytes)
    f.fsync
  end
  puts f.read_at(0, 3).text, f.size
end
puts File.read("scores.bin")
File.delete("scores.bin")
```

```output
Ana
7
Ana  12
```

- `read_at` and `write_at` say where, so tasks can use the same open file.
- `lock` waits for the other tasks and programs that ask for the lock, 30 seconds unless it has a `timeout`. With `shared: true` several can read at once. It does not stop who does not ask.
- `fsync` waits until the data is in the disk, where a power cut does not lose it.
- `truncate(size)` cuts it, and without `write: true` it is only to read.

## Other programs

```lume
import process

res = process.run(["echo", "hello"], timeout: 5.0)
puts res.output if res.ok?
```

No shell reads the arguments, so text from anywhere is safe there. After the `timeout`, and with Ctrl+C, the program ends with all those that it started.

## Other protocols

`net` connects with a server to speak a protocol that Lume does not have. The block closes the connection at the end, also after an error.

```lume
import net

net.open("example.com", 443, tls: true, timeout: 10.0) do |c|
  c.write_text("HEAD / HTTP/1.0\r\nHost: example.com\r\n\r\n")
  puts c.read_line || "nothing"
end
```

There are also `write`, `read`, `read_bytes(size)` and `read_all`, with `Bytes`. `secure` goes on with TLS, for protocols that ask for it later, and `address` is that of the server that answered. The `timeout` is for each operation, and for each part of a long `write` or `read_all`. The package [mail](https://github.com/ceritium/lume/tree/main/packages/mail) is an example.
