//! DEFLATE, and the zlib and gzip formats around it.

const LARGE: &str = "it is larger than the maximum";
const BROKEN: &str = "this data is broken or not compressed";
/// How far a repeat can be, and how many places to look at for each one.
const WINDOW: usize = 32 * 1024;
const TRIES: usize = 48;
/// Literals and repeats of each block, which has codes of its own.
const BLOCK: usize = 1 << 15;
/// The order in which the lengths of the codes for lengths go.
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Bits go from the lowest of each byte.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}
impl Bits {
    fn put(&mut self, value: u32, count: u32) {
        self.held |= (value as u64) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }
    fn symbol(&mut self, codes: &[(u32, u32)], s: u32) {
        let (code, size) = codes[s as usize];
        self.put(code, size);
    }
}
/// Lengths and distances share a pattern: `group` codes for each number of extra bits.
fn bucket(n: u32, group: u32) -> (u32, u32, u32) {
    if n < 2 * group {
        return (n, 0, 0);
    }
    let extra = n.ilog2() - group.ilog2();
    (extra * group + (n >> extra), extra, n & ((1 << extra) - 1))
}
fn length(len: u16) -> (u32, u32, u32) {
    let (s, extra, rest) = if len == 258 { (28, 0, 0) } else { bucket(len as u32 - 3, 4) };
    (257 + s, extra, rest)
}
/// The codes of some sizes. Their highest bit goes first, so they are backwards.
fn codes(sizes: &[u8]) -> Vec<(u32, u32)> {
    let mut code = 0u32;
    let mut out = vec![(0, 0); sizes.len()];
    for size in 1..=15 {
        for (i, _) in sizes.iter().enumerate().filter(|s| *s.1 == size) {
            out[i] = (code.reverse_bits() >> (32 - size as u32), size as u32);
            code += 1;
        }
        code <<= 1;
    }
    out
}
/// The sizes of the codes that make the text shortest, of up to `max` bits.
fn sizes(counts: &[u32], max: u8) -> Vec<u8> {
    let mut counts = counts.to_vec();
    // Some readers do not accept a single code.
    for i in 0..2 {
        if counts.iter().filter(|c| **c > 0).count() < 2 && counts[i] == 0 {
            counts[i] = 1;
        }
    }
    loop {
        let mut heap: std::collections::BinaryHeap<_> =
            counts.iter().enumerate().filter(|c| *c.1 > 0).map(|(i, c)| std::cmp::Reverse((*c, i))).collect();
        let mut parent = vec![0; counts.len()];
        while let (Some(a), Some(b)) = (heap.pop(), heap.pop()) {
            let (a, b) = (a.0, b.0);
            (parent[a.1], parent[b.1]) = (parent.len(), parent.len());
            heap.push(std::cmp::Reverse((a.0 + b.0, parent.len())));
            parent.push(0);
        }
        let mut deep = vec![0u8; parent.len()];
        for i in (0..parent.len() - 1).rev().filter(|i| parent[*i] > 0) {
            deep[i] = deep[parent[i]].saturating_add(1);
        }
        deep.truncate(counts.len());
        if deep.iter().all(|d| *d <= max) {
            return deep;
        }
        counts.iter_mut().filter(|c| **c > 0).for_each(|c| *c = *c / 2 + 1);
    }
}
/// The sizes, where 16 repeats the one before and 17 and 18 are many zeros. Each has
/// the bits that follow it and how many they are.
fn pack(all: &[u8]) -> Vec<(u8, u32, u32)> {
    let mut out = vec![];
    let mut i = 0;
    while i < all.len() {
        let run = all[i..].iter().take_while(|s| **s == all[i]).count();
        i += match (all[i], run) {
            (0, 11..) => {
                out.push((18, run.min(138) as u32 - 11, 7));
                run.min(138)
            }
            (0, 3..) => {
                out.push((17, run as u32 - 3, 3));
                run
            }
            (s, 4..) if s > 0 => {
                out.push((s, 0, 0));
                out.push((16, (run - 1).min(6) as u32 - 3, 2));
                (run - 1).min(6) + 1
            }
            (s, _) => {
                out.push((s, 0, 0));
                1
            }
        };
    }
    out
}
/// The sizes that DEFLATE has fixed.
fn fixed() -> (Vec<u8>, Vec<u8>) {
    let of = |i| match i {
        0..=143 => 8,
        144..=255 => 9,
        256..=279 => 7,
        _ => 8,
    };
    ((0..288).map(of).collect(), vec![5; 30])
}
/// `items` are literals, with a distance of 0, or repeats. `raw` is what they say.
fn block(bits: &mut Bits, items: &[(u16, u16)], raw: &[u8], last: bool) {
    let (mut literals, mut distances) = ([0u32; 286], [0u32; 30]);
    literals[256] = 1;
    let mut extras = 0;
    for (value, distance) in items {
        if *distance == 0 {
            literals[*value as usize] += 1;
        } else {
            let (s, extra, _) = length(*value);
            let (d, more, _) = bucket(*distance as u32 - 1, 2);
            literals[s as usize] += 1;
            distances[d as usize] += 1;
            extras += extra + more;
        }
    }
    let cost = |counts: &[u32], sizes: &[u8]| counts.iter().zip(sizes).map(|(c, s)| c * *s as u32).sum::<u32>();
    let (mut a, mut b) = (sizes(&literals, 15), sizes(&distances, 15));
    let used = |s: &[u8], least: usize| s.iter().rposition(|s| *s > 0).map_or(0, |i| i + 1).max(least);
    a.truncate(used(&a, 257));
    b.truncate(used(&b, 1));
    let packed = pack(&[&a[..], &b[..]].concat());
    let mut counts = [0u32; 19];
    packed.iter().for_each(|p| counts[p.0 as usize] += 1);
    let small = sizes(&counts, 7);
    let sent = ORDER.iter().rposition(|i| small[*i] > 0).map_or(4, |i| (i + 1).max(4));
    let head = 14 + 3 * sent as u32 + cost(&counts, &small) + packed.iter().map(|p| p.2).sum::<u32>();
    let own = head + cost(&literals, &a) + cost(&distances, &b) + extras;
    let (c, d) = fixed();
    let shared = cost(&literals, &c) + cost(&distances, &d) + extras;
    if raw.len() as u32 * 8 + 40 < own.min(shared) {
        // Nothing repeats: as it is, in parts because the size has 16 bits.
        for (i, part) in raw.chunks(0xffff).enumerate() {
            bits.put((last && (i + 1) * 0xffff >= raw.len()) as u32, 3);
            bits.put(0, (8 - bits.count) % 8);
            bits.put(part.len() as u32, 16);
            bits.put(!(part.len() as u32) & 0xffff, 16);
            bits.out.extend(part);
        }
        return;
    }
    bits.put(last as u32, 1);
    if own < shared {
        bits.put(2, 2);
        bits.put(a.len() as u32 - 257, 5);
        bits.put(b.len() as u32 - 1, 5);
        bits.put(sent as u32 - 4, 4);
        ORDER[..sent].iter().for_each(|i| bits.put(small[*i] as u32, 3));
        let small = codes(&small);
        for (s, rest, extra) in packed {
            bits.symbol(&small, s as u32);
            bits.put(rest, extra);
        }
    } else {
        bits.put(1, 2);
        (a, b) = (c, d);
    }
    let (a, b) = (codes(&a), codes(&b));
    for (value, distance) in items {
        if *distance == 0 {
            bits.symbol(&a, *value as u32);
            continue;
        }
        let (s, extra, rest) = length(*value);
        bits.symbol(&a, s);
        bits.put(rest, extra);
        let (s, extra, rest) = bucket(*distance as u32 - 1, 2);
        bits.symbol(&b, s);
        bits.put(rest, extra);
    }
    bits.symbol(&a, 256);
}

pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits::default();
    // Where each group of three bytes was last, and before that one, and 1 more.
    let mut last = vec![0u32; 1 << 15];
    let mut before = vec![0u32; WINDOW];
    let hash = |i: usize| (u32::from_le_bytes([data[i], data[i + 1], data[i + 2], 0]).wrapping_mul(0x9e37_79b1) >> 17) as usize;
    let mut items = Vec::with_capacity(BLOCK);
    let (mut i, mut start) = (0, 0);
    while i < data.len() {
        let (mut len, mut distance) = (0, 0);
        if i + 3 <= data.len() {
            let mut from = last[hash(i)] as usize;
            for _ in 0..TRIES {
                if from == 0 || i + 1 - from >= WINDOW {
                    break;
                }
                let found = data[i..].iter().take(258).zip(&data[from - 1..]).take_while(|(a, b)| a == b).count();
                if found > len {
                    (len, distance) = (found, i + 1 - from);
                }
                let next = before[(from - 1) % WINDOW] as usize;
                if len == 258 || next >= from {
                    break;
                }
                from = next;
            }
        }
        if len < 3 {
            items.push((data[i] as u16, 0));
            len = 1;
        } else {
            items.push((len as u16, distance as u16));
        }
        for at in i..(i + len).min(data.len().saturating_sub(2)) {
            let slot = &mut last[hash(at)];
            before[at % WINDOW] = std::mem::replace(slot, at as u32 + 1);
        }
        i += len;
        if items.len() == BLOCK && i < data.len() {
            block(&mut bits, &items, &data[start..i], false);
            items.clear();
            start = i;
        }
    }
    block(&mut bits, &items, &data[start..], true);
    bits.put(0, 7);
    bits.out
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    held: u64,
    count: u32,
}
/// The symbol and the size for each group of bits.
struct Table {
    all: Vec<(u16, u8)>,
    bits: u32,
}
impl Table {
    fn new(sizes: &[u8]) -> Option<Table> {
        let bits = *sizes.iter().max()? as u32;
        let used: u32 = sizes.iter().filter(|s| **s > 0).map(|s| 1u32 << (bits - *s as u32)).sum();
        if used > 1 << bits {
            return None;
        }
        // Those that no code has stay with size 0.
        let mut all = vec![(0, 0); 1 << bits];
        for (s, (code, size)) in codes(sizes).into_iter().enumerate().filter(|c| c.1 .1 > 0) {
            all[code as usize..].iter_mut().step_by(1 << size).for_each(|t| *t = (s as u16, size as u8));
        }
        Some(Table { all, bits })
    }
}
impl Reader<'_> {
    fn fill(&mut self) {
        while self.count <= 48 {
            let Some(b) = self.data.get(self.at) else { return };
            self.held |= (*b as u64) << self.count;
            self.at += 1;
            self.count += 8;
        }
    }
    fn take(&mut self, count: u32) -> Option<u32> {
        self.fill();
        let v = (self.held & ((1 << count) - 1)) as u32;
        self.count = self.count.checked_sub(count)?;
        self.held >>= count;
        Some(v)
    }
    fn symbol(&mut self, t: &Table) -> Option<u16> {
        self.fill();
        let (s, size) = t.all[(self.held & ((1 << t.bits) - 1)) as usize];
        if size == 0 {
            return None;
        }
        self.take(size as u32).map(|_| s)
    }
    /// The number that a symbol and some more bits make. The opposite of `bucket`.
    fn number(&mut self, s: u32, group: u32) -> Option<usize> {
        if s < 2 * group {
            return Some(s as usize);
        }
        let extra = s / group - 1;
        Some((((group + s % group) << extra) + self.take(extra)?) as usize)
    }
    fn tables(&mut self) -> Option<(Table, Table)> {
        let (a, b, n) = (self.take(5)? as usize + 257, self.take(5)? as usize + 1, self.take(4)? as usize + 4);
        let mut small = [0u8; 19];
        for i in &ORDER[..n] {
            small[*i] = self.take(3)? as u8;
        }
        let small = Table::new(&small)?;
        let mut all = vec![];
        while all.len() < a + b {
            let (size, times) = match self.symbol(&small)? {
                16 => (*all.last()?, 3 + self.take(2)?),
                17 => (0, 3 + self.take(3)?),
                18 => (0, 11 + self.take(7)?),
                s => (s as u8, 1),
            };
            all.extend(std::iter::repeat_n(size, times as usize));
        }
        if all.len() > a + b {
            return None;
        }
        Some((Table::new(&all[..a])?, Table::new(&all[a..])?))
    }
    /// To the end of the bytes that DEFLATE uses.
    fn position(&self) -> usize {
        self.at - self.count as usize / 8
    }
}
/// Returns what there was and how many bytes it took.
pub fn inflate(data: &[u8], max: usize) -> Result<(Vec<u8>, usize), &'static str> {
    let mut r = Reader { data, at: 0, held: 0, count: 0 };
    let mut out = vec![];
    loop {
        let last = r.take(1).ok_or(BROKEN)?;
        let tables = match r.take(2).ok_or(BROKEN)? {
            0 => {
                r.take(r.count % 8).ok_or(BROKEN)?;
                let (size, check) = (r.take(16).ok_or(BROKEN)?, r.take(16).ok_or(BROKEN)?);
                let from = r.position();
                let part = data.get(from..from + size as usize).filter(|_| size == !check & 0xffff).ok_or(BROKEN)?;
                if out.len() + part.len() > max {
                    return Err(LARGE);
                }
                out.extend(part);
                (r.at, r.held, r.count) = (from + part.len(), 0, 0);
                None
            }
            1 => {
                let (a, b) = fixed();
                Some((Table::new(&a).unwrap(), Table::new(&b).unwrap()))
            }
            2 => Some(r.tables().ok_or(BROKEN)?),
            _ => return Err(BROKEN),
        };
        while let Some((literals, distances)) = &tables {
            let s = r.symbol(literals).ok_or(BROKEN)? as u32;
            let len = match s {
                0..=255 => {
                    if out.len() == max {
                        return Err(LARGE);
                    }
                    out.push(s as u8);
                    continue;
                }
                256 => break,
                285 => 258,
                257..=284 => r.number(s - 257, 4).ok_or(BROKEN)? + 3,
                _ => return Err(BROKEN),
            };
            let s = r.symbol(distances).filter(|s| *s < 30).ok_or(BROKEN)?;
            let distance = r.number(s as u32, 2).ok_or(BROKEN)? + 1;
            let start = out.len().checked_sub(distance).ok_or(BROKEN)?;
            if out.len() + len > max {
                return Err(LARGE);
            }
            for i in start..start + len {
                out.push(out[i]);
            }
        }
        if last == 1 {
            return Ok((out, r.position()));
        }
    }
}

pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let (mut c, mut bit) = (i as u32, 0);
            while bit < 8 {
                c = c >> 1 ^ if c & 1 == 1 { 0xedb8_8320 } else { 0 };
                bit += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    !data.iter().fold(!0, |c, b| c >> 8 ^ TABLE[(c as u8 ^ b) as usize])
}
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // As many as fit without going over 32 bits.
    for part in data.chunks(5552) {
        for byte in part {
            a += *byte as u32;
            b += a;
        }
        (a, b) = (a % 65521, b % 65521);
    }
    b << 16 | a
}

pub fn zlib(data: &[u8]) -> Vec<u8> {
    [&[0x78, 0x9c], &deflate(data)[..], &adler32(data).to_be_bytes()].concat()
}
pub fn unzlib(data: &[u8], max: usize) -> Result<Vec<u8>, &'static str> {
    if data.len() < 6 || data[0] & 15 != 8 || u16::from_be_bytes([data[0], data[1]]) % 31 != 0 || data[1] & 32 != 0 {
        return Err(BROKEN);
    }
    let (out, used) = inflate(&data[2..], max)?;
    if data.get(2 + used..6 + used) == Some(&adler32(&out).to_be_bytes()) { Ok(out) } else { Err(BROKEN) }
}
pub fn gzip(data: &[u8]) -> Vec<u8> {
    let size = data.len() as u32;
    [&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255], &deflate(data)[..], &crc32(data).to_le_bytes(), &size.to_le_bytes()].concat()
}
/// A file can have several, one after another.
pub fn gunzip(mut data: &[u8], max: usize) -> Result<Vec<u8>, &'static str> {
    let mut all = vec![];
    loop {
        let start = head(data).ok_or(BROKEN)?;
        let (out, used) = inflate(&data[start..], max - all.len())?;
        let end = data.get(start + used..start + used + 8).ok_or(BROKEN)?;
        if end[..4] != crc32(&out).to_le_bytes() || end[4..] != (out.len() as u32).to_le_bytes() {
            return Err(BROKEN);
        }
        all.extend(out);
        data = &data[start + used + 8..];
        // Some programs fill the end with zeros.
        if data.iter().all(|b| *b == 0) {
            return Ok(all);
        }
    }
}
/// The size of the head of gzip, which can have a name and other things.
fn head(data: &[u8]) -> Option<usize> {
    if data.get(..3)? != [0x1f, 0x8b, 8] {
        return None;
    }
    let flags = *data.get(3)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]) as usize;
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += data.get(at..)?.iter().position(|b| *b == 0)? + 1;
        }
    }
    at += if flags & 2 != 0 { 2 } else { 0 };
    (at <= data.len()).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let mut seed = 7u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            seed >> 16
        };
        for size in [0, 1, 2, 3, 100, 70_000, 400_000] {
            for kind in 0..4 {
                let mut data: Vec<u8> = vec![];
                while data.len() < size {
                    match kind {
                        0 => data.push(random() as u8),
                        1 => data.push(b'a'),
                        2 => data.push(b"the quick brown fox "[random() as usize % 20]),
                        _ => {
                            let from = data.len().saturating_sub(1 + random() as usize);
                            let part: Vec<u8> = data[from..].iter().take(random() as usize % 300).copied().collect();
                            data.extend(part);
                            data.push(random() as u8);
                        }
                    }
                }
                let small = deflate(&data);
                assert!(small.len() <= data.len() + 5 * (data.len() / 30_000 + 2), "{size} {kind}: {}", small.len());
                assert!(inflate(&small, data.len()) == Ok((data.clone(), small.len())), "{size} {kind}");
                assert!(unzlib(&zlib(&data), data.len()).as_ref() == Ok(&data));
                assert!(gunzip(&[gzip(&data), gzip(&data)].concat(), 2 * data.len()).unwrap() == data.repeat(2));
                if size > 0 {
                    assert_eq!(inflate(&small, data.len() - 1), Err(LARGE));
                }
            }
        }
    }
    #[test]
    fn broken() {
        let good = zlib(b"some text that repeats, some text that repeats".as_slice());
        for i in 0..good.len() {
            assert!(unzlib(&good[..i], 1000).is_err());
            for bit in 0..8 {
                let mut bad = good.clone();
                bad[i] ^= 1 << bit;
                let _ = unzlib(&bad, 1000);
                let _ = inflate(&bad, 1000);
            }
        }
    }
}
