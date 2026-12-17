//! Upper and lower case: the simple mapping of one character, and the builtins `lower` and `upper`.

use uddin_vm::{Count, Exc, Rt, Value};

use super::results::{build_if, room};
use super::runes::{REPLACEMENT, RUNE_ERROR, decode_rune, push_rune};
use super::tables::CASE_RANGES;

const UPPER: usize = 0;
const LOWER: usize = 1;

/// The simple case mapping of `r`: `UPPER` or `LOWER`.
fn to_case(case: usize, r: u32) -> u32 {
    if r < 0x80 {
        return match (case, r) {
            (UPPER, 0x61..=0x7A) => r - 32,
            (LOWER, 0x41..=0x5A) => r + 32,
            _ => r,
        };
    }
    let (mut lo, mut hi) = (0, CASE_RANGES.len());
    while lo < hi {
        let m = (lo + hi) / 2;
        let (first, last, delta) = CASE_RANGES[m];
        if first <= r && r <= last {
            let d = delta[case];
            if d > 0x10FFFF {
                // A run that alternates upper and lower case, starting with upper case.
                return first + ((r - first) & !1 | case as u32 & 1);
            }
            return (i64::from(r) + i64::from(d)) as u32;
        }
        if r < first {
            hi = m;
        } else {
            lo = m + 1;
        }
    }
    r
}

/// `lower` and `upper`: the string itself when no rune changes.
fn change_case(rt: &mut Rt<'_>, args: &[Value], name: &str, case: usize) -> Result<Value, Exc> {
    let [arg] = args else {
        return Err(rt.arity_error(name, 1, args.len()));
    };
    let Value::Str(s) = *arg else {
        return Err(rt.type_error(format!("{name}() requires a string")));
    };
    rt.work(Count::Free, u64::from(s.len))?;
    let made = build_if(rt, |rt, buf| {
        let bytes = rt.heap.str_bytes(s);
        room(rt, buf, bytes.len())?;
        let mut changed = false;
        let mut i = 0;
        while i < bytes.len() {
            let (r, w) = decode_rune(&bytes[i..]);
            if r == RUNE_ERROR && w == 1 {
                changed = true;
                room(rt, buf, 3)?;
                buf.extend_from_slice(REPLACEMENT);
            } else {
                let m = to_case(case, r);
                changed |= m != r;
                if m < 0x80 {
                    buf.push(m as u8);
                } else {
                    room(rt, buf, 4)?;
                    push_rune(buf, m);
                }
            }
            i += w;
        }
        Ok(changed)
    })?;
    Ok(Value::Str(made.unwrap_or(s)))
}

/// `text` with every character mapped to its lower or upper case, a byte that is not part of a valid sequence
/// becoming U+FFFD, as the reference's `strings.ToLower` and `strings.ToUpper` write it.
fn map_case(text: &[u8], case: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let (r, w) = decode_rune(&text[i..]);
        if r == RUNE_ERROR && w == 1 {
            out.extend_from_slice(REPLACEMENT);
        } else {
            push_rune(&mut out, to_case(case, r));
        }
        i += w;
    }
    out
}

/// `text` in lower case, for a comparison that ignores case.
pub fn lower_text(text: &[u8]) -> Vec<u8> {
    map_case(text, LOWER)
}

/// `text` in upper case.
pub fn upper_text(text: &[u8]) -> Vec<u8> {
    map_case(text, UPPER)
}

pub(super) fn lower(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    change_case(rt, args, "lower", LOWER)
}

pub(super) fn upper(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    change_case(rt, args, "upper", UPPER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_mapping_is_the_simple_one() {
        let up = |c: char| char::from_u32(to_case(UPPER, u32::from(c))).unwrap();
        let low = |c: char| char::from_u32(to_case(LOWER, u32::from(c))).unwrap();
        assert_eq!((low('İ'), low('Σ'), low('\u{1E9E}')), ('i', 'σ', 'ß'));
        assert_eq!(
            (up('ß'), up('ǆ'), up('ǅ'), up('ſ'), up('ı')),
            ('ß', 'Ǆ', 'Ǆ', 'S', 'I')
        );
        assert_eq!((low('ᾈ'), up('ᾀ')), ('ᾀ', 'ᾈ'));
    }
}
