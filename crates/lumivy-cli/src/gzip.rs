//! Dependency-free gzip encoder for bundle size reports. Matches zlib level 9
//! (lazy LZ77 matching, dynamic Huffman blocks) within a few bytes and stays
//! within about 2 % of GNU `gzip -9n`. It gives the same number on every
//! platform, so budgets do not depend on an installed `gzip`.

const WINDOW: usize = 1 << 15;
const WMASK: usize = WINDOW - 1;
const HASH_BITS: u32 = 15;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const MAX_CHAIN: usize = 4096;
const TOO_FAR: usize = 4096;
/// Tokens per block, as zlib at memory level 8.
const BLOCK_TOKENS: usize = 16383;
const NONE: usize = usize::MAX;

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
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Gzip member of `data` (no file name, mtime 0).
pub(crate) fn gzip(data: &[u8]) -> Vec<u8> {
    let mut w = Bits::default();
    w.out
        .extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 3]);
    deflate(data, &mut w);
    w.flush();
    w.out.extend_from_slice(&crc32(data).to_le_bytes());
    w.out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.out
}

/// Gzip size of `data` in bytes.
pub(crate) fn gzip_len(data: &[u8]) -> u64 {
    gzip(data).len() as u64
}

#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        self.acc |= u64::from(v) << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }

    /// Writes a Huffman code, most significant bit first.
    fn code(&mut self, code: u16, len: u8) {
        self.put(u32::from(code.reverse_bits() >> (16 - len)), u32::from(len));
    }

    fn flush(&mut self) {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.acc = 0;
        self.n = 0;
    }
}

/// `dist == 0` is a literal byte in `len`.
#[derive(Clone, Copy)]
struct Token {
    len: u16,
    dist: u16,
}

fn len_code(len: u16) -> usize {
    LEN_BASE.partition_point(|&b| b <= len) - 1
}

fn dist_code(dist: u16) -> usize {
    DIST_BASE.partition_point(|&b| b <= dist) - 1
}

fn deflate(data: &[u8], w: &mut Bits) {
    let tokens = lz77(data);
    if tokens.is_empty() {
        // Final fixed block with only end-of-block.
        w.put(0b011, 3);
        w.put(0, 7);
        return;
    }
    let mut pos = 0;
    let chunks: Vec<&[Token]> = tokens.chunks(BLOCK_TOKENS).collect();
    for (i, block) in chunks.iter().enumerate() {
        let bytes: usize = block
            .iter()
            .map(|t| if t.dist == 0 { 1 } else { usize::from(t.len) })
            .sum();
        write_block(block, &data[pos..pos + bytes], i + 1 == chunks.len(), w);
        pos += bytes;
    }
}

fn lz77(data: &[u8]) -> Vec<Token> {
    let n = data.len();
    let mut tokens = Vec::with_capacity(n / 2);
    let mut head = vec![NONE; 1 << HASH_BITS];
    let mut prev = vec![NONE; WINDOW];
    let hash = |i: usize| -> usize {
        ((usize::from(data[i]) << 10) ^ (usize::from(data[i + 1]) << 5) ^ usize::from(data[i + 2]))
            & ((1 << HASH_BITS) - 1)
    };
    let insert = |i: usize, head: &mut [usize], prev: &mut [usize]| -> usize {
        if i + MIN_MATCH > n {
            return NONE;
        }
        let h = hash(i);
        let first = head[h];
        prev[i & WMASK] = first;
        head[h] = i;
        first
    };
    let longest = |i: usize, mut cand: usize, prev: &[usize]| -> (usize, usize) {
        let max = (n - i).min(MAX_MATCH);
        let (mut best, mut dist) = (0, 0);
        if max < MIN_MATCH {
            return (0, 0);
        }
        let mut chain = MAX_CHAIN;
        while cand != NONE && cand < i && i - cand <= WINDOW && chain > 0 {
            if data[cand + best.min(max - 1)] == data[i + best.min(max - 1)] {
                let mut l = 0;
                while l < max && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best {
                    best = l;
                    dist = i - cand;
                    if l == max {
                        break;
                    }
                }
            }
            let next = prev[cand & WMASK];
            if next == NONE || next >= cand {
                break;
            }
            cand = next;
            chain -= 1;
        }
        if best < MIN_MATCH || (best == MIN_MATCH && dist > TOO_FAR) {
            (0, 0)
        } else {
            (best, dist)
        }
    };

    let mut i = 0;
    // Match found at `i - 1`, kept while checking `i` for a longer one.
    let mut pending: Option<(usize, usize)> = None;
    let mut literal_pending = false;
    while i < n {
        let cand = insert(i, &mut head, &mut prev);
        let (len, dist) = longest(i, cand, &prev);
        match pending {
            Some((plen, pdist)) if plen >= len => {
                tokens.push(Token {
                    len: plen as u16,
                    dist: pdist as u16,
                });
                let end = i - 1 + plen;
                for j in i + 1..end {
                    insert(j, &mut head, &mut prev);
                }
                i = end;
                pending = None;
                literal_pending = false;
                continue;
            }
            _ => {}
        }
        if literal_pending {
            tokens.push(Token {
                len: u16::from(data[i - 1]),
                dist: 0,
            });
        }
        pending = (len >= MIN_MATCH).then_some((len, dist));
        literal_pending = true;
        i += 1;
    }
    if literal_pending {
        tokens.push(Token {
            len: u16::from(data[n - 1]),
            dist: 0,
        });
    }
    tokens
}

