//! The builtin `split`: at a separator, at white space, or into characters.

use uddin_vm::{
    Count, Exc, LIST_COST, Rt, SPLIT_PART_COST, Str, Value, checked_product, sum_estimate,
};

use super::results::{list_of, part, str_of};
use super::runes::{REPLACEMENT, RUNE_ERROR, decode_rune, is_space, rune_count};
use super::search::Finder;

/// The most parts a split of the first argument by the second can make; a split at white space of `n` bytes has
/// at most `n / 2 + 1`.
fn split_parts(rt: &Rt<'_>, args: &[Value]) -> Option<usize> {
    let s = str_of(args.first())?;
    let bytes = rt.heap.str_bytes(s);
    Some(match str_of(args.get(1)) {
        Some(sep) if sep.len == 0 => rune_count(bytes),
        Some(sep) => {
            let needle = rt.heap.str_bytes(sep);
            Finder::new(needle).count(needle, bytes) + 1
        }
        None => bytes.len() / 2 + 1,
    })
}

pub(super) fn split_reserve(rt: &mut Rt<'_>, args: &[Value]) -> Result<i64, Exc> {
    if let Some(Value::Str(s)) = args.first() {
        rt.work(Count::Free, u64::from(s.len))?;
    }
    let Some(parts) = split_parts(rt, args) else {
        return Ok(0);
    };
    rt.size_check(parts as i64)?;
    rt.reserve(sum_estimate(
        LIST_COST,
        checked_product(SPLIT_PART_COST, parts as i64),
    ))
}

pub(super) fn split(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    if args.len() != 1 && args.len() != 2 {
        return Err(rt.type_error(format!("split() requires 1 or 2 args, got {}", args.len())));
    }
    let Value::Str(s) = args[0] else {
        return Err(rt.type_error("split() requires first argument to be a string"));
    };
    let sep = match args.get(1) {
        None | Some(Value::Null) => None,
        Some(&Value::Str(sep)) => Some(sep),
        Some(_) => return Err(rt.type_error("split() requires separator to be a str or null")),
    };
    rt.work(Count::Free, u64::from(s.len))?;
    let mut parts: Vec<Value> = Vec::new();
    if matches!(sep, Some(sep) if sep.len == 0) {
        explode(rt, s, &mut parts)?;
        return list_of(rt, &parts);
    }
    let bytes = rt.heap.str_bytes(s);
    match sep {
        None => fields(bytes, s, &mut parts),
        Some(sep) => {
            let needle = rt.heap.str_bytes(sep);
            let finder = Finder::new(needle);
            let (mut at, step) = (0, sep.len as usize);
            while let Some(i) = finder.find(needle, bytes, at) {
                parts.push(Value::Str(part(s, at, i)));
                at = i + step;
            }
            parts.push(Value::Str(part(s, at, bytes.len())));
        }
    }
    list_of(rt, &parts)
}

/// The runs of the bytes that are not white space, as parts of `s`.
fn fields(bytes: &[u8], s: Str, out: &mut Vec<Value>) {
    let mut start = None;
    let mut i = 0;
    while i < bytes.len() {
        let (r, w) = if bytes[i] < 0x80 {
            (u32::from(bytes[i]), 1)
        } else {
            decode_rune(&bytes[i..])
        };
        if is_space(r) {
            if let Some(from) = start.take() {
                out.push(Value::Str(part(s, from, i)));
            }
        } else if start.is_none() {
            start = Some(i);
        }
        i += w;
    }
    if let Some(from) = start {
        out.push(Value::Str(part(s, from, bytes.len())));
    }
}

/// One part per character. A byte that is not part of a valid sequence is one character, U+FFFD, as it is in
/// `for`, `reverse_str`, `upper` and `lower`.
fn explode(rt: &mut Rt<'_>, s: Str, out: &mut Vec<Value>) -> Result<(), Exc> {
    let mut i = 0;
    while i < s.len as usize {
        let (r, w) = decode_rune(&rt.heap.str_bytes(s)[i..]);
        let item = if r == RUNE_ERROR && w == 1 {
            rt.heap.new_str(REPLACEMENT).map_err(rt.oom())?
        } else {
            part(s, i, i + w)
        };
        out.push(Value::Str(item));
        i += w;
    }
    Ok(())
}
