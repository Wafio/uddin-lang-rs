//! The builtin `replace`.

use uddin_vm::{Count, Exc, Rt, Value, checked_product};

use super::results::{build, room, str_of};
use super::runes::{decode_rune, rune_count};
use super::search::Finder;

pub(super) fn replace_guard(rt: &mut Rt<'_>, args: &[Value]) -> Result<i64, Exc> {
    // An argument that is not a string counts as an empty one here; the call reports its type.
    let len = |i| str_of(args.get(i)).map_or(0, |s| i64::from(s.len));
    let (s_len, old_len, new_len) = (len(0), len(1), len(2));
    if new_len > old_len {
        let count = if old_len == 0 {
            s_len + 1
        } else {
            rt.work(Count::Free, s_len as u64)?;
            let hay = str_of(args.first()).map_or(&[][..], |s| rt.heap.str_bytes(s));
            let old = str_of(args.get(1)).map_or(&[][..], |s| rt.heap.str_bytes(s));
            Finder::new(old).count(old, hay) as i64
        };
        rt.size_check(s_len + checked_product(new_len - old_len, count))?;
    }
    Ok(0)
}

pub(super) fn replace(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    let [s, old, new] = args else {
        return Err(rt.arity_error("replace", 3, args.len()));
    };
    let Value::Str(s) = *s else {
        return Err(rt.type_error("replace() requires first argument to be a string"));
    };
    let Value::Str(old) = *old else {
        return Err(rt.type_error("replace() requires second argument to be a string"));
    };
    let Value::Str(new) = *new else {
        return Err(rt.type_error("replace() requires third argument to be a string"));
    };
    rt.work(Count::Free, u64::from(s.len))?;
    // Nothing to change when the text to find is the text to put, or does not occur: the result is the string.
    let finder = {
        let (b, o, n) = (
            rt.heap.str_bytes(s),
            rt.heap.str_bytes(old),
            rt.heap.str_bytes(new),
        );
        let finder = Finder::new(o);
        if o == n || finder.count(o, b) == 0 {
            return Ok(Value::Str(s));
        }
        finder
    };
    let made = build(rt, |rt, buf| {
        let bytes = rt.heap.str_bytes(s);
        let (o, n) = (rt.heap.str_bytes(old), rt.heap.str_bytes(new));
        if o.is_empty() {
            room(rt, buf, bytes.len() + n.len() * (rune_count(bytes) + 1))?;
            let mut i = 0;
            while i < bytes.len() {
                buf.extend_from_slice(n);
                let w = decode_rune(&bytes[i..]).1;
                buf.extend_from_slice(&bytes[i..i + w]);
                i += w;
            }
            buf.extend_from_slice(n);
            return Ok(());
        }
        let mut at = 0;
        room(rt, buf, bytes.len())?;
        while let Some(i) = finder.find(o, bytes, at) {
            room(rt, buf, i - at + n.len())?;
            buf.extend_from_slice(&bytes[at..i]);
            buf.extend_from_slice(n);
            at = i + o.len();
        }
        buf.extend_from_slice(&bytes[at..]);
        Ok(())
    })?;
    Ok(Value::Str(made))
}
