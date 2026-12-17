//! Layouts: a layout is an example of how the reference time, Monday 2 January 2006 at 15:04:05 in the zone seven
//! hours west of UTC, is written. `2006` is a year, `01` a month, `Mon` a weekday, `15` an hour, `-0700` an
//! offset, and so on; the characters between are copied. This module writes a time as a layout says, and reads the
//! few layouts the builtins read.

use super::civil::{
    Loc, Time, ZoneInfo, clock, date, days_in, days_to_date, days_to_year_yday, host_lookup,
    host_lookup_name, is_leap, weekday,
};

const LONG_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const LONG_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub(super) const RFC3339: &[u8] = b"2006-01-02T15:04:05Z07:00";

/// One element of a layout.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Std {
    LongMonth,
    Month,
    NumMonth,
    ZeroMonth,
    LongWeekDay,
    WeekDay,
    Day,
    UnderDay,
    ZeroDay,
    UnderYearDay,
    ZeroYearDay,
    Hour,
    Hour12,
    ZeroHour12,
    Minute,
    ZeroMinute,
    Second,
    ZeroSecond,
    LongYear,
    Year,
    Pm,
    PmLower,
    Tz,
    Iso8601Tz,
    Iso8601SecondsTz,
    Iso8601ShortTz,
    Iso8601ColonTz,
    Iso8601ColonSecondsTz,
    NumTz,
    NumSecondsTz,
    NumShortTz,
    NumColonTz,
    NumColonSecondsTz,
    /// `.000`: the digits, and whether the separator is a comma.
    Frac0(usize, bool),
    /// `.999`: the digits with trailing zeros left out.
    Frac9(usize, bool),
}

fn starts_with_lower(s: &[u8]) -> bool {
    s.first().is_some_and(u8::is_ascii_lowercase)
}

fn is_digit_at(s: &[u8], i: usize) -> bool {
    s.get(i).is_some_and(u8::is_ascii_digit)
}

impl Std {
    fn is_iso8601(self) -> bool {
        matches!(
            self,
            Std::Iso8601Tz
                | Std::Iso8601ColonTz
                | Std::Iso8601SecondsTz
                | Std::Iso8601ShortTz
                | Std::Iso8601ColonSecondsTz
        )
    }
}

/// The offset elements that start with `-`, longest spelling of a prefix first.
const NUM_OFFSETS: [(&[u8], Std); 5] = [
    (b"-070000", Std::NumSecondsTz),
    (b"-07:00:00", Std::NumColonSecondsTz),
    (b"-0700", Std::NumTz),
    (b"-07:00", Std::NumColonTz),
    (b"-07", Std::NumShortTz),
];

/// The offset elements that start with `Z`, longest spelling of a prefix first.
const ISO_OFFSETS: [(&[u8], Std); 5] = [
    (b"Z070000", Std::Iso8601SecondsTz),
    (b"Z07:00:00", Std::Iso8601ColonSecondsTz),
    (b"Z0700", Std::Iso8601Tz),
    (b"Z07:00", Std::Iso8601ColonTz),
    (b"Z07", Std::Iso8601ShortTz),
];

/// An element of a layout found at some place: what it is, where its text starts and how long the text is.
type Found = Option<(Std, usize, usize)>;

/// The element of the layout whose text starts at byte `i`, or starts one byte on for `_2006`.
fn element_at(layout: &[u8], i: usize) -> Found {
    let has = |at: usize, w: &[u8]| layout[at..].starts_with(w);
    let hit = |std: Std, len: usize| Some((std, i, len));
    match layout[i] {
        b'J' if has(i, b"Jan") => {
            if has(i, b"January") {
                hit(Std::LongMonth, 7)
            } else if !starts_with_lower(&layout[i + 3..]) {
                hit(Std::Month, 3)
            } else {
                None
            }
        }
        b'M' => {
            if has(i, b"Monday") {
                hit(Std::LongWeekDay, 6)
            } else if has(i, b"Mon") && !starts_with_lower(&layout[i + 3..]) {
                hit(Std::WeekDay, 3)
            } else if has(i, b"MST") {
                hit(Std::Tz, 3)
            } else {
                None
            }
        }
        b'0' => zero_padded_at(layout, i),
        b'1' => {
            if layout.get(i + 1) == Some(&b'5') {
                hit(Std::Hour, 2)
            } else {
                hit(Std::NumMonth, 1)
            }
        }
        b'2' => {
            if has(i, b"2006") {
                hit(Std::LongYear, 4)
            } else {
                hit(Std::Day, 1)
            }
        }
        b'_' => underscore_at(layout, i),
        b'3' => hit(Std::Hour12, 1),
        b'4' => hit(Std::Minute, 1),
        b'5' => hit(Std::Second, 1),
        b'P' if has(i, b"PM") => hit(Std::Pm, 2),
        b'p' if has(i, b"pm") => hit(Std::PmLower, 2),
        b'-' => offset_at(&NUM_OFFSETS, layout, i),
        b'Z' => offset_at(&ISO_OFFSETS, layout, i),
        b'.' | b',' => fraction_at(layout, i),
        _ => None,
    }
}

