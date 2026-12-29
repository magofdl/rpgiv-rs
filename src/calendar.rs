//! Exact calendar arithmetic on the interpreter's ISO date and timestamp images.
use super::*;
use functions::INVALID_DATE;
const DAY: i128 = 86_400_000_000;

fn first(year: i128) -> i128 {
    let n = year - 1;
    365 * n + n / 4 - n / 100 + n / 400
}
fn length(y: i128, m: i128) -> i128 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
fn date(day: i128) -> Res<(i128, i128, i128)> {
    if !(0..first(10000)).contains(&day) {
        return Err(INVALID_DATE.into());
    }
    let (mut lo, mut hi) = (1, 10000);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if first(mid) <= day {
            lo = mid
        } else {
            hi = mid
        }
    }
    let mut rem = day - first(lo);
    for m in 1..=12 {
        let days = length(lo, m);
        if rem < days {
            return Ok((lo, m, rem + 1));
        }
        rem -= days;
    }
    Err(INVALID_DATE.into())
}
pub(super) fn clock(s: &str) -> Res<i128> {
    if s.len() != 16
        || !s.bytes().enumerate().all(|(i, b)| match i {
            0 => b == b'-',
            3 | 6 | 9 => b == b'.',
            _ => b.is_ascii_digit(),
        })
    {
        return Err(INVALID_DATE.into());
    }
    let num = |v: &str| v.parse::<i128>().map_err(|_| INVALID_DATE);
    let (h, m, t) = (num(&s[1..3])?, num(&s[4..6])?, num(&s[7..9])?);
    if h >= 24 || m >= 60 || t >= 60 {
        return Err(INVALID_DATE.into());
    }
    Ok(((h * 60 + m) * 60 + t) * 1_000_000 + num(&s[10..])?)
}
pub(super) fn shift(s: &str, unit: &str, n: i128, require_timestamp: bool) -> Res<Value> {
    let (y, m, d) = functions::components(s.get(..10).ok_or(INVALID_DATE)?)?;
    let (y, m, d) = (i128::from(y), i128::from(m), i128::from(d));
    let stamp = s.len() != 10;
    let mut us = if stamp {
        clock(&s[10..])?
    } else if require_timestamp {
        return Err(INVALID_DATE.into());
    } else {
        0
    };
    let (y, m, d) = match unit {
        "%MONTHS" | "%YEARS" => {
            let month = (y - 1) * 12 + (m - 1) + if unit == "%YEARS" { n * 12 } else { n };
            if !(0..9999 * 12).contains(&month) {
                return Err(INVALID_DATE.into());
            }
            let (y, m) = (month / 12 + 1, month % 12 + 1);
            (y, m, d.min(length(y, m)))
        }
        _ => {
            let step = match unit {
                "%DAYS" => DAY,
                _ if !stamp => return Err("clock duration requires timestamp".into()),
                "%HOURS" => 3_600_000_000,
                "%MINUTES" => 60_000_000,
                "%SECONDS" => 1_000_000,
                "%MSECONDS" => 1,
                _ => return Err("unsupported duration".into()),
            };
            us += step * n;
            let ordinal =
                first(y) + (1..m).map(|i| length(y, i)).sum::<i128>() + d - 1 + us.div_euclid(DAY);
            us = us.rem_euclid(DAY);
            date(ordinal)?
        }
    };
    let mut result = format!("{y:04}-{m:02}-{d:02}");
    if stamp {
        let secs = us / 1_000_000;
        result += &format!(
            "-{:02}.{:02}.{:02}.{:06}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60,
            us % 1_000_000
        )
    }
    Ok(Value::Text(result))
}

pub(super) fn format_date(date: &str, fmt: &str) -> Res<String> {
    let (y, m, d) = functions::components(date)?;
    let yy = y % 100;
    let ordinal = d
        + (1..m)
            .map(|i| length(y.into(), i.into()) as u32)
            .sum::<u32>();
    if matches!(fmt, "*JUL" | "*DMY" | "*MDY" | "*YMD") && !(1940..=2039).contains(&y)
        || matches!(fmt, "*CYMD" | "*CDMY" | "*CMDY") && !(1900..=2899).contains(&y)
    {
        return Err("year outside date format range".into());
    }
    let c = (y / 100).saturating_sub(19);
    Ok(match fmt {
        "*ISO" | "*JIS" => date.to_owned(),
        "*USA" | "*MDYY" => format!("{m:02}/{d:02}/{y:04}"),
        "*EUR" => format!("{d:02}.{m:02}.{y:04}"),
        "*DMYY" => format!("{d:02}/{m:02}/{y:04}"),
        "*YYMD" => format!("{y:04}/{m:02}/{d:02}"),
        "*CYMD" => format!("{c}{yy:02}/{m:02}/{d:02}"),
        "*CMDY" => format!("{c}{m:02}/{d:02}/{yy:02}"),
        "*CDMY" => format!("{c}{d:02}/{m:02}/{yy:02}"),
        "*DMY" => format!("{d:02}/{m:02}/{yy:02}"),
        "*MDY" => format!("{m:02}/{d:02}/{yy:02}"),
        "*YMD" => format!("{yy:02}/{m:02}/{d:02}"),
        "*JUL" => format!("{yy:02}/{ordinal:03}"),
        "*LONGJUL" => format!("{y:04}/{ordinal:03}"),
        _ => return Err("unsupported date conversion".into()),
    })
}
