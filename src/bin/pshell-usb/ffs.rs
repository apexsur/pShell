// SPDX-License-Identifier: AGPL-3.0-or-later
//! What our function looks like to a computer, in the form FunctionFS wants, and what the kernel tells about it.

/// Class 6, 1, 1 is a camera (PTP). With this name computers take it for MTP, as on Android.
const NAME: &[u8] = b"MTP\0";

/// To the computer, from it, and news: the files ep1, ep2 and ep3.
fn endpoints(bulk: u16, more: bool) -> Vec<u8> {
    let mut out = vec![9, 4, 0, 0, 3, 6, 1, 1, 1];
    for (at, kind, size, often) in [(0x81, 2, bulk, 0), (0x02, 2, bulk, 0), (0x83, 3, 28, 6)] {
        let s: [u8; 2] = u16::to_le_bytes(size);
        out.extend([7, 5, at, kind, s[0], s[1], often]);
        if more {
            // USB 3 wants to know more about each.
            out.extend([6, 0x30, 0, 0, if kind == 3 { 28 } else { 0 }, 0]);
        }
    }
    out
}

pub fn descriptors() -> Vec<u8> {
    let (full, high, up) = (
        endpoints(64, false),
        endpoints(512, false),
        endpoints(1024, true),
    );
    let body = [full, high, up].concat();
    // The version, the length, which speeds there are, and how many descriptors each has.
    let head = [3, 24 + body.len() as u32, 1 | 2 | 4, 4, 4, 7];
    let mut out: Vec<u8> = head.iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend(body);
    out
}
pub fn strings() -> Vec<u8> {
    let head = [2, 16 + 2 + NAME.len() as u32, 1, 1];
    let mut out: Vec<u8> = head.iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend(0x0409u16.to_le_bytes());
    out.extend(NAME);
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Unbind,
    Enable,
    Disable,
    Suspend,
    Resume,
    Setup(Setup),
    Other,
}
/// A request on endpoint 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub kind: u8,
    pub request: u8,
    pub len: u16,
}
pub const EVENT: usize = 12;

pub fn event(b: &[u8; EVENT]) -> Event {
    match b[8] {
        1 => Event::Unbind,
        2 => Event::Enable,
        3 => Event::Disable,
        4 => Event::Setup(Setup {
            kind: b[0],
            request: b[1],
            len: u16::from_le_bytes([b[6], b[7]]),
        }),
        5 => Event::Suspend,
        6 => Event::Resume,
        _ => Event::Other,
    }
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    /// The computer gives up on what it asked for, or on everything.
    Cancel,
    Status([u8; 4]),
    Refuse,
}
/// The three requests of the still image class. `busy` while something is being cancelled.
pub fn answer(s: Setup, busy: bool) -> Answer {
    match (s.kind, s.request) {
        (0x21, 0x64 | 0x66) if s.len <= 64 => Answer::Cancel,
        (0xA1, 0x67) if s.len >= 4 => {
            let code: u16 = if busy { 0x2019 } else { 0x2001 };
            let c = code.to_le_bytes();
            Answer::Status([4, 0, c[0], c[1]])
        }
        _ => Answer::Refuse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_add_up() {
        let d = descriptors();
        let n = |i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!((n(0), n(4)), (3, d.len()));
        // Every descriptor begins with its length.
        let (mut at, mut count) = (24, 0);
        while at < d.len() {
            at += d[at] as usize;
            count += 1;
        }
        assert_eq!((at, count), (d.len(), n(12) + n(16) + n(20)));
        let s = strings();
        assert_eq!(s[4..8], (s.len() as u32).to_le_bytes());
        assert!(s.ends_with(b"\x09\x04MTP\0"));
    }

    #[test]
    fn what_the_kernel_tells() {
        let mut b = [0xA1, 0x67, 0, 0, 0, 0, 20, 0, 4, 0, 0, 0];
        let Event::Setup(s) = event(&b) else { panic!() };
        assert_eq!(answer(s, false), Answer::Status([4, 0, 1, 0x20]));
        assert_eq!(answer(s, true), Answer::Status([4, 0, 0x19, 0x20]));
        (b[0], b[1], b[6]) = (0x21, 0x64, 6);
        let Event::Setup(s) = event(&b) else { panic!() };
        assert_eq!(answer(s, false), Answer::Cancel);
        for (kind, request) in [(0x21, 0x67), (0xA1, 0x64), (0x40, 0x66), (0, 9)] {
            let s = Setup { kind, request, ..s };
            assert_eq!(answer(s, false), Answer::Refuse);
        }
        for (n, e) in [
            (0, Event::Other),
            (2, Event::Enable),
            (3, Event::Disable),
            (99, Event::Other),
        ] {
            b[8] = n;
            assert_eq!(event(&b), e);
        }
    }
}