/// `01` to `06` and `002`.
fn zero_padded_at(layout: &[u8], i: usize) -> Found {
    if let Some(&digit @ b'1'..=b'6') = layout.get(i + 1) {
        let std = [
            Std::ZeroMonth,
            Std::ZeroDay,
            Std::ZeroHour12,
            Std::ZeroMinute,
            Std::ZeroSecond,
            Std::Year,
        ][usize::from(digit - b'1')];
        Some((std, i, 2))
    } else if layout[i..].starts_with(b"002") {
        Some((Std::ZeroYearDay, i, 3))
    } else {
        None
    }
}

/// `_2`, `__2` and `_2006`, where the underscore stays text.
fn underscore_at(layout: &[u8], i: usize) -> Found {
    if layout.get(i + 1) == Some(&b'2') {
        if layout[i + 1..].starts_with(b"2006") {
            Some((Std::LongYear, i + 1, 4))
        } else {
            Some((Std::UnderDay, i, 2))
        }
    } else if layout[i..].starts_with(b"__2") {
        Some((Std::UnderYearDay, i, 3))
    } else {
        None
    }
}

fn offset_at(table: &[(&[u8], Std)], layout: &[u8], i: usize) -> Found {
    table
        .iter()
        .find(|(text, _)| layout[i..].starts_with(text))
        .map(|&(text, std)| (std, i, text.len()))
}

/// A fraction of a second: a separator and a run of `0` or of `9` that no digit follows.
fn fraction_at(layout: &[u8], i: usize) -> Found {
    let digit = *layout.get(i + 1).filter(|d| matches!(d, b'0' | b'9'))?;
    let end = i + 1 + layout[i + 1..].iter().take_while(|&&c| c == digit).count();
    if is_digit_at(layout, end) {
        return None;
    }
    let n = (end - (i + 1)) & 0xFFF;
    let comma = layout[i] == b',';
    let std = if digit == b'0' {
        Std::Frac0(n, comma)
    } else {
        Std::Frac9(n, comma)
    };
    Some((std, i, end - i))
}

/// The text before the next element of the layout, the element, and the text after it.
fn next_chunk(layout: &[u8]) -> (&[u8], Option<Std>, &[u8]) {
    for i in 0..layout.len() {
        if let Some((std, start, len)) = element_at(layout, i) {
            return (&layout[..start], Some(std), &layout[start + len..]);
        }
    }
    (layout, None, &[])
}

/// Appends `x` in decimal, with a sign when it is negative, padded with zeros to `width` digits.
fn append_int(b: &mut Vec<u8>, x: i64, width: usize) {
    let mut u = x as u64;
    if x < 0 {
        b.push(b'-');
        u = u.wrapping_neg();
    }
    let digits = u.to_string();
    for _ in digits.len()..width {
        b.push(b'0');
    }
    b.extend_from_slice(digits.as_bytes());
}

fn append_nano(b: &mut Vec<u8>, nanosec: i32, digits: usize, comma: bool, trim: bool) {
    if trim && (digits == 0 || nanosec == 0) {
        return;
    }
    let sep = if comma { b',' } else { b'.' };
    b.push(sep);
    let mut nine = Vec::new();
    append_int(&mut nine, i64::from(nanosec), 9);
    nine.truncate(digits.min(9));
    b.extend_from_slice(&nine);
    if trim {
        while b.last() == Some(&b'0') {
            b.pop();
        }
        if b.last() == Some(&sep) {
            b.pop();
        }
    }
}

/// A time as the calendar fields a layout can ask for.
struct Broken<'a> {
    time: &'a Time,
    zone: ZoneInfo,
    days: u64,
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    min: i64,
    sec: i64,
}

impl<'a> Broken<'a> {
    fn new(time: &'a Time) -> Self {
        let zone = time.zone();
        let abs = time.abs_sec(zone.offset);
        let days = abs / 86_400;
        let (year, month, day) = days_to_date(days);
        let (hour, min, sec) = clock(abs);
        Broken {
            time,
            zone,
            days,
            year,
            month,
            day,
            hour,
            min,
            sec,
        }
    }

