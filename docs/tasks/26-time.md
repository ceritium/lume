# 26. Dates and time zones

Status: done

## Acceptance criteria

- [x] The parts of a date in any zone, with the week and the day of the week.
- [x] Reading and writing dates with a format, and those of ISO 8601.
- [x] Adding years, months, days and hours, also across a change of the clocks.
- [x] Years after the last change in the file of a zone use its rule.
- [x] A zone that does not exist, a path as a zone and dates out of range are errors.
- [x] The general definition of done in `AGENTS.md`.

## Result

20,000 random moments between 1874 and 2191 in 13 zones give the same as Python's
`zoneinfo`: date, offset, name of the zone, week and the way back from local time.
