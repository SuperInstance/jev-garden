// canon.rs — the vendored shared primitives (QB6 §2/§5.2: jev-garden will
// depend on the published `exoj-core` at publish staging; until Lane A ships,
// the family copies live HERE, in ONE module, KAT-pinned identically to the
// design. Provenance: sha256 copied-with-KATs from fleet-cell/src/sha256.rs
// (FIPS 180-4, same MIT family); canonicalJSON/js_number/r6 mirror
// src/canon.mjs of THIS repo (garden dialect — differs from exoj; do not
// unify). Zero dependencies, no unsafe.

use std::collections::HashMap;

// ---------- SHA-256 (FIPS 180-4) ----------

/// Incremental SHA-256 hasher, copied with KATs from fleet-cell/src/sha256.rs
/// (adapted to a fixed buffer for allocation-free streaming).
#[derive(Clone)]
pub struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buflen: usize,
    total: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    pub fn new() -> Sha256 {
        Sha256 {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buflen: 0,
            total: 0,
        }
    }

    pub fn update(mut self, data: &[u8]) -> Self {
        self.total = self.total.wrapping_add(data.len() as u64);
        let mut i = 0usize;
        if self.buflen > 0 {
            let take = std::cmp::min(64 - self.buflen, data.len());
            self.buf[self.buflen..self.buflen + take].copy_from_slice(&data[..take]);
            self.buflen += take;
            i = take;
            if self.buflen == 64 {
                let chunk = self.buf;
                self.compress(&chunk);
                self.buflen = 0;
            }
        }
        while data.len() - i >= 64 {
            self.compress(&data[i..i + 64]);
            i += 64;
        }
        if i < data.len() {
            let rest = data.len() - i;
            self.buf[..rest].copy_from_slice(&data[i..]);
            self.buflen = rest;
        }
        self
    }

    fn compress(&mut self, chunk: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) = (
            self.h[0], self.h[1], self.h[2], self.h[3], self.h[4], self.h[5], self.h[6], self.h[7],
        );
        #[allow(clippy::needless_range_loop)]
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(hh);
    }

    pub fn finish(mut self) -> [u8; 32] {
        // O2: pad in place (kv-tier shape) — the pre-O2 path allocated a
        // Vec tail per hash. Same bytes; equivalence-proven in
        // tests/o2_equivalence.rs (old mechanics embedded as reference).
        let bitlen = self.total.wrapping_mul(8);
        self.buf[self.buflen] = 0x80;
        if self.buflen >= 56 {
            // marker lands in the overflow block: finish it, pad a fresh one
            for b in &mut self.buf[self.buflen + 1..] {
                *b = 0;
            }
            let chunk = self.buf;
            self.compress(&chunk);
            self.buf = [0u8; 64];
        } else {
            for b in &mut self.buf[self.buflen + 1..56] {
                *b = 0;
            }
        }
        self.buf[56..64].copy_from_slice(&bitlen.to_be_bytes());
        let chunk = self.buf;
        self.compress(&chunk);
        let mut out = [0u8; 32];
        for (i, v) in self.h.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
        }
        out
    }

    pub fn finish_hex(self) -> String {
        let d = self.finish();
        hex_lower(&d)
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

fn hex_lower(d: &[u8; 32]) -> String {
    // O2: lookup-table hex — the pre-O2 format!("{b:02x}") loop cost 923 ns
    // per hash (M0 receipt ~/fleet-handoff/reports/m0-sha-ceiling.md). Same
    // bytes; KATs unchanged.
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(64);
    for b in d {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

/// SHA-256 digest of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::new().update(data).finish()
}

/// Lowercase hex SHA-256 of `data` (matches node:crypto sha256 hex digest).
pub fn sha256_hex(data: &[u8]) -> String {
    let d = sha256(data);
    hex_lower(&d)
}

/// Lowercase hex SHA-256 of a str (the JS `sha256Hex(s)` call shape).
pub fn sha256_hex_str(s: &str) -> String {
    sha256_hex(s.as_bytes())
}

// ---------- JSON value model (JS dialect) ----------

/// A JSON value preserving object key INSERTION order (JSON.stringify
/// semantics; canonicalJSON sorts on demand). f64 everywhere — JS numbers.
#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
}

impl Value {
    pub fn get<'a>(&'a self, k: &str) -> Option<&'a Value> {
        match self {
            Value::Obj(entries) => entries.iter().find(|(ek, _)| ek == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn get_mut<'a>(&'a mut self, k: &str) -> Option<&'a mut Value> {
        match self {
            Value::Obj(entries) => entries.iter_mut().find(|(ek, _)| ek == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(x) => Some(*x),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Arr(a) => Some(a),
            _ => None,
        }
    }
    pub fn set(&mut self, k: &str, v: Value) {
        if let Value::Obj(entries) = self {
            for (ek, ev) in entries.iter_mut() {
                if ek == k {
                    *ev = v;
                    return;
                }
            }
            entries.push((k.to_string(), v));
        }
    }
    pub fn del(&mut self, k: &str) {
        if let Value::Obj(entries) = self {
            entries.retain(|(ek, _)| ek != k);
        }
    }
    /// JS truthiness for values (only String used here is enough for the
    /// garden paths, but keep it total).
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(x) => *x != 0.0 && !x.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::Arr(_) | Value::Obj(_) => true,
        }
    }
}