    fn write(&self, b: &mut Vec<u8>, std: Std) {
        match std {
            Std::Year => append_int(b, self.year.wrapping_abs() % 100, 2),
            Std::LongYear => append_int(b, self.year, 4),
            Std::Month => {
                b.extend_from_slice(&LONG_MONTHS[(self.month - 1) as usize].as_bytes()[..3])
            }
            Std::LongMonth => {
                b.extend_from_slice(LONG_MONTHS[(self.month - 1) as usize].as_bytes())
            }
            Std::NumMonth => append_int(b, self.month, 0),
            Std::ZeroMonth => append_int(b, self.month, 2),
            Std::WeekDay => b.extend_from_slice(&LONG_DAYS[weekday(self.days)].as_bytes()[..3]),
            Std::LongWeekDay => b.extend_from_slice(LONG_DAYS[weekday(self.days)].as_bytes()),
            Std::Day => append_int(b, self.day, 0),
            Std::UnderDay => {
                if self.day < 10 {
                    b.push(b' ');
                }
                append_int(b, self.day, 0);
            }
            Std::ZeroDay => append_int(b, self.day, 2),
            Std::UnderYearDay => {
                let (_, yday) = days_to_year_yday(self.days);
                if yday < 100 {
                    b.push(b' ');
                    if yday < 10 {
                        b.push(b' ');
                    }
                }
                append_int(b, yday, 0);
            }
            Std::ZeroYearDay => append_int(b, days_to_year_yday(self.days).1, 3),
            Std::Hour => append_int(b, self.hour, 2),
            Std::Hour12 | Std::ZeroHour12 => {
                let hr = match self.hour % 12 {
                    0 => 12,
                    h => h,
                };
                append_int(b, hr, if std == Std::Hour12 { 0 } else { 2 });
            }
            Std::Minute => append_int(b, self.min, 0),
            Std::ZeroMinute => append_int(b, self.min, 2),
            Std::Second => append_int(b, self.sec, 0),
            Std::ZeroSecond => append_int(b, self.sec, 2),
            Std::Pm => b.extend_from_slice(if self.hour >= 12 { b"PM" } else { b"AM" }),
            Std::PmLower => b.extend_from_slice(if self.hour >= 12 { b"pm" } else { b"am" }),
            Std::Iso8601Tz
            | Std::Iso8601ColonTz
            | Std::Iso8601SecondsTz
            | Std::Iso8601ShortTz
            | Std::Iso8601ColonSecondsTz
            | Std::NumTz
            | Std::NumColonTz
            | Std::NumSecondsTz
            | Std::NumShortTz
            | Std::NumColonSecondsTz => self.write_offset(b, std),
            Std::Tz => self.write_zone_abbreviation(b),
            Std::Frac0(n, comma) => append_nano(b, self.time.nsec, n, comma, false),
            Std::Frac9(n, comma) => append_nano(b, self.time.nsec, n, comma, true),
        }
    }

    /// The offset from UTC as an offset element spells it; the `Z` elements write `Z` for UTC itself.
    fn write_offset(&self, b: &mut Vec<u8>, std: Std) {
        let offset = self.zone.offset;
        if offset == 0 && std.is_iso8601() {
            b.push(b'Z');
            return;
        }
        let mut zone_min = i64::from(offset) / 60;
        let mut abs_offset = i64::from(offset);
        if zone_min < 0 {
            b.push(b'-');
            zone_min = -zone_min;
            abs_offset = -abs_offset;
        } else {
            b.push(b'+');
        }
        append_int(b, zone_min / 60, 2);
        let colon = matches!(
            std,
            Std::Iso8601ColonTz
                | Std::NumColonTz
                | Std::Iso8601ColonSecondsTz
                | Std::NumColonSecondsTz
        );
        if colon {
            b.push(b':');
        }
        if !matches!(std, Std::NumShortTz | Std::Iso8601ShortTz) {
            append_int(b, zone_min % 60, 2);
        }
        if matches!(
            std,
            Std::Iso8601SecondsTz
                | Std::NumSecondsTz
                | Std::NumColonSecondsTz
                | Std::Iso8601ColonSecondsTz
        ) {
            if matches!(std, Std::NumColonSecondsTz | Std::Iso8601ColonSecondsTz) {
                b.push(b':');
            }
            append_int(b, abs_offset % 60, 2);
        }
    }

    /// The name of the zone, or `+hhmm` for a zone that has none.
    fn write_zone_abbreviation(&self, b: &mut Vec<u8>) {
        if !self.zone.name.is_empty() {
            b.extend_from_slice(self.zone.name.as_bytes());
            return;
        }
        let mut zone_min = i64::from(self.zone.offset) / 60;
        if zone_min < 0 {
            b.push(b'-');
            zone_min = -zone_min;
        } else {
            b.push(b'+');
        }
        append_int(b, zone_min / 60, 2);
        append_int(b, zone_min % 60, 2);
    }
}

/// The time written as `layout` says.
pub(super) fn format(t: &Time, layout: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(layout.len() + 10);
    let broken = Broken::new(t);
    let mut layout = layout;
    while !layout.is_empty() {
        let (prefix, std, suffix) = next_chunk(layout);
        b.extend_from_slice(prefix);
        let Some(std) = std else {
            break;
        };
        layout = suffix;
        broken.write(&mut b, std);
    }
    b
}

