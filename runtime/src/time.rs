//! Dates, time zones and their formats. The rules of the zones are those of the
//! machine, in /usr/share/zoneinfo.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// From the year 1 to 9999. Nothing below overflows inside of it.
const RANGE: std::ops::RangeInclusive<i64> = -62_135_596_800..=253_402_300_799;
const DAY: i64 = 86_400;
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

// ---- calendar, with Howard Hinnant's algorithms ----

/// Years start in March, so leap days go last.
pub(crate) fn date_of(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, doy - (153 * mp + 2) / 5 + 1)
}
fn days_of(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
fn days_in(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}
/// From 1, Monday, to 7.
fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7) + 1
}
fn iso_week(days: i64) -> (i64, i64) {
    // The week belongs to the year of its Thursday.
    let thursday = days - weekday(days) + 4;
    let year = date_of(thursday).0;
    (year, (thursday - days_of(year, 1, 1)) / 7 + 1)
}

// ---- zones ----

#[derive(Clone, Debug, PartialEq)]
struct Offset {
    seconds: i64,
    name: String,
}
#[derive(Debug, Clone, Copy)]
enum On {
    /// Month, week and weekday, where 0 is Sunday and week 5 the last one.
    Week(i64, i64, i64),
    /// From 1 to 365: never counts February 29.
    Day(i64),
    /// From 0 to 365.
    Any(i64),
}
/// What repeats every year after the last change of the file.
#[derive(Debug)]
struct Rule {
    standard: Offset,
    /// Its offset, and when it starts and ends, with the local time of each.
    summer: Option<(Offset, (On, i64), (On, i64))>,
}
#[derive(Debug, Default)]
pub(crate) struct Zone {
    changes: Vec<(i64, Offset)>,
    first: Option<Offset>,
    rule: Option<Rule>,
}