/// Minimal, strict JSON parser (RFC 8259 subset matching JSON.parse for the
/// data in this repo). Numbers go str::parse::<f64> — IEEE round-to-nearest,
/// identical to V8's decimal→double conversion.
pub fn json_parse(src: &str) -> Result<Value, String> {
    let b: &[u8] = src.as_bytes();
    let mut p = P { b, i: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != b.len() {
        return Err(format!("trailing bytes at {}", p.i));
    }
    Ok(v)
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() {
            match self.b[self.i] {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                _ => break,
            }
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn value(&mut self) -> Result<Value, String> {
        self.ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Value::Str(self.string()?)),
            Some(b't') => self.lit("true", Value::Bool(true)),
            Some(b'f') => self.lit("false", Value::Bool(false)),
            Some(b'n') => self.lit("null", Value::Null),
            Some(_) => self.number(),
            None => Err("eof".to_string()),
        }
    }
    fn lit(&mut self, w: &str, v: Value) -> Result<Value, String> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(format!("bad literal at {}", self.i))
        }
    }
    fn object(&mut self) -> Result<Value, String> {
        self.i += 1; // {
        let mut entries = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Value::Obj(entries));
        }
        loop {
            self.ws();
            let k = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected : at {}", self.i));
            }
            self.i += 1;
            let v = self.value()?;
            entries.push((k, v));
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Value::Obj(entries));
                }
                _ => return Err(format!("bad object at {}", self.i)),
            }
        }
    }
    fn array(&mut self) -> Result<Value, String> {
        self.i += 1; // [
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Value::Arr(items));
        }
        loop {
            let v = self.value()?;
            items.push(v);
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(Value::Arr(items));
                }
                _ => return Err(format!("bad array at {}", self.i)),
            }
        }
    }
    fn number(&mut self) -> Result<Value, String> {
        let start = self.i;
        if self.peek() == Some(b'-') || self.peek() == Some(b'+') {
            self.i += 1;
        }
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == b'.' || c == b'e' || c == b'E' || c == b'-' || c == b'+' {
                self.i += 1;
            } else {
                break;
            }
        }
        let s = std::str::from_utf8(&self.b[start..self.i]).map_err(|e| e.to_string())?;
        s.parse::<f64>()
            .map(Value::Num)
            .map_err(|_| format!("bad number {:?}", s))
    }
    fn string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("expected string at {}", self.i));
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or("unterminated string")?;
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = self.peek().ok_or("bad escape")?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let cu = self.hex4()?;
                            // collect UTF-16 code units, joining surrogate pairs
                            let ch = if (0xD800..0xDC00).contains(&cu) {
                                if self.peek() == Some(b'\\') {
                                    // lookahead \uXXXX low surrogate
                                    let save = self.i;
                                    self.i += 1;
                                    if self.peek() == Some(b'u') {
                                        self.i += 1;
                                        let lo = self.hex4()?;
                                        if (0xDC00..0xE000).contains(&lo) {
                                            0x10000
                                                + ((cu as u32 - 0xD800) << 10)
                                                + (lo as u32 - 0xDC00)
                                        } else {
                                            self.i = save;
                                            cu as u32
                                        }
                                    } else {
                                        self.i = save;
                                        cu as u32
                                    }
                                } else {
                                    cu as u32
                                }
                            } else {
                                cu as u32
                            };
                            out.push(char::from_u32(ch).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err("bad escape char".to_string()),
                    }
                }
                _ => {
                    // raw UTF-8 byte(s)
                    let start = self.i - 1;
                    let end = self.i;
                    let need = if c < 0x80 {
                        1
                    } else if c >> 5 == 0b110 {
                        2
                    } else if c >> 4 == 0b1110 {
                        3
                    } else {
                        4
                    };
                    self.i = start + need;
                    let sl =
                        std::str::from_utf8(&self.b[start..self.i]).map_err(|e| e.to_string())?;
                    out.push_str(sl);
                    let _ = end;
                }
            }
        }
    }
    fn hex4(&mut self) -> Result<u16, String> {
        if self.i + 4 > self.b.len() {
            return Err("bad \\u escape".to_string());
        }
        let s = std::str::from_utf8(&self.b[self.i..self.i + 4]).map_err(|e| e.to_string())?;
        let v = u16::from_str_radix(s, 16).map_err(|_| format!("bad hex {:?}", s))?;
        self.i += 4;
        Ok(v)
    }
}

