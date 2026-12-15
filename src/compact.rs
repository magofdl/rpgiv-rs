//! Exact signed coefficient and decimal scale. Failed checked operations promote
//! both inputs to arbitrary precision before evaluating the same expression.
use super::*;

const POW10: [i64; 19] = {
    let mut powers = [1; 19];
    let mut i = 1;
    while i < 19 {
        powers[i] = powers[i - 1] * 10;
        i += 1;
    }
    powers
};
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compact {
    raw: i64,
    scale: u32,
}
impl Compact {
    pub(super) const ZERO: Self = Self { raw: 0, scale: 0 };
    pub(super) fn from_parts(raw: i64, scale: u32) -> Option<Self> {
        (scale <= 18).then_some(Self { raw, scale })
    }
    fn change_scale(self, target: u32) -> Option<i64> {
        if self.scale == target {
            Some(self.raw)
        } else if self.scale < target {
            self.raw.checked_mul(POW10[(target - self.scale) as usize])
        } else {
            Some(self.raw / POW10[(self.scale - target) as usize])
        }
    }
    // Only truncate at a storage boundary. The destination cast still checks
    // precision and INT range. Wider intermediates use exact rational division.
    pub(super) fn divide_for(self, rhs: Self, target: &Kind) -> Option<Value> {
        let scale = match target {
            Kind::Int => 0,
            Kind::Decimal(_, s) if *s <= 18 => *s,
            _ => return None,
        };
        let shift = scale + rhs.scale;
        let mut numerator = i128::from(self.raw);
        let mut denominator = i128::from(rhs.raw);
        if shift >= self.scale {
            numerator *= i128::from(*POW10.get((shift - self.scale) as usize)?);
        } else {
            denominator *= i128::from(POW10[(self.scale - shift) as usize]);
        }
        let raw = i64::try_from(numerator.checked_div(denominator)?).ok()?;
        Some(Value::Small(Self { raw, scale }))
    }
    pub(super) fn integer(self) -> Option<i64> {
        let unit = POW10[self.scale as usize];
        (self.raw % unit == 0).then(|| self.raw / unit)
    }
    /// Exact value for consumers inspecting numeric literals in the AST.
    pub fn rational(self) -> Number {
        Number::new(self.raw.into(), POW10[self.scale as usize].into())
    }
    pub(super) fn cast(self, p: u32, s: u32) -> Option<Res<Value>> {
        if s > 18 {
            return None;
        }
        let raw = self.change_scale(s)?;
        if p <= 18 && raw.unsigned_abs() >= POW10[p as usize] as u64 {
            return Some(Err("decimal overflow".into()));
        }
        Some(Ok(Value::Small(Self { raw, scale: s })))
    }
    pub(super) fn render(self, fixed: bool) -> String {
        if self.scale == 0 {
            return self.raw.to_string();
        }
        // At most 19 digits plus a decimal point and a sign. Build backwards
        // so leading fractional zeros and the sign need no string inserts.
        let mut buf = [b'0'; 21];
        let mut start = buf.len();
        let mut raw = self.raw.unsigned_abs();
        let mut scale = self.scale;
        while !fixed && scale > 0 && raw.is_multiple_of(10) {
            raw /= 10;
            scale -= 1;
        }
        for _ in 0..scale {
            start -= 1;
            buf[start] += (raw % 10) as u8;
            raw /= 10;
        }
        if scale > 0 {
            start -= 1;
            buf[start] = b'.';
        }
        loop {
            start -= 1;
            buf[start] += (raw % 10) as u8;
            raw /= 10;
            if raw == 0 {
                break;
            }
        }
        if self.raw < 0 {
            start -= 1;
            buf[start] = b'-';
        }
        String::from_utf8(buf[start..].to_vec()).unwrap()
    }
    #[inline]
    pub(super) fn binary(self, op: &str, rhs: Self) -> Option<Value> {
        if op == "*" {
            return Self::from_parts(self.raw.checked_mul(rhs.raw)?, self.scale + rhs.scale)
                .map(Value::Small);
        }
        if op == "%DIV" {
            return Some(Value::Small(Self {
                raw: self.integer()?.checked_div(rhs.integer()?)?,
                scale: 0,
            }));
        }
        let scale = self.scale.max(rhs.scale);
        let a = self.change_scale(scale)?;
        let b = rhs.change_scale(scale)?;
        Some(match op {
            "+" => Value::Small(Self {
                raw: a.checked_add(b)?,
                scale,
            }),
            "-" => Value::Small(Self {
                raw: a.checked_sub(b)?,
                scale,
            }),
            "=" => Value::Flag(a == b),
            "<>" => Value::Flag(a != b),
            "<" => Value::Flag(a < b),
            ">" => Value::Flag(a > b),
            "<=" => Value::Flag(a <= b),
            ">=" => Value::Flag(a >= b),
            _ => return None,
        })
    }
}

