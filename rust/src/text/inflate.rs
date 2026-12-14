//! Minimal gzip reader (RFC 1952 container + RFC 1951 inflate, after zlib's `puff.c`), so that
//! `fastq_to_fasta_python` can read `fastqsanger.gz` inputs without an extra crate dependency.
//! Semantics follow Python's `gzip` module: multi-member files are concatenated, zero padding
//! after a member is skipped, CRC32 and ISIZE are verified, anything else is an error.
use anyhow::{bail, Result};

pub fn is_gzip(data: &[u8]) -> bool {
    data.len() >= 2 && data[0] == 0x1f && data[1] == 0x8b
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    cnt: u32,
}

impl Bits<'_> {
    fn bits(&mut self, n: u32) -> Result<u32> {
        while self.cnt < n {
            let Some(&b) = self.data.get(self.pos) else {
                bail!("gzip: unexpected end of compressed data")
            };
            self.buf |= (b as u64) << self.cnt;
            self.pos += 1;
            self.cnt += 8;
        }
        let v = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.cnt -= n;
        Ok(v)
    }
}

const MAXBITS: usize = 15;

struct Huffman {
    count: [u16; MAXBITS + 1],
    symbol: Vec<u16>,
}

/// Build a canonical Huffman decoder; returns (table, left) as puff's `construct`.
fn construct(lengths: &[u8]) -> (Huffman, i32) {
    let mut h = Huffman {
        count: [0; MAXBITS + 1],
        symbol: vec![0; lengths.len()],
    };
    for &l in lengths {
        h.count[l as usize] += 1;
    }
    if h.count[0] as usize == lengths.len() {
        return (h, 0);
    }
    let mut left: i32 = 1;
    for len in 1..=MAXBITS {
        left <<= 1;
        left -= h.count[len] as i32;
        if left < 0 {
            return (h, left);
        }
    }
    let mut offs = [0u16; MAXBITS + 1];
    for len in 1..MAXBITS {
        offs[len + 1] = offs[len] + h.count[len];
    }
    for (sym, &l) in lengths.iter().enumerate() {
        if l != 0 {
            h.symbol[offs[l as usize] as usize] = sym as u16;
            offs[l as usize] += 1;
        }
    }
    (h, left)
}

fn decode(s: &mut Bits, h: &Huffman) -> Result<u16> {
    let (mut code, mut first, mut index): (i32, i32, i32) = (0, 0, 0);
    for len in 1..=MAXBITS {
        code |= s.bits(1)? as i32;
        let count = h.count[len] as i32;
        if code - count < first {
            return Ok(h.symbol[(index + (code - first)) as usize]);
        }
        index += count;
        first += count;
        first <<= 1;
        code <<= 1;
    }
    bail!("gzip: invalid Huffman code")
}

const LBASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn codes(s: &mut Bits, out: &mut Vec<u8>, lencode: &Huffman, distcode: &Huffman) -> Result<()> {
    loop {
        let sym = decode(s, lencode)? as usize;
        if sym < 256 {
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let sym = sym - 257;
            if sym >= 29 {
                bail!("gzip: invalid length symbol");
            }
            let len = LBASE[sym] as usize + s.bits(LEXT[sym])? as usize;
            let ds = decode(s, distcode)? as usize;
            if ds >= 30 {
                bail!("gzip: invalid distance symbol");
            }
            let dist = DBASE[ds] as usize + s.bits(DEXT[ds])? as usize;
            if dist > out.len() {
                bail!("gzip: distance too far back");
            }
            let start = out.len() - dist;
            for k in 0..len {
                let b = out[start + k];
                out.push(b);
            }
        }
    }
}

