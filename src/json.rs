//! JSON, with the place of each key: a finding in a catalog names its line and column, which no parser with a value
//! type gives. RFC 8259, as Rune's own parser reads it.

use std::iter::Peekable;
use std::str::Chars;

/// As deep as Rune's parser goes.
const MAX_DEPTH: usize = 128;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Json {
    String(String),
    Array(Vec<Json>),
    /// In the order written; a name may stand in it twice.
    Object(Vec<(Name, Json)>),
    /// As written.
    Number(String),
    /// `true`, `false` or `null`.
    Other,
}

/// The name of a member, and where its opening quote is, from 1 and in characters.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) text: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl Json {
    /// The last member called `name`, as Rune takes it.
    pub(crate) fn get(&self, name: &str) -> Option<&Json> {
        let Json::Object(members) = self else { return None };
        members.iter().rev().find(|(n, _)| n.text == name).map(|(_, v)| v)
    }

    pub(crate) fn array(&self) -> Option<&[Json]> {
        if let Json::Array(items) = self { Some(items) } else { None }
    }

    pub(crate) fn string(&self) -> Option<&str> {
        if let Json::String(s) = self { Some(s) } else { None }
    }
}

/// The value `text` is, or `line:column: why` it is none.
pub(crate) fn parse(text: &str) -> Result<Json, String> {
    let mut p = Parser { chars: text.chars().peekable(), line: 1, column: 1 };
    let value = p.value(0).and_then(|v| {
        p.space();
        if p.chars.peek().is_none() { Ok(v) } else { Err("something follows the value".to_string()) }
    });
    value.map_err(|why| format!("{}:{}: {why}", p.line, p.column))
}

/// `text` as a JSON string, with its quotes.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'t> {
    chars: Peekable<Chars<'t>>,
    line: usize,
    column: usize,
}

impl Parser<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.chars.next()?;
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    fn space(&mut self) {
        while matches!(self.chars.peek(), Some(' ' | '\t' | '\r' | '\n')) {
            self.next();
        }
    }

    /// Whether `c` is next, after any space. It is taken.
    fn takes(&mut self, c: char) -> bool {
        self.space();
        let is = self.chars.peek() == Some(&c);
        if is {
            self.next();
        }
        is
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.takes(c) { Ok(()) } else { Err(format!("expected `{c}`")) }
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return Err(format!("nested deeper than {MAX_DEPTH}"));
        }
        self.space();
        match self.chars.peek() {
            Some('"') => Ok(Json::String(self.string()?)),
            Some('[') => {
                self.next();
                let mut items = Vec::new();
                if self.takes(']') {
                    return Ok(Json::Array(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    if !self.takes(',') {
                        self.expect(']')?;
                        return Ok(Json::Array(items));
                    }
                }
            }
            Some('{') => {
                self.next();
                let mut members = Vec::new();
                if self.takes('}') {
                    return Ok(Json::Object(members));
                }
                loop {
                    self.space();
                    let (line, column) = (self.line, self.column);
                    let text = self.string()?;
                    self.expect(':')?;
                    members.push((Name { text, line, column }, self.value(depth + 1)?));
                    if !self.takes(',') {
                        self.expect('}')?;
                        return Ok(Json::Object(members));
                    }
                }
            }
            _ => self.other(),
        }
    }

    fn other(&mut self) -> Result<Json, String> {
        let mut word = String::new();
        while let Some(&c) = self.chars.peek().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.')) {
            word.push(c);
            self.next();
        }
        let number = word.starts_with(|c: char| c == '-' || c.is_ascii_digit()) && word.parse::<f64>().is_ok_and(f64::is_finite);
        match word.as_str() {
            "true" | "false" | "null" => Ok(Json::Other),
            _ if number => Ok(Json::Number(word)),
            _ => Err("expected a value".into()),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.next().ok_or("a string has no end")? {
                '"' => return Ok(out),
                '\\' => out.push(self.escape()?),
                c if c < ' ' => return Err("a control character in a string".into()),
                c => out.push(c),
            }
        }
    }

    fn escape(&mut self) -> Result<char, String> {
        Ok(match self.next() {
            Some(c @ ('"' | '\\' | '/')) => c,
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('u') => {
                let first = self.hex()?;
                let units = if (0xD800..0xDC00).contains(&first) {
                    if self.next() != Some('\\') || self.next() != Some('u') {
                        return Err("half of a surrogate pair".into());
                    }
                    vec![first, self.hex()?]
                } else {
                    vec![first]
                };
                match char::decode_utf16(units).next() {
                    Some(Ok(c)) => c,
                    _ => return Err("half of a surrogate pair".into()),
                }
            }
            _ => return Err("an unknown escape".into()),
        })
    }

    fn hex(&mut self) -> Result<u16, String> {
        let mut unit = 0;
        for _ in 0..4 {
            let digit = self.next().and_then(|c| c.to_digit(16)).and_then(|d| u16::try_from(d).ok());
            unit = unit * 16 + digit.ok_or("`\\u` needs four hex digits")?;
        }
        Ok(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_its_place_in_characters() {
        let json = parse("{\n  \"é\": \"x\", \"b\": [1, -2.5e3, true, null, {}, []]\n}").expect("it parses");
        let Json::Object(members) = &json else { panic!("{json:?}") };
        let places: Vec<_> = members.iter().map(|(n, _)| (n.text.as_str(), n.line, n.column)).collect();
        assert_eq!(places, [("é", 2, 3), ("b", 2, 13)]);
        assert_eq!(json.get("b").and_then(Json::array).map(<[Json]>::len), Some(6));
    }

    #[test]
    fn escapes_are_read() {
        assert_eq!(parse(r#""a\n\"\\\/\u00e9\ud83d\ude00""#), Ok(Json::String("a\n\"\\/é😀".into())));
    }

    #[test]
    fn the_last_of_two_members_counts() {
        assert_eq!(parse(r#"{"a": "1", "a": "2"}"#).expect("it parses").get("a").and_then(Json::string), Some("2"));
    }

    #[test]
    fn what_is_no_json_says_where() {
        for (text, why) in [
            ("", "1:1: expected a value"),
            ("{\"a\": \"b\",\n}", "2:1: expected `\"`"),
            ("{\"a\" 1}", "1:6: expected `:`"),
            ("[1 2]", "1:4: expected `]`"),
            ("{} x", "1:4: something follows the value"),
            ("\"a", "1:3: a string has no end"),
            ("\"a\nb\"", "2:1: a control character in a string"),
            (r#""\ud800x""#, "1:9: half of a surrogate pair"),
            (r#""\ude00""#, "1:8: half of a surrogate pair"),
            (r#""\x""#, "1:4: an unknown escape"),
            ("nul", "1:4: expected a value"),
        ] {
            assert_eq!(parse(text), Err(why.to_string()), "{text}");
        }
        assert!(parse(&"[".repeat(100_000)).is_err_and(|e| e.contains("nested deeper")));
    }
}
