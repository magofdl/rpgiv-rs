//! Local Unicode, two-byte cells. No host DBCS tables are consulted.
use super::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Ucs2,
    Utf16,
    Graphic,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wide {
    pub encoding: Encoding,
    pub capacity: usize,
    pub varying: bool,
}
impl Wide {
    pub(super) fn convert(&self, v: Value) -> Res<Value> {
        let text = match v {
            Value::Wide(k, s) if k == self.encoding => s,
            Value::Text(s) if s.is_ascii() => s,
            _ => return Err("expected matching double-byte value".into()),
        };
        if self.encoding != Encoding::Utf16 && text.chars().any(|c| c.len_utf16() != 1) {
            return Err("supplementary characters unsupported".into());
        }
        let mut out = String::new();
        let mut remaining = self.capacity;
        for c in text.chars() {
            if c.len_utf16() > remaining {
                break;
            }
            out.push(c);
            remaining -= c.len_utf16()
        }
        if !self.varying {
            out.push_str(&" ".repeat(remaining))
        }
        Ok(Value::Wide(self.encoding, out))
    }
    pub(super) fn size(self) -> usize {
        2 * self.capacity + if self.varying { 2 } else { 0 }
    }
    pub(super) fn encode(self, v: &Value) -> Res<Vec<u8>> {
        let Value::Wide(_, s) = self.convert(v.clone())? else {
            unreachable!()
        };
        let mut bytes = Vec::with_capacity(self.size());
        if self.varying {
            bytes.extend((s.encode_utf16().count() as u16).to_be_bytes())
        }
        for n in s.encode_utf16() {
            bytes.extend(n.to_be_bytes())
        }
        bytes.resize(self.size(), 0);
        Ok(bytes)
    }
    pub(super) fn decode(self, b: &[u8]) -> Res<Value> {
        if b.len() != self.size() {
            return Err("invalid wide field width".into());
        }
        let text = if self.varying {
            let n = u16::from_be_bytes([b[0], b[1]]) as usize;
            b.get(2..2 + 2 * n)
                .ok_or("invalid varying character length")?
        } else {
            b
        };
        let s = if self.encoding == Encoding::Utf16 {
            let u: Vec<_> = text
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_be_bytes)
                .collect();
            String::from_utf16(&u).map_err(|_| "invalid UTF-16 sequence")?
        } else {
            units(text)?
        };
        Ok(Value::Wide(self.encoding, s))
    }
}
fn units(b: &[u8]) -> Res<String> {
    b.as_chunks::<2>()
        .0
        .iter()
        .map(|p| {
            char::from_u32(u16::from_be_bytes(*p) as u32)
                .ok_or_else(|| "invalid UCS-2 surrogate".into())
        })
        .collect()
}
pub(super) fn literal(raw: &str, encoding: Encoding) -> Res<String> {
    let s = raw
        .strip_prefix(char::from(39))
        .ok_or("expected quoted double-byte literal")?;
    if s.is_empty() {
        return Err("empty wide literal".into());
    }
    if encoding == Encoding::Graphic {
        let pairs = s
            .strip_prefix('\u{e}')
            .and_then(|s| s.strip_suffix('\u{f}'))
            .ok_or("expected graphic shift delimiters")?;
        if pairs.is_empty() || !pairs.len().is_multiple_of(2) || !pairs.is_ascii() {
            return Err("invalid graphic pairs".into());
        }
        return units(pairs.as_bytes());
    }
    if !s.len().is_multiple_of(4) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid UCS-2 literal".into());
    }
    (0..s.len())
        .step_by(4)
        .map(|i| {
            u32::from_str_radix(&s[i..i + 4], 16)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| "invalid UCS-2 code unit".into())
        })
        .collect()
}
