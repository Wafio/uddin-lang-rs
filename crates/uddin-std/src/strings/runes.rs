//! Characters in a byte string: decoding them, counting them and telling what they are.

use super::tables::IS_PRINT;

pub(super) const RUNE_ERROR: u32 = 0xFFFD;
pub(super) const REPLACEMENT: &[u8] = "\u{FFFD}".as_bytes();

/// The first rune of `s` and its width. A bad or cut sequence is `(RUNE_ERROR, 1)`, an empty slice `(RUNE_ERROR, 0)`.
pub(super) fn decode_rune(s: &[u8]) -> (u32, usize) {
    let Some(&b0) = s.first() else {
        return (RUNE_ERROR, 0);
    };
    if b0 < 0x80 {
        return (u32::from(b0), 1);
    }
    let (lo, hi, width) = match b0 {
        0xC2..=0xDF => (0x80, 0xBF, 2),
        0xE0 => (0xA0, 0xBF, 3),
        0xE1..=0xEC | 0xEE..=0xEF => (0x80, 0xBF, 3),
        0xED => (0x80, 0x9F, 3),
        0xF0 => (0x90, 0xBF, 4),
        0xF1..=0xF3 => (0x80, 0xBF, 4),
        0xF4 => (0x80, 0x8F, 4),
        _ => return (RUNE_ERROR, 1),
    };
    if s.len() < width || s[1] < lo || s[1] > hi {
        return (RUNE_ERROR, 1);
    }
    if s[2..width].iter().any(|b| !(0x80..=0xBF).contains(b)) {
        return (RUNE_ERROR, 1);
    }
    let mut r = u32::from(b0) & (0x7F >> width);
    for &b in &s[1..width] {
        r = r << 6 | u32::from(b & 0x3F);
    }
    (r, width)
}

/// The last rune of `s` and its width, found by stepping back over at most three continuation bytes.
pub(super) fn decode_last_rune(s: &[u8]) -> (u32, usize) {
    let end = s.len();
    if end == 0 {
        return (RUNE_ERROR, 0);
    }
    if s[end - 1] < 0x80 {
        return (u32::from(s[end - 1]), 1);
    }
    let lim = end.saturating_sub(4);
    let mut start = end - 1;
    while start > lim {
        start -= 1;
        if s[start] & 0xC0 != 0x80 {
            break;
        }
    }
    let (r, width) = decode_rune(&s[start..end]);
    if start + width != end {
        return (RUNE_ERROR, 1);
    }
    (r, width)
}

pub(super) fn push_rune(out: &mut Vec<u8>, r: u32) {
    let c = char::from_u32(r).unwrap_or('\u{FFFD}');
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

pub(super) fn rune_count(s: &[u8]) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < s.len() {
        i += if s[i] < 0x80 {
            1
        } else {
            decode_rune(&s[i..]).1
        };
        n += 1;
    }
    n
}

pub(super) fn is_space(r: u32) -> bool {
    if r <= 0xFF {
        matches!(r, 0x09..=0x0D | 0x20 | 0x85 | 0xA0)
    } else {
        matches!(
            r,
            0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
        )
    }
}

pub(super) fn is_print(r: u32) -> bool {
    let i = IS_PRINT.partition_point(|&(_, hi)| hi < r);
    i < IS_PRINT.len() && IS_PRINT[i].0 <= r
}

/// `text` without the white space at both ends.
pub fn trim_space(text: &[u8]) -> &[u8] {
    let (mut start, mut stop) = (0, text.len());
    while start < stop {
        let (r, w) = decode_rune(&text[start..stop]);
        if !is_space(r) {
            break;
        }
        start += w;
    }
    while stop > start {
        let (r, w) = decode_last_rune(&text[start..stop]);
        if !is_space(r) {
            break;
        }
        stop -= w;
    }
    &text[start..stop]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runes_decode_as_the_standard_does() {
        for c in ('\0'..='\u{10FFFF}').step_by(7) {
            let mut buf = [0u8; 4];
            let bytes = c.encode_utf8(&mut buf).as_bytes();
            assert_eq!(decode_rune(bytes), (u32::from(c), bytes.len()));
            assert_eq!(decode_last_rune(bytes), (u32::from(c), bytes.len()));
        }
        for bad in [
            &b"\xC3"[..],
            b"\xE2\x82",
            b"\xED\xA0\x80",
            b"\xF4\x90\x80\x80",
            b"\xC0\x80",
            b"\x80",
            b"\xFF",
        ] {
            assert_eq!(decode_rune(bad), (RUNE_ERROR, 1), "{bad:x?}");
        }
        assert_eq!(decode_last_rune(b"a\xE2\x82"), (RUNE_ERROR, 1));
        assert_eq!(decode_last_rune("\u{20AC}".as_bytes()), (0x20AC, 3));
    }
}
