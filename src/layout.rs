//! Synthetic fixed-width ASCII interchange. No native IBM packed bytes.
use super::*;
impl Machine<'_> {
    pub(super) fn layout_name(&self, name: &str) -> String {
        if let Some(frame) = self.frames.last() {
            let scoped = format!("@{}:{name}", frame.procedure);
            if self.layouts.contains_key(&scoped) {
                return scoped;
            }
        }
        name.to_owned()
    }
    pub(super) fn compatible_fields(&self, a: &Kind, b: &Kind) -> bool {
        if a == b {
            return true;
        }
        if let (Kind::Record(x), Kind::Record(y)) = (a, b)
            && let (Some(left), Some(right)) = (self.layouts.get(x), self.layouts.get(y))
        {
            return left == right;
        }
        false
    }
    pub(super) fn in_range(&mut self, k: &str, end: &Expr, down: bool) -> Res<bool> {
        let limit = self.eval(end)?;
        if !matches!(self.field(k)?.0, Kind::Int | Kind::Decimal(_, 0)) {
            return Err("FOR requires integer counter".into());
        }
        Ok(matches!(
            binary(
                if down { ">=" } else { "<=" },
                self.field(k)?.1.clone(),
                limit
            )?,
            Value::Flag(true)
        ))
    }
    pub(super) fn for_target(&mut self, t: &Kind, e: &Expr) -> Res<Value> {
        let Expr::Fill(s) = e else {
            return self.eval(e);
        };
        match (t, s.as_str()) {
            (Kind::Decimal(p, 0), "*HIVAL" | "*LOVAL") => {
                let n = pow(*p) - BigInt::from(1);
                Ok(Value::Num(Number::from_integer(if s == "*LOVAL" {
                    -n
                } else {
                    n
                })))
            }
            (Kind::Char(w), _) if s.starts_with(char::from(39)) => {
                Ok(Value::Text(s[1..].chars().cycle().take(*w).collect()))
            }
            (Kind::Decimal(p, 0), _) if s.starts_with(char::from(39)) => {
                decimal(&s[1..].chars().cycle().take(*p as usize).collect::<String>())
            }
            _ => Err("unsupported figurative constant for target".into()),
        }
    }
    pub(super) fn like_kind(&self, k: &str) -> Res<Kind> {
        if let Ok((t, _)) = self.field(k) {
            if matches!(t, Kind::Record(_)) {
                return Err("LIKE requires a scalar".into());
            }
            return Ok(t.clone());
        }
        let mut path = k.split('.');
        let mut ty = Kind::Record(self.layout_name(path.next().unwrap()));
        for field in path {
            let Kind::Record(id) = ty else {
                return Err("LIKE requires a structure".into());
            };
            ty = self
                .layout(&id)
                .and_then(|fields| fields.iter().find(|(name, _, n)| name == field && *n == 0))
                .ok_or_else(|| format!("unknown LIKE field {k}"))?
                .1
                .clone()
        }
        if matches!(ty, Kind::Record(_)) {
            return Err("LIKE requires a scalar".into());
        }
        Ok(ty)
    }
    pub(super) fn leaves(&self, k: &str, out: &mut Vec<String>) -> Res<()> {
        if let Kind::Record(id) = &self.field(k)?.0 {
            for (name, _, count) in self.layout(id).ok_or("unknown layout")? {
                for i in 1..=(*count).max(1) {
                    let part = if *count == 0 {
                        format!("{k}.{name}")
                    } else {
                        format!("{k}.{name}({i})")
                    };
                    self.leaves(&part, out)?
                }
            }
        } else {
            out.push(k.into())
        }
        Ok(())
    }
    fn width(&self, k: &str) -> Res<usize> {
        match self.field(k)?.0 {
            Kind::Char(w) => Ok(w),
            Kind::Ind => Ok(1),
            Kind::Decimal(p, _) => Ok(p as usize),
            _ => Err(format!("unsupported ASCII layout for {k}")),
        }
    }
    pub(super) fn size(&self, k: &str) -> Res<usize> {
        if matches!(self.field(k)?.0, Kind::Int) {
            return Ok(4);
        }
        let mut fields = vec![];
        self.leaves(k, &mut fields)?;
        let mut size = 0;
        for name in fields {
            size += self.width(&name)?;
            if size > 65535 {
                return Err("record width limit".into());
            }
        }
        Ok(size)
    }
    pub(super) fn pack(&self, k: &str) -> Res<String> {
        let mut fields = vec![];
        self.leaves(k, &mut fields)?;
        let mut text = String::new();
        for name in fields {
            let w = self.width(&name)?;
            if text.len() + w > 65535 {
                return Err("record width limit".into());
            }
            let raw = self.formatted(&name)?;
            if matches!(self.field(&name)?.0, Kind::Decimal(..)) {
                let digits = raw.trim_start_matches('-').replace('.', "");
                if digits.len() > w && !digits[..digits.len() - w].bytes().all(|b| b == b'0') {
                    return Err("record decimal overflow".into());
                }
                text += &format!("{:0>w$}", &digits[digits.len().saturating_sub(w)..]);
                if raw.starts_with('-') {
                    let last = text.pop().unwrap() as usize - '0' as usize;
                    text.push(b"}JKLMNOPQR"[last] as char);
                }
            } else {
                text += &raw
            }
        }
        Ok(text)
    }
    pub(super) fn unpack(&mut self, k: &str, text: &str) -> Res<()> {
        if !text.is_ascii() || text.len() != self.size(k)? {
            return Err("record width mismatch".into());
        }
        let mut fields = vec![];
        self.leaves(k, &mut fields)?;
        let mut pos = 0;
        let mut values = vec![];
        for name in fields {
            let end = pos + self.width(&name)?;
            let mut raw = text[pos..end].to_owned();
            pos = end;
            if let Kind::Decimal(_, scale) = self.field(&name)?.0 {
                let negative = b"}JKLMNOPQR"
                    .iter()
                    .position(|b| Some(b) == raw.as_bytes().last());
                if let Some(i) = negative {
                    raw.pop();
                    raw.push((b'0' + i as u8) as char)
                }
                if !raw.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("invalid ASCII decimal".into());
                }
                if scale > 0 {
                    raw.insert(raw.len() - scale as usize, '.');
                    if raw.starts_with('.') {
                        raw.insert(0, '0')
                    }
                }
                if negative.is_some() {
                    raw.insert(0, '-')
                }
            }
            let v = self.convert(&name, &raw)?;
            values.push((name, v))
        }
        for (name, v) in values {
            self.assign(&name, v)?
        }
        Ok(())
    }
}