/// Inflate one raw deflate stream starting at `data[0]`; returns bytes consumed.
fn inflate(data: &[u8], out: &mut Vec<u8>) -> Result<usize> {
    let mut s = Bits {
        data,
        pos: 0,
        buf: 0,
        cnt: 0,
    };
    loop {
        let last = s.bits(1)?;
        let typ = s.bits(2)?;
        match typ {
            0 => {
                s.buf = 0;
                s.cnt = 0;
                if s.pos + 4 > data.len() {
                    bail!("gzip: truncated stored block");
                }
                let len = data[s.pos] as usize | (data[s.pos + 1] as usize) << 8;
                let nlen = data[s.pos + 2] as usize | (data[s.pos + 3] as usize) << 8;
                if len != (!nlen & 0xffff) {
                    bail!("gzip: stored block length mismatch");
                }
                s.pos += 4;
                if s.pos + len > data.len() {
                    bail!("gzip: truncated stored block");
                }
                out.extend_from_slice(&data[s.pos..s.pos + len]);
                s.pos += len;
            }
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let (lencode, _) = construct(&l);
                let (distcode, _) = construct(&[5u8; 30]);
                codes(&mut s, out, &lencode, &distcode)?;
            }
            2 => {
                let nlen = s.bits(5)? as usize + 257;
                let ndist = s.bits(5)? as usize + 1;
                let ncode = s.bits(4)? as usize + 4;
                if nlen > 286 || ndist > 30 {
                    bail!("gzip: bad dynamic block counts");
                }
                const ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut lengths = [0u8; 320];
                for &o in ORDER.iter().take(ncode) {
                    lengths[o] = s.bits(3)? as u8;
                }
                let (lc, err) = construct(&lengths[..19]);
                if err != 0 {
                    bail!("gzip: incomplete code length code");
                }
                let mut index = 0;
                while index < nlen + ndist {
                    let sym = decode(&mut s, &lc)?;
                    if sym < 16 {
                        lengths[index] = sym as u8;
                        index += 1;
                    } else {
                        let (rep, val) = match sym {
                            16 => {
                                if index == 0 {
                                    bail!("gzip: repeat with no first length");
                                }
                                (3 + s.bits(2)? as usize, lengths[index - 1])
                            }
                            17 => (3 + s.bits(3)? as usize, 0),
                            _ => (11 + s.bits(7)? as usize, 0),
                        };
                        if index + rep > nlen + ndist {
                            bail!("gzip: too many lengths");
                        }
                        lengths[index..index + rep].fill(val);
                        index += rep;
                    }
                }
                if lengths[256] == 0 {
                    bail!("gzip: no end-of-block code");
                }
                let (lencode, err) = construct(&lengths[..nlen]);
                if err != 0 && (err < 0 || nlen != (lencode.count[0] + lencode.count[1]) as usize) {
                    bail!("gzip: bad literal/length code");
                }
                let (distcode, err) = construct(&lengths[nlen..nlen + ndist]);
                if err != 0
                    && (err < 0 || ndist != (distcode.count[0] + distcode.count[1]) as usize)
                {
                    bail!("gzip: bad distance code");
                }
                codes(&mut s, out, &lencode, &distcode)?;
            }
            _ => bail!("gzip: invalid block type"),
        }
        if last == 1 {
            return Ok(s.pos);
        }
    }
}

/// Decompress a (possibly multi-member) gzip file.
pub fn gunzip(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0;
    let mut first = true;
    loop {
        if !first {
            while pos < data.len() && data[pos] == 0 {
                pos += 1;
            }
            if pos >= data.len() {
                break;
            }
        }
        first = false;
        let d = &data[pos..];
        if d.len() < 10 || d[0] != 0x1f || d[1] != 0x8b {
            bail!("gzip: Not a gzipped file");
        }
        if d[2] != 8 {
            bail!("gzip: Unknown compression method");
        }
        let flags = d[3];
        let mut p = 10;
        if flags & 4 != 0 {
            if p + 2 > d.len() {
                bail!("gzip: truncated header");
            }
            p += 2 + (d[p] as usize | (d[p + 1] as usize) << 8);
        }
        for bit in [8u8, 16u8] {
            if flags & bit != 0 {
                while p < d.len() && d[p] != 0 {
                    p += 1;
                }
                p += 1;
            }
        }
        if flags & 2 != 0 {
            p += 2;
        }
        if p > d.len() {
            bail!("gzip: truncated header");
        }
        let start = out.len();
        let used = inflate(&d[p..], &mut out)?;
        p += used;
        if p + 8 > d.len() {
            bail!("gzip: Compressed file ended before the end-of-stream marker was reached");
        }
        let crc = u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]);
        let isize = u32::from_le_bytes([d[p + 4], d[p + 5], d[p + 6], d[p + 7]]);
        if crc != crc32(&out[start..]) {
            bail!("gzip: CRC check failed");
        }
        if isize != ((out.len() - start) as u64 & 0xffff_ffff) as u32 {
            bail!("gzip: Incorrect length of data produced");
        }
        pos += p + 8;
        if pos >= data.len() {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_fixed_blocks() {
        // gzip of b"hello\n" produced by `printf 'hello\n' | gzip -n` (fixed Huffman block).
        let gz: [u8; 26] = [
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xcb, 0x48, 0xcd, 0xc9,
            0xc9, 0xe7, 0x02, 0x00, 0x20, 0x30, 0x3a, 0x36, 0x06, 0x00, 0x00, 0x00,
        ];
        assert_eq!(gunzip(&gz).unwrap(), b"hello\n".to_vec());
        // two members concatenated
        let mut two = gz.to_vec();
        two.extend_from_slice(&gz);
        assert_eq!(gunzip(&two).unwrap(), b"hello\nhello\n".to_vec());
        // stored block: header + [01 len nlen data] + trailer
        let data = b"abc";
        let mut st = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 0x01, 3, 0, 0xfc, 0xff];
        st.extend_from_slice(data);
        st.extend_from_slice(&crc32(data).to_le_bytes());
        st.extend_from_slice(&3u32.to_le_bytes());
        assert_eq!(gunzip(&st).unwrap(), b"abc".to_vec());
        assert!(gunzip(b"not gzip").is_err());
    }
}
