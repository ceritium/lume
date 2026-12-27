# 167. Times in the rows of a database

Status: done

A model kept its dates as an `Int`, so each place that showed one had `time.at(created, zone: "Europe/Madrid")`. A field `time.Time` compiled, but its column was `{"unix":1782907200,"zone":"UTC"}`, which no query can order or compare.

- [x] A `time.Time` in a row is its seconds since 1970, in `to_row`, `from_row` and `from_rows`, also if it is optional. A column that had them as an `Int` stays as it is. Those that were saved as JSON are still read.
- [x] It can go in a query: `Session.where("expires < ?", time.now)`, also with `sql` alone.
- [x] The zone goes once, `ar.connect(address, zone: "Europe/Madrid")` or that of `sql.connect`. One that does not exist is an error there.
- [x] The forms of `mvc` have a field of date and hour for them, in that zone.
- [x] The accounts that `mvc` creates use it.

The zone is only for what comes from a row. As a default for the whole of `time` it would also change the packages: `mail` writes the date of a message in UTC.

Not done: a type `Time` in `lume exec mvc generate`, and the columns `timestamp` of PostgreSQL, which are not numbers.
