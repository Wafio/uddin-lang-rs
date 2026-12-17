//! JSON text to a [`Json`] value, the way a Go decoder that keeps numbers as text reads it: standard JSON, numbers
//! left as written, a name that appears twice keeping its last value, nesting up to 10,000 levels.

use std::collections::HashMap;

use uddin_vm::Json;

/// How deep a document may nest before the reader gives up, as Go's decoder does.
const MAX_DEPTH: usize = 10_000;

enum Open {
    Array(Vec<Json>),
    /// The entries so far, the name whose value is being read, and where each name is among the entries.
    Object(
        Vec<(Vec<u8>, Json)>,
        Option<Vec<u8>>,
        HashMap<Vec<u8>, usize>,
    ),
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip_space(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn word(&mut self, word: &[u8]) -> Option<()> {
        self.text[self.at..]
            .starts_with(word)
            .then(|| self.at += word.len())
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek()? {
            b'0' => self.at += 1,
            b'1'..=b'9' => self.digits(),
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            self.some_digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.some_digits()?;
        }
        let text = std::str::from_utf8(&self.text[start..self.at]).ok()?;
        Some(Json::Number(text.to_owned()))
    }

    fn digits(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
    }

    fn some_digits(&mut self) -> Option<()> {
        let before = self.at;
        self.digits();
        (self.at > before).then_some(())
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        let mut n = 0;
        for &d in digits {
            n = n * 16 + char::from(d).to_digit(16)?;
        }
        self.at += 4;
        Some(n)
    }

    /// A string, from its opening quote. An invalid UTF-8 byte and a lone surrogate escape each become U+FFFD.
    fn string(&mut self) -> Option<Vec<u8>> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let c = self.peek()?;
            self.at += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = self.peek()?;
                    self.at += 1;
                    match e {
                        b'"' | b'\\' | b'/' => out.push(e),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let mut code = self.hex4()?;
                            if (0xD800..0xDC00).contains(&code)
                                && self.text[self.at..].starts_with(b"\\u")
                            {
                                let save = self.at;
                                self.at += 2;
                                match self.hex4() {
                                    Some(low) if (0xDC00..0xE000).contains(&low) => {
                                        code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    }
                                    _ => self.at = save,
                                }
                            }
                            let c = char::from_u32(code).unwrap_or('\u{FFFD}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return None,
                    }
                }
                0..=0x1F => return None,
                0x20..=0x7F => out.push(c),
                _ => {
                    let rest = &self.text[self.at - 1..];
                    let (r, w) = uddin_vm::decode_rune(rest);
                    if r == 0xFFFD && w == 1 {
                        out.extend_from_slice("\u{FFFD}".as_bytes());
                    } else {
                        out.extend_from_slice(&rest[..w]);
                        self.at += w - 1;
                    }
                }
            }
        }
    }
}

fn add(open: &mut [Open], value: Json) -> Option<Json> {
    match open.last_mut() {
        None => Some(value),
        Some(Open::Array(items)) => {
            items.push(value);
            None
        }
        Some(Open::Object(entries, key, index)) => {
            let k = key.take()?;
            match index.get(&k) {
                Some(&at) => entries[at].1 = value,
                None => {
                    index.insert(k.clone(), entries.len());
                    entries.push((k, value));
                }
            }
            None
        }
    }
}

/// What a container that opens leaves: the whole value when it is empty, or a container that is now open.
enum Opened {
    Empty(Json),
    Open,
}

/// What follows a value: the document when it ends there, or the next member or element.
enum Next {
    More,
    Done(Json),
}

/// Sets the name whose value is read next in the object that is open.
fn set_key(open: &mut [Open], name: Vec<u8>) {
    if let Some(Open::Object(_, key, _)) = open.last_mut() {
        *key = Some(name);
    }
}