struct Text<'a>(&'a str);
impl<'a> Text<'a> {
    fn eat(&mut self, c: char) -> bool {
        self.0.strip_prefix(c).map(|rest| self.0 = rest).is_some()
    }
    fn take(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let (a, b) = self.0.split_at(self.0.find(|c| !f(c)).unwrap_or(self.0.len()));
        self.0 = b;
        a
    }
    /// A number with at most some digits.
    fn number(&mut self, most: usize) -> Option<i64> {
        let n = self.0.bytes().take(most).take_while(u8::is_ascii_digit).count();
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a.parse().ok()
    }
    /// `-3:30:15` in seconds.
    fn clock(&mut self) -> Option<i64> {
        let minus = self.eat('-');
        if !minus {
            self.eat('+');
        }
        let mut all = self.number(3)? * 3600;
        for unit in [60, 1] {
            if self.eat(':') {
                all += self.number(2)? * unit;
            }
        }
        Some(if minus { -all } else { all })
    }
    fn on(&mut self) -> Option<(On, i64)> {
        let on = if self.eat('M') {
            let month = self.number(2).filter(|m| (1..=12).contains(m))?;
            let week = self.eat('.').then(|| self.number(1))?.filter(|w| (1..=5).contains(w))?;
            On::Week(month, week, self.eat('.').then(|| self.number(1))?.filter(|d| *d < 7)?)
        } else if self.eat('J') {
            On::Day(self.number(3)?)
        } else {
            On::Any(self.number(3)?)
        };
        Some((on, if self.eat('/') { self.clock()? } else { 7200 }))
    }
    fn zone(&mut self) -> Option<String> {
        let name = if self.eat('<') {
            let name = self.take(|c| c != '>');
            self.eat('>');
            name
        } else {
            self.take(|c| c.is_ascii_alphabetic())
        };
        (!name.is_empty()).then(|| name.into())
    }
}
/// `CET-1CEST,M3.5.0,M10.5.0/3`. Its offsets are those of the west.
fn rule(s: &str) -> Option<Rule> {
    let mut t = Text(s);
    let standard = Offset { name: t.zone()?, seconds: -t.clock()? };
    let mut summer = None;
    if let Some(name) = t.zone() {
        let seconds = if t.0.starts_with(',') { standard.seconds + 3600 } else { -t.clock()? };
        let start = t.eat(',').then(|| t.on())??;
        summer = Some((Offset { name, seconds }, start, t.eat(',').then(|| t.on())??));
    }
    t.0.is_empty().then_some(Rule { standard, summer })
}
impl Rule {
    fn at(&self, unix: i64) -> &Offset {
        let Some((summer, start, end)) = &self.summer else { return &self.standard };
        let year = date_of((unix + self.standard.seconds).div_euclid(DAY)).0;
        let day = |on: On| match on {
            On::Week(month, week, wanted) => {
                let first = days_of(year, month, 1);
                let day = first + (wanted - weekday(first)).rem_euclid(7) + (week - 1) * 7;
                if day - first >= days_in(year, month) { day - 7 } else { day }
            }
            On::Day(n) => days_of(year, 1, 1) + n - 1 + i64::from(n > 59 && days_in(year, 2) == 29),
            On::Any(n) => days_of(year, 1, 1) + n,
        };
        let start = day(start.0) * DAY + start.1 - self.standard.seconds;
        let end = day(end.0) * DAY + end.1 - summer.seconds;
        // In the south summer starts in one year and ends in the next one.
        let inside = if start < end { (start..end).contains(&unix) } else { !(end..start).contains(&unix) };
        if inside { summer } else { &self.standard }
    }
}
impl Zone {
    fn at(&self, unix: i64) -> Offset {
        let next = self.changes.partition_point(|c| c.0 <= unix);
        let last = if next == 0 { self.first.as_ref() } else { Some(&self.changes[next - 1].1) };
        let rule = self.rule.as_ref().filter(|_| next == self.changes.len()).map(|r| r.at(unix));
        rule.or(last).cloned().unwrap_or(Offset { seconds: 0, name: "UTC".into() })
    }
    /// The moment when the clocks show some time. If they show it twice it is the
    /// first one, and if they skip it, it is as much later as they jump.
    fn unix(&self, local: i64) -> i64 {
        let (before, after) = (self.at(local - DAY).seconds, self.at(local + DAY).seconds);
        [before, after].into_iter().map(|o| (local - o, o)).find(|(u, o)| self.at(*u).seconds == *o).map_or(local - before, |c| c.0)
    }
    /// The format of RFC 9636.
    fn read(data: &[u8]) -> Option<Zone> {
        let word = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
        let sizes = |at: usize| {
            let magic = data.get(at..at + 4)? == b"TZif";
            let mut n = [0; 6];
            for (i, n) in n.iter_mut().enumerate() {
                *n = word(at + 20 + i * 4)?;
            }
            magic.then_some(n)
        };
        let length = |[utc, standard, leaps, times, types, chars]: [usize; 6], time: usize| {
            times * (time + 1) + types * 6 + chars + leaps * (time + 4) + standard + utc
        };
        // A first part has times of 4 bytes, for old programs.
        let (at, time) = if *data.get(4)? >= b'2' { (44 + length(sizes(0)?, 4), 8) } else { (0, 4) };
        let n = sizes(at)?;
        let start = at + 44;
        let end = start + length(n, time);
        let [_, _, _, times, types, chars] = n;
        let kinds = start + times * time;
        let offsets = kinds + times;
        let names = data.get(offsets + types * 6..offsets + types * 6 + chars)?;
        let offset = |i: usize| {
            let at = offsets + i * 6;
            let name = names.get(*data.get(at + 5)? as usize..)?.split(|b| *b == 0).next()?;
            Some(Offset { seconds: word(at)? as u32 as i32 as i64, name: String::from_utf8_lossy(name).into_owned() })
        };
        let mut zone = Zone { first: offset(0), ..Zone::default() };
        for i in 0..times {
            let at = start + i * time;
            let when = if time == 8 { i64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?) } else { word(at)? as u32 as i32 as i64 };
            zone.changes.push((when, offset(*data.get(kinds + i)? as usize)?));
        }
        if time == 8 {
            let footer = std::str::from_utf8(data.get(end..)?).ok()?.trim_matches('\n');
            zone.rule = rule(footer);
        }
        zone.first.is_some().then_some(zone)
    }
}

