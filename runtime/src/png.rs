//! Writes PNG images: RGB with 8 bits per color.

use crate::deflate::{crc32, zlib};

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(name);
    out.extend(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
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