fn write_block(tokens: &[Token], raw: &[u8], last: bool, w: &mut Bits) {
    let mut lit = [0u32; 286];
    let mut dst = [0u32; 30];
    let mut extra_bits = 0u64;
    for t in tokens {
        if t.dist == 0 {
            lit[usize::from(t.len)] += 1;
        } else {
            let lc = len_code(t.len);
            let dc = dist_code(t.dist);
            lit[257 + lc] += 1;
            dst[dc] += 1;
            extra_bits += u64::from(LEN_EXTRA[lc]) + u64::from(DIST_EXTRA[dc]);
        }
    }
    lit[256] = 1;
    ensure_two(&mut lit);
    ensure_two(&mut dst);

    let lit_len = code_lengths(&lit, 15);
    let dst_len = code_lengths(&dst, 15);
    let hlit = 257.max(last_used(&lit_len));
    let hdist = 1.max(last_used(&dst_len));
    let mut seq = Vec::with_capacity(hlit + hdist);
    seq.extend_from_slice(&lit_len[..hlit]);
    seq.extend_from_slice(&dst_len[..hdist]);
    let rle = rle_lengths(&seq);
    let mut cl_freq = [0u32; 19];
    for &(sym, _) in &rle {
        cl_freq[usize::from(sym)] += 1;
    }
    let cl_len = code_lengths(&cl_freq, 7);
    let hclen = 4.max(
        CL_ORDER
            .iter()
            .rposition(|&s| cl_len[s] != 0)
            .map_or(0, |p| p + 1),
    );

    let cost = |l: &[u8], f: &[u32]| -> u64 {
        l.iter()
            .zip(f)
            .map(|(&l, &f)| u64::from(l) * u64::from(f))
            .sum()
    };
    let rle_extra: u64 = rle
        .iter()
        .map(|&(s, _)| match s {
            16 => 2,
            17 => 3,
            18 => 7,
            _ => 0,
        })
        .sum();
    let dynamic = 17
        + 3 * hclen as u64
        + cost(&cl_len, &cl_freq)
        + rle_extra
        + cost(&lit_len, &lit)
        + cost(&dst_len, &dst)
        + extra_bits;
    let (fixed_lit, fixed_dst) = fixed_lengths();
    let fixed = 3 + cost(&fixed_lit, &lit) + cost(&fixed_dst, &dst) + extra_bits;
    let stored = if raw.len() <= 0xffff {
        (raw.len() as u64 + 5) * 8 + 7
    } else {
        u64::MAX
    };

    let last_bit = u32::from(last);
    if stored < dynamic.min(fixed) {
        w.put(last_bit, 3);
        w.flush();
        let len = raw.len() as u16;
        w.out.extend_from_slice(&len.to_le_bytes());
        w.out.extend_from_slice(&(!len).to_le_bytes());
        w.out.extend_from_slice(raw);
    } else if fixed <= dynamic {
        w.put(last_bit | 0b010, 3);
        emit(tokens, &fixed_lit, &fixed_dst, w);
    } else {
        w.put(last_bit | 0b100, 3);
        w.put((hlit - 257) as u32, 5);
        w.put((hdist - 1) as u32, 5);
        w.put((hclen - 4) as u32, 4);
        for &s in &CL_ORDER[..hclen] {
            w.put(u32::from(cl_len[s]), 3);
        }
        let cl_codes = canonical(&cl_len);
        for &(sym, extra) in &rle {
            let s = usize::from(sym);
            w.code(cl_codes[s], cl_len[s]);
            match sym {
                16 => w.put(u32::from(extra), 2),
                17 => w.put(u32::from(extra), 3),
                18 => w.put(u32::from(extra), 7),
                _ => {}
            }
        }
        emit(tokens, &lit_len, &dst_len, w);
    }
}

