//! Minimal zlib (RFC 1950) inflater, std only.
//!
//! Used to unpack `wardrobe_*.rnpz` shards. Every error path returns `None`;
//! bad input must never panic.

/// Inflate a zlib wrapper around a raw deflate stream. `None` if the header,
/// the deflate blocks, or the Adler-32 check fail.
pub fn zlib_inflate(src: &[u8]) -> Option<Vec<u8>> {
    if src.len() < 6 {
        return None;
    }
    let cmf = src[0];
    let flg = src[1];
    if cmf & 0x0F != 8 {
        return None; // only deflate
    }
    if (cmf as u16 * 256 + flg as u16) % 31 != 0 {
        return None;
    }
    if flg & 0x20 != 0 {
        return None; // preset dictionary not used
    }
    let body = src.get(2..src.len() - 4)?;
    let expect = u32::from_be_bytes(src[src.len() - 4..].try_into().ok()?);
    let out = inflate_raw(body)?;
    if adler32(&out) != expect {
        return None;
    }
    Some(out)
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

struct Bits<'a> {
    src: &'a [u8],
    pos: usize, // bit offset
}

impl<'a> Bits<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self { src, pos: 0 }
    }
    fn get(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if n > 32 {
            return None;
        }
        let mut v = 0u32;
        for i in 0..n {
            let p = self.pos;
            let byte = *self.src.get(p / 8)?;
            let bit = (byte >> (p % 8)) & 1;
            v |= (bit as u32) << i;
            self.pos += 1;
        }
        Some(v)
    }
    fn align_byte(&mut self) {
        let rem = self.pos % 8;
        if rem != 0 {
            self.pos += 8 - rem;
        }
    }
}

/// Huffman tree: 15-bit max codes, decoded one bit at a time.
struct Huff {
    /// For each symbol, (code, bitlen). Code is packed LSB-first as read.
    counts: [u16; 16],
    /// symbols in canonical order, indexed by the first-code tables
    first: [u16; 16],
    nums: [u16; 16],
    syms: Vec<u16>,
}

