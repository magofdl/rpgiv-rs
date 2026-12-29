//! Strict host representations for explicitly formatted temporal fields.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Temporal {
    IsoDate,
    HmsTime,
    Timestamp,
}
pub(super) const INVALID: &str = "invalid SQL temporal value";
const DAY: i64 = 86_400_000_000;
fn time(s: &str, sep: u8) -> Res<i64> {
    let b = s.as_bytes();
    if b.len() != 8 || b[2] != sep || b[5] != sep {
        return Err("unsupported SQL time representation".into());
    }
    let part = |i: usize, limit| -> Res<i64> {
        let (a, b) = (b[i], b[i + 1]);
        if !(a.is_ascii_digit() && b.is_ascii_digit()) {
            return Err("invalid SQL time syntax".into());
        }
        let n = i64::from(a - b'0') * 10 + i64::from(b - b'0');
        if n >= limit {
            return Err(INVALID.into());
        }
        Ok(n)
    };
    Ok(part(0, 24)? * 3600 + part(3, 60)? * 60 + part(6, 60)?)
}
fn stamp(s: &str, delta: i64) -> Res<String> {
    if !s.is_ascii()
        || s.len() != 26
        || &s[10..11] != "-"
        || &s[19..20] != "."
        || !s[20..].bytes().all(|b| b.is_ascii_digit())
    {
        return Err("unsupported SQL timestamp representation".into());
    }
    let (mut y, mut m, mut d) = functions::components(&s[..10]).map_err(|_| INVALID)?;
    let seconds = time(&s[11..19], b'.')?;
    let micros = s[20..].parse::<i64>().map_err(|_| INVALID)?;
    if !(-DAY..=DAY).contains(&delta) {
        return Err("timestamp offset exceeds one day".into());
    }
    let total = seconds * 1_000_000 + micros + delta;
    if total >= DAY {
        d += 1;
        if d > functions::month_days(y, m) {
            d = 1;
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
    } else if total < 0 {
        if d > 1 {
            d -= 1;
        } else {
            if m > 1 {
                m -= 1;
            } else {
                m = 12;
                y -= 1;
            }
            d = functions::month_days(y, m);
        }
    }
    if !(1..=9999).contains(&y) {
        return Err("timestamp arithmetic outside supported years".into());
    }
    let t = total.rem_euclid(DAY);
    let (h, min, sec, frac) = (
        t / 3_600_000_000,
        t / 60_000_000 % 60,
        t / 1_000_000 % 60,
        t % 1_000_000,
    );
    Ok(format!(
        "{y:04}-{m:02}-{d:02}-{h:02}.{min:02}.{sec:02}.{frac:06}"
    ))
}
impl Temporal {
    pub(super) fn initial(self) -> &'static str {
        match self {
            Self::IsoDate => "0001-01-01",
            Self::HmsTime => "00:00:00",
            Self::Timestamp => "0001-01-01-00.00.00.000000",
        }
    }
    pub(super) fn convert(self, raw: &str, delta: i64) -> Res<String> {
        let text = raw.trim_end_matches(' ');
        if self != Self::Timestamp && delta != 0 {
            return Err("expected a timestamp interval".into());
        }
        match self {
            Self::IsoDate => {
                if text.len() != 10 || !text.is_ascii() || &text[4..5] != "-" || &text[7..8] != "-"
                {
                    return Err("unsupported SQL date representation".into());
                }
                functions::components(text).map_err(|_| INVALID)?;
            }
            Self::HmsTime => {
                time(text, b':')?;
            }
            Self::Timestamp => return stamp(text, delta),
        }
        Ok(text.to_owned())
    }
}
