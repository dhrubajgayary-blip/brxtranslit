//! Reading the data files: raw bytes, the corpus counts and a small JSON reader.

use crate::Error;
use std::ops::Deref;

/// File contents: owned, or mapped into memory.
pub enum Bytes {
    Owned(Vec<u8>),
    #[cfg(all(feature = "mmap", not(target_arch = "wasm32")))]
    Mapped(memmap2::Mmap),
}

impl Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Bytes::Owned(v) => v,
            #[cfg(all(feature = "mmap", not(target_arch = "wasm32")))]
            Bytes::Mapped(m) => m,
        }
    }
}

impl Bytes {
    #[cfg(all(feature = "mmap", not(target_arch = "wasm32")))]
    pub fn open(path: &std::path::Path) -> std::io::Result<Bytes> {
        let f = std::fs::File::open(path)?;
        // SAFETY: the data files are only read; as with any mapped file, nothing may rewrite them while the engine runs.
        Ok(Bytes::Mapped(unsafe { memmap2::Mmap::map(&f)? }))
    }
    #[cfg(not(all(feature = "mmap", not(target_arch = "wasm32"))))]
    pub fn open(path: &std::path::Path) -> std::io::Result<Bytes> {
        Ok(Bytes::Owned(std::fs::read(path)?))
    }
}

pub fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
pub fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Corpus counts of words and of word pairs ("previous\tword"), looked up in place.
///
/// `counts.bin` = "BDC1", u32 number of tables, then per table: u32 n, u32 offsets[n+1], u32 values[n], UTF-8 keys.
/// Keys are sorted by their bytes.
pub struct Counts {
    data: Bytes,
    words: Table,
    pairs: Table,
}

struct Table {
    n: usize,
    offsets: usize,
    values: usize,
    keys: usize,
    end: usize,
}

impl Table {
    fn new(b: &[u8], pos: usize) -> Result<Table, Error> {
        let bad = || Error::Data("counts.bin is cut short".into());
        if b.len() < pos + 4 {
            return Err(bad());
        }
        let n = u32_at(b, pos) as usize;
        let offsets = pos + 4;
        let values = offsets + 4 * (n + 1);
        let keys = values + 4 * n;
        if b.len() < keys {
            return Err(bad());
        }
        let end = keys + u32_at(b, offsets + 4 * n) as usize;
        if b.len() < end {
            return Err(bad());
        }
        Ok(Table { n, offsets, values, keys, end })
    }