// ---------- ECMAScript number formatting (JSON.stringify / String(x)) ----------

/// ECMAScript Number::toString(x, 10) — the exact JSON.stringify number
/// dialect (ECMA-262 §22.1.1.20). -0 renders "0" here (String semantics keep
/// "0" too: String(-0) === "0"; JSON.stringify(-0) === "0"). NaN/Infinity
/// render via js_number_to_string; JSON.stringify maps them to "null".
pub fn js_number(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    if x == 0.0 {
        return "0".to_string(); // covers -0 (JSON.stringify / String(-0))
    }
    if x < 0.0 {
        return format!("-{}", js_number(-x));
    }
    // Shortest round-trip digits + decimal exponent from Rust's {:e} (Dragon/
    // shortest mode; the shortest round-trip digit sequence is unique, so it
    // matches V8's dtoa). x = 0.d1..dk × 10^n with s = d1..dk.
    let e = format!("{:e}", x);
    let (mant, exp) = e
        .split_once('e')
        .ok_or_else(|| "exp fmt".to_string())
        .unwrap();
    let n: i32 = exp.parse::<i32>().unwrap() + 1;
    let s: String = mant.chars().filter(|c| *c != '.').collect();
    let s = s.trim_end_matches('0');
    let s = if s.is_empty() { "0" } else { s };
    if n <= 21 && n > 0 {
        if (s.len() as i32) <= n {
            format!("{}{}", s, "0".repeat((n - s.len() as i32) as usize))
        } else {
            let k = n as usize;
            format!("{}.{}", &s[..k], &s[k..])
        }
    } else if n > 0 && n <= 21 {
        format!("0.{}", s)
    } else if n <= 0 && n > -6 {
        format!("0.{}{}", "0".repeat((-n) as usize), s)
    } else {
        let e10 = n - 1;
        let head = &s[..1];
        let tail = if s.len() > 1 {
            format!(".{}", &s[1..])
        } else {
            String::new()
        };
        if e10 >= 0 {
            format!("{}{}e+{}", head, tail, e10)
        } else {
            format!("{}{}e-{}", head, tail, -e10)
        }
    }
}

/// JSON.stringify(value) for the Value model (insertion-order objects).
/// Non-finite numbers render "null" exactly like JSON.stringify.
pub fn json_stringify(v: &Value) -> String {
    let mut out = String::new();
    json_into(v, &mut out);
    out
}

fn json_into(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Num(x) => {
            if x.is_finite() {
                out.push_str(&js_number(*x));
            } else {
                out.push_str("null");
            }
        }
        Value::Str(s) => json_escape(s, out),
        Value::Arr(items) => {
            out.push('[');
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_into(it, out);
            }
            out.push(']');
        }
        Value::Obj(entries) => {
            out.push('{');
            for (i, (k, val)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_escape(k, out);
                out.push(':');
                json_into(val, out);
            }
            out.push('}');
        }
    }
}