/// Zones never change while the program runs.
pub(crate) fn zone(name: &str) -> Result<Arc<Zone>, String> {
    static KNOWN: Mutex<Option<HashMap<String, Arc<Zone>>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap();
    let known = known.get_or_insert_with(|| HashMap::from([("UTC".into(), Arc::default())]));
    if let Some(z) = known.get(name) {
        return Ok(z.clone());
    }
    let valid = !name.is_empty() && !name.starts_with('/') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-+".contains(&b));
    let folders = ["/usr/share/zoneinfo", "/etc/zoneinfo"];
    if !folders.iter().any(|f| std::path::Path::new(f).is_dir()) {
        return Err(format!("cannot use the time zone {name:?}: this machine has none, install tzdata"));
    }
    let data = folders.iter().filter(|_| valid).find_map(|f| std::fs::read(format!("{f}/{name}")).ok());
    let zone = data.and_then(|d| Zone::read(&d)).map(Arc::new).ok_or_else(|| format!("there is no time zone {name:?}"))?;
    known.insert(name.into(), zone.clone());
    Ok(zone)
}

// ---- what programs call ----

fn checked(unix: i64) -> Result<i64, String> {
    if RANGE.contains(&unix) { Ok(unix) } else { Err("the date is not between the years 1 and 9999".into()) }
}
/// Year, month, day, hour, minute, second, weekday, day of the year, year and
/// number of the week, and offset. Their order is that of `cli/std/time.lume`.
pub(crate) fn part(unix: i64, name: &str, which: i64) -> Result<i64, String> {
    let offset = zone(name)?.at(checked(unix)?).seconds;
    let (days, clock) = ((unix + offset).div_euclid(DAY), (unix + offset).rem_euclid(DAY));
    let (year, month, day) = date_of(days);
    let week = iso_week(days);
    let all = [year, month, day, clock / 3600, clock / 60 % 60, clock % 60, weekday(days), days - days_of(year, 1, 1) + 1, week.0, week.1, offset];
    Ok(all[which as usize])
}
pub(crate) fn make(parts: [i64; 6], name: &str) -> Result<i64, String> {
    let [year, month, day, hour, minute, second] = parts;
    let good = (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in(year, month)).contains(&day)
        && (0..24).contains(&hour)
        && (0..60).contains(&minute)
        && (0..60).contains(&second);
    if !good {
        return Err(format!("there is no date {year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"));
    }
    checked(zone(name)?.unix(days_of(year, month, day) * DAY + hour * 3600 + minute * 60 + second))
}
/// Months and days keep the time of the clock. A month without that day ends before.
pub(crate) fn add(unix: i64, name: &str, months: i64, days: i64, seconds: i64) -> Result<i64, String> {
    let zone = zone(name)?;
    let mut unix = checked(unix)?;
    // Only to stay far from overflowing.
    let limit = |n: i64| checked(n.saturating_abs()).map(|_| n);
    let (months, days, seconds) = (limit(months)?, limit(days)?, limit(seconds)?);
    if months != 0 || days != 0 {
        let local = unix + zone.at(unix).seconds;
        let (year, month, day) = date_of(local.div_euclid(DAY));
        let month = year * 12 + month - 1 + months;
        let (year, month) = (month.div_euclid(12), month.rem_euclid(12) + 1);
        let date = days_of(year, month, day.min(days_in(year, month))) + days;
        let local = date.checked_mul(DAY).map(|d| d + local.rem_euclid(DAY));
        // A zone is never a day away from UTC.
        unix = zone.unix(local.map_or(Err("the date is not between the years 1 and 9999".to_string()), |l| checked(l))?);
    }
    checked(unix + seconds)
}

