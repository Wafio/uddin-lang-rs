//! Strings: contains find join split lower upper replace reverse_str substr trim starts_with ends_with.
//!
//! Strings are byte strings, and invalid UTF-8 follows one rule. A builtin that hands back characters (`split` with
//! an empty separator, `reverse_str`, `upper`, `lower`, and `for` and the spread of a string in the machine) reads
//! each byte that is not part of a valid sequence as one character, U+FFFD, and hands back U+FFFD. A builtin that
//! finds, cuts or compares bytes (`contains`, `find`, `substr`, `replace`, `trim`, `starts_with`, `ends_with`,
//! `join`, and `split` by a separator or at white space) keeps the bytes as they are, and a result that is a part of
//! an argument shares the argument's bytes.

use uddin_vm::{BuiltinDef, Count, Exc, Fresh, Rt, Value};

mod case;
mod join;
mod replace;
mod results;
mod runes;
mod search;
mod split;
mod tables;

use case::{lower, upper};
use join::{join, join_guard};
use replace::{replace, replace_guard};
use results::{build, part, room};
use runes::{REPLACEMENT, RUNE_ERROR, decode_last_rune, decode_rune, is_space};
use search::{contains, find};
use split::{split, split_reserve};

pub use case::{lower_text, upper_text};
pub use runes::trim_space;

pub(crate) const TABLE: &[BuiltinDef] = &[
    BuiltinDef::new("contains", contains, 2).fast_path().deep(),
    BuiltinDef::new("find", find, 2).deep(),
    BuiltinDef::new("join", join, 2)
        .fast_path()
        .deep()
        .guard(join_guard),
    BuiltinDef::new("split", split, 2)
        .fast_path()
        .reserve(split_reserve)
        .fresh(Fresh::Elements),
    BuiltinDef::new("lower", lower, 1).fast_path(),
    BuiltinDef::new("upper", upper, 1).fast_path(),
    BuiltinDef::new("replace", replace, 3).guard(replace_guard),
    BuiltinDef::new("reverse_str", reverse_str, 1).fast_path(),
    BuiltinDef::new("substr", substr, 3),
    BuiltinDef::new("trim", trim, 1).fast_path(),
    BuiltinDef::new("starts_with", starts_with, 2),
    BuiltinDef::new("ends_with", ends_with, 2),
];

fn reverse_str(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    let [arg] = args else {
        return Err(rt.arity_error("reverse_str", 1, args.len()));
    };
    let Value::Str(s) = *arg else {
        return Err(rt.type_error("reverse_str() requires a string argument"));
    };
    rt.work(Count::Free, u64::from(s.len))?;
    let made = build(rt, |rt, buf| {
        let bytes = rt.heap.str_bytes(s);
        // Each rune is written from the end, so the width of the result is counted first.
        let (mut i, mut total) = (0, 0);
        while i < bytes.len() {
            let (r, w) = decode_rune(&bytes[i..]);
            total += if r == RUNE_ERROR { 3 } else { w };
            i += w;
        }
        room(rt, buf, total)?;
        buf.resize(total, 0);
        let (mut i, mut end) = (0, total);
        while i < bytes.len() {
            let (r, w) = decode_rune(&bytes[i..]);
            let width = if r == RUNE_ERROR { 3 } else { w };
            end -= width;
            if r == RUNE_ERROR {
                buf[end..end + 3].copy_from_slice(REPLACEMENT);
            } else {
                buf[end..end + width].copy_from_slice(&bytes[i..i + w]);
            }
            i += w;
        }
        Ok(())
    })?;
    Ok(Value::Str(made))
}

fn substr(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    let [s, start, end] = args else {
        return Err(rt.arity_error("substr", 3, args.len()));
    };
    let Value::Str(s) = *s else {
        return Err(rt.type_error("substr() requires first argument to be a string"));
    };
    let Value::Int(start) = *start else {
        return Err(rt.type_error("substr() requires second argument to be an integer"));
    };
    let Value::Int(end) = *end else {
        return Err(rt.type_error("substr() requires third argument to be an integer"));
    };
    let len = i64::from(s.len);
    if start < 0 || end < start || end > len {
        return Err(Exc::value_error(
            rt.pos,
            format!("substr() range {start}:{end} is outside a string of {len} bytes"),
        ));
    }
    Ok(Value::Str(part(s, start as usize, end as usize)))
}

fn trim(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    let [arg] = args else {
        return Err(rt.arity_error("trim", 1, args.len()));
    };
    let Value::Str(s) = *arg else {
        return Err(rt.type_error("trim() requires a string argument"));
    };
    rt.work(Count::Free, u64::from(s.len))?;
    let bytes = rt.heap.str_bytes(s);
    let (mut start, mut stop) = (0, bytes.len());
    while start < stop {
        let (r, w) = if bytes[start] < 0x80 {
            (u32::from(bytes[start]), 1)
        } else {
            decode_rune(&bytes[start..stop])
        };
        if !is_space(r) {
            break;
        }
        start += w;
    }
    while stop > start {
        let (r, w) = decode_last_rune(&bytes[start..stop]);
        if !is_space(r) {
            break;
        }
        stop -= w;
    }
    Ok(Value::Str(if start == 0 && stop == bytes.len() {
        s
    } else {
        part(s, start, stop)
    }))
}

fn affix(
    rt: &mut Rt<'_>,
    args: &[Value],
    name: &str,
    test: fn(&[u8], &[u8]) -> bool,
) -> Result<Value, Exc> {
    let [s, other] = args else {
        return Err(rt.arity_error(name, 2, args.len()));
    };
    let Value::Str(s) = *s else {
        return Err(rt.type_error(format!("{name}() requires first argument to be a string")));
    };
    let Value::Str(other) = *other else {
        return Err(rt.type_error(format!("{name}() requires second argument to be a string")));
    };
    Ok(Value::Bool(test(
        rt.heap.str_bytes(s),
        rt.heap.str_bytes(other),
    )))
}

fn starts_with(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    affix(rt, args, "starts_with", |s, p| s.starts_with(p))
}

fn ends_with(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    affix(rt, args, "ends_with", |s, p| s.ends_with(p))
}