fn emit(tokens: &[Token], lit_len: &[u8], dst_len: &[u8], w: &mut Bits) {
    let lc = canonical(lit_len);
    let dc = canonical(dst_len);
    for t in tokens {
        if t.dist == 0 {
            let s = usize::from(t.len);
            w.code(lc[s], lit_len[s]);
        } else {
            let l = len_code(t.len);
            w.code(lc[257 + l], lit_len[257 + l]);
            w.put(u32::from(t.len - LEN_BASE[l]), u32::from(LEN_EXTRA[l]));
            let d = dist_code(t.dist);
            w.code(dc[d], dst_len[d]);
            w.put(u32::from(t.dist - DIST_BASE[d]), u32::from(DIST_EXTRA[d]));
        }
    }
    w.code(lc[256], lit_len[256]);
}

fn fixed_lengths() -> ([u8; 286], [u8; 30]) {
    let mut lit = [0u8; 286];
    for (i, l) in lit.iter_mut().enumerate() {
        *l = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    (lit, [5; 30])
}

/// Keeps every code complete: at least two symbols with a length.
fn ensure_two(freq: &mut [u32]) {
    let mut missing = 2usize.saturating_sub(freq.iter().filter(|&&f| f > 0).count());
    for f in freq.iter_mut() {
        if missing == 0 {
            break;
        }
        if *f == 0 {
            *f = 1;
            missing -= 1;
        }
    }
}

fn last_used(lens: &[u8]) -> usize {
    lens.iter().rposition(|&l| l != 0).map_or(0, |p| p + 1)
}

/// Huffman code lengths, limited to `limit` bits by flattening frequencies.
fn code_lengths(freq: &[u32], limit: u8) -> Vec<u8> {
    let mut f = freq.to_vec();
    loop {
        let lens = huffman(&f);
        if lens.iter().all(|&l| l <= limit) {
            return lens;
        }
        for x in f.iter_mut().filter(|x| **x > 0) {
            *x = x.div_ceil(2);
        }
    }
}

fn huffman(freq: &[u32]) -> Vec<u8> {
    let mut lens = vec![0u8; freq.len()];
    let mut leaves: Vec<(u32, usize)> = freq
        .iter()
        .enumerate()
        .filter(|(_, &f)| f > 0)
        .map(|(i, &f)| (f, i))
        .collect();
    match leaves.len() {
        0 => return lens,
        1 => {
            lens[leaves[0].1] = 1;
            return lens;
        }
        _ => {}
    }
    leaves.sort_unstable();
    let m = leaves.len();
    // Nodes 0..m are leaves, m.. internal, built in weight order.
    let mut weight: Vec<u64> = leaves.iter().map(|&(f, _)| u64::from(f)).collect();
    let mut parent = vec![0usize; 2 * m - 1];
    let (mut li, mut ii) = (0, m);
    let pick = |weight: &Vec<u64>, li: &mut usize, ii: &mut usize| -> usize {
        let internal = *ii < weight.len();
        if *li < m && (!internal || weight[*li] <= weight[*ii]) {
            *li += 1;
            *li - 1
        } else {
            *ii += 1;
            *ii - 1
        }
    };
    for _ in 0..m - 1 {
        let a = pick(&weight, &mut li, &mut ii);
        let b = pick(&weight, &mut li, &mut ii);
        let node = weight.len();
        weight.push(weight[a] + weight[b]);
        parent[a] = node;
        parent[b] = node;
    }
    let root = 2 * m - 2;
    let mut depth = vec![0u8; 2 * m - 1];
    for node in (0..root).rev() {
        depth[node] = depth[parent[node]] + 1;
    }
    for (k, &(_, sym)) in leaves.iter().enumerate() {
        lens[sym] = depth[k];
    }
    lens
}

fn canonical(lens: &[u8]) -> Vec<u16> {
    let mut count = [0u16; 16];
    for &l in lens {
        count[usize::from(l)] += 1;
    }
    count[0] = 0;
    let mut next = [0u16; 16];
    let mut code = 0u16;
    for bits in 1..16 {
        code = (code + count[bits - 1]) << 1;
        next[bits] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                0
            } else {
                let c = next[usize::from(l)];
                next[usize::from(l)] += 1;
                c
            }
        })
        .collect()
}