/// The directives of strftime, with the names in English.
pub(crate) fn format(unix: i64, name: &str, format: &str) -> Result<String, String> {
    let offset = zone(name)?.at(checked(unix)?);
    let local = unix + offset.seconds;
    let (days, clock) = (local.div_euclid(DAY), local.rem_euclid(DAY));
    let (year, month, day) = date_of(days);
    let (hour, minute, second) = (clock / 3600, clock / 60 % 60, clock % 60);
    let half = if hour % 12 == 0 { 12 } else { hour % 12 };
    let week = iso_week(days);
    let (month_name, day_name) = (MONTHS[month as usize - 1], WEEKDAYS[weekday(days) as usize - 1]);
    let (sign, away) = (if offset.seconds < 0 { '-' } else { '+' }, offset.seconds.abs() / 60);
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut directive = chars.next();
        let plain = directive == Some('-');
        if plain {
            directive = chars.next();
        }
        let two = |n: i64| if plain { n.to_string() } else { format!("{n:02}") };
        out += &match directive {
            Some('Y') => format!("{year:04}"),
            Some('y') => two(year % 100),
            Some('m') => two(month),
            Some('d') => two(day),
            Some('e') => format!("{day:2}"),
            Some('H') => two(hour),
            Some('I') => two(half),
            Some('M') => two(minute),
            Some('S') => two(second),
            Some('p') => if hour < 12 { "AM" } else { "PM" }.into(),
            Some('j') => format!("{:03}", days - days_of(year, 1, 1) + 1),
            Some('B') => month_name.into(),
            Some('b') => month_name[..3].into(),
            Some('A') => day_name.into(),
            Some('a') => day_name[..3].into(),
            Some('u') => weekday(days).to_string(),
            Some('G') => format!("{:04}", week.0),
            Some('V') => two(week.1),
            Some('F') => format!("{year:04}-{month:02}-{day:02}"),
            Some('T') => format!("{hour:02}:{minute:02}:{second:02}"),
            Some('s') => unix.to_string(),
            Some('Z') => offset.name.clone(),
            Some('z') => format!("{sign}{:02}{:02}", away / 60, away % 60),
            Some(':') if chars.next() == Some('z') => format!("{sign}{:02}:{:02}", away / 60, away % 60),
            Some('%') => "%".into(),
            _ => return Err(unknown(format)),
        };
    }
    Ok(out)
}
fn unknown(format: &str) -> String {
    format!("the format {format:?} has a directive that does not exist")
}

