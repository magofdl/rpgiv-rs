//! Program-described, fixed-width array input and LR-controlled output.
use super::*;

#[derive(Debug)]
pub struct Device {
    pub(crate) name: String,
    pub(crate) width: usize,
    pub(crate) input: bool,
    pub(crate) output: bool,
}
#[derive(Debug, Default)]
pub(super) struct Transfer {
    pub from: Option<String>,
    pub to: Option<String>,
    pub format: Option<String>,
    pub per: usize,
    pub(crate) width: usize,
    pub(crate) count: usize,
    pub(crate) order: Option<bool>,
    pub(crate) scale: Option<u32>,
}
#[derive(Debug, Default)]
pub(super) struct Arrays {
    pub specs: Map<String, Transfer>,
    pub translation: Map<String, Map<u8, u8>>,
}
impl Arrays {
    pub fn split<'a>(&mut self, src: &'a str) -> Res<&'a str> {
        let mut offset = 0;
        for raw in src.split_inclusive('\n') {
            if raw.trim_end().eq_ignore_ascii_case("**FTRANS") {
                let mut group = vec![];
                let mut mapped = false;
                for line in src[offset + raw.len()..].lines() {
                    if !line.is_ascii() || line.len() > 80 || line.len() < 11 {
                        return Err("invalid FTRANS card".into());
                    }
                    let id = line[..10].trim().to_ascii_uppercase();
                    let pairs = line[10..].trim_end();
                    if id == "*EQUATE" && group.is_empty() {
                        group = pairs.split(',').map(str::to_ascii_uppercase).collect();
                        if group.iter().any(|k| k.is_empty()) || group.len() > 32 {
                            return Err("invalid *EQUATE group".into());
                        }
                        continue;
                    }
                    let names = if id == "*EQUATE" {
                        mapped = true;
                        group.clone()
                    } else {
                        vec![id]
                    };
                    if names.is_empty() || pairs.is_empty() || !pairs.len().is_multiple_of(4) {
                        return Err("invalid FTRANS pairs".into());
                    }
                    for key in names {
                        let map = self.translation.entry(key).or_default();
                        for i in (0..pairs.len()).step_by(4) {
                            let byte = |j: usize| {
                                u8::from_str_radix(&pairs[j..j + 2], 16)
                                    .ok()
                                    .filter(|b| b.is_ascii())
                                    .ok_or("expected ASCII translation")
                            };
                            let (a, b) = (byte(i)?, byte(i + 2)?);
                            if map.values().any(|v| *v == b) || map.insert(a, b).is_some() {
                                return Err("ambiguous FTRANS table".into());
                            }
                        }
                    }
                }
                if self.translation.is_empty() || !group.is_empty() && !mapped {
                    return Err("missing FTRANS pairs".into());
                }
                return Ok(&src[..offset]);
            }
            offset += raw.len()
        }
        Ok(src)
    }
    pub fn bind(&mut self, body: &Block, mode: Option<&str>) -> Res<()> {
        if self.translation.is_empty() == (mode == Some("*SRC")) {
            return Err("FTRANS(*SRC) requires translation cards".into());
        }
        let mut files = Map::new();
        let mut used = std::collections::BTreeSet::new();
        let mut local = false;
        for stmt in body {
            match &stmt.op {
                Op::Begin(_, true, _) => local = true,
                Op::End(true) => local = false,
                Op::ArrayDevice(device) => {
                    if local || files.insert(device.name.clone(), device).is_some() {
                        return Err("invalid array file declaration".into());
                    }
                }
                Op::Array(k, kind, n) | Op::OrderedArray(k, kind, n, _)
                    if self.specs.contains_key(k) =>
                {
                    let t = self.specs.get_mut(k).unwrap();
                    if local || t.width != 0 {
                        return Err("expected unique global file array".into());
                    }
                    t.count = *n as usize;
                    if let Op::OrderedArray(_, _, _, order) = stmt.op {
                        t.order = Some(order)
                    }
                    t.width = match kind {
                        Kind::Char(w) if t.format.is_none() => *w,
                        Kind::Packed(p, s) | Kind::Decimal(p, s) | Kind::BinaryDecimal(p, s) => {
                            t.scale = Some(*s);
                            *p as usize
                                + match t.format.as_deref() {
                                    None | Some("S") => 0,
                                    Some("L" | "R") => 1,
                                    _ => return Err("unsupported EXTFMT".into()),
                                }
                        }
                        _ => return Err("unsupported file array element".into()),
                    };
                    for (key, input) in [(t.from.as_ref(), true), (t.to.as_ref(), false)] {
                        let Some(key) = key else { continue };
                        let dev = files.get(key).ok_or("undeclared array file")?;
                        if !used.insert((key.clone(), input))
                            || if input { !dev.input } else { !dev.output }
                            || t.width.checked_mul(t.per) != Some(dev.width)
                        {
                            return Err("array file layout or usage mismatch".into());
                        }
                    }
                }
                _ => (),
            }
        }
        if self.specs.values().any(|t| t.width == 0)
            || self.translation.keys().any(|k| {
                if k == "*FILES" {
                    files.is_empty() || self.translation.len() != 1
                } else {
                    !files.contains_key(k)
                }
            })
            || files.values().any(|d| {
                d.input && !used.contains(&(d.name.clone(), true))
                    || d.output && !used.contains(&(d.name.clone(), false))
            })
        {
            return Err("unbound array file or translation".into());
        }
        Ok(())
    }
    fn translate(&self, key: &str, line: &str, out: bool) -> Res<String> {
        if !line.is_ascii() {
            return Err("expected ASCII array record".into());
        }
        let Some(map) = self
            .translation
            .get(key)
            .or_else(|| self.translation.get("*FILES"))
        else {
            return Ok(line.into());
        };
        Ok(line
            .bytes()
            .map(|b| {
                char::from(
                    if out {
                        map.iter().find_map(|(x, y)| (*y == b).then_some(*x))
                    } else {
                        map.get(&b).copied()
                    }
                    .unwrap_or(b),
                )
            })
            .collect())
    }
}
impl Transfer {
    fn decode(&self, raw: &str) -> Res<Value> {
        let Some(scale) = self.scale else {
            return Ok(Value::Text(raw.into()));
        };
        let mut s = raw.to_owned();
        let sign = match self.format.as_deref() {
            Some("L") => Some(s.remove(0)),
            Some("R") => s.pop(),
            _ => None,
        };
        if sign.is_some()
            && (!s.bytes().all(|b| b.is_ascii_digit()) || !matches!(sign, Some('+' | '-' | ' ')))
        {
            return Err("invalid signed array field".into());
        }
        layout::decode_decimal(&mut s, scale)?;
        if sign == Some('-') {
            s.insert(0, '-')
        }
        decimal(&s)
    }
    fn encode(&self, value: &Value) -> Res<String> {
        let Some(scale) = self.scale else {
            return String::from_utf8(value.bytes()?).map_err(|_| "invalid text array".into());
        };
        let raw = match value {
            Value::Small(n) => n.render(true),
            Value::Num(n) => format_num(n, scale),
            _ => return Err("expected numeric array".into()),
        };
        let sign = if raw.starts_with('-') { '-' } else { '+' };
        if let Some(pos @ ("L" | "R")) = self.format.as_deref() {
            let digits = layout::encode_decimal(raw.trim_start_matches('-'), self.width - 1)?;
            return Ok(if pos == "L" {
                format!("{sign}{digits}")
            } else {
                format!("{digits}{sign}")
            });
        }
        layout::encode_decimal(&raw, self.width)
    }
}
impl Machine<'_> {
    pub(super) fn load_array_file(&mut self, k: &str) -> Res<()> {
        let arrays = &self.program.modules[0].arrays;
        let Some(t) = arrays.specs.get(k) else {
            return Ok(());
        };
        let Some(file) = &t.from else { return Ok(()) };
        self.permit("READ", file)?;
        let rows = self.fixture.tables.get(file).ok_or("missing array file")?;
        if rows.len() != t.count.div_ceil(t.per) {
            return Err("array file record count".into());
        }
        let mut prev = None;
        for (i, row) in rows.iter().enumerate() {
            let line = row.get("DATA").ok_or("expected DATA column")?;
            if row.len() != 1 || line.len() != t.width * t.per {
                return Err("array record width".into());
            }
            self.charge(line.len())?;
            let line = arrays.translate(file, line, false)?;
            for j in 0..t.per {
                let index = i * t.per + j;
                if index == t.count {
                    if !line[j * t.width..].trim().is_empty() {
                        return Err("extra array data".into());
                    }
                    break;
                }
                self.tick()?;
                let v = t.decode(&line[j * t.width..(j + 1) * t.width])?;
                if let (Some(desc), Some(before)) = (t.order, prev.take())
                    && matches!(
                        binary(if desc { "<" } else { ">" }, before, v.clone())?,
                        Value::Flag(true)
                    )
                {
                    return Err("array out of sequence".into());
                }
                self.assign(&format!("{k}({})", index + 1), v.clone())?;
                prev = Some(v)
            }
        }
        Ok(())
    }
    pub(super) fn flush_array_files(&mut self) -> Res<()> {
        if !matches!(self.field("*INLR")?.1, Value::Flag(true)) {
            return Ok(());
        }
        let arrays = &self.program.modules[0].arrays;
        for (k, t) in &arrays.specs {
            let Some(file) = &t.to else { continue };
            self.permit("WRITE", file)?;
            for i in (1..=t.count).step_by(t.per) {
                self.charge(t.width * t.per + file.len() + 96)?;
                let mut line = String::new();
                for j in i..=t.count.min(i + t.per - 1) {
                    self.tick()?;
                    line += &t.encode(&self.field(&format!("{k}({j})"))?.1)?;
                }
                let line = arrays.translate(
                    file,
                    &format!("{line:width$}", width = t.width * t.per),
                    true,
                )?;
                self.report.effects.push(Effect::Write {
                    file: file.clone(),
                    row: [("DATA".into(), line)].into(),
                })
            }
        }
        Ok(())
    }
}
