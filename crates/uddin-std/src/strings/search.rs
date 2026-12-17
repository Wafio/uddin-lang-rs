//! Finding a needle in a byte string, and the builtins `contains` and `find`.

use uddin_vm::{Count, Exc, Rt, Value};

use super::runes::rune_count;

/// A needle of up to this many bytes is found by a scan for its first byte, a longer one with a table.
const SHORT_NEEDLE: usize = 8;

/// Finds the first occurrence of a needle from a given place, as often as asked, in time linear in the haystack.
/// It is made from the needle and then used with it, so a call that searches many times makes the table once.
pub(super) struct Finder {
    /// For a needle longer than `SHORT_NEEDLE`: the length of the longest proper prefix of each prefix of the
    /// needle that is also its suffix.
    fail: Vec<u32>,
}

impl Finder {
    pub(super) fn new(needle: &[u8]) -> Finder {
        let mut fail = Vec::new();
        if needle.len() > SHORT_NEEDLE {
            fail.resize(needle.len(), 0u32);
            let mut k = 0usize;
            for i in 1..needle.len() {
                while k > 0 && needle[i] != needle[k] {
                    k = fail[k - 1] as usize;
                }
                if needle[i] == needle[k] {
                    k += 1;
                }
                fail[i] = k as u32;
            }
        }
        Finder { fail }
    }

    /// The place of the first occurrence of `n` in `hay` at or after `from`. An empty needle is found at `from`.
    pub(super) fn find(&self, n: &[u8], hay: &[u8], from: usize) -> Option<usize> {
        if n.is_empty() {
            return (from <= hay.len()).then_some(from);
        }
        if from >= hay.len() || hay.len() - from < n.len() {
            return None;
        }
        if n.len() <= SHORT_NEEDLE {
            let last = hay.len() - n.len();
            let mut i = from;
            while i <= last {
                i += hay[i..=last].iter().position(|&b| b == n[0])?;
                if &hay[i..i + n.len()] == n {
                    return Some(i);
                }
                i += 1;
            }
            return None;
        }
        let mut k = 0usize;
        for (i, &b) in hay.iter().enumerate().skip(from) {
            while k > 0 && b != n[k] {
                k = self.fail[k - 1] as usize;
            }
            if b == n[k] {
                k += 1;
                if k == n.len() {
                    return Some(i + 1 - k);
                }
            }
        }
        None
    }

    /// How many times `n` occurs in `hay` without overlapping. An empty needle is a place before each rune and
    /// one after the last.
    pub(super) fn count(&self, n: &[u8], hay: &[u8]) -> usize {
        if n.is_empty() {
            return rune_count(hay) + 1;
        }
        let (mut count, mut at) = (0, 0);
        while let Some(i) = self.find(n, hay, at) {
            count += 1;
            at = i + n.len();
        }
        count
    }
}

pub(super) fn contains(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    let [hay, needle] = args else {
        return Err(rt.arity_error("contains", 2, args.len()));
    };
    match *hay {
        Value::Str(h) => {
            let Value::Str(n) = *needle else {
                return Err(
                    rt.type_error("contains() on str requires second argument to be a string")
                );
            };
            rt.work(Count::Free, u64::from(h.len))?;
            let (needle, hay) = (rt.heap.str_bytes(n), rt.heap.str_bytes(h));
            Ok(Value::Bool(
                Finder::new(needle).find(needle, hay, 0).is_some(),
            ))
        }
        Value::List(l) => {
            for i in 0..rt.heap.list(l).items.len() {
                let v = rt.heap.list(l).items[i];
                if rt.equal(*needle, v)? {
                    return Ok(Value::Bool(true));
                }
            }
            Ok(Value::Bool(false))
        }
        _ => Err(rt.type_error("contains() requires first argument to be a string or array")),
    }
}

pub(super) fn find(rt: &mut Rt<'_>, args: &[Value]) -> Result<Value, Exc> {
    let [hay, needle] = args else {
        return Err(rt.arity_error("find", 2, args.len()));
    };
    match *hay {
        Value::Str(h) => {
            let Value::Str(n) = *needle else {
                return Err(
                    rt.type_error("find() on string requires second argument to be a string")
                );
            };
            rt.work(Count::Free, u64::from(h.len))?;
            let (needle, hay) = (rt.heap.str_bytes(n), rt.heap.str_bytes(h));
            let found = Finder::new(needle).find(needle, hay, 0);
            Ok(Value::Int(found.map_or(-1, |i| i as i64)))
        }
        Value::List(l) => {
            for i in 0..rt.heap.list(l).items.len() {
                let v = rt.heap.list(l).items[i];
                if rt.equal(*needle, v)? {
                    return Ok(Value::Int(i as i64));
                }
            }
            Ok(Value::Int(-1))
        }
        _ => Err(rt.type_error("find() requires first argument to be a string or array")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed pseudo-random sequence, so the cases are the same on every run.
    fn next(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *state >> 33
    }

    #[test]
    fn the_finder_agrees_with_a_plain_search() {
        let mut state = 7;
        for _ in 0..20000 {
            let hay: Vec<u8> = (0..next(&mut state) % 40)
                .map(|_| b'a' + (next(&mut state) % 2) as u8)
                .collect();
            let needle: Vec<u8> = (0..next(&mut state) % 14)
                .map(|_| b'a' + (next(&mut state) % 2) as u8)
                .collect();
            let from = (next(&mut state) as usize) % (hay.len() + 1);
            let want = (from..=hay.len()).find(|&i| hay[i..].starts_with(&needle));
            assert_eq!(Finder::new(&needle).find(&needle, &hay, from), want);
        }
    }

    #[test]
    fn counts_do_not_overlap() {
        assert_eq!(Finder::new(b"aa").count(b"aa", b"aaaaa"), 2);
        assert_eq!(Finder::new(b"").count(b"", "héllo".as_bytes()), 6);
        assert_eq!(
            Finder::new(b"abcabcabcab").count(b"abcabcabcab", b"abcabcabcabcabcabcab"),
            1
        );
    }
}