/// The time as RFC 3339 writes it, without fractions.
pub(super) fn format_rfc3339(t: &Time) -> Vec<u8> {
    format(t, RFC3339)
}

/// The text as the messages of this module show it: in double quotes, a quote or backslash escaped, and every byte of
/// a character outside printable ASCII as `\x` and two hex digits.
pub(super) fn quote(s: &[u8]) -> Vec<u8> {
    let mut out = vec![b'"'];
    let mut i = 0;
    while i < s.len() {
        let (c, w) = decode(&s[i..]);
        if !(0x20..0x80).contains(&c) {
            let width = if c == 0xFFFD {
                if i + 2 < s.len() && s[i..i + 3] == [0xEF, 0xBF, 0xBD] {
                    3
                } else {
                    1
                }
            } else {
                w
            };
            for &byte in &s[i..i + width] {
                out.extend_from_slice(b"\\x");
                out.push(b"0123456789abcdef"[usize::from(byte >> 4)]);
                out.push(b"0123456789abcdef"[usize::from(byte & 0xF)]);
            }
            i += w.max(width);
            continue;
        }
        if c == 0x22 || c == 0x5C {
            out.push(b'\\');
        }
        out.push(s[i]);
        i += 1;
    }
    out.push(b'"');
    out
}

/// The character at the start of `s` and its width; an invalid byte is U+FFFD of width 1.
fn decode(s: &[u8]) -> (u32, usize) {
    match std::str::from_utf8(&s[..s.len().min(4)]) {
        Ok(text) => text
            .chars()
            .next()
            .map_or((0xFFFD, 1), |c| (c as u32, c.len_utf8())),
        Err(e) if e.valid_up_to() > 0 => {
            let text = std::str::from_utf8(&s[..e.valid_up_to()]).unwrap_or("");
            text.chars()
                .next()
                .map_or((0xFFFD, 1), |c| (c as u32, c.len_utf8()))
        }
        Err(_) => (0xFFFD, 1),
    }
}

/// A value the layout does not describe: what was being read and where, in the words of the reference.
struct ParseError {
    layout: Vec<u8>,
    value: Vec<u8>,
    layout_elem: Vec<u8>,
    value_elem: Vec<u8>,
    message: Vec<u8>,
}

impl ParseError {
    fn text(&self) -> Vec<u8> {
        let mut out = b"parsing time ".to_vec();
        out.extend(quote(&self.value));
        if self.message.is_empty() {
            out.extend_from_slice(b" as ");
            out.extend(quote(&self.layout));
            out.extend_from_slice(b": cannot parse ");
            out.extend(quote(&self.value_elem));
            out.extend_from_slice(b" as ");
            out.extend(quote(&self.layout_elem));
        } else {
            out.extend_from_slice(&self.message);
        }
        out
    }
}

/// Two digits, or one when `fixed` is false.
fn getnum(s: &[u8], fixed: bool) -> Option<(i64, &[u8])> {
    if !is_digit_at(s, 0) {
        return None;
    }
    if !is_digit_at(s, 1) {
        if fixed {
            return None;
        }
        return Some((i64::from(s[0] - b'0'), &s[1..]));
    }
    Some((
        i64::from(s[0] - b'0') * 10 + i64::from(s[1] - b'0'),
        &s[2..],
    ))
}

/// Takes the literal text `prefix` off the front of `value`; a space in the prefix stands for any run of spaces.
fn skip<'a>(mut value: &'a [u8], mut prefix: &[u8]) -> Result<&'a [u8], &'a [u8]> {
    while let Some(&p) = prefix.first() {
        if p == b' ' {
            if value.first().is_some_and(|&v| v != b' ') {
                return Err(value);
            }
            prefix = &prefix[prefix.iter().take_while(|&&c| c == b' ').count()..];
            value = &value[value.iter().take_while(|&&c| c == b' ').count()..];
            continue;
        }
        if value.first() != Some(&p) {
            return Err(value);
        }
        prefix = &prefix[1..];
        value = &value[1..];
    }
    Ok(value)
}

/// `[0-9]*` at the start of `s` and what follows it; `None` when the number does not fit.
fn leading_int(s: &[u8]) -> Option<(u64, &[u8])> {
    let mut x: u64 = 0;
    let mut i = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        if x > (1u64 << 63) / 10 {
            return None;
        }
        x = x * 10 + u64::from(s[i] - b'0');
        if x > 1u64 << 63 {
            return None;
        }
        i += 1;
    }
    Some((x, &s[i..]))
}

/// A whole number with an optional sign, and nothing else.
fn atoi(s: &[u8]) -> Option<i64> {
    let (neg, digits) = match s.first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let (q, rest) = leading_int(digits)?;
    if !rest.is_empty() {
        return None;
    }
    let x = q as i64;
    Some(if neg { x.wrapping_neg() } else { x })
}

