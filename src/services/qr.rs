// SPDX-License-Identifier: AGPL-3.0-or-later
//! QR codes, as ISO 18004 describes them: any bytes, with error correction level M, up to version 10.

/// For each version from 1: error correction bytes per block, then how many blocks of how many data bytes.
const BLOCKS: [(usize, &[(usize, usize)]); 10] = [
    (10, &[(1, 16)]),
    (16, &[(1, 28)]),
    (26, &[(1, 44)]),
    (18, &[(2, 32)]),
    (24, &[(2, 43)]),
    (16, &[(4, 27)]),
    (18, &[(4, 31)]),
    (22, &[(2, 38), (2, 39)]),
    (22, &[(3, 36), (2, 37)]),
    (26, &[(4, 43), (1, 44)]),
];
/// Where the small squares are, in both directions.
const MARKS: [&[usize]; 10] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];

/// A square of dark and light.
pub struct Code {
    pub size: usize,
    dark: Vec<bool>,
    /// What isn't data and must not be masked.
    fixed: Vec<bool>,
}

/// Multiplies in the field that the error correction counts in.
fn times(a: u8, b: u8) -> u8 {
    let (mut a, mut r) = (a as u16, 0u16);
    for i in 0..8 {
        if b >> i & 1 == 1 {
            r ^= a;
        }
        a <<= 1;
        if a & 0x100 != 0 {
            a ^= 0x11d;
        }
    }
    r as u8
}
/// The error correction for one block.
fn correction(data: &[u8], n: usize) -> Vec<u8> {
    // The product of (x - 2^i), without its first 1.
    let mut by = vec![0u8; n];
    by[n - 1] = 1;
    let mut root = 1;
    for _ in 0..n {
        for j in 0..n {
            by[j] = times(by[j], root);
            if j + 1 < n {
                by[j] ^= by[j + 1];
            }
        }
        root = times(root, 2);
    }
    let mut rest = vec![0u8; n];
    for d in data {
        let f = d ^ rest.remove(0);
        rest.push(0);
        for (r, b) in rest.iter_mut().zip(&by) {
            *r ^= times(*b, f);
        }
    }
    rest
}

/// None when it is too long.
pub fn encode(text: &[u8]) -> Option<Code> {
    let room = |v: usize| -> usize { BLOCKS[v - 1].1.iter().map(|(n, d)| n * d).sum() };
    let long = |v: usize| if v < 10 { 8 } else { 16 };
    let version = (1..=10).find(|v| 4 + long(*v) + 8 * text.len() <= 8 * room(*v))?;

    let mut bits: Vec<bool> = vec![];
    let mut put = |v: usize, n: usize| bits.extend((0..n).rev().map(|i| v >> i & 1 == 1));
    put(0b0100, 4);
    put(text.len(), long(version));
    for b in text {
        put(*b as usize, 8);
    }
    let all = 8 * room(version);
    bits.extend(vec![false; 4.min(all - bits.len())]);
    bits.resize(bits.len().next_multiple_of(8), false);
    let mut data: Vec<u8> = (bits.chunks(8))
        .map(|c| c.iter().fold(0, |a, b| a << 1 | *b as u8))
        .collect();
    let mut fill = [0xec, 0x11].into_iter().cycle();
    data.resize_with(room(version), || fill.next().unwrap_or(0));

    // Cut into blocks, which are then dealt out byte by byte like cards.
    let (ec, groups) = BLOCKS[version - 1];
    let (mut blocks, mut at) = (vec![], 0);
    for &(n, len) in groups {
        for _ in 0..n {
            blocks.push(&data[at..at + len]);
            at += len;
        }
    }
    let checks: Vec<Vec<u8>> = blocks.iter().map(|b| correction(b, ec)).collect();
    let mut bytes = vec![];
    for i in 0..blocks.iter().map(|b| b.len()).max()? {
        bytes.extend(blocks.iter().filter_map(|b| b.get(i)));
    }
    for i in 0..ec {
        bytes.extend(checks.iter().map(|c| c[i]));
    }

    let mut c = Code::frame(version);
    c.fill(&bytes);
    let best = (0..8).min_by_key(|m| {
        c.mask(*m);
        c.format(*m);
        let bad = c.bad();
        c.mask(*m); // twice is not at all
        bad
    })?;
    c.mask(best);
    c.format(best);
    Some(c)
}