impl Reader<'_> {
    /// A member's name and the `:` after it.
    fn member_name(&mut self) -> Option<Vec<u8>> {
        if self.peek() != Some(b'"') {
            return None;
        }
        let name = self.string()?;
        self.skip_space();
        if self.peek() != Some(b':') {
            return None;
        }
        self.at += 1;
        Some(name)
    }

    /// An array that starts at the cursor.
    fn open_array(&mut self, open: &mut Vec<Open>) -> Option<Opened> {
        self.at += 1;
        if open.len() >= MAX_DEPTH {
            return None;
        }
        self.skip_space();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Some(Opened::Empty(Json::Array(Vec::new())));
        }
        open.push(Open::Array(Vec::new()));
        Some(Opened::Open)
    }

    /// An object that starts at the cursor, with the name of its first member read.
    fn open_object(&mut self, open: &mut Vec<Open>) -> Option<Opened> {
        self.at += 1;
        if open.len() >= MAX_DEPTH {
            return None;
        }
        self.skip_space();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Some(Opened::Empty(Json::Object(Vec::new())));
        }
        open.push(Open::Object(Vec::new(), None, HashMap::new()));
        let name = self.member_name()?;
        set_key(open, name);
        Some(Opened::Open)
    }

    /// Puts `value` where it belongs, then closes every container the text closes, up to the next member or
    /// element, or the end of the document.
    fn after_value(&mut self, open: &mut Vec<Open>, value: Json) -> Option<Next> {
        let mut done = add(open, value);
        loop {
            if let Some(v) = done {
                self.skip_space();
                return (self.at == self.text.len()).then_some(Next::Done(v));
            }
            self.skip_space();
            match (self.peek()?, open.last()?) {
                (b',', Open::Array(_)) => {
                    self.at += 1;
                    return Some(Next::More);
                }
                (b',', Open::Object(..)) => {
                    self.at += 1;
                    self.skip_space();
                    let name = self.member_name()?;
                    set_key(open, name);
                    return Some(Next::More);
                }
                (b']', Open::Array(_)) | (b'}', Open::Object(..)) => {
                    self.at += 1;
                    let closed = match open.pop()? {
                        Open::Array(items) => Json::Array(items),
                        Open::Object(entries, ..) => Json::Object(entries),
                    };
                    done = add(open, closed);
                }
                _ => return None,
            }
        }
    }
}