/// Nothing if the text does not have that format or that date does not exist.
pub(crate) fn parse(text: &str, format: &str, name: &str) -> Result<Option<i64>, String> {
    let zone = zone(name)?;
    let mut text = Text(text);
    let mut parts = [1970, 1, 1, 0, 0, 0];
    let (mut unix, mut offset, mut afternoon) = (None, None, None);
    let mut chars = format.chars();
    macro_rules! some {
        ($e:expr) => {
            match $e {
                Some(v) => v,
                None => return Ok(None),
            }
        };
    }
    while let Some(c) = chars.next() {
        if c == ' ' {
            if text.take(char::is_whitespace).is_empty() {
                return Ok(None);
            }
            continue;
        }
        if c != '%' {
            if !text.eat(c) {
                return Ok(None);
            }
            continue;
        }
        let mut directive = chars.next();
        if directive == Some('-') {
            directive = chars.next();
        }
        match directive {
            Some('Y') => parts[0] = some!(text.number(4)),
            Some('y') => parts[0] = some!(text.number(2).map(|y| if y < 69 { 2000 + y } else { 1900 + y })),
            Some('m') => parts[1] = some!(text.number(2)),
            Some('d' | 'e') => {
                text.take(|c| c == ' ');
                parts[2] = some!(text.number(2));
            }
            Some('H' | 'I') => parts[3] = some!(text.number(2)),
            Some('M') => parts[4] = some!(text.number(2)),
            Some('S') => {
                // The last second of a minute can be a leap one.
                parts[5] = some!(text.number(2).map(|s| if s == 60 { 59 } else { s }));
                if text.0.starts_with('.') {
                    text.eat('.');
                    text.take(|c| c.is_ascii_digit());
                }
            }
            Some('p') => {
                let half = text.take(char::is_alphabetic);
                afternoon = Some(half.eq_ignore_ascii_case("pm"));
                if !half.eq_ignore_ascii_case("am") && afternoon == Some(false) {
                    return Ok(None);
                }
            }
            Some('b' | 'B') => parts[1] = some!(position(text.take(char::is_alphabetic), &MONTHS)),
            Some('a' | 'A') => _ = some!(position(text.take(char::is_alphabetic), &WEEKDAYS)),
            Some('F') => {
                for (i, digits) in [4, 2, 2].into_iter().enumerate() {
                    if i > 0 && !text.eat('-') {
                        return Ok(None);
                    }
                    parts[i] = some!(text.number(digits));
                }
            }
            Some('T') => {
                for i in 3..6 {
                    if i > 3 && !text.eat(':') {
                        return Ok(None);
                    }
                    parts[i] = some!(text.number(2));
                }
            }
            Some('s') => {
                let minus = text.eat('-');
                unix = Some(some!(text.number(12)) * if minus { -1 } else { 1 });
            }
            Some('z' | 'Z') => offset = Some(some!(away(&mut text))),
            Some(':') if chars.next() == Some('z') => offset = Some(some!(away(&mut text))),
            Some('%') if text.eat('%') => {}
            Some('%') => return Ok(None),
            _ => return Err(unknown(format)),
        }
    }
    if !text.0.is_empty() {
        return Ok(None);
    }
    if let Some(unix) = unix {
        return Ok(checked(unix).ok());
    }
    if let Some(afternoon) = afternoon {
        if !(1..=12).contains(&parts[3]) {
            return Ok(None);
        }
        parts[3] = parts[3] % 12 + if afternoon { 12 } else { 0 };
    }
    let Ok(utc) = make(parts, "UTC") else { return Ok(None) };
    Ok(checked(offset.map_or_else(|| zone.unix(utc), |o| utc - o)).ok())
}
/// A whole name or its first three letters.
fn position(word: &str, names: &[&str]) -> Option<i64> {
    let same = |n: &&str| n.eq_ignore_ascii_case(word) || n[..3].eq_ignore_ascii_case(word);
    names.iter().position(same).map(|i| i as i64 + 1)
}
/// `+0100`, `+01:00`, `Z` or the names that mail and feeds use.
fn away(text: &mut Text) -> Option<i64> {
    let name = text.take(|c| c.is_ascii_alphabetic());
    if !name.is_empty() {
        let hours = match name.to_ascii_uppercase().as_str() {
            "Z" | "UT" | "UTC" | "GMT" => 0,
            "EDT" => -4,
            "EST" | "CDT" => -5,
            "CST" | "MDT" => -6,
            "MST" | "PDT" => -7,
            "PST" => -8,
            _ => return None,
        };
        return Some(hours * 3600);
    }
    let minus = text.eat('-');
    if !minus && !text.eat('+') {
        return None;
    }
    let hours = text.number(2)?;
    text.eat(':');
    let seconds = hours * 3600 + text.number(2).unwrap_or(0) * 60;
    (seconds < DAY).then_some(if minus { -seconds } else { seconds })
}
/// The formats of ISO 8601 that programs use, also with a space in the middle.
pub(crate) fn iso(text: &str, zone: &str) -> Result<Option<i64>, String> {
    let text = text.trim().replacen(' ', "T", 1);
    for format in ["%Y-%m-%d", "%Y-%m-%dT%H:%M:%S%z", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M%z", "%Y-%m-%dT%H:%M"] {
        if let Some(unix) = parse(&text, format, zone)? {
            return Ok(Some(unix));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar() {
        for days in (-719_162..2_932_896).step_by(37) {
            let (y, m, d) = date_of(days);
            assert_eq!(days_of(y, m, d), days);
        }
    }
    #[test]
    fn rules() {
        let at = |r: &str, u| rule(r).unwrap().at(u).seconds;
        let madrid = "CET-1CEST,M3.5.0,M10.5.0/3";
        // 2050-03-27 and 2050-10-30, at 01:00 UTC.
        assert_eq!([2_531_955_599, 2_531_955_600, 2_550_704_399, 2_550_704_400].map(|u| at(madrid, u)), [3600, 7200, 7200, 3600]);
        let sydney = "AEST-10AEDT,M10.1.0,M4.1.0/3";
        assert_eq!([1_767_225_600, 1_782_864_000].map(|u| at(sydney, u)), [39_600, 36_000]);
        assert_eq!(at("<-03>3", 0), -10_800);
        assert_eq!(at("EST5EDT,0/0,J365/25", 0), -14_400);
        for bad in ["", "CET", "CET-1CEST", "CET-1CEST,M13.5.0,M10.5.0", "CET-1x!"] {
            assert!(rule(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn broken_files() {
        assert!(Zone::read(b"").is_none());
        assert!(Zone::read(b"TZif2").is_none());
        let good = std::fs::read("/usr/share/zoneinfo/Europe/Madrid").unwrap();
        assert!(Zone::read(&good).unwrap().rule.is_some());
        for size in 0..good.len() - 1 {
            let _ = Zone::read(&good[..size]);
        }
    }
}
