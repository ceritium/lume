//! SHA-256 and what is built with it, for the `crypto` package.
use std::fmt::Write;

const fn is_prime(n: u32) -> bool {
    let mut d = 2;
    while d * d <= n {
        if n % d == 0 {
            return false;
        }
        d += 1;
    }
    true
}
/// The first 32 bits of the fractional part of the square or cube root of `n`.
const fn root(n: u32, power: u32) -> u32 {
    // The biggest x with x^power <= n * 2^(32 * power), found bit by bit.
    let mut x: u128 = 0;
    let mut bit = 1u128 << 36;
    while bit > 0 {
        let y = x | bit;
        // x has up to 36 bits, so its cube fits in 128.
        let fits = if power == 2 { y * y <= (n as u128) << 64 } else { y * y * y <= (n as u128) << 96 };
        if fits {
            x = y;
        }
        bit >>= 1;
    }
    x as u32
}
const fn roots<const N: usize>(power: u32) -> [u32; N] {
    let (mut out, mut i, mut n) = ([0; N], 0, 2);
    while i < N {
        if is_prime(n) {
            out[i] = root(n, power);
            i += 1;
        }
        n += 1;
    }
    out
}
const K: [u32; 64] = roots(3);
const START: [u32; 8] = roots(2);

fn compress(state: &mut [u32; 8], block: &[u8]) {
    let mut w = [0u32; 64];
    for (w, b) in w.iter_mut().zip(block.chunks_exact(4)) {
        *w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    }
    for i in 16..64 {
        let (a, b) = (w[i - 15], w[i - 2]);
        let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
        let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let t1 = h.wrapping_add(s1).wrapping_add((e & f) ^ (!e & g)).wrapping_add(K[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
        (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *s = s.wrapping_add(v);
    }
}
type Hash = [u8; 32];
/// Continues from `state`, which has already seen `before` bytes.
fn finish(mut state: [u32; 8], before: usize, data: &[u8]) -> Hash {
    let mut blocks = data.chunks_exact(64);
    blocks.by_ref().for_each(|b| compress(&mut state, b));
    let rest = blocks.remainder();
    let mut last = [0u8; 128];
    last[..rest.len()].copy_from_slice(rest);
    last[rest.len()] = 0x80;
    let end = if rest.len() < 56 { 64 } else { 128 };
    last[end - 8..end].copy_from_slice(&((before + data.len()) as u64 * 8).to_be_bytes());
    last[..end].chunks_exact(64).for_each(|b| compress(&mut state, b));
    let mut out = [0; 32];
    out.chunks_exact_mut(4).zip(state).for_each(|(o, s)| o.copy_from_slice(&s.to_be_bytes()));
    out
}
pub(crate) fn sha256(data: &[u8]) -> Hash {
    finish(START, 0, data)
}
/// The key, already mixed in, so that using it many times costs less.
struct Hmac([u32; 8], [u32; 8]);
impl Hmac {
    fn new(key: &[u8]) -> Self {
        let mut block = [0u8; 64];
        if key.len() > 64 {
            block[..32].copy_from_slice(&sha256(key));
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let keyed = |with: u8| {
            let mut state = START;
            compress(&mut state, &block.map(|b| b ^ with));
            state
        };
        Hmac(keyed(0x36), keyed(0x5c))
    }
    fn of(&self, data: &[u8]) -> Hash {
        finish(self.1, 64, &finish(self.0, 64, data))
    }
}
pub(crate) fn hmac(key: &[u8], data: &[u8]) -> Hash {
    Hmac::new(key).of(data)
}
fn pbkdf2(password: &[u8], salt: &[u8], rounds: u32) -> Hash {
    let key = Hmac::new(password);
    let mut last = key.of(&[salt, &1u32.to_be_bytes()].concat());
    let mut out = last;
    for _ in 1..rounds {
        last = key.of(&last);
        out.iter_mut().zip(last).for_each(|(o, l)| *o ^= l);
    }
    out
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        _ = write!(s, "{b:02x}");
        s
    })
}
/// Takes the same time wherever the difference is.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && std::hint::black_box(a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b))) == 0
}
pub(crate) fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0; N];
    let status = unsafe { libc::getentropy(out.as_mut_ptr() as *mut _, N) };
    if status == 0 { Ok(out) } else { Err("the system has no random numbers".into()) }
}
/// What OWASP recommends for PBKDF2 with SHA-256.
const ROUNDS: u32 = 600_000;
/// `pbkdf2-sha256$rounds$salt$hash`: what is needed to check it later.
pub(crate) fn hash_password(password: &str) -> Result<String, String> {
    let salt = hex(&random::<16>()?);
    Ok(format!("pbkdf2-sha256${ROUNDS}${salt}${}", hex(&pbkdf2(password.as_bytes(), salt.as_bytes(), ROUNDS))))
}
pub(crate) fn check_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    let ["pbkdf2-sha256", rounds, salt, hash] = parts[..] else { return false };
    let Some(rounds) = rounds.parse().ok().filter(|r| (1..=10_000_000).contains(r)) else { return false };
    same(&hex(&pbkdf2(password.as_bytes(), salt.as_bytes(), rounds)), hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// From FIPS 180-4, RFC 4231 and RFC 7914.
    #[test]
    fn published_examples() {
        assert_eq!(K[..2], [0x428a2f98, 0x71374491]);
        assert_eq!(K[63], 0xc67178f2);
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&hmac(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        let start = "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc";
        assert_eq!(hex(&pbkdf2(b"passwd", b"salt", 1)), start);
    }
}