/// The value `text` holds, or `None` when it is not one JSON document.
pub fn parse_json(text: &[u8]) -> Option<Json> {
    let mut r = Reader { text, at: 0 };
    let mut open: Vec<Open> = Vec::new();
    loop {
        r.skip_space();
        // A value starts here, or a container opens.
        let value = match r.peek()? {
            b'[' => match r.open_array(&mut open)? {
                Opened::Empty(value) => value,
                Opened::Open => continue,
            },
            b'{' => match r.open_object(&mut open)? {
                Opened::Empty(value) => value,
                Opened::Open => continue,
            },
            b'"' => Json::String(r.string()?),
            b't' => {
                r.word(b"true")?;
                Json::Bool(true)
            }
            b'f' => {
                r.word(b"false")?;
                Json::Bool(false)
            }
            b'n' => {
                r.word(b"null")?;
                Json::Null
            }
            _ => r.number()?,
        };
        if let Next::Done(document) = r.after_value(&mut open, value)? {
            return Some(document);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Json {
        Json::Number(s.to_owned())
    }

    #[test]
    fn reads_a_document_with_numbers_as_written() {
        let got = parse_json(
            br#" {"a": [1, 2.50, -0, 1e400, 1E+2], "b": {"c": null}, "a": "x\u00e9\ud83d\ude00"} "#,
        );
        let want = Json::Object(vec![
            (
                b"a".to_vec(),
                Json::String("x\u{e9}\u{1F600}".as_bytes().to_vec()),
            ),
            (
                b"b".to_vec(),
                Json::Object(vec![(b"c".to_vec(), Json::Null)]),
            ),
        ]);
        assert_eq!(got, Some(want));
        assert_eq!(
            parse_json(b"[1, 2.50, -0, 1e400, 1E+2]"),
            Some(Json::Array(vec![
                n("1"),
                n("2.50"),
                n("-0"),
                n("1e400"),
                n("1E+2")
            ]))
        );
    }

    #[test]
    fn refuses_what_is_not_json() {
        for bad in [
            "",
            "[",
            "[1,]",
            "{\"a\"}",
            "01",
            "1.",
            "-",
            "+1",
            "nul",
            "[1] x",
            "'a'",
            "\"a",
            "{1:2}",
            "[\"\\x\"]",
            "[\"\n\"]",
            "{\"a\":1,}",
        ] {
            assert_eq!(parse_json(bad.as_bytes()), None, "{bad:?}");
        }
    }

    #[test]
    fn an_object_of_many_names_is_read_in_linear_time() {
        let names: Vec<String> = (0..20_000).map(|i| format!("\"k{i}\":1")).collect();
        let text = format!("{{{},\"k5\":2}}", names.join(","));
        let parsed = parse_json(text.as_bytes()).expect("a document");
        let Json::Object(entries) = &parsed else {
            panic!("an object");
        };
        assert_eq!(entries.len(), 20_000);
        assert_eq!(entries[5], (b"k5".to_vec(), n("2")));
    }

    #[test]
    fn objects_and_mixed_containers_nest_to_the_same_depth() {
        let objects = |n: usize| format!("{}1{}", "{\"a\":".repeat(n), "}".repeat(n));
        assert!(parse_json(objects(10_000).as_bytes()).is_some());
        assert_eq!(parse_json(objects(10_001).as_bytes()), None);
        let mixed = |n: usize| format!("{}1{}", "[{\"a\":".repeat(n / 2), "}]".repeat(n / 2));
        assert!(parse_json(mixed(10_000).as_bytes()).is_some());
        assert_eq!(parse_json(mixed(10_002).as_bytes()), None);
    }

    #[test]
    fn nesting_has_a_depth_and_frees_without_recursion() {
        let deep = |n: usize| format!("{}1{}", "[".repeat(n), "]".repeat(n));
        assert!(parse_json(deep(10_000).as_bytes()).is_some());
        assert_eq!(parse_json(deep(10_001).as_bytes()), None);
    }

    #[test]
    fn reads_nested_documents_and_refuses_misplaced_punctuation() {
        let cases: &[(&[u8], &str)] = &[
            (b"[]", "Some(Array([]))"),
            (b"{}", "Some(Object([]))"),
            (b" [ ] ", "Some(Array([]))"),
            (b" { } ", "Some(Object([]))"),
            (b"[[],{}]", "Some(Array([Array([]), Object([])]))"),
            (
                b"{\"a\":[],\"b\":{}}",
                "Some(Object([([97], Array([])), ([98], Object([]))]))",
            ),
            (
                b"[[[1]],[2,[3]]]",
                "Some(Array([Array([Array([Number(\"1\")])]), Array([Number(\"2\"), Array([Number(\"3\")])])]))",
            ),
            (
                b"{\"a\":{\"b\":{\"c\":1}},\"d\":[{\"e\":null},true,false]}",
                "Some(Object([([97], Object([([98], Object([([99], Number(\"1\"))]))])), ([100], Array([Object([([101], Null)]), Bool(true), Bool(false)]))]))",
            ),
            (
                b"{\"a\":1,\"a\":2,\"b\":3,\"a\":4}",
                "Some(Object([([97], Number(\"4\")), ([98], Number(\"3\"))]))",
            ),
            (
                b"{\"a\":{\"x\":1,\"x\":2},\"a\":{\"y\":3}}",
                "Some(Object([([97], Object([([121], Number(\"3\"))]))]))",
            ),
            (
                b"[{\"k\":1,\"k\":2},{\"k\":3}]",
                "Some(Array([Object([([107], Number(\"2\"))]), Object([([107], Number(\"3\"))])]))",
            ),
            (
                b"\t\r\n[\t1 ,\r\n2\n]\t",
                "Some(Array([Number(\"1\"), Number(\"2\")]))",
            ),
            (
                b"{ \"a\" : 1 , \"b\" : [ 2 ] }",
                "Some(Object([([97], Number(\"1\")), ([98], Array([Number(\"2\")]))]))",
            ),
            (b"\"x\"", "Some(String([120]))"),
            (b"1", "Some(Number(\"1\"))"),
            (b"-1.5e-3", "Some(Number(\"-1.5e-3\"))"),
            (b"true", "Some(Bool(true))"),
            (b"false", "Some(Bool(false))"),
            (b"null", "Some(Null)"),
            (b" null ", "Some(Null)"),
            (b"nulll", "None"),
            (b"tru", "None"),
            (b"truex", "None"),
            (b"[1 2]", "None"),
            (b"[1,,2]", "None"),
            (b"[,1]", "None"),
            (b"[1,]", "None"),
            (b"[", "None"),
            (b"]", "None"),
            (b"[]]", "None"),
            (b"[[]", "None"),
            (b"{", "None"),
            (b"}", "None"),
            (b"{}}", "None"),
            (b"{{}}", "None"),
            (b"[}", "None"),
            (b"{]", "None"),
            (b"{\"a\"}", "None"),
            (b"{\"a\":}", "None"),
            (b"{\"a\" 1}", "None"),
            (b"{\"a\":1 \"b\":2}", "None"),
            (b"{\"a\":1,}", "None"),
            (b"{,\"a\":1}", "None"),
            (b"{\"a\":1,,\"b\":2}", "None"),
            (b"{1:2}", "None"),
            (b"{\'a\':1}", "None"),
            (b"{a:1}", "None"),
            (b"{\"a\":1}x", "None"),
            (b"{\"a\":1} {}", "None"),
            (b"[1] [2]", "None"),
            (b"[\"a\" \"b\"]", "None"),
            (b"[\"a\":1]", "None"),
            (b"{\"a\":[1,2}", "None"),
            (b"[{\"a\":1]", "None"),
            (b"{\"a\":[}", "None"),
            (b"[\"\\ud800\"]", "Some(Array([String([239, 191, 189])]))"),
            (
                b"[\"\\ud800x\"]",
                "Some(Array([String([239, 191, 189, 120])]))",
            ),
            (
                b"[\"\\ud800\\u0041\"]",
                "Some(Array([String([239, 191, 189, 65])]))",
            ),
            (b"[\"\\udc00\"]", "Some(Array([String([239, 191, 189])]))"),
            (
                b"[\"\\ud83d\\ude00\"]",
                "Some(Array([String([240, 159, 152, 128])]))",
            ),
            (
                b"[\"\\u00e9\\u0000\"]",
                "Some(Array([String([195, 169, 0])]))",
            ),
            (b"[\"\\u12\"]", "None"),
            (b"[\"\\u12g4\"]", "None"),
            (
                b"[\"\\/\\b\\f\\n\\r\\t\\\\\\\"\"]",
                "Some(Array([String([47, 8, 12, 10, 13, 9, 92, 34])]))",
            ),
            (b"[\"\\a\"]", "None"),
            (
                b"[\"a\xffb\"]",
                "Some(Array([String([97, 239, 191, 189, 98])]))",
            ),
            (
                b"[\"\xe2\x82\"]",
                "Some(Array([String([239, 191, 189, 239, 191, 189])]))",
            ),
            (
                b"[\"\xe2\x82\xac\"]",
                "Some(Array([String([226, 130, 172])]))",
            ),
            (b"[\"\x01\"]", "None"),
            (b"[\"tab\there\"]", "None"),
            (b"[\"\x7f\"]", "Some(Array([String([127])]))"),
            (
                b"{\"\xff\":1}",
                "Some(Object([([239, 191, 189], Number(\"1\"))]))",
            ),
            (
                b"{\"a\\u0062\":1,\"ab\":2}",
                "Some(Object([([97, 98], Number(\"2\"))]))",
            ),
            (b"[01]", "None"),
            (b"[-01]", "None"),
            (b"[-]", "None"),
            (b"[1.]", "None"),
            (b"[.5]", "None"),
            (b"[1e]", "None"),
            (b"[1e+]", "None"),
            (b"[1E5]", "Some(Array([Number(\"1E5\")]))"),
            (b"[-0]", "Some(Array([Number(\"-0\")]))"),
            (b"[0.0e0]", "Some(Array([Number(\"0.0e0\")]))"),
            (b"[+1]", "None"),
            (b"[0x1]", "None"),
            (b"[1_0]", "None"),
            (b"[NaN]", "None"),
            (b"[Infinity]", "None"),
            (b"[1.5.5]", "None"),
            (b"[1ee5]", "None"),
            (b"[\"unterminated", "None"),
            (b"{\"unterminated", "None"),
            (b"[\"a\\", "None"),
            (b"", "None"),
            (b" ", "None"),
            (b"\x00", "None"),
            (b"[\x00]", "None"),
            (b"\xef\xbb\xbf[]", "None"),
            (b"[\"a\"] ", "Some(Array([String([97])]))"),
            (
                b"[1,2,3,4,5,6,7,8,9,10]",
                "Some(Array([Number(\"1\"), Number(\"2\"), Number(\"3\"), Number(\"4\"), Number(\"5\"), Number(\"6\"), Number(\"7\"), Number(\"8\"), Number(\"9\"), Number(\"10\")]))",
            ),
        ];
        for &(text, want) in cases {
            assert_eq!(
                format!("{:?}", parse_json(text)),
                want,
                "{}",
                text.escape_ascii()
            );
        }
    }
}