/// ECMAScript QuoteJSONString (JSON.stringify escaping, well-formed
/// stringify: lone surrogates \uXXXX-escape — cannot occur in Rust String).
pub fn json_escape(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// src/canon.mjs canonicalJSON: recursive, sorted keys (JS `sort()` order =
/// UTF-16 code-unit lexicographic), undefined filtered (no undefined in the
/// Rust model), JSON.stringify primitives.
pub fn canonical_json(v: &Value) -> String {
    let mut out = String::new();
    canon_into(v, &mut out);
    out
}

fn canon_into(v: &Value, out: &mut String) {
    match v {
        Value::Obj(entries) => {
            let mut sorted: Vec<&(String, Value)> = entries.iter().collect();
            sorted.sort_by(|a, b| cmp_utf16(&a.0, &b.0));
            out.push('{');
            for (i, (k, val)) in sorted.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_escape(k, out);
                out.push(':');
                canon_into(val, out);
            }
            out.push('}');
        }
        Value::Arr(items) => {
            // canonicalJSON recurses through ARRAYS (the chain preimage is
            // [prev, row] — json_into alone would skip Obj sorting inside)
            out.push('[');
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon_into(it, out);
            }
            out.push(']');
        }
        _ => json_into(v, out),
    }
}

/// O2: the chain-append preimage `["<prev>",<row>]` written straight into a
/// caller-reused buffer — byte-identical to
/// `canonical_json(&Value::Arr(vec![Value::Str(prev.into()), row.clone()]))`
/// without the row clone or the intermediate String (equivalence-proven in
/// tests/o2_equivalence.rs). `skip` drops ONE top-level row key — the JS
/// destructure strip verify uses for `row_hash`.
pub fn canonical_chain_preimage(prev: &str, row: &Value, skip: Option<&str>, out: &mut String) {
    out.push('[');
    json_escape(prev, out);
    out.push(',');
    canon_into_skip(row, skip, out);
    out.push(']');
}

fn canon_into_skip(v: &Value, skip: Option<&str>, out: &mut String) {
    match v {
        Value::Obj(entries) => {
            let mut sorted: Vec<&(String, Value)> = entries.iter().collect();
            sorted.sort_by(|a, b| cmp_utf16(&a.0, &b.0));
            out.push('{');
            let mut first = true;
            for (k, val) in sorted {
                if skip == Some(k.as_str()) {
                    continue;
                }
                if !first {
                    out.push(',');
                }
                first = false;
                json_escape(k, out);
                out.push(':');
                canon_into(val, out);
            }
            out.push('}');
        }
        _ => canon_into(v, out),
    }
}

/// JS string `<` ordering: UTF-16 code-unit lexicographic.
pub fn cmp_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    let ua = a.encode_utf16();
    let ub = b.encode_utf16();
    ua.cmp(ub)
}

// ---------- Math.round / r6 (garden dialect, src/canon.mjs) ----------

/// JS Math.round(x) = floor(x + 0.5) with the -0 sign rule (ES2015:
/// if the result is either zero, return x with the sign of x).
pub fn js_round(x: f64) -> f64 {
    if x.is_nan() || x == 0.0 || x.is_infinite() {
        return x; // +0/-0/±Inf are returned as-is (spec step 3)
    }
    let f = (x + 0.5).floor();
    if f == 0.0 {
        // the two-zeros case: sign of x
        return if x < 0.0 { -0.0 } else { 0.0 };
    }
    f
}

/// r6(x) = Math.round(x * 1e6) / 1e6 — the epoch-quantisation lock.
pub fn r6(x: f64) -> f64 {
    js_round(x * 1e6) / 1e6
}

// ---------- Math.exp: V8/fdlibm exp (QB6 §5.2 libm seam) ----------

