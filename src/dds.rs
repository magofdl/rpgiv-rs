//! One physical record format. Only unconditioned scalar fields are supported.
//! https://www.ibm.com/docs/en/i/7.4.0?topic=dds-example-describing-physical-file-using
use super::*;

pub fn parse_dds(source: &str) -> Res<(String, Vec<(String, Kind)>)> {
    let fmt = schema(source)?;
    Ok((fmt.name, fmt.fields))
}
#[derive(Clone)]
pub(super) struct Format {
    pub name: String,
    pub fields: Vec<(String, Kind)>,
    pub zoned: std::collections::BTreeSet<String>,
    pub keys: Vec<String>,
}
pub(super) fn schema(source: &str) -> Res<Format> {
    let mut zoned = std::collections::BTreeSet::new();
    let mut keys = vec![];
    if !source.is_ascii() || source.len() > 1_000_000 {
        return Err("expected ASCII DDS <= 1 MB".into());
    }
    let mut record = None;
    let mut fields = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for (i, raw) in source.lines().enumerate() {
        let bad = || format!("DDS line {}: unsupported layout", i + 1);
        if raw.trim().is_empty() {
            continue;
        }
        let line = format!("{raw:<80}").to_ascii_uppercase();
        if &line[5..6] != "A" {
            return Err(bad());
        }
        if &line[6..7] == "*" {
            continue;
        }
        let name = line[18..28].trim();
        if !line[6..16].trim().is_empty()
            || !line[17..18].trim().is_empty()
            || !line[28..29].trim().is_empty()
            || !line[37..].trim().is_empty()
            || !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(bad());
        }
        match &line[16..17] {
            "R" if record.is_none() && line[29..].trim().is_empty() => {
                record = Some(name.to_owned())
            }
            "K" if keys.len() < 32
                && seen.contains(name)
                && line[29..].trim().is_empty()
                && !keys.iter().any(|k| k == name) =>
            {
                keys.push(name.to_owned())
            }
            " " if keys.is_empty() && record.is_some() && seen.insert(name.to_owned()) => {
                let n = line[29..34].trim().parse::<u32>().map_err(|_| bad())?;
                let dec = line[35..37].trim();
                let ty = match &line[34..35] {
                    "A" | " " if dec.is_empty() && (1..=65535).contains(&n) => {
                        Kind::Char(n as usize)
                    }
                    "P" | "S" | " " if (1..=63).contains(&n) => {
                        let scale = dec.parse::<u32>().map_err(|_| bad())?;
                        if scale > n {
                            return Err(bad());
                        }
                        if &line[34..35] == "S" {
                            zoned.insert(name.to_owned());
                        }
                        Kind::Decimal(n, scale)
                    }
                    _ => return Err(bad()),
                };
                fields.push((name.to_owned(), ty));
            }
            _ => return Err(bad()),
        }
    }
    if fields.is_empty() {
        return Err("missing DDS fields".into());
    }
    Ok(Format {
        name: record.ok_or("missing record")?,
        fields,
        keys,
        zoned,
    })
}
