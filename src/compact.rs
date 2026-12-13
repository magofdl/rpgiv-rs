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
#[derive(Debug, Clone, Copy)]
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
        let mut text = format!(
            "{:0>width$}",
            self.raw.unsigned_abs(),
            width = self.scale as usize + 1
        );
        text.insert(text.len() - self.scale as usize, '.');
        if !fixed {
            while text.ends_with('0') {
                text.pop();
            }
            if text.ends_with('.') {
                text.pop();
            }
        }
        if self.raw < 0 {
            text.insert(0, '-')
        }
        text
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
