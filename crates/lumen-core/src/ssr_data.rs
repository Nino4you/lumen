//! Zero-dependency SSR data transfer store (`SsrData`).
//!
//! Server renders populate [`SsrData`] via [`provide_ssr_data`], embed
//! [`SsrData::to_script_tag`] into the HTML document, and browser hydration
//! reads it back via `lumen_web::read_ssr_data` so hydrated resources skip
//! duplicate initial fetches.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::rc::Rc;

/// DOM `id` used by [`SsrData::to_script_tag`] and client-side hydration lookup.
pub const SSR_DATA_SCRIPT_ID: &str = "__lumen_ssr_data__";

/// Key-value payload transferred from SSR to client hydration as JSON.
#[derive(Clone, Debug)]
pub struct SsrData {
    inner: Rc<RefCell<BTreeMap<String, String>>>,
    consume_on_read: bool,
}

impl Default for SsrData {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for SsrData {
    fn eq(&self, other: &Self) -> bool {
        *self.inner.borrow() == *other.inner.borrow()
    }
}

impl Eq for SsrData {}

impl SsrData {
    /// Create an empty server-side store (`consume_on_read = false`) so entries
    /// remain intact for [`SsrData::to_script_tag`] after rendering.
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(BTreeMap::new())),
            consume_on_read: false,
        }
    }

    /// Insert or overwrite a serialized entry.
    pub fn insert(&self, key: impl Into<String>, value: impl Into<String>) {
        self.inner.borrow_mut().insert(key.into(), value.into());
    }

    /// Non-destructive lookup.
    pub fn get(&self, key: &str) -> Option<String> {
        self.inner.borrow().get(key).cloned()
    }

    /// Read and remove an entry.
    pub fn take(&self, key: &str) -> Option<String> {
        self.inner.borrow_mut().remove(key)
    }

    pub(crate) fn read_for_hydration(&self, key: &str) -> Option<String> {
        if self.consume_on_read {
            self.take(key)
        } else {
            self.get(key)
        }
    }

    /// Number of stored entries.
    pub fn len(&self) -> usize {
        self.inner.borrow().len()
    }

    /// Returns `true` when no entries are stored.
    pub fn is_empty(&self) -> bool {
        self.inner.borrow().is_empty()
    }

    /// Serialize as an XSS-safe RFC 8259 JSON object (`<`, `>`, `&` escaped).
    pub fn to_json(&self) -> String {
        let map = self.inner.borrow();
        let mut out = String::with_capacity(2 + map.len() * 24);
        out.push('{');
        for (idx, (k, v)) in map.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            push_json_str(&mut out, k);
            out.push(':');
            push_json_str(&mut out, v);
        }
        out.push('}');
        out
    }

    /// Parse a flat JSON object (`{"key":"value",...}`) into a client-side store
    /// (`consume_on_read = true`).
    pub fn from_json(input: &str) -> Result<Self, String> {
        let mut parser = JsonParser {
            bytes: input.as_bytes(),
            pos: 0,
        };
        let map = parser.parse_object()?;
        Ok(Self {
            inner: Rc::new(RefCell::new(map)),
            consume_on_read: true,
        })
    }

    /// Render an embeddable `<script id="__lumen_ssr_data__" type="application/json">` tag,
    /// or an empty string if the store is empty.
    pub fn to_script_tag(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        format!(
            "<script id=\"{}\" type=\"application/json\">{}</script>",
            SSR_DATA_SCRIPT_ID,
            self.to_json()
        )
    }
}

/// Provide `data` via context in the active scope.
pub fn provide_ssr_data(data: SsrData) {
    crate::provide_context(data);
}

/// Read the active [`SsrData`] from context, if provided.
pub fn use_ssr_data() -> Option<SsrData> {
    crate::use_context::<SsrData>()
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), String> {
        self.skip_ws();
        match self.peek() {
            Some(b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            Some(b) => Err(format!(
                "expected '{}' at byte {}, found '{}'",
                expected as char, self.pos, b as char
            )),
            None => Err(format!(
                "expected '{}' at byte {}, found EOF",
                expected as char, self.pos
            )),
        }
    }

    fn parse_object(&mut self) -> Result<BTreeMap<String, String>, String> {
        let mut map = BTreeMap::new();
        self.expect_byte(b'{')?;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.skip_ws();
            if self.pos != self.bytes.len() {
                return Err(format!("trailing bytes after JSON object at {}", self.pos));
            }
            return Ok(map);
        }
        loop {
            let key = self.parse_string()?;
            self.expect_byte(b':')?;
            let val = self.parse_string()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                Some(b) => {
                    return Err(format!(
                        "expected ',' or '}}' at byte {}, found '{}'",
                        self.pos, b as char
                    ));
                }
                None => return Err("unexpected EOF inside JSON object".to_string()),
            }
        }
        self.skip_ws();
        if self.pos != self.bytes.len() {
            return Err(format!("trailing bytes after JSON object at {}", self.pos));
        }
        Ok(map)
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\uXXXX escape".to_string());
        }
        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "invalid UTF-8 in \\uXXXX escape".to_string())?;
        let val = u16::from_str_radix(hex, 16)
            .map_err(|_| format!("invalid hex in \\uXXXX escape: {hex}"))?;
        self.pos += 4;
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err("unterminated escape sequence".to_string());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.pos + 2 > self.bytes.len()
                                || self.bytes[self.pos] != b'\\'
                                || self.bytes[self.pos + 1] != b'u'
                            {
                                return Err("unpaired high surrogate".to_string());
                            }
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err("invalid low surrogate".to_string());
                            }
                            let cp =
                                0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            let ch = char::from_u32(cp)
                                .ok_or_else(|| "invalid unicode scalar".to_string())?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err("unexpected low surrogate".to_string());
                        } else {
                            let ch = char::from_u32(code as u32)
                                .ok_or_else(|| "invalid unicode scalar".to_string())?;
                            out.push(ch);
                        }
                    }
                    other => {
                        return Err(format!("invalid JSON escape '\\{}'", other as char));
                    }
                }
                continue;
            }
            if b < 0x20 {
                return Err(format!("unescaped control byte 0x{b:02x} in JSON string"));
            }
            let s = std::str::from_utf8(&self.bytes[self.pos..])
                .map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
            let ch = s.chars().next().ok_or("unexpected EOF")?;
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err("unterminated JSON string".to_string())
    }
}
