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

    pub keys: Vec<String>,
    pub aliases: Row,
    pub nullable: std::collections::BTreeSet<String>,
}
pub(super) fn schema(source: &str) -> Res<Format> {
    schema_with(source, false)
}
pub(super) fn schema_with(source: &str, datetime: bool) -> Res<Format> {
    let mut aliases = Row::new();
    let mut keys = vec![];
    let mut nullable = std::collections::BTreeSet::new();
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
                let kw = line[37..].trim();
                if !kw.is_empty() && kw != "ALWNULL" {
                    let alias = kw
                        .strip_prefix("ALIAS(")
                        .and_then(|s| s.strip_suffix(')'))
                        .ok_or_else(bad)?;
                    if alias.len() > 100
                        || !alias.starts_with(|c: char| c.is_ascii_alphabetic())
                        || !alias
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    {
                        return Err(bad());
                    }
                    aliases.insert(name.to_owned(), alias.to_owned());
                }
                let n = if datetime && line[29..34].trim().is_empty() {
                    0
                } else {
                    line[29..34].trim().parse::<u32>().map_err(|_| bad())?
                };
                let dec = line[35..37].trim();
                let ty = match &line[34..35] {
                    "L" | "T" | "Z" if datetime && n == 0 && dec.is_empty() => {
                        Kind::Char(match &line[34..35] {
                            "L" => 10,
                            "T" => 8,
                            _ => 26,
                        })
                    }
                    "A" | " " if dec.is_empty() && (1..=65535).contains(&n) => {
                        Kind::Char(n as usize)
                    }
                    "P" | "S" | " " if (1..=63).contains(&n) => {
                        let scale = dec.parse::<u32>().map_err(|_| bad())?;
                        if scale > n {
                            return Err(bad());
                        }
                        if &line[34..35] == "S" {
                            Kind::Decimal(n, scale)
                        } else {
                            Kind::Packed(n, scale)
                        }
                    }
                    _ => return Err(bad()),
                };
                if line[37..].trim() == "ALWNULL" {
                    nullable.insert(name.to_owned());
                }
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
        aliases,
        keys,
        nullable,
    })
}

pub(super) fn disk_schema(text: &str, spec: &FileSpec, datetime: bool) -> Res<Format> {
    if spec.formats.is_none() {
        return schema_with(text, datetime);
    }
    if !text.is_ascii() || text.len() > 1_000_000 {
        return Err("invalid disk DDS".into());
    }
    let (include, names) = spec.formats.as_ref().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let text = text.replace("\r\n", "\n");
    let mut parts = vec![];
    for (offset, line) in text.lines().scan(0, |o, line| {
        let pos = *o;
        *o += line.len() + 1;
        Some((pos, line))
    }) {
        if line.as_bytes().get(16) == Some(&b'R') && !line.starts_with("     A*") {
            parts.push(offset)
        }
    }
    if let Some(start) = parts.first_mut() {
        *start = 0
    }
    parts.push(text.len());
    let mut selected = None;
    for pair in parts.windows(2) {
        let fmt = schema_with(&text[pair[0]..pair[1]], datetime)?;
        if !seen.insert(fmt.name.clone()) {
            return Err("duplicate disk format".into());
        }
        if names.contains(&fmt.name) == *include && selected.replace(fmt).is_some() {
            return Err("select exactly one disk format".into());
        }
    }
    if names.iter().any(|n| !seen.contains(n)) {
        return Err("unknown disk format".into());
    }
    selected.ok_or_else(|| "no disk format selected".into())
}

#[derive(Debug, Default)]
pub(crate) struct Names {
    pub alias: bool,
    pub prefix: Option<(String, usize)>,
    pub replacements: Row,
}
impl Names {
    pub fn layout(&self, fmt: &Format) -> Res<Vec<(String, Kind, u32)>> {
        let mut seen = std::collections::BTreeSet::new();
        let mut fields = vec![];
        let mut used = 0;
        for (k, ty) in &fmt.fields {
            let alias = fmt.aliases.get(k).filter(|_| self.alias);
            let base = alias.unwrap_or(k);
            let name = if let Some(local) = self.replacements.get(base) {
                used += 1;
                local.clone()
            } else if let Some((prefix, skip)) = &self.prefix {
                let offset = if alias.is_some() { 0 } else { *skip };
                format!(
                    "{prefix}{}",
                    base.get(offset..)
                        .filter(|s| !s.is_empty())
                        .ok_or("invalid prefix replacement")?
                )
            } else {
                base.clone()
            };
            if !seen.insert(name.clone()) {
                return Err("duplicate external field name".into());
            }
            fields.push((name, ty.clone(), 0))
        }
        if used != self.replacements.len() {
            return Err("unknown EXTFLD".into());
        }
        Ok(fields)
    }
}