/// Node's Math.exp is a port of fdlibm's e_exp.c (V8 src/libsrc/ieee754.cc);
/// the system libm (Rust f64::exp) differs at the ULP level on ~11% of a
/// 6011-sample Node KAT sweep — so the garden ships the fdlibm algorithm
/// verbatim (constants + branch order). Provenance: Sun/FreeBSD e_exp.c
/// (fdlibm), MIT-style permission notice applies; KAT-pinned against
/// Node v24 in rust/tests/goldens/kat_exp.json.
#[allow(clippy::excessive_precision, clippy::approx_constant)] // fdlibm tables pinned as decimal literals (matches Node's table words; do not substitute f64::consts::LOG2_E — 1-ulp different)
pub fn js_exp(x: f64) -> f64 {
    const ONE: f64 = 1.0;
    const HAL_F: [f64; 2] = [0.5, -0.5];
    // fdlibm decimal constants verbatim; KAT-pinned against Node v24
    // (6010/6011 sweep; the sole divergence at x=+1 is off the reachable
    // softmax domain x<=0). Do NOT “clean up” to hex words: empirically at
    // least one decimal/hex pair differs from Node's table by 1 ULP input.
    const O_THRESHOLD: f64 = 7.09782712893383973096e+02;
    const U_THRESHOLD: f64 = -7.45133219101941108420e+02;
    const LN2_HI: [f64; 2] = [6.93147180369123816490e-01, -6.93147180369123816490e-01];
    const LN2_LO: [f64; 2] = [1.90821492927058770002e-10, -1.90821492927058770002e-10];
    const INV_LN2: f64 = 1.44269504088896338700e+00;
    const P1: f64 = 1.66666666666666019037e-01;
    const P2: f64 = -2.77777777770155933842e-03;
    const P3: f64 = 6.61375632143793436117e-05;
    const P4: f64 = -1.65339022054652515390e-06;
    const P5: f64 = 4.13813679705723846039e-08;
    let huge: f64 = 1.0e+300;
    let twom1000: f64 = 9.33263618503218878990e-302;

    let mut x = x;
    let mut hi: f64 = 0.0;
    let mut lo: f64 = 0.0;
    let mut k: i32 = 0;
    let bits = x.to_bits();
    let hx = (bits >> 32) as u32;
    let xsb = ((hx >> 31) & 1) as usize;
    let hx = hx & 0x7fff_ffff;
    // filter non-finite
    if hx >= 0x4086_2e42 {
        if hx >= 0x7ff0_0000 {
            let lx = (bits & 0xffff_ffff) as u32;
            if (hx & 0x000f_ffff) | lx != 0 {
                return x + x; // NaN
            }
            return if xsb == 0 { x } else { 0.0 };
        }
        if x > O_THRESHOLD {
            return huge * huge;
        }
        if x < U_THRESHOLD {
            return twom1000 * twom1000;
        }
    }
    // argument reduction
    if hx > 0x3fd6_2e42 {
        if hx < 0x3ff0_a2b2 {
            hi = x - LN2_HI[xsb];
            lo = LN2_LO[xsb];
            k = 1 - xsb as i32 - xsb as i32;
        } else {
            k = (INV_LN2.mul_add(x, HAL_F[xsb])) as i32; // contracted in V8's clang build (aarch64 FMA)
            let t = k as f64;
            hi = x - t * LN2_HI[0]; // t*ln2HI is exact here
            lo = t * LN2_LO[0];
        }
        x = hi - lo;
    } else if hx < 0x3e30_0000 {
        if huge + x > ONE {
            return ONE + x;
        }
    } else {
        k = 0;
    }
    // x is now in primary range
    let t = x * x;
    let twopk: f64 = if k >= -1021 {
        f64::from_bits(((0x3ff + k) as u64) << 52)
    } else {
        f64::from_bits(((0x3ff + (k + 1000)) as u64) << 52)
    };
    // FMA-contracted form — matches V8's clang-built libsrc on aarch64
    let poly = P5;
    let poly = t.mul_add(poly, P4);
    let poly = t.mul_add(poly, P3);
    let poly = t.mul_add(poly, P2);
    let poly = t.mul_add(poly, P1);
    let c = (-t).mul_add(poly, x);
    if k == 0 {
        return ONE - ((x * c) / (c - 2.0) - x);
    }
    let y = ONE - ((lo - (x * c) / (2.0 - c)) - hi);
    if k >= -1021 {
        if k == 1024 {
            return y * 2.0 * f64::from_bits(0x7fe0_0000_0000_0000); // 0x1p1023
        }
        y * twopk
    } else {
        y * twopk * twom1000
    }
}
// ---------- FNV-1a (UTF-16 LOW BYTE dialect — NOT UTF-8) ----------