impl Huff {
    fn new(lengths: &[u8]) -> Option<Self> {
        if lengths.len() > 288 {
            return None;
        }
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return None;
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        if counts.iter().skip(1).all(|&c| c == 0) {
            return None;
        }
        let mut first = [0u16; 16];
        let mut nums = [0u16; 16];
        let mut code = 0u16;
        for bits in 1..=15 {
            code = code.wrapping_add(counts[bits - 1]) << 1;
            first[bits] = code;
            nums[bits] = 0;
        }
        let mut next = [0u16; 16];
        let mut pos = [0usize; 16];
        let mut off = 0usize;
        for bits in 1..=15 {
            pos[bits] = off;
            off += counts[bits] as usize;
            next[bits] = 0;
        }
        let mut syms = vec![0u16; off];
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let b = l as usize;
            let i = pos[b] + next[b] as usize;
            if i >= syms.len() {
                return None;
            }
            syms[i] = sym as u16;
            next[b] += 1;
        }
        Some(Self {
            counts,
            first,
            nums: pos.map(|p| p as u16),
            syms,
        })
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Option<u16> {
        let mut code = 0u16;
        for nbits in 1..=15 {
            let b = bits.get(1)? as u16;
            code = (code << 1) | b;
            let count = self.counts[nbits];
            if count == 0 {
                continue;
            }
            let first = self.first[nbits];
            if code >= first && (code as u32) < first as u32 + count as u32 {
                let idx = self.nums[nbits] as usize + (code - first) as usize;
                return self.syms.get(idx).copied();
            }
        }
        None
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODELEN_ORDER: [u8; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn inflate_raw(src: &[u8]) -> Option<Vec<u8>> {
    let mut bits = Bits::new(src);
    let mut out = Vec::new();
    loop {
        let last = bits.get(1)?;
        let btype = bits.get(2)?;
        match btype {
            0 => stored_block(&mut bits, &mut out)?,
            1 => {
                let lit = fixed_lit()?;
                let dist = fixed_dist()?;
                decode_codes(&mut bits, &mut out, &lit, &dist)?;
            }
            2 => {
                let (lit, dist) = dynamic_tables(&mut bits)?;
                decode_codes(&mut bits, &mut out, &lit, &dist)?;
            }
            _ => return None,
        }
        if last == 1 {
            break;
        }
    }
    Some(out)
}

fn stored_block(bits: &mut Bits<'_>, out: &mut Vec<u8>) -> Option<()> {
    bits.align_byte();
    let len = bits.get(16)? as usize;
    let nlen = bits.get(16)? as usize;
    if len ^ 0xFFFF != nlen {
        return None;
    }
    let start = bits.pos / 8;
    let slice = bits.src.get(start..start + len)?;
    out.extend_from_slice(slice);
    bits.pos = (start + len) * 8;
    Some(())
}

fn fixed_lit() -> Option<Huff> {
    let mut len = [0u8; 288];
    for i in 0..144 {
        len[i] = 8;
    }
    for i in 144..256 {
        len[i] = 9;
    }
    for i in 256..280 {
        len[i] = 7;
    }
    for i in 280..288 {
        len[i] = 8;
    }
    Huff::new(&len)
}

fn fixed_dist() -> Option<Huff> {
    Huff::new(&[5u8; 32])
}

fn dynamic_tables(bits: &mut Bits<'_>) -> Option<(Huff, Huff)> {
    let nlit = bits.get(5)? as usize + 257;
    let ndist = bits.get(5)? as usize + 1;
    let nclen = bits.get(4)? as usize + 4;
    if nlit > 286 || ndist > 32 || nclen > 19 {
        return None;
    }
    let mut clen = [0u8; 19];
    for i in 0..nclen {
        clen[CODELEN_ORDER[i] as usize] = bits.get(3)? as u8;
    }
    let clen_h = Huff::new(&clen)?;
    let mut lens = vec![0u8; nlit + ndist];
    let mut i = 0;
    while i < lens.len() {
        let s = clen_h.decode(bits)? as usize;
        match s {
            0..=15 => {
                lens[i] = s as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return None;
                }
                let n = bits.get(2)? as usize + 3;
                let v = lens[i - 1];
                if i + n > lens.len() {
                    return None;
                }
                for _ in 0..n {
                    lens[i] = v;
                    i += 1;
                }
            }
            17 => {
                let n = bits.get(3)? as usize + 3;
                if i + n > lens.len() {
                    return None;
                }
                i += n;
            }
            18 => {
                let n = bits.get(7)? as usize + 11;
                if i + n > lens.len() {
                    return None;
                }
                i += n;
            }
            _ => return None,
        }
    }
    let lit = Huff::new(&lens[..nlit])?;
    let dist = Huff::new(&lens[nlit..])?;
    Some((lit, dist))
}

fn decode_codes(bits: &mut Bits<'_>, out: &mut Vec<u8>, lit: &Huff, dist: &Huff) -> Option<()> {
    loop {
        let s = lit.decode(bits)? as usize;
        match s {
            0..=255 => out.push(s as u8),
            256 => return Some(()),
            257..=285 => {
                let li = s - 257;
                let extra = LEN_EXTRA.get(li).copied()?;
                let len = LEN_BASE[li] as usize + bits.get(extra as u32)? as usize;
                let d = dist.decode(bits)? as usize;
                let de = DIST_EXTRA.get(d).copied()?;
                let dist = DIST_BASE.get(d).copied()? as usize + bits.get(de as u32)? as usize;
                if dist == 0 || dist > out.len() {
                    return None;
                }
                for _ in 0..len {
                    let b = out[out.len() - dist];
                    out.push(b);
                }
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflates_python_zlib_empty_and_short() {
        // zlib.compress(b'', 9)
        let empty: &[u8] = &[0x78, 0xda, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
        assert_eq!(zlib_inflate(empty).as_deref(), Some(&b""[..]));
        // zlib.compress(b'hello', 9) and (b'abc' * 40)
        let hello = [
            0x78, 0xda, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00, 0x06, 0x2c, 0x02, 0x15,
        ];
        assert_eq!(zlib_inflate(&hello).as_deref(), Some(&b"hello"[..]));
    }

    #[test]
    fn rejects_truncated_and_corrupt() {
        assert!(zlib_inflate(b"").is_none());
        assert!(zlib_inflate(&[0x78, 0xda, 0x03]).is_none());
        let mut hello = vec![
            0x78, 0xda, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00, 0x06, 0x2c, 0x02, 0x15,
        ];
        *hello.last_mut().unwrap() ^= 0xff;
        assert!(zlib_inflate(&hello).is_none());
    }

    #[test]
    fn inflates_stored_and_repetitive() {
        let stored: &[u8] = &[
            0x78, 0x01, 0x01, 0x08, 0x00, 0xf7, 0xff, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47,
            0x48, 0x09, 0x80, 0x02, 0x25,
        ];
        assert_eq!(zlib_inflate(stored).as_deref(), Some(&b"ABCDEFGH"[..]));
        let rep: &[u8] = &[
            0x78, 0xda, 0xab, 0xa8, 0xac, 0xaa, 0x18, 0x45, 0xa3, 0x88, 0xda, 0x08, 0x00, 0xf8,
            0x28, 0x1b, 0xa8,
        ];
        let got = zlib_inflate(rep).expect("rep");
        assert_eq!(got, b"xyz".repeat(200));
    }
}
