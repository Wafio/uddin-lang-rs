//! The pieces of a builtin's result: a part of a string, a string built in the scratch buffer, a list.

use uddin_vm::{Exc, Rt, Str, Value};

pub(super) fn str_of(v: Option<&Value>) -> Option<Str> {
    match v {
        Some(&Value::Str(s)) => Some(s),
        _ => None,
    }
}

/// A part of `s`: the same bytes, no copy.
pub(super) fn part(s: Str, from: usize, to: usize) -> Str {
    if from == to {
        return Str::EMPTY;
    }
    Str {
        off: s.off + from as u32,
        len: (to - from) as u32,
    }
}

pub(super) fn too_big(rt: &Rt<'_>) -> Exc {
    Exc::limit(uddin_vm::LimitReason::Memory, rt.pos)
}

/// Makes room for `n` more bytes without aborting when there is none.
pub(super) fn room(rt: &Rt<'_>, buf: &mut Vec<u8>, n: usize) -> Result<(), Exc> {
    buf.try_reserve(n).map_err(|_| too_big(rt))
}

/// Builds a string in the scratch buffer. `fill` writes it, may keep reading the arguments, and says whether the
/// buffer is the result.
pub(super) fn build_if(
    rt: &mut Rt<'_>,
    fill: impl FnOnce(&mut Rt<'_>, &mut Vec<u8>) -> Result<bool, Exc>,
) -> Result<Option<Str>, Exc> {
    let mut buf = std::mem::take(&mut *rt.scratch);
    buf.clear();
    let made = match fill(rt, &mut buf) {
        Ok(true) => rt.heap.new_str(&buf).map(Some).map_err(rt.oom()),
        Ok(false) => Ok(None),
        Err(e) => Err(e),
    };
    *rt.scratch = buf;
    made
}

pub(super) fn build(
    rt: &mut Rt<'_>,
    fill: impl FnOnce(&mut Rt<'_>, &mut Vec<u8>) -> Result<(), Exc>,
) -> Result<Str, Exc> {
    let made = build_if(rt, |rt, buf| fill(rt, buf).map(|()| true))?;
    Ok(made.unwrap_or(Str::EMPTY))
}

pub(super) fn list_of(rt: &mut Rt<'_>, items: &[Value]) -> Result<Value, Exc> {
    let id = rt
        .heap
        .new_list(items.len(), items.len())
        .map_err(rt.oom())?;
    for &v in items {
        rt.heap.list_push(id, v).map_err(rt.oom())?;
    }
    Ok(Value::List(id))
}