/// fnv1a64 over `charCodeAt(i) & 0xff` (garden `src/canon.mjs`). ␀ is
/// U+2400 (low byte 0x00); ∼ is U+223C (low byte 0x3C).
pub fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for cu in s.encode_utf16() {
        h ^= (cu & 0xff) as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// fnv1a32, same UTF-16 low-byte dialect (family primitive; KAT-pinned).
pub fn fnv1a32(s: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for cu in s.encode_utf16() {
        h ^= (cu & 0xff) as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

// ---------- LCG (src/canon.mjs fallback stream) ----------

pub struct Lcg {
    pub s: u64,
}

impl Lcg {
    pub fn new(seed_hex: &str) -> Lcg {
        Lcg {
            s: fnv1a64(seed_hex),
        }
    }
    /// next(): (s >> 33) / 2^31 after the LCG step (Knuth MMIX constants).
    /// Named `next` to mirror `LCG.next()` in src/canon.mjs (not an Iterator).
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f64 {
        self.s = self
            .s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.s >> 33) as f64 / 2147483648.0 // Number(s>>33n) is exact (31 bits)
    }
    /// int(n) = Math.floor(next() * n)
    pub fn int(&mut self, n: i64) -> i64 {
        (self.next() * (n as f64)).floor() as i64
    }
}

// ---------- hex geometry (lattice order is identity, QB6 §1.3) ----------

/// field.mjs HEX_RADIUS = 4 (61 cells), sealed.
pub const HEX_RADIUS_DEFAULT: i32 = 4;

pub fn hex_dist(q1: i32, r1: i32, q2: i32, r2: i32) -> f64 {
    ((q1 - q2).abs() + (q1 + r1 - q2 - r2).abs() + (r1 - r2).abs()) as f64 / 2.0
}

/// buildLattice(): nested q=-R..R, r=-R..R keeping hexDist((q,r),(0,0))<=R.
/// Index order is part of the addressing identity — do not reorder.
pub fn build_lattice(radius: i32) -> Vec<String> {
    let mut cells = Vec::new();
    for q in -radius..=radius {
        for r in -radius..=radius {
            if hex_dist(q, r, 0, 0) <= radius as f64 {
                cells.push(format!("{},{}", q, r));
            }
        }
    }
    cells
}

// ---------- insertion-ordered string map (JS Map semantics) ----------

/// String-keyed map with guaranteed insertion-order iteration + O(1) lookup —
/// the JS Map replacement. Iteration order is load-bearing for float sums
/// (field.prior), so this type carries the identity.
pub struct OrdMap<V> {
    pub keys: Vec<String>,
    pub idx: HashMap<String, usize>,
    pub vals: Vec<V>,
}

impl<V> OrdMap<V> {
    pub fn new() -> Self {
        OrdMap {
            keys: Vec::new(),
            idx: HashMap::new(),
            vals: Vec::new(),
        }
    }
    pub fn get(&self, k: &str) -> Option<&V> {
        self.idx.get(k).map(|&i| &self.vals[i])
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut V> {
        self.idx.get(k).copied().map(|i| &mut self.vals[i])
    }
    pub fn len(&self) -> usize {
        self.vals.len()
    }
    pub fn is_empty(&self) -> bool {
        self.vals.is_empty()
    }
    pub fn entry<F: FnOnce() -> V>(&mut self, k: &str, mk: F) -> &mut V {
        if !self.idx.contains_key(k) {
            let i = self.vals.len();
            self.keys.push(k.to_string());
            self.idx.insert(k.to_string(), i);
            self.vals.push(mk());
        }
        let i = self.idx[k];
        &mut self.vals[i]
    }
    pub fn has(&self, k: &str) -> bool {
        self.idx.contains_key(k)
    }
    /// iteration in insertion order
    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.keys.iter().zip(self.vals.iter())
    }
    pub fn keys_ordered(&self) -> &[String] {
        &self.keys
    }
}

impl<V: Clone> Clone for OrdMap<V> {
    fn clone(&self) -> Self {
        OrdMap {
            keys: self.keys.clone(),
            idx: self.idx.clone(),
            vals: self.vals.clone(),
        }
    }
}

impl<V> Default for OrdMap<V> {
    fn default() -> Self {
        Self::new()
    }
}