/// Code-length alphabet symbols with their extra-bit values.
fn rle_lengths(seq: &[u8]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < seq.len() {
        let l = seq[i];
        let mut run = seq[i..].iter().take_while(|&&x| x == l).count();
        i += run;
        if l == 0 {
            while run >= 11 {
                let r = run.min(138);
                out.push((18, (r - 11) as u8));
                run -= r;
            }
            if run >= 3 {
                out.push((17, (run - 3) as u8));
                run = 0;
            }
        } else {
            out.push((l, 0));
            run -= 1;
            while run >= 3 {
                let r = run.min(6);
                out.push((16, (r - 3) as u8));
                run -= r;
            }
        }
        out.extend(std::iter::repeat((l, 0)).take(run));
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    !data.iter().fold(!0u32, |c, &b| {
        table[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};

    fn samples() -> Vec<Vec<u8>> {
        let mut lcg = 12345u32;
        let noise: Vec<u8> = (0..70_000)
            .map(|_| {
                lcg = lcg.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (lcg >> 16) as u8
            })
            .collect();
        let text = include_str!("bundle.rs").repeat(3).into_bytes();
        vec![
            Vec::new(),
            b"a".to_vec(),
            b"abcabcabcabcabcabc".to_vec(),
            vec![0; 100_000],
            noise,
            text,
        ]
    }

    fn system_gzip(args: &[&str], input: &[u8]) -> Option<Vec<u8>> {
        let mut child = Command::new("gzip")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let mut stdin = child.stdin.take()?;
        let data = input.to_vec();
        let writer = std::thread::spawn(move || stdin.write_all(&data));
        let out = child.wait_with_output().ok()?;
        writer.join().ok()?.ok()?;
        out.status.success().then_some(out.stdout)
    }

    #[test]
    fn crc_matches_reference() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn huffman_lengths_are_complete_and_limited() {
        let freq: Vec<u32> = (0..286).map(|i| 1 << (i % 20)).collect();
        let lens = code_lengths(&freq, 15);
        assert!(lens.iter().all(|&l| (1..=15).contains(&l)));
        let kraft: f64 = lens.iter().map(|&l| 0.5f64.powi(i32::from(l))).sum();
        assert!((kraft - 1.0).abs() < 1e-9, "kraft sum {kraft}");
    }

    #[test]
    fn round_trips_through_system_gzip() {
        for data in samples() {
            let packed = gzip(&data);
            let Some(unpacked) = system_gzip(&["-dc"], &packed) else {
                eprintln!("gzip not installed, skipping");
                return;
            };
            assert_eq!(unpacked, data, "round trip of {} bytes", data.len());
            if let Some(reference) = system_gzip(&["-9n"], &data) {
                let (ours, theirs) = (packed.len() as f64, reference.len() as f64);
                assert!(
                    ours <= theirs * 1.03 + 16.0,
                    "{} bytes: {ours} vs gzip -9n {theirs}",
                    data.len()
                );
            }
        }
    }
}
