//! Physical record images with packed BCD and synthetic ASCII text and zoned fields.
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
            && let (Some(left), Some(right)) = (self.layout(x), self.layout(y))
        {
            return left == right;
        }
        false
    }
    pub(super) fn in_range(&mut self, k: &str, end: &Expr, down: bool) -> Res<bool> {
        let limit = self.eval(end)?;
        if !matches!(
            self.field(k)?.0,
            Kind::Unsigned(_)
                | Kind::Int20
                | Kind::Int5
                | Kind::Int3
                | Kind::Int
                | Kind::Decimal(_, 0)
                | Kind::Packed(_, 0)
        ) {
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
            (Kind::Wide(w), _) if s.starts_with("*ALLU") || s.starts_with("*ALLG") => {
                if (w.encoding == Encoding::Graphic) != s.starts_with("*ALLG") {
                    return Err("incompatible wide fill".into());
                }
                Ok(Value::Wide(
                    w.encoding,
                    s[5..].chars().cycle().take(w.capacity).collect(),
                ))
            }
            (Kind::Char(w), _) if s.starts_with("*ALLX") => {
                let bytes = s.as_bytes()[5..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| {
                        u8::from_str_radix(
                            std::str::from_utf8(pair).map_err(|_| "invalid hex")?,
                            16,
                        )
                        .map_err(|_| "invalid hex")
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::image(bytes.into_iter().cycle().take(*w).collect()))
            }
            (Kind::Char(w), "*ZERO" | "*ZEROS") => Ok(Value::Text("0".repeat(*w))),
            (_, "*ZERO" | "*ZEROS") => self.eval(e),
            (Kind::Unsigned(_), "*HIVAL") => {
                decimal(&t.unsigned_max().ok_or("invalid UNS")?.to_string())
            }
            (Kind::Unsigned(_), "*LOVAL") => decimal("0"),
            (Kind::Int, "*HIVAL") => decimal("2147483647"),
            (Kind::Int, "*LOVAL") => decimal("-2147483648"),
            (Kind::Int20, "*HIVAL") => decimal("9223372036854775807"),
            (Kind::Int20, "*LOVAL") => decimal("-9223372036854775808"),
            (Kind::Int5, "*HIVAL") => decimal("32767"),
            (Kind::Int5, "*LOVAL") => decimal("-32768"),
            (Kind::Int3, "*HIVAL") => decimal("127"),
            (Kind::Int3, "*LOVAL") => decimal("-128"),
            (
                Kind::BinaryDecimal(p, scale) | Kind::Decimal(p, scale) | Kind::Packed(p, scale),
                "*HIVAL" | "*LOVAL",
            ) => {
                let n = pow(*p) - BigInt::from(1);
                Ok(Value::Num(Number::new(
                    if s == "*LOVAL" { -n } else { n },
                    pow(*scale),
                )))
            }
            (Kind::Char(w), _) if s.starts_with(char::from(39)) => {
                Ok(Value::Text(s[1..].chars().cycle().take(*w).collect()))
            }
            (Kind::Decimal(p, 0) | Kind::Packed(p, 0), _) if s.starts_with(char::from(39)) => {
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
            if let Kind::Decimal(n, s) = t
                && self.db.unqualified_fields.contains_key(k)
                && self.frames.is_empty()
                && self.program.cycle
            {
                return Ok(Kind::Packed(*n, *s));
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
        self.field(k)?
            .0
            .storage_width()
            .ok_or_else(|| format!("unsupported layout for {k}"))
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
    pub(super) fn pack(&self, k: &str) -> Res<Vec<u8>> {
        let mut out = Vec::with_capacity(self.size(k)?);
        let mut fields = vec![];
        self.leaves(k, &mut fields)?;
        for name in fields {
            let (ty, value) = self.field(&name)?;
            out.extend(encode(ty, value)?);
        }
        Ok(out)
    }
    pub(super) fn unpack(&mut self, k: &str, text: &[u8]) -> Res<()> {
        if text.len() != self.size(k)? {
            return Err("record width mismatch".into());
        }
        let mut fields = vec![];
        self.leaves(k, &mut fields)?;
        let mut pos = 0;
        let mut values = vec![];
        for name in fields {
            let end = pos + self.width(&name)?;
            let v = self.decode_local(&self.field(&name)?.0, &name, &text[pos..end])?;
            values.push((name, v));
            pos = end;
        }
        for (name, v) in values {
            self.assign(&name, v)?
        }
        Ok(())
    }
}
impl Kind {
    pub(super) fn unsigned_max(&self) -> Option<u64> {
        match self {
            Self::Unsigned(3) => Some(u8::MAX.into()),
            Self::Unsigned(5) => Some(u16::MAX.into()),
            Self::Unsigned(10) => Some(u32::MAX.into()),
            Self::Unsigned(20) => Some(u64::MAX),
            _ => None,
        }
    }
    pub(super) fn storage_width(&self) -> Option<usize> {
        match self {
            Self::Wide(w) => Some(w.size()),
            Self::Char(w) => Some(*w),
            Self::Unsigned(_) => self.unsigned_max().map(|n| (n.count_ones() / 8) as usize),
            Self::Float(n @ (4 | 8)) => Some(*n as usize),
            Self::BinaryDecimal(1..=4, _) => Some(2),
            Self::BinaryDecimal(5..=9, _) => Some(4),
            Self::Int20 => Some(8),
            Self::Ind | Self::Int3 => Some(1),
            Self::Int5 => Some(2),
            Self::Decimal(p, _) => Some(*p as usize),
            Self::Packed(p, _) => Some(*p as usize / 2 + 1),
            _ => None,
        }
    }
    pub(super) fn same_value_type(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Decimal(p, s), Self::Packed(q, t))
            | (Self::Packed(p, s), Self::Decimal(q, t)) => p == q && s == t,
            _ => self == other,
        }
    }
}
impl Value {
    pub(super) fn image(b: Vec<u8>) -> Self {
        if b.iter().all(|v| matches!(v, 32..=126)) {
            Self::Text(String::from_utf8(b).unwrap())
        } else {
            Self::Bytes(b)
        }
    }
    pub(super) fn bytes(&self) -> Res<Vec<u8>> {
        match self {
            Self::Text(s) if s.is_ascii() => Ok(s.as_bytes().to_vec()),
            Self::Bytes(b) => Ok(b.clone()),
            _ => Err("expected text or record bytes".into()),
        }
    }
}
pub(super) fn encode(ty: &Kind, value: &Value) -> Res<Vec<u8>> {
    match ty {
        Kind::Decimal(p, s) | Kind::Packed(p, s) => {
            let raw = match value {
                Value::Small(n) => n.render(true),
                Value::Num(n) => format_num(n, *s),
                _ => return Err("expected decimal".into()),
            };
            if matches!(ty, Kind::Packed(..)) {
                packed(&raw, *p, *s)
            } else {
                Ok(encode_decimal(&raw, *p as usize)?.into_bytes())
            }
        }
        Kind::Unsigned(_) => {
            let n = ty
                .cast(value.clone())?
                .render()
                .parse::<u64>()
                .map_err(|_| "expected UNS")?;
            Ok(n.to_be_bytes()[8 - ty.storage_width().ok_or("invalid UNS")?..].to_vec())
        }
        Kind::Wide(w) => w.encode(value),
        Kind::Float(n) => float_bytes(*n, value.clone()),
        Kind::BinaryDecimal(_, scale) => {
            let Value::Small(n) = ty.cast(value.clone())? else {
                return Err("expected BINDEC".into());
            };
            let raw = i32::try_from((n.rational() * pow(*scale)).to_integer())
                .map_err(|_| "BINDEC overflow")?;
            Ok(raw.to_be_bytes()[4 - ty.storage_width().ok_or("invalid BINDEC")?..].to_vec())
        }
        Kind::Int20 => Ok(ty
            .cast(value.clone())?
            .render()
            .parse::<i64>()
            .map_err(|_| "invalid INT(20)")?
            .to_be_bytes()
            .to_vec()),
        Kind::Int3 => {
            let Value::Small(n) = ty.cast(value.clone())? else {
                return Err("expected INT(3)".into());
            };
            let signed = n
                .integer()
                .and_then(|x| i8::try_from(x).ok())
                .ok_or("decimal overflow")?;
            Ok(signed.to_be_bytes().to_vec())
        }
        Kind::Int5 => {
            let Value::Small(n) = ty.cast(value.clone())? else {
                return Err("expected INT(5)".into());
            };
            let signed = n
                .integer()
                .and_then(|x| i16::try_from(x).ok())
                .ok_or("decimal overflow")?;
            Ok(signed.to_be_bytes().to_vec())
        }
        Kind::Ind => Ok(value.render().into_bytes()),
        _ => value.bytes(),
    }
}
pub(super) fn decode(ty: &Kind, key: &str, b: &[u8]) -> Res<Value> {
    if matches!(ty, Kind::Char(_)) {
        return Ok(Value::image(b.to_vec()));
    }
    let raw = match ty {
        Kind::Ind => {
            return match b {
                b"0" => Ok(Value::Flag(false)),
                b"1" => Ok(Value::Flag(true)),
                _ => Err("invalid indicator image".into()),
            };
        }
        Kind::Wide(w) => return w.decode(b),
        Kind::Float(n) => return float_value(*n, b),
        Kind::BinaryDecimal(_, scale) => {
            if Some(b.len()) != ty.storage_width() {
                return Err("invalid BINDEC width".into());
            }
            return ty.cast(Value::Num(Number::new(
                BigInt::from_signed_bytes_be(b),
                pow(*scale),
            )));
        }
        Kind::Unsigned(_) => {
            if Some(b.len()) != ty.storage_width() {
                return Err("invalid UNS width".into());
            }
            let mut data = [0; 8];
            data[8 - b.len()..].copy_from_slice(b);
            u64::from_be_bytes(data).to_string()
        }
        Kind::Int20 => {
            i64::from_be_bytes(b.try_into().map_err(|_| "invalid INT(20) width")?).to_string()
        }
        Kind::Int3 => {
            i8::from_be_bytes(b.try_into().map_err(|_| "invalid INT(3) width")?).to_string()
        }
        Kind::Int5 => {
            i16::from_be_bytes(b.try_into().map_err(|_| "invalid INT(5) width")?).to_string()
        }
        Kind::Packed(p, s) => unpacked(b, *p, *s)?,
        _ => {
            if !b.is_ascii() {
                return Err("invalid ASCII decimal".into());
            }
            let mut raw = String::from_utf8(b.to_vec()).unwrap();
            if let Kind::Decimal(_, s) = ty {
                decode_decimal(&mut raw, *s)?
            }
            raw
        }
    };
    Machine::convert_as(ty, key, &raw)
}
// The input is already cast to the declared scale. The extra high nibble
// for an even precision is padding, never an additional significant digit.
pub(super) fn packed(raw: &str, p: u32, s: u32) -> Res<Vec<u8>> {
    let magnitude = raw.strip_prefix('-').unwrap_or(raw);
    if !(1..=63).contains(&p)
        || s > p
        || magnitude.is_empty()
        || magnitude.starts_with('.')
        || magnitude.ends_with('.')
        || magnitude.matches('.').count() > 1
        || magnitude.split_once('.').map_or(0, |(_, d)| d.len()) != s as usize
        || !magnitude
            .replace('.', "")
            .bytes()
            .all(|v| v.is_ascii_digit())
    {
        return Err("invalid packed decimal".into());
    }
    let digits = encode_decimal(magnitude, p as usize)?;
    let mut nibbles = vec![0; usize::from(p.is_multiple_of(2))];
    nibbles.extend(digits.bytes().map(|d| d - b'0'));
    nibbles.push(if raw.starts_with('-') && nibbles.iter().any(|d| *d != 0) {
        13
    } else {
        15
    });
    Ok(nibbles
        .as_chunks::<2>()
        .0
        .iter()
        .map(|n| (n[0] << 4) | n[1])
        .collect())
}
pub(super) fn unpacked(b: &[u8], p: u32, s: u32) -> Res<String> {
    if !(1..=63).contains(&p) || s > p || b.len() != p as usize / 2 + 1 {
        return Err("invalid packed width".into());
    }
    let mut n: Vec<_> = b.iter().flat_map(|v| [v >> 4, v & 15]).collect();
    let negative = match n.pop() {
        Some(11 | 13) => true,
        Some(10 | 12 | 14 | 15) => false,
        _ => return Err("invalid packed sign".into()),
    };
    if p.is_multiple_of(2) && n.remove(0) != 0 {
        return Err("invalid packed padding".into());
    }
    if n.iter().any(|d| *d > 9) {
        return Err("invalid packed digit".into());
    }
    let mut raw: String = n.iter().map(|d| char::from(b'0' + d)).collect();
    let leading = raw.bytes().take_while(|d| *d == b'0').count();
    raw.drain(..leading.min((p - s).saturating_sub(1) as usize));
    decode_decimal(&mut raw, s)?;
    if negative && n.iter().any(|d| *d != 0) {
        raw.insert(0, '-')
    }
    Ok(raw)
}
pub(super) fn encode_decimal(raw: &str, w: usize) -> Res<String> {
    let mut text = String::new();
    let digits = raw.trim_start_matches('-').replace('.', "");
    if digits.len() > w && !digits[..digits.len() - w].bytes().all(|b| b == b'0') {
        return Err("record decimal overflow".into());
    }
    text += &format!("{:0>w$}", &digits[digits.len().saturating_sub(w)..]);
    if raw.starts_with('-') {
        let last = text.pop().unwrap() as usize - '0' as usize;
        text.push(b"}JKLMNOPQR"[last] as char);
    }

    Ok(text)
}
pub(super) fn decode_decimal(raw: &mut String, scale: u32) -> Res<()> {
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

    Ok(())
}

pub(super) fn float_bytes(width: u32, value: Value) -> Res<Vec<u8>> {
    use num_traits::ToPrimitive;
    let Value::Num(n) = value.promote() else {
        return Err("expected numeric FLOAT".into());
    };
    let n = n
        .to_f64()
        .filter(|x| x.is_finite())
        .ok_or("FLOAT overflow")?;
    match width {
        4 if (n as f32).is_finite() => Ok((n as f32).to_be_bytes().to_vec()),
        8 => Ok(n.to_be_bytes().to_vec()),
        _ => Err("invalid FLOAT size or overflow".into()),
    }
}
pub(super) fn float_value(width: u32, b: &[u8]) -> Res<Value> {
    let value = match width {
        4 => f32::from_be_bytes(b.try_into().map_err(|_| "invalid FLOAT(4) width")?) as f64,
        8 => f64::from_be_bytes(b.try_into().map_err(|_| "invalid FLOAT(8) width")?),
        _ => return Err("invalid FLOAT width".into()),
    };
    Ok(Value::Num(
        Number::from_float(value).ok_or("non-finite FLOAT")?,
    ))
}

#[cfg(test)]
mod binary_tests {
    use super::*;
    use proptest::prelude::*;
    proptest! {
    #[test]
    fn scaled_storage(n in -9999i32..=9999, scale in 0..=4u32, precision in prop_oneof![Just(4u32),Just(5u32),Just(9u32)]){
    let t=Kind::BinaryDecimal(precision,scale);
    let v=Value::Num(Number::new(n.into(),pow(scale)));
    let raw=encode(&t,&v).unwrap();
    prop_assert_eq!(&raw[..],&n.to_be_bytes()[if precision<=4{2}else{0}..]);
    prop_assert_eq!(decode(&t,"N",&raw).unwrap().promote().render(),v.render());
    }
    #[test]
    fn finite_binary32(bits in any::<u32>()){
    let n=f32::from_bits(bits); let b=bits.to_be_bytes();
    if n.is_finite(){
    let value=float_value(4,&b).unwrap();
    let expected=if n==0.0{[0;4]}else{b};
    prop_assert_eq!(float_bytes(4,value).unwrap(),expected.to_vec());
    }else{prop_assert!(float_value(4,&b).is_err())}
    }
    }
}
