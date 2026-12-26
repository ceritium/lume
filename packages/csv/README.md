# csv

Reads and writes CSV, for Lume.

```sh
lume add csv
```

```ruby
import csv

csv.parse(File.read("people.csv")).each { |row| puts row["name"] || "" }
csv.rows("a;b\n1;2", by: ";")                 # [["a", "b"], ["1", "2"]]
File.write("out.csv", csv.write([["name", "age"], ["Ana", "30"]]))
```

- `rows` gives the fields of each row, and `parse` gives them the names of the first row. A row
  with more or fewer fields than names is an error of `parse`.
- Every field is a `String`: `"30".to_i` is an `Int?`.
- A file for a spreadsheet, with text of others, needs `csv.harmless(text)` in each field: a
  spreadsheet runs what starts with `=`.
