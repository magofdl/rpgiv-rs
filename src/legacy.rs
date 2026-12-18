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
    pub(super) fn legacy(&mut self, op: &str, args: &[Expr]) -> Res<()> {
        let k = field(&args[0])?;
        match op {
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
            "DIV" => {
                let a = self.eval(&args[1])?;
                let b = self.eval(&args[2])?;
                let q = self.field(k)?.0.cast(binary("/", a.clone(), b.clone())?)?;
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
