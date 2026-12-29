//! Explicit interpreter extensions for RPG/400 operations that need runtime types.
use super::*;
fn field(e: &Expr) -> Res<&str> {
    if let Expr::Var(name) = e {
        Ok(name)
    } else {
        Err("expected RPG III field".into())
    }
}
pub(super) fn validate(op: &str, args: &[Expr]) -> Res<()> {
    let ok = matches!(
        (op, args),
        ("CAT" | "CATP", [Expr::Var(_), _, _, _])
            | (
                "MHHZO" | "MHLZO" | "MLHZO" | "MLLZO" | "BITON" | "BITOFF",
                [Expr::Var(_), _]
            )
            | ("TESTZ" | "TESTN", [Expr::Var(_), Expr::Lit(Value::Text(_))])
            | ("TESTB", [Expr::Var(_), _, Expr::Lit(Value::Text(_))])
            | ("DIV", [Expr::Var(_), _, _])
            | (
                "MOVE"
                    | "MOVEL"
                    | "MOVEP"
                    | "MOVELP"
                    | "FLAGS"
                    | "INPUT"
                    | "DATE"
                    | "DATEL"
                    | "TIME",
                [Expr::Var(_), _],
            )
            | (
                "LAYOUT" | "FORMAT" | "SAVE" | "MVR" | "STATUS",
                [Expr::Var(_)]
            )
            | ("RAF", [Expr::Var(_), Expr::Var(_)])
            | ("FORCE" | "DEACT", [Expr::Var(_)])
            | ("NEXT", [Expr::Var(_), _])
            | ("CYCLE", [Expr::Var(_)] | [Expr::Var(_), Expr::Var(_)])
            | ("RENAME", [Expr::Var(_), Expr::Var(_), Expr::Var(_)])
    );
    if !ok {
        return Err(format!("unsupported RPG III operation or arguments {op}"));
    }
    Ok(())
}
impl Machine<'_> {
    fn legacy_text(&mut self, e: &Expr) -> Res<String> {
        if let Expr::Var(k) = e
            && let Kind::Decimal(p, _) | Kind::Packed(p, _) = self.field(k)?.0
        {
            return layout::encode_decimal(&self.formatted(k)?, p as usize);
        }
        match self.eval(e)? {
            Value::Bytes(_) => Err("binary image requires a byte transfer".into()),
            value => Ok(value.render()),
        }
    }
    pub(super) fn move_bytes(&mut self, k: &str, src: &[u8], left: bool, pad: bool) -> Res<()> {
        let mut dst = self.field(k)?.1.bytes()?;
        if pad {
            dst.fill(b' ')
        }
        let n = dst.len().min(src.len());
        let offset = if left { 0 } else { dst.len() - n };
        let start = if left { 0 } else { src.len() - n };
        dst[offset..offset + n].copy_from_slice(&src[start..start + n]);
        self.assign(k, Value::image(dst))
    }
    fn transfer(&mut self, k: &str, src: &str, left: bool, pad: bool) -> Res<()> {
        if !src.is_ascii() {
            return Err("expected ASCII move".into());
        }
        let kind = self.field(k)?.0.clone();
        if matches!(kind, Kind::Char(_)) {
            return self.move_bytes(k, src.as_bytes(), left, pad);
        }
        if kind == Kind::Ind {
            return self.assign(k, self.convert(k, src)?);
        }
        let mut dst = self.legacy_text(&Expr::Var(k.into()))?;
        if pad {
            dst = "0".repeat(dst.len())
        }
        let n = src.len().min(dst.len());
        if left {
            dst.replace_range(..n, &src[..n])
        } else {
            dst.replace_range(dst.len() - n.., &src[src.len() - n..])
        }
        if let Kind::Decimal(_, s) | Kind::Packed(_, s) = kind {
            layout::decode_decimal(&mut dst, s)?
        }
        self.assign(k, self.convert(k, &dst)?)
    }
    fn test_flags(&mut self, expr: &Expr, values: [bool; 3]) -> Res<()> {
        let Expr::Lit(Value::Text(flags)) = expr else {
            return Err("expected flags".into());
        };
        if flags.len() != 6 || !flags.is_ascii() {
            return Err("bad indicators".into());
        }
        for (i, set) in values.into_iter().enumerate() {
            let flag = &flags[2 * i..2 * i + 2];
            if flag == "  " {
                continue;
            }
            if !flag.bytes().all(|v| v.is_ascii_digit()) || flag == "00" {
                return Err("invalid indicator".into());
            }
            self.assign(&format!("*IN{flag}"), Value::Flag(set))?
        }
        Ok(())
    }
    pub(super) fn legacy(&mut self, op: &str, args: &[Expr]) -> Res<()> {
        let k = field(&args[0])?;
        match op {
            "RAWFILE" => self.bind_raw(k),
            "RAF" => self.address_file(k, field(&args[1])?),
            "FORCE" => {
                if !self.db.cycle.iter().any(|x| x == k) {
                    return Err("FORCE requires cycle file".into());
                }
                self.db.force = Some(k.into());
                Ok(())
            }
            "CYCLE" => {
                let names = args
                    .iter()
                    .map(|a| field(a).map(str::to_owned))
                    .collect::<Res<Vec<_>>>()?;
                if names.iter().any(|s| !self.db.files.contains_key(s))
                    || names.len() == 2 && names[0] == names[1]
                {
                    return Err("invalid cycle input".into());
                }
                self.db.cycle = names.clone();
                let mut order = names;
                if self.db.force.take().is_some_and(|f| f != k) {
                    order.reverse()
                }
                for name in order {
                    self.access(&files::Access::read(&name))?;
                    if !self.eof[&name] {
                        return Ok(());
                    }
                }
                self.assign("*INLR", Value::Flag(true))
            }
            "NEXT" => {
                let name = self.eval(&args[1])?.render();
                self.next_device(k, name.trim_end())
            }
            "DEACT" => {
                self.permit("FREE", k)?;
                if !self.db.active_programs.remove(k) {
                    return Err("FREE requires active call stub".into());
                }
                self.report.effects.push(Effect::Deactivate(k.into()));
                Ok(())
            }
            "TESTZ" => {
                if !matches!(self.field(k)?.0, Kind::Char(_)) {
                    return Err("TESTZ requires fixed character".into());
                }
                let bytes = self.field(k)?.1.bytes()?;
                let b = *bytes.first().ok_or("empty TESTZ operand")?;
                let plus = matches!(b,b'&'|b'A'..=b'I'|b'{'|0xc0..=0xcf);
                let minus = matches!(b,b'-'|b'J'..=b'R'|b'}'|0xd0..=0xdf);
                self.test_flags(&args[1], [plus, minus, !plus && !minus])
            }
            "TESTN" => {
                if !matches!(self.field(k)?.0, Kind::Char(_)) {
                    return Err("TESTN requires fixed character".into());
                }
                let bytes = self.field(k)?.1.bytes()?;
                let digits = bytes.trim_ascii_start();
                let numeric = digits.split_last().is_some_and(|(last, leading)| {
                    leading.iter().all(u8::is_ascii_digit)
                        && matches!(last,b'0'..=b'9'|b'A'..=b'R'|b'{'|b'}')
                });
                let spaces = bytes[..bytes.len() - digits.len()]
                    .iter()
                    .all(|v| *v == b' ');
                self.test_flags(
                    &args[1],
                    [
                        numeric && digits.len() == bytes.len(),
                        numeric && spaces && digits.len() < bytes.len(),
                        spaces && digits.is_empty(),
                    ],
                )
            }
            "MHHZO" | "MHLZO" | "MLHZO" | "MLLZO" => {
                let src = field(&args[1])?;
                if !matches!(self.field(k)?.0, Kind::Char(_))
                    || !matches!(self.field(src)?.0, Kind::Char(_))
                {
                    return Err("zone move requires fixed character fields".into());
                }
                let source = self.field(src)?.1.bytes()?;
                let mut dest = self.field(k)?.1.bytes()?;
                let i = if op.as_bytes()[1] == b'H' {
                    0
                } else {
                    source.len() - 1
                };
                let j = if op.as_bytes()[2] == b'H' {
                    0
                } else {
                    dest.len() - 1
                };
                dest[j] = (dest[j] & 15) | (source[i] & 240);
                self.assign(k, Value::image(dest))
            }
            "BITON" | "BITOFF" | "TESTB" => {
                let mask = match &args[1] {
                    Expr::Lit(Value::Text(s))
                        if (1..=8).contains(&s.len())
                            && s.bytes().all(|b| matches!(b, b'0'..=b'7')) =>
                    {
                        s.bytes().fold(0u8, |m, b| m | (128 >> (b - b'0')))
                    }
                    Expr::Var(src) if self.field(src)?.0 == Kind::Char(1) => {
                        self.field(src)?.1.bytes()?[0]
                    }
                    _ => return Err("expected bit numbers or a one-byte mask".into()),
                };
                if self.field(k)?.0 != Kind::Char(1) {
                    return Err("expected one-byte bit field".into());
                }
                let byte = self.field(k)?.1.bytes()?[0];
                if op == "TESTB" {
                    let v = byte & mask;
                    self.test_flags(&args[2], [v == 0, v != 0 && v != mask, v == mask])
                } else {
                    self.assign(
                        k,
                        Value::image(vec![if op == "BITON" {
                            byte | mask
                        } else {
                            byte & !mask
                        }]),
                    )
                }
            }
            "LAYOUT" | "FORMAT" | "RENAME" => Ok(()), // validated in file preparation
            "STATUS" => {
                let layout = self.layouts.get(k).ok_or("missing status layout")?;
                for (name, _, _) in layout {
                    self.tick()?;
                    let key = format!("PSDS:{name}");
                    let raw = self
                        .fixture
                        .context
                        .get(&key)
                        .ok_or_else(|| format!("missing context {key}"))?;
                    self.assign(name, self.convert(name, raw)?)?;
                }
                Ok(())
            }
            "INPUT" => {
                let key = self.eval(&args[1])?.render();
                let raw = self
                    .fixture
                    .context
                    .get(&key)
                    .ok_or_else(|| format!("missing context {key}"))?;
                self.assign(k, self.convert(k, raw)?)
            }
            "TRUNC" => {
                let value = self.eval(&args[1])?;
                let v = self.fixed_result(k, value)?;
                self.assign(k, v)
            }
            "DIV" => {
                let a = self.eval(&args[1])?;
                let b = self.eval(&args[2])?;
                let q = self.fixed_result(k, binary("/", a.clone(), b.clone())?)?;
                self.remainder = Some(binary("-", a, binary("*", q.clone(), b)?)?);
                self.assign(k, q)
            }
            "MVR" => {
                let rem = self.remainder.take().ok_or("MVR requires DIV")?;
                self.assign(k, rem)
            }
            "SAVE" => {
                let mut text = String::new();
                for i in 1..=99 {
                    self.tick()?;
                    text += &self.formatted(&format!("*IN{i:02}"))?;
                }
                self.transfer(k, &text, true, false)
            }
            "FLAGS" => {
                let start = functions::positive(self.eval(&args[1])?)?;
                if start > 99 {
                    return Err("invalid indicator index".into());
                }
                let text = self.formatted(k)?;
                let bytes = &text.as_bytes()[..text.len().min(100 - start)];
                if !bytes.iter().all(|b| matches!(b, b'0' | b'1')) {
                    return Err("expected 0/1 indicators".into());
                }
                for (i, b) in bytes.iter().enumerate() {
                    self.tick()?;
                    self.assign(&format!("*IN{:02}", start + i), Value::Flag(*b == b'1'))?
                }
                Ok(())
            }
            "TIME" | "DATE" | "DATEL" => {
                let width = match self.field(k)?.0 {
                    Kind::Packed(p, _) => p as usize,
                    _ => self.size(k)?,
                };
                let mut text = String::new();
                if op == "TIME" {
                    let t = self
                        .fixture
                        .context
                        .get("TIME")
                        .ok_or("missing context TIME")?;
                    if t.len() != 6
                        || !t.bytes().all(|c| c.is_ascii_digit())
                        || &t[..2] > "23"
                        || &t[2..4] > "59"
                        || &t[4..] > "59"
                    {
                        return Err("invalid HHMMSS".into());
                    }
                    text += t;
                }
                if width != text.len() {
                    let date = self.fixture.date.as_deref().ok_or("missing date")?;
                    if date.len() != 10
                        || !date.is_ascii()
                        || &date[4..5] != "-"
                        || &date[7..8] != "-"
                        || !date
                            .bytes()
                            .enumerate()
                            .all(|(i, b)| matches!(i, 4 | 7) || b.is_ascii_digit())
                    {
                        return Err("expected YYYY-MM-DD".into());
                    }
                    let year = match width.checked_sub(text.len()) {
                        Some(6) => &date[2..4],
                        Some(8) => &date[..4],
                        Some(9..) if op != "TIME" && matches!(self.field(k)?.0, Kind::Char(_)) => {
                            &date[..4]
                        }
                        _ => return Err("invalid date/time field width".into()),
                    };
                    let m = &date[5..7];
                    let d = &date[8..];
                    text += &match self.eval(&args[1])?.render().as_str() {
                        "Y" => format!("{year}{m}{d}"),
                        "D" => format!("{d}{m}{year}"),
                        "M" => format!("{m}{d}{year}"),
                        _ => return Err("date order".into()),
                    };
                }
                if op != "TIME" && width > text.len() {
                    return self.transfer(k, &text, op == "DATEL", false);
                }
                self.assign(k, self.convert(k, &text)?)
            }
            "CAT" | "CATP" => {
                let a = self.legacy_text(&args[1])?;
                let b = self.legacy_text(&args[2])?;
                let spaces = self
                    .eval(&args[3])?
                    .render()
                    .parse::<usize>()
                    .map_err(|_| "invalid CAT spacing")?;
                if spaces > 65535 {
                    return Err("CAT spacing limit".into());
                }
                let text = if matches!(&args[3], Expr::Lit(Value::Text(_))) {
                    a + &b
                } else {
                    format!("{}{}{b}", a.trim_end_matches(' '), " ".repeat(spaces))
                };
                self.transfer(k, &text, true, op == "CATP")
            }
            "MOVE" | "MOVEL" | "MOVEP" | "MOVELP" => {
                if matches!(self.field(k)?.0, Kind::Char(_))
                    && let Expr::Var(source) = &args[1]
                    && matches!(self.field(source)?.0, Kind::Char(_) | Kind::Record(_))
                {
                    let bytes = self.eval(&args[1])?.bytes()?;
                    return self.move_bytes(k, &bytes, op.starts_with("MOVEL"), op.ends_with('P'));
                }
                let src = self.legacy_text(&args[1])?;
                self.transfer(k, &src, op.starts_with("MOVEL"), op.ends_with('P'))
            }
            _ => Err("unsupported RPG III instruction".into()),
        }
    }
}