    fn get(&self, b: &[u8], key: &[u8]) -> u32 {
        let (mut lo, mut hi) = (0, self.n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let from = self.keys + u32_at(b, self.offsets + 4 * mid) as usize;
            let to = self.keys + u32_at(b, self.offsets + 4 * (mid + 1)) as usize;
            match b[from..to].cmp(key) {
                std::cmp::Ordering::Equal => return u32_at(b, self.values + 4 * mid),
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        0
    }
}

impl Counts {
    pub fn new(data: Bytes) -> Result<Counts, Error> {
        if !data.starts_with(b"BDC1") {
            return Err(Error::Data("not a counts file".into()));
        }
        let words = Table::new(&data, 8)?;
        let pairs = Table::new(&data, words.end)?;
        Ok(Counts { data, words, pairs })
    }
    /// how often the word occurs in the corpus
    pub fn word(&self, w: &str) -> u32 {
        self.words.get(&self.data, w.as_bytes())
    }
    /// how often `w` follows `prev`
    pub fn pair(&self, prev: &str, w: &str) -> u32 {
        self.pairs.get(&self.data, format!("{prev}\t{w}").as_bytes())
    }
}

/// A JSON value; objects keep the order of the file.
#[derive(Debug)]
pub enum Json {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(text: &str) -> Result<Json, Error> {
        let mut p = Parser { s: text.as_bytes(), text, i: 0 };
        let v = p.value()?;
        p.space();
        if p.i != p.s.len() {
            return p.fail("extra text");
        }
        Ok(v)
    }
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.obj().iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    /// members of an object (empty for anything else)
    pub fn obj(&self) -> &[(String, Json)] {
        if let Json::Obj(v) = self { v } else { &[] }
    }
    /// items of a list (empty for anything else)
    pub fn arr(&self) -> &[Json] {
        if let Json::Arr(v) = self { v } else { &[] }
    }
    pub fn str(&self) -> &str {
        if let Json::Str(s) = self { s } else { "" }
    }
    pub fn num(&self) -> f64 {
        if let Json::Num(n) = self { *n } else { 0.0 }
    }
    pub fn strings(&self) -> Vec<String> {
        self.arr().iter().map(|x| x.str().to_string()).collect()
    }
}

struct Parser<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn fail<T>(&self, what: &str) -> Result<T, Error> {
        Err(Error::Data(format!("JSON: {what} at byte {}", self.i)))
    }
    fn space(&mut self) {
        while matches!(self.s.get(self.i), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> u8 {
        self.space();
        self.s.get(self.i).copied().unwrap_or(0)
    }
    fn word(&mut self, w: &str, v: Json) -> Result<Json, Error> {
        if !self.s[self.i..].starts_with(w.as_bytes()) {
            return self.fail("unknown value");
        }
        self.i += w.len();
        Ok(v)
    }
    fn value(&mut self) -> Result<Json, Error> {
        match self.peek() {
            b'{' => {
                let mut v = Vec::new();
                self.i += 1;
                if self.peek() == b'}' {
                    self.i += 1;
                    return Ok(Json::Obj(v));
                }
                loop {
                    self.space();
                    let k = self.string()?;
                    if self.peek() != b':' {
                        return self.fail("':' expected");
                    }
                    self.i += 1;
                    v.push((k, self.value()?));
                    match self.peek() {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Ok(Json::Obj(v));
                        }
                        _ => return self.fail("',' expected"),
                    }
                }
            }
            b'[' => {
                let mut v = Vec::new();
                self.i += 1;
                if self.peek() == b']' {
                    self.i += 1;
                    return Ok(Json::Arr(v));
                }
                loop {
                    v.push(self.value()?);
                    match self.peek() {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Ok(Json::Arr(v));
                        }
                        _ => return self.fail("',' expected"),
                    }
                }
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.word("true", Json::Bool),
            b'f' => self.word("false", Json::Bool),
            b'n' => self.word("null", Json::Null),
            _ => {
                let from = self.i;
                while matches!(self.s.get(self.i), Some(b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E')) {
                    self.i += 1;
                }
                match self.text[from..self.i].parse() {
                    Ok(n) => Ok(Json::Num(n)),
                    Err(_) => self.fail("value expected"),
                }
            }
        }
    }
    fn hex(&mut self) -> Result<u32, Error> {
        let h = self.text.get(self.i..self.i + 4).and_then(|h| u32::from_str_radix(h, 16).ok());
        match h {
            Some(h) => {
                self.i += 4;
                Ok(h)
            }
            None => self.fail("bad \\u"),
        }
    }
    fn string(&mut self) -> Result<String, Error> {
        if self.s.get(self.i) != Some(&b'"') {
            return self.fail("string expected");
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let from = self.i;
            while !matches!(self.s.get(self.i), None | Some(b'"' | b'\\')) {
                self.i += 1;
            }
            out.push_str(&self.text[from..self.i]);
            let Some(&c) = self.s.get(self.i) else { return self.fail("string not closed") };
            self.i += 1;
            if c == b'"' {
                return Ok(out);
            }
            let e = self.s.get(self.i).copied().unwrap_or(0);
            self.i += 1;
            out.push(match e {
                b'"' | b'\\' | b'/' => e as char,
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let mut c = self.hex()?;
                    if (0xD800..0xDC00).contains(&c) && self.s[self.i..].starts_with(b"\\u") {
                        self.i += 2;
                        c = 0x10000 + ((c - 0xD800) << 10) + self.hex()?.wrapping_sub(0xDC00) % 0x400;
                    }
                    char::from_u32(c).unwrap_or('\u{FFFD}')
                }
                _ => return self.fail("bad escape"),
            });
        }
    }
}