/// One to three digits, or exactly three when `fixed` is set.
fn getnum3(s: &[u8], fixed: bool) -> Option<(i64, &[u8])> {
    let mut n = 0i64;
    let mut i = 0;
    while i < 3 && is_digit_at(s, i) {
        n = n * 10 + i64::from(s[i] - b'0');
        i += 1;
    }
    if i == 0 || (fixed && i != 3) {
        return None;
    }
    Some((n, &s[i..]))
}

/// The first name of `names`, or of its first three letters when `short`, that `value` starts with, ignoring ASCII
/// case, and what follows it.
fn lookup<'a>(names: &[&str], short: bool, value: &'a [u8]) -> Option<(usize, &'a [u8])> {
    for (i, name) in names.iter().enumerate() {
        let name = if short { &name[..3] } else { name };
        let n = name.len();
        if value.len() >= n && value[..n].eq_ignore_ascii_case(name.as_bytes()) {
            return Some((i, &value[n..]));
        }
    }
    None
}

/// The nanoseconds of a fraction of a second that starts with its separator and is `nbytes` long: the number, and
/// the range message when it is negative. `None` when the text is not a number.
fn parse_nanoseconds(value: &[u8], mut nbytes: usize) -> Option<(i64, &'static str)> {
    if !matches!(value[0], b',' | b'.') {
        return None;
    }
    if nbytes > 10 {
        nbytes = 10;
    }
    let mut ns = atoi(&value[1..nbytes])?;
    if ns < 0 {
        return Some((ns, "fractional second"));
    }
    for _ in 0..10 - nbytes {
        ns = ns.wrapping_mul(10);
    }
    Some((ns, ""))
}

/// The length of a signed offset such as `+03` or `-04` at the start of `value`, or 0.
fn parse_signed_offset(value: &[u8]) -> usize {
    if !matches!(value.first(), Some(b'-' | b'+')) {
        return 0;
    }
    match leading_int(&value[1..]) {
        Some((x, rest)) if rest.len() != value.len() - 1 && x <= 23 => value.len() - rest.len(),
        _ => 0,
    }
}

/// The length of a zone name at the start of `value`, if it looks like one: names are made up by people, so this
/// only looks for a run of capital letters, and the few names that are not.
fn parse_time_zone(value: &[u8]) -> Option<usize> {
    if value.len() < 3 {
        return None;
    }
    if value.starts_with(b"ChST") || value.starts_with(b"MeST") {
        return Some(4);
    }
    if value.starts_with(b"GMT") {
        let rest = &value[3..];
        return Some(
            3 + if rest.is_empty() {
                0
            } else {
                parse_signed_offset(rest)
            },
        );
    }
    if matches!(value[0], b'+' | b'-') {
        return Some(parse_signed_offset(value)).filter(|&n| n > 0);
    }
    let upper = value
        .iter()
        .take(6)
        .take_while(|c| c.is_ascii_uppercase())
        .count();
    match upper {
        5 if value[4] == b'T' => Some(5),
        4 if value[3] == b'T' || value.starts_with(b"WITA") => Some(4),
        3 => Some(3),
        _ => None,
    }
}

fn days_before(month: i64) -> i64 {
    const BEFORE: [i64; 13] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334, 365];
    BEFORE[(month - 1) as usize]
}

/// The layout and the value being read, for the words of a refusal.
struct Source<'a> {
    layout: &'a [u8],
    value: &'a [u8],
}

impl Source<'_> {
    fn refuse(&self, layout_elem: &[u8], value_elem: &[u8], message: &[u8]) -> Vec<u8> {
        ParseError {
            layout: self.layout.to_vec(),
            value: self.value.to_vec(),
            layout_elem: layout_elem.to_vec(),
            value_elem: value_elem.to_vec(),
            message: message.to_vec(),
        }
        .text()
    }
}

/// Whether `value` starts with a separator and a digit: a fraction of a second.
fn starts_fraction(value: &[u8]) -> bool {
    value.len() >= 2 && matches!(value[0], b'.' | b',') && is_digit_at(value, 1)
}

/// The length of the fraction at the start of `value`: the separator and its digits.
fn fraction_len(value: &[u8]) -> usize {
    1 + value[1..].iter().take_while(|c| c.is_ascii_digit()).count()
}

/// The sign, hours, minutes and seconds of an offset as its element spells it; a part it leaves out is `00`.
fn offset_fields(text: &[u8]) -> (u8, &[u8], &[u8], &[u8]) {
    let (hh, mm, ss): (&[u8], &[u8], &[u8]) = match text.len() {
        6 => (&text[1..3], &text[4..6], b"00"),
        3 => (&text[1..3], b"00", b"00"),
        9 => (&text[1..3], &text[4..6], &text[7..9]),
        7 => (&text[1..3], &text[3..5], &text[5..7]),
        _ => (&text[1..3], &text[3..5], b"00"),
    };
    (text[0], hh, mm, ss)
}