impl Value {
    pub(super) fn promote(self) -> Self {
        match self {
            Self::Small(x) => Self::Num(x.rational()),
            v => v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(v: Value) -> String {
        match v.promote() {
            Value::Num(n) => n.to_string(),
            v => v.render(),
        }
    }

    #[test]
    fn stored_division_matches_exact_conversion() {
        let amount = Compact { raw: 100, scale: 2 };
        let divisor = Compact { raw: 117, scale: 2 };
        let stored = amount.divide_for(divisor, &Kind::Decimal(3, 2)).unwrap();
        assert_eq!(stored.render(), "0.85");

        let inputs: Vec<_> = [i64::MIN, -117, -1, 0, 1, 3, i64::MAX]
            .into_iter()
            .flat_map(|raw| [0, 2, 18].map(|scale| Compact { raw, scale }))
            .collect();
        for &a in &inputs {
            for &b in &inputs {
                for kind in [Kind::Int, Kind::Decimal(3, 2), Kind::Decimal(19, 18)] {
                    if let Some(value) = a.divide_for(b, &kind) {
                        let expected = kind.cast(Value::Num(a.rational() / b.rational()));
                        assert_eq!(
                            kind.cast(value).map(exact),
                            expected.map(exact),
                            "{a:?} / {b:?} as {kind:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn division_truncates_only_on_assignment() {
        let run = |expr: &str| {
            parse(&format!(
                "**free\ndcl-s x packed(3:2); x = {expr}; dsply x;"
            ))
            .unwrap()
            .run(&Fixture::default())
        };
        assert_eq!(run("1 / 3").output(), ["0.33"]);
        assert_eq!(run("1 / 3 * 3").output(), ["1"]);
        assert_eq!(run("1 / 0").error.as_deref(), Some("division by zero"));
        assert_eq!(run("100 / 3").error.as_deref(), Some("decimal overflow"));
    }

    // Force the existing arbitrary-precision path as an independent arithmetic
    // oracle. Compare rationals, not just the strings rounded for presentation.
    #[test]
    fn checked_operations_match_rationals() {
        let values = [i64::MIN, -1001, -10, -1, 0, 1, 10, 1001, i64::MAX];
        let inputs: Vec<_> = values
            .into_iter()
            .flat_map(|raw| [0, 1, 2, 18].map(|scale| Compact { raw, scale }))
            .collect();
        for &a in &inputs {
            assert_eq!(a.render(true), format_num(&a.rational(), a.scale));
            assert_eq!(a.render(false), Value::Num(a.rational()).render());
            for &b in &inputs {
                for op in ["+", "-", "*", "/", "%DIV", "=", "<>", "<", "<=", ">", ">="] {
                    let actual = binary(op, Value::Small(a), Value::Small(b)).map(exact);
                    let oracle =
                        binary(op, Value::Num(a.rational()), Value::Num(b.rational())).map(exact);
                    assert_eq!(actual, oracle, "{a:?} {op} {b:?}");
                }
            }
            for (precision, scale) in [(1, 0), (6, 3), (18, 0), (18, 18), (19, 0), (63, 42)] {
                let kind = Kind::Decimal(precision, scale);
                let result = kind.cast(Value::Small(a)).map(exact);
                let raw = (a.rational() * pow(scale)).to_integer();
                let expected = if raw.magnitude() >= pow(precision).magnitude() {
                    Err("decimal overflow".to_owned())
                } else {
                    Ok(Number::new(raw, pow(scale)).to_string())
                };
                assert_eq!(result, expected);
            }
        }
    }
}
