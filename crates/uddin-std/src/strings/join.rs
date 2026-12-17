//! The builtin `join`, and the bound of the text it writes.

use uddin_vm::{Exc, ListId, Rt, Str, Value, checked_product, sum_estimate, to_text};

use super::results::{build, room, str_of};
use super::runes::{RUNE_ERROR, decode_rune, is_print};

/// An upper bound of `s` once quoted: a JSON encoder escapes `<`, `>`, `&`, U+2028 and U+2029, and a quoted
/// literal every rune that does not print.
fn quoted_len(s: &[u8], json: bool) -> usize {
    let mut n = 2;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c < 0x80 {
            n += match c {
                b'"' | b'\\' => 2,
                _ if c < 0x20 || c == 0x7F => 6,
                b'<' | b'>' | b'&' if json => 6,
                _ => 1,
            };
            i += 1;
            continue;
        }
        let (r, w) = decode_rune(&s[i..]);
        n += if r == RUNE_ERROR && w == 1 || json && (r == 0x2028 || r == 0x2029) {
            6
        } else if !json && !is_print(r) {
            10
        } else {
            w
        };
        i += w;
    }
    n
}

/// A bound of the text `join` writes for `list`, counted until it passes `budget`: a string element as it is,
/// anything nested in an element as `str` shows it, quoted. The separators come on top.
fn join_size(rt: &Rt<'_>, list: ListId, budget: i64) -> i64 {
    let mut n = 0i64;
    let mut stack: Vec<(Value, bool)> = Vec::new();
    for i in 0..rt.heap.list(list).items.len() {
        match rt.heap.list(list).items[i] {
            Value::Str(s) => n += i64::from(s.len),
            v @ (Value::List(_) | Value::Map(_)) => stack.push((v, true)),
            _ => n += 24,
        }
        if n > budget {
            return n;
        }
    }
    while n <= budget {
        let Some((cur, quoted)) = stack.pop() else {
            break;
        };
        match cur {
            Value::Str(s) => {
                let b = rt.heap.str_bytes(s);
                n += if quoted {
                    quoted_len(b, false) as i64
                } else {
                    b.len() as i64
                };
            }
            Value::List(l) => {
                n += 2;
                for i in 0..rt.heap.list(l).items.len() {
                    n += 2;
                    if n > budget {
                        break;
                    }
                    stack.push((rt.heap.list(l).items[i], true));
                }
            }
            Value::Map(m) => {
                n += 2;
                for i in 0..rt.heap.map_len(m) {
                    let (k, e) = rt.heap.map_entries(m)[i];
                    n += quoted_len(rt.heap.str_bytes(k), false) as i64 + 4;
                    if n > budget {
                        break;
                    }
                    stack.push((e, true));
                }
            }
            _ => n += 24,
        }
    }
    n
}

pub(super) fn join_guard(rt: &mut Rt<'_>, args: &[Value]) -> Result<i64, Exc> {
    let Some(&Value::List(l)) = args.first() else {
        return Ok(0);
    };
    let budget = rt.meter.lim.max_value_len as i64;
    let sep = str_of(args.get(1)).map_or(0, |s| i64::from(s.len));
    let count = rt.heap.list(l).items.len() as i64;
    let total = sum_estimate(join_size(rt, l, budget), checked_product(sep, count));
    rt.size_check(total)?;
    Ok(0)
}

pub(super) fn join(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    let [list, sep] = args else {
        return Err(rt.arity_error("join", 2, args.len()));
    };
    let Value::List(l) = *list else {
        return Err(rt.type_error("join() requires first argument to be an array"));
    };
    let Value::Str(sep) = *sep else {
        return Err(rt.type_error("join() requires second argument to be a string"));
    };
    let n = rt.heap.list(l).items.len();
    if n == 0 {
        return Ok(Value::Str(Str::EMPTY));
    }
    let made = build(rt, |rt, buf| {
        for i in 0..n {
            if i > 0 {
                let sep = rt.heap.str_bytes(sep);
                room(rt, buf, sep.len())?;
                buf.extend_from_slice(sep);
            }
            let v = rt.heap.list(l).items[i];
            to_text(rt.env, rt.heap, rt.meter, v, false, 0, buf)?;
        }
        Ok(())
    })?;
    Ok(Value::Str(made))
}
