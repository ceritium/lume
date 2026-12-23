//! Writes PNG images: RGB with 8 bits per color.

/// Bits go from the lowest of each byte, as DEFLATE wants.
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
    /// Huffman codes are the exception: their highest bit goes first.
    fn code(&mut self, code: u32, count: u32) {
        self.put(code.reverse_bits() >> (32 - count), count);
    }
    /// A literal, the end or a length, with the codes that DEFLATE has fixed.
    fn symbol(&mut self, s: u32) {
        match s {
            0..=143 => self.code(0x30 + s, 8),
            144..=255 => self.code(0x190 + s - 144, 9),
            256..=279 => self.code(s - 256, 7),
            _ => self.code(0xc0 + s - 280, 8),
        }
    }
    fn copy(&mut self, len: usize, distance: usize) {
        if len == 258 {
            self.symbol(285);
        } else {
            let (bucket, extra, rest) = bucket(len as u32 - 3, 4);
            self.symbol(257 + bucket);
            self.put(rest, extra);
        }
        let (bucket, extra, rest) = bucket(distance as u32 - 1, 2);
        self.code(bucket, 5);
        self.put(rest, extra);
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

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits { out: vec![0x78, 0x01], ..Default::default() };
    // One last block with the fixed codes.
    bits.put(1, 1);
    bits.put(1, 2);
    // Where each group of three bytes was seen last, and 1 more, so that 0 is never.
    let mut seen = vec![0usize; 1 << 15];
    let mut i = 0;
    while i < data.len() {
        let mut len = 0;
        if i + 3 <= data.len() {
            let three = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], 0]);
            let slot = &mut seen[(three.wrapping_mul(0x9e37_79b1) >> 17) as usize];
            let from = std::mem::replace(slot, i + 1);
            if from > 0 && i + 1 - from <= 32 * 1024 {
                len = data[i..].iter().take(258).zip(&data[from - 1..]).take_while(|(a, b)| a == b).count();
            }
            if len >= 3 {
                bits.copy(len, i + 1 - from);
            }
        }
        if len < 3 {
            bits.symbol(data[i] as u32);
            len = 1;
        }
        i += len;
    }
    bits.symbol(256);
    bits.put(0, 7);
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + *byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    bits.out.extend((b << 16 | a).to_be_bytes());
    bits.out
}

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(name);
    out.extend(data);
    let mut crc = !0u32;
    for byte in &out[start..] {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = crc >> 1 ^ if crc & 1 == 1 { 0xedb8_8320 } else { 0 };
        }
    }
    out.extend((!crc).to_be_bytes());
}

pub fn encode(width: i64, pixels: &[u64]) -> Result<Vec<u8>, String> {
    let limit = i32::MAX as usize;
    let w = usize::try_from(width).ok().filter(|w| *w > 0 && *w <= limit).ok_or("the width of an image has to be more than 0")?;
    if pixels.is_empty() || pixels.len() % w != 0 || pixels.len() / w > limit {
        return Err(format!("{} pixels do not make rows of {width}", pixels.len()));
    }
    if let Some(bad) = pixels.iter().find(|p| **p > 0xff_ffff) {
        return Err(format!("{} is not a color: they go from 0 to 16777215", *bad as i64));
    }
    let mut data = Vec::with_capacity(pixels.len() * 3 + pixels.len() / w);
    let mut above = vec![0u8; w * 3];
    for row in pixels.chunks(w) {
        let row: Vec<u8> = row.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        // The difference with the row of above, which is often nothing.
        data.push(2);
        data.extend(row.iter().zip(&above).map(|(a, b)| a.wrapping_sub(*b)));
        above = row;
    }
    let mut head = Vec::new();
    head.extend((w as u32).to_be_bytes());
    head.extend(((pixels.len() / w) as u32).to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &head);
    chunk(&mut out, b"IDAT", &zlib(&data));
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}