/// What the elements of a layout have given so far.
struct Parsed {
    year: i64,
    month: i64,
    day: i64,
    yday: i64,
    hour: i64,
    min: i64,
    sec: i64,
    nsec: i64,
    am_set: bool,
    pm_set: bool,
    z_utc: bool,
    zone_offset: i64,
    zone_name: Vec<u8>,
    /// What the element just read has out of range; empty when it is in range. The caller looks at it right after
    /// each element, so it is empty when an element starts.
    range_err: &'static str,
}

impl Parsed {
    fn new() -> Self {
        Parsed {
            year: 0,
            month: -1,
            day: -1,
            yday: -1,
            hour: 0,
            min: 0,
            sec: 0,
            nsec: 0,
            am_set: false,
            pm_set: false,
            z_utc: false,
            zone_offset: -1,
            zone_name: Vec::new(),
            range_err: "",
        }
    }

    /// Reads the element `std` from the front of `value`, and gives what follows it; `None` when the value does
    /// not hold the element. `layout` is what follows the element in the layout.
    fn read<'v>(&mut self, std: Std, value: &'v [u8], layout: &[u8]) -> Option<&'v [u8]> {
        match std {
            Std::Year => self.short_year(value),
            Std::LongYear => self.long_year(value),
            Std::Month | Std::LongMonth => {
                let (m, rest) = lookup(&LONG_MONTHS, std == Std::Month, value)?;
                self.month = m as i64 + 1;
                Some(rest)
            }
            Std::NumMonth | Std::ZeroMonth => {
                let (m, rest) = self.bounded(value, std == Std::ZeroMonth, 1..=12, "month")?;
                self.month = m;
                Some(rest)
            }
            Std::WeekDay | Std::LongWeekDay => {
                lookup(&LONG_DAYS, std == Std::WeekDay, value).map(|(_, rest)| rest)
            }
            Std::Day | Std::UnderDay | Std::ZeroDay => self.day_of_month(std, value),
            Std::UnderYearDay | Std::ZeroYearDay => self.day_of_year(std, value),
            Std::Hour => {
                let (h, rest) = self.bounded(value, false, 0..=23, "hour")?;
                self.hour = h;
                Some(rest)
            }
            Std::Hour12 | Std::ZeroHour12 => {
                let (h, rest) = self.bounded(value, std == Std::ZeroHour12, 0..=12, "hour")?;
                self.hour = h;
                Some(rest)
            }
            Std::Minute | Std::ZeroMinute => {
                let (m, rest) = self.bounded(value, std == Std::ZeroMinute, 0..=59, "minute")?;
                self.min = m;
                Some(rest)
            }
            Std::Second | Std::ZeroSecond => self.second(std == Std::ZeroSecond, value, layout),
            Std::Pm | Std::PmLower => self.meridiem(std == Std::PmLower, value),
            Std::Iso8601Tz
            | Std::Iso8601ShortTz
            | Std::Iso8601ColonTz
            | Std::Iso8601SecondsTz
            | Std::Iso8601ColonSecondsTz
            | Std::NumTz
            | Std::NumShortTz
            | Std::NumColonTz
            | Std::NumSecondsTz
            | Std::NumColonSecondsTz => self.numeric_zone(std, value),
            Std::Tz => self.zone_abbreviation(value),
            Std::Frac0(digits, _) => {
                let n = 1 + digits;
                if value.len() < n {
                    return None;
                }
                self.fraction(value, n)?;
                Some(&value[n..])
            }
            Std::Frac9(..) => {
                if !starts_fraction(value) {
                    return Some(value);
                }
                let n = fraction_len(value);
                self.fraction(value, n)?;
                Some(&value[n..])
            }
        }
    }

    /// A number of one or two digits, two when `fixed`; a number outside `allowed` is the range error `what`.
    fn bounded<'v>(
        &mut self,
        value: &'v [u8],
        fixed: bool,
        allowed: std::ops::RangeInclusive<i64>,
        what: &'static str,
    ) -> Option<(i64, &'v [u8])> {
        let (n, rest) = getnum(value, fixed)?;
        if !allowed.contains(&n) {
            self.range_err = what;
        }
        Some((n, rest))
    }

    fn short_year<'v>(&mut self, value: &'v [u8]) -> Option<&'v [u8]> {
        let (digits, rest) = value.split_at_checked(2)?;
        let y = atoi(digits)?;
        self.year = y + if y >= 69 { 1900 } else { 2000 };
        Some(rest)
    }

    fn long_year<'v>(&mut self, value: &'v [u8]) -> Option<&'v [u8]> {
        if !is_digit_at(value, 0) {
            return None;
        }
        let (digits, rest) = value.split_at_checked(4)?;
        self.year = atoi(digits)?;
        Some(rest)
    }

    fn day_of_month<'v>(&mut self, std: Std, value: &'v [u8]) -> Option<&'v [u8]> {
        let value = if std == Std::UnderDay {
            value.strip_prefix(b" ").unwrap_or(value)
        } else {
            value
        };
        let (d, rest) = getnum(value, std == Std::ZeroDay)?;
        self.day = d;
        Some(rest)
    }

    fn day_of_year<'v>(&mut self, std: Std, value: &'v [u8]) -> Option<&'v [u8]> {
        let mut value = value;
        if std == Std::UnderYearDay {
            for _ in 0..2 {
                value = value.strip_prefix(b" ").unwrap_or(value);
            }
        }
        let (d, rest) = getnum3(value, std == Std::ZeroYearDay)?;
        self.yday = d;
        Some(rest)
    }

    /// Seconds, and a fraction that follows them unless the layout has an element for it.
    fn second<'v>(&mut self, fixed: bool, value: &'v [u8], layout: &[u8]) -> Option<&'v [u8]> {
        let (s, rest) = self.bounded(value, fixed, 0..=59, "second")?;
        self.sec = s;
        if !self.range_err.is_empty() || !starts_fraction(rest) {
            return Some(rest);
        }
        let (_, next, _) = next_chunk(layout);
        if matches!(next, Some(Std::Frac0(..) | Std::Frac9(..))) {
            return Some(rest);
        }
        let n = fraction_len(rest);
        self.fraction(rest, n)?;
        Some(&rest[n..])
    }

    /// Reads the `n` bytes at the start of `value` as a fraction of a second.
    fn fraction(&mut self, value: &[u8], n: usize) -> Option<()> {
        let (ns, range) = parse_nanoseconds(value, n)?;
        self.nsec = ns;
        self.range_err = range;
        Some(())
    }

    fn meridiem<'v>(&mut self, lower: bool, value: &'v [u8]) -> Option<&'v [u8]> {
        let (text, rest) = value.split_at_checked(2)?;
        let (pm, am): (&[u8], &[u8]) = if lower {
            (b"pm", b"am")
        } else {
            (b"PM", b"AM")
        };
        if text == pm {
            self.pm_set = true;
        } else if text == am {
            self.am_set = true;
        } else {
            return None;
        }
        Some(rest)
    }

    /// An offset from UTC such as `+05:30`, or `Z` where the element allows it.
    fn numeric_zone<'v>(&mut self, std: Std, value: &'v [u8]) -> Option<&'v [u8]> {
        if std.is_iso8601() && value.first() == Some(&b'Z') {
            self.z_utc = true;
            return Some(&value[1..]);
        }
        // How much of the value the sign, hours, minutes and seconds take.
        let (need, colon) = match std {
            Std::Iso8601ColonTz | Std::NumColonTz => (6, true),
            Std::NumShortTz | Std::Iso8601ShortTz => (3, false),
            Std::Iso8601ColonSecondsTz | Std::NumColonSecondsTz => (9, true),
            Std::Iso8601SecondsTz | Std::NumSecondsTz => (7, false),
            _ => (5, false),
        };
        if value.len() < need || (colon && (value[3] != b':' || (need == 9 && value[6] != b':'))) {
            return None;
        }
        let (sign, hh, mm, ss) = offset_fields(&value[..need]);
        let num = |t: &[u8]| getnum(t, true).map(|(n, _)| n);
        let (hr, mi, se) = (num(hh), num(mm), num(ss));
        let mut bad = hr.is_none() || mi.is_none() || se.is_none();
        let (hr, mi, se) = (hr.unwrap_or(0), mi.unwrap_or(0), se.unwrap_or(0));
        if hr > 24 {
            self.range_err = "time zone offset hour";
        }
        if mi > 60 {
            self.range_err = "time zone offset minute";
        }
        if se > 60 {
            self.range_err = "time zone offset second";
        }
        self.zone_offset = (hr * 60 + mi) * 60 + se;
        match sign {
            b'+' => {}
            b'-' => self.zone_offset = -self.zone_offset,
            _ => bad = true,
        }
        (!bad).then(|| &value[need..])
    }

    fn zone_abbreviation<'v>(&mut self, value: &'v [u8]) -> Option<&'v [u8]> {
        if let Some(rest) = value.strip_prefix(b"UTC") {
            self.z_utc = true;
            return Some(rest);
        }
        let n = parse_time_zone(value)?;
        self.zone_name = value[..n].to_vec();
        Some(&value[n..])
    }

    /// The time the fields describe, once the whole value is read.
    fn into_time(mut self, source: &Source<'_>) -> Result<Time, Vec<u8>> {
        if self.pm_set && self.hour < 12 {
            self.hour += 12;
        } else if self.am_set && self.hour == 12 {
            self.hour = 0;
        }
        if self.yday >= 0 {
            self.apply_day_of_year(source)?;
        } else {
            if self.month < 0 {
                self.month = 1;
            }
            if self.day < 0 {
                self.day = 1;
            }
        }
        if self.day < 1 || self.day > days_in(self.month, self.year) {
            return Err(source.refuse(b"", b"", b": day out of range"));
        }
        Ok(self.in_zone())
    }

    /// Takes the month and day from the day of the year, and checks them against the ones the layout read.
    fn apply_day_of_year(&mut self, source: &Source<'_>) -> Result<(), Vec<u8>> {
        let mut yday = self.yday;
        let (mut m, mut d) = (0i64, 0i64);
        if is_leap(self.year) {
            if yday == 31 + 29 {
                m = 2;
                d = 29;
            } else if yday > 31 + 29 {
                yday -= 1;
            }
        }
        if !(1..=365).contains(&yday) {
            return Err(source.refuse(b"", b"", b": day-of-year out of range"));
        }
        if m == 0 {
            m = (yday - 1) / 31 + 1;
            if days_before(m + 1) < yday {
                m += 1;
            }
            d = yday - days_before(m);
        }
        if self.month >= 0 && self.month != m {
            return Err(source.refuse(b"", b"", b": day-of-year does not match month"));
        }
        self.month = m;
        if self.day >= 0 && self.day != d {
            return Err(source.refuse(b"", b"", b": day-of-year does not match day"));
        }
        self.day = d;
        Ok(())
    }

    fn at(&self, loc: Loc) -> Time {
        date(
            self.year, self.month, self.day, self.hour, self.min, self.sec, self.nsec, loc,
        )
    }

    fn in_zone(&self) -> Time {
        if self.z_utc {
            return self.at(Loc::Utc);
        }
        if self.zone_offset != -1 {
            return self.in_offset_zone();
        }
        if !self.zone_name.is_empty() {
            return self.in_named_zone();
        }
        self.at(Loc::Utc)
    }

    /// The fields were written as local time with an offset: the host's zone when it has that offset then.
    fn in_offset_zone(&self) -> Time {
        let mut t = self
            .at(Loc::Utc)
            .add(-self.zone_offset.wrapping_mul(1_000_000_000));
        let info = host_lookup(t.unix_sec());
        let named = String::from_utf8_lossy(&self.zone_name).into_owned();
        if i64::from(info.offset) == self.zone_offset
            && (self.zone_name.is_empty() || info.name == named)
        {
            t.loc = Loc::Local;
        } else if self.zone_name.is_empty() {
            t.loc = Loc::Fixed(self.zone_offset as i32);
        } else {
            t.loc = Loc::Named(self.zone_offset as i32, named.into());
        }
        t
    }

    /// The fields were written as local time in a zone known by its abbreviation only.
    fn in_named_zone(&self) -> Time {
        let mut t = self.at(Loc::Utc);
        let named = String::from_utf8_lossy(&self.zone_name).into_owned();
        if let Some(offset) = host_lookup_name(&named, t.unix_sec()) {
            t = t.add(-i64::from(offset).wrapping_mul(1_000_000_000));
            t.loc = Loc::Local;
            return t;
        }
        let hours = if self.zone_name.len() > 3 && self.zone_name.starts_with(b"GMT") {
            atoi(&self.zone_name[3..]).unwrap_or(0) * 3600
        } else {
            0
        };
        t.loc = Loc::Named(hours as i32, named.into());
        t
    }
}

