use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    pub fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            Self::Obj(m) => m.get(key),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Num(n) => Some(*n),
            Self::Str(s) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        self.as_f64().map(|n| n as i64)
    }

    pub fn as_u64(&self) -> Option<u64> {
        self.as_f64().filter(|&n| n >= 0.0).map(|n| n as u64)
    }

    pub fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_id_string(&self) -> Option<String> {
        match self {
            Self::Str(s) if !s.is_empty() => Some(s.clone()),
            Self::Num(n) => Some(format!("{}", *n as u64)),
            _ => None,
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Num(n) => *n != 0.0,
            Self::Str(s) => !s.is_empty(),
            Self::Arr(a) => !a.is_empty(),
            Self::Obj(m) => !m.is_empty(),
        }
    }
}

pub fn parse(input: &str) -> Result<JsonVal, String> {
    parse_inner(input, false)
}

pub(crate) fn parse_with_undefined(input: &str) -> Result<JsonVal, String> {
    parse_inner(input, true)
}

fn parse_inner(input: &str, allow_undefined: bool) -> Result<JsonVal, String> {
    let mut p = Parser { s: input.as_bytes(), i: 0, allow_undefined };
    let val = p.value()?;
    p.skip_ws();
    if p.i != p.s.len() {
        return Err("trailing characters in JSON".to_owned());
    }
    Ok(val)
}

pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    push_quoted(&mut out, s);
    out
}

pub fn push_quoted(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    allow_undefined: bool,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        let b = *self.s.get(self.i).ok_or_else(|| "unexpected EOF".to_owned())?;
        match b {
            b'"' => self.string().map(JsonVal::Str),
            b'{' => self.object(),
            b'[' => self.array(),
            b't' if self.s[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(JsonVal::Bool(true))
            }
            b'f' if self.s[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(JsonVal::Bool(false))
            }
            b'n' if self.s[self.i..].starts_with(b"null") => {
                self.i += 4;
                Ok(JsonVal::Null)
            }
            b'u' if self.allow_undefined && self.s[self.i..].starts_with(b"undefined") => {
                self.i += 9;
                Ok(JsonVal::Null)
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(format!("unexpected byte at {}", self.i)),
        }
    }

    fn number(&mut self) -> Result<JsonVal, String> {
        let start = self.i;
        while self.i < self.s.len()
            && matches!(self.s[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
        {
            self.i += 1;
        }
        let raw = std::str::from_utf8(&self.s[start..self.i]).map_err(|e| e.to_string())?;
        raw.parse::<f64>().map(JsonVal::Num).map_err(|e| e.to_string())
    }

    fn hex4(&mut self) -> Result<u16, String> {
        let slice = self.s.get(self.i..self.i + 4).ok_or_else(|| "truncated \\u escape".to_owned())?;
        let text = std::str::from_utf8(slice).map_err(|e| e.to_string())?;
        self.i += 4;
        u16::from_str_radix(text, 16).map_err(|e| e.to_string())
    }

    fn string(&mut self) -> Result<String, String> {
        if self.s.get(self.i) != Some(&b'"') {
            return Err("expected '\"'".to_owned());
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.s.len() {
            let b = self.s[self.i];
            if b == b'"' {
                self.i += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.i += 1;
                let esc = *self.s.get(self.i).ok_or_else(|| "truncated escape".to_owned())?;
                self.i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'u' => {
                        let hi = self.hex4()?;
                        if (0xD800..=0xDBFF).contains(&hi)
                            && self.s.get(self.i..self.i + 2) == Some(b"\\u")
                        {
                            self.i += 2;
                            let lo = self.hex4()?;
                            let cp = 0x10000 + (((u32::from(hi) - 0xD800) << 10) | (u32::from(lo) - 0xDC00));
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(u32::from(hi)) {
                            out.push(ch);
                        }
                    }
                    _ => return Err("invalid JSON escape".to_owned()),
                }
            } else {
                let start = self.i;
                while self.i < self.s.len() && self.s[self.i] != b'"' && self.s[self.i] != b'\\' {
                    self.i += 1;
                }
                let chunk = std::str::from_utf8(&self.s[start..self.i]).map_err(|e| e.to_string())?;
                out.push_str(chunk);
            }
        }
        Err("unterminated string".to_owned())
    }

    fn array(&mut self) -> Result<JsonVal, String> {
        self.i += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.s.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_ws();
            match *self.s.get(self.i).ok_or_else(|| "unterminated array".to_owned())? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err("expected ',' or ']'".to_owned()),
            }
        }
    }

    fn object(&mut self) -> Result<JsonVal, String> {
        self.i += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.s.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            if self.s.get(self.i) != Some(&b':') {
                return Err("expected ':'".to_owned());
            }
            self.i += 1;
            let val = self.value()?;
            map.insert(key, val);
            self.skip_ws();
            match *self.s.get(self.i).ok_or_else(|| "unterminated object".to_owned())? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    return Ok(JsonVal::Obj(map));
                }
                _ => return Err("expected ',' or '}'".to_owned()),
            }
        }
    }
}
