# zip

Reads and writes zip files, for Lume.

```sh
lume add zip
```

```ruby
import zip

archive = zip.open("photos.zip")
puts archive.names
text = archive.read("readme.txt")&.text
archive.extract("photos", max: 50_000_000)

zip.save("copy.zip", [
  zip.Entry.new("readme.txt", "Hello".bytes),
  zip.Entry.new("data/list.csv", File.read_bytes("list.csv")),
])
```

`zip.read(bytes)` and `zip.write(entries)` do the same without files, for example with what a
web receives or answers.

- A name that would go out of the folder is an error, before anything is written.
- `max` limits what comes out, because a small zip can hide a huge file.
- Everything is in memory, so it is not for files of many gigabytes. Files with a password and
  those of more than 4 GB (zip64) are errors.