impl Code {
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.fixed[y * self.size + x] = true;
    }
    /// All that is the same whatever it says.
    fn frame(version: usize) -> Code {
        let size = 17 + 4 * version;
        let no = vec![false; size * size];
        let mut c = Code {
            size,
            dark: no.clone(),
            fixed: no,
        };
        for i in 0..size {
            c.set(6, i, i % 2 == 0);
            c.set(i, 6, i % 2 == 0);
        }
        // The three large squares, with light around them.
        for (cx, cy) in [(3, 3), (size as i32 - 4, 3), (3, size as i32 - 4)] {
            for dy in -4..=4i32 {
                for dx in -4..=4i32 {
                    let (x, y) = (cx + dx, cy + dy);
                    if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                        let far = dx.abs().max(dy.abs());
                        c.set(x as usize, y as usize, far != 2 && far != 4);
                    }
                }
            }
        }
        let marks = MARKS[version - 1];
        let last = marks.len().saturating_sub(1);
        for (i, cx) in marks.iter().enumerate() {
            for (j, cy) in marks.iter().enumerate() {
                if matches!((i, j), (0, 0)) || (i, j) == (0, last) || (i, j) == (last, 0) {
                    continue;
                }
                for dy in 0..5usize {
                    for dx in 0..5usize {
                        let far = dx.abs_diff(2).max(dy.abs_diff(2));
                        c.set(cx + dx - 2, cy + dy - 2, far != 1);
                    }
                }
            }
        }
        if version >= 7 {
            let mut rest = version as u32;
            for _ in 0..12 {
                rest = rest << 1 ^ (rest >> 11) * 0x1f25;
            }
            let bits = (version as u32) << 12 | rest;
            for i in 0..18 {
                let (a, b) = (size - 11 + i % 3, i / 3);
                c.set(a, b, bits >> i & 1 == 1);
                c.set(b, a, bits >> i & 1 == 1);
            }
        }
        c.format(0); // keeps its place
        c
    }
    /// The level and the mask, twice.
    fn format(&mut self, mask: usize) {
        // Level M is 0.
        let data = mask as u32;
        let mut rest = data;
        for _ in 0..10 {
            rest = rest << 1 ^ (rest >> 9) * 0x537;
        }
        let bits = (data << 10 | rest) ^ 0x5412;
        let bit = |i: usize| bits >> i & 1 == 1;
        let n = self.size;
        for i in 0..6 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(n - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, n - 15 + i, bit(i));
        }
        self.set(8, n - 8, true);
    }
    /// Up and down in columns of two, from the right.
    fn fill(&mut self, bytes: &[u8]) {
        let n = self.size;
        let mut bits = (bytes.iter()).flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1));
        let mut right = n - 1;
        let mut up = true;
        loop {
            for i in 0..n {
                let y = if up { n - 1 - i } else { i };
                for x in [right, right - 1] {
                    if !self.fixed[y * n + x] {
                        self.dark[y * n + x] = bits.next().unwrap_or(false);
                    }
                }
            }
            up = !up;
            if right < 2 {
                return;
            }
            right -= 2;
            if right == 6 {
                right = 5; // that column is taken
            }
            if right == 0 {
                return;
            }
        }
    }
    fn mask(&mut self, m: usize) {
        for y in 0..self.size {
            for x in 0..self.size {
                let flips = match m {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                let i = y * self.size + x;
                self.dark[i] ^= flips && !self.fixed[i];
            }
        }
    }
    /// How hard it is to read: long lines, blocks, what looks like a large square, and too much of one kind.
    fn bad(&self) -> usize {
        let n = self.size;
        let mut sum = 0;
        for across in [true, false] {
            for a in 0..n {
                let line: Vec<bool> = (0..n)
                    .map(|b| {
                        if across {
                            self.dark(b, a)
                        } else {
                            self.dark(a, b)
                        }
                    })
                    .collect();
                for run in line.chunk_by(|a, b| a == b).filter(|r| r.len() >= 5) {
                    sum += run.len() - 2;
                }
                const EYE: [bool; 11] = [
                    true, false, true, true, true, false, true, false, false, false, false,
                ];
                sum += 40
                    * line
                        .windows(11)
                        .filter(|w| w.iter().eq(&EYE) || w.iter().eq(EYE.iter().rev()))
                        .count();
            }
        }
        for y in 1..n {
            for x in 1..n {
                let d = self.dark(x, y);
                if d == self.dark(x - 1, y)
                    && d == self.dark(x, y - 1)
                    && d == self.dark(x - 1, y - 1)
                {
                    sum += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        sum + (dark * 20).abs_diff(n * n * 10) / (n * n) * 10
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_large_as_it_must_be() {
        let size = |n: usize| encode(&vec![b'a'; n]).map(|c| c.size);
        // What fits is written in the standard: 14 bytes in the smallest, 213 in version 10.
        assert_eq!(
            (size(0), size(14), size(15)),
            (Some(21), Some(21), Some(25))
        );
        assert_eq!((size(122), size(123)), (Some(45), Some(49)));
        assert_eq!((size(213), size(214)), (Some(57), None));
    }

    #[test]
    fn the_check_bytes_are_those_of_the_standard() {
        // "HELLO WORLD" in version 1-M, a well-known example.
        let data = [
            32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17,
        ];
        let want = [196, 35, 39, 119, 235, 215, 231, 226, 93, 23];
        assert_eq!(correction(&data, 10), want);
    }
}