/// Reads `value` as `layout` says, with every element of a layout. On failure the text of the error.
pub(super) fn parse(layout: &[u8], value: &[u8]) -> Result<Time, Vec<u8>> {
    let source = Source { layout, value };
    let (mut layout, mut value) = (layout, value);
    let mut parsed = Parsed::new();
    loop {
        let (prefix, std, suffix) = next_chunk(layout);
        let std_text = &layout[prefix.len()..layout.len() - suffix.len()];
        value = match skip(value, prefix) {
            Ok(v) => v,
            Err(v) => return Err(source.refuse(prefix, v, b"")),
        };
        let Some(std) = std else {
            if !value.is_empty() {
                let mut msg = b": extra text: ".to_vec();
                msg.extend(quote(value));
                return Err(source.refuse(b"", value, &msg));
            }
            break;
        };
        layout = suffix;
        let rest = parsed.read(std, value, layout);
        if !parsed.range_err.is_empty() {
            let msg = format!(": {} out of range", parsed.range_err);
            return Err(source.refuse(std_text, value, msg.as_bytes()));
        }
        match rest {
            Some(rest) => value = rest,
            None => return Err(source.refuse(std_text, value, b"")),
        }
    }
    parsed.into_time(&source)
}

#[cfg(test)]
mod tests;
