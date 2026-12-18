//! Logical display fields, key responses and subfile relationships, not 5250 rendering.
use super::*;
use std::collections::BTreeSet;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Definition {
    formats: Option<Map<String, ScreenFormat>>,
    dds: Option<String>,
    events: Vec<ScreenInput>,
}

impl TryFrom<Definition> for Workstation {
    type Error = String;
    fn try_from(def: Definition) -> Res<Self> {
        let mut ws = match (def.formats, def.dds) {
            (Some(formats), None) => Workstation {
                formats,
                ..Default::default()
            },
            (None, Some(s)) => parse_display_dds(&s)?,
            _ => return Err("provide either formats or dds per workstation".into()),
        };
        ws.events = def.events;
        Ok(ws)
    }
}

fn arg<'a>(s: &'a str, op: &str) -> Option<&'a str> {
    s.strip_prefix(op)?.strip_prefix('(')?.strip_suffix(')')
}

fn valid_name(k: &str) -> bool {
    k.starts_with(|c: char| c.is_ascii_alphabetic())
        && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Parse a single, bounded, externally described display file.
pub fn parse_display_dds(text: &str) -> Res<Workstation> {
    if text.len() > 1_000_000 || !text.is_ascii() || text.contains('\t') {
        return Err("invalid display DDS source".into());
    }
    let mut ws = Workstation::default();
    let mut current = String::new();
    let mut lists = BTreeSet::new();
    for (i, raw) in text.lines().enumerate() {
        let bad = || format!("display DDS line {}: unsupported layout or keyword", i + 1);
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
        let keyword = line[44..].trim();
        let cond = line[6..16].trim();
        if !line[17..18].trim().is_empty() || !line[28..29].trim().is_empty() {
            return Err(bad());
        }
        match &line[16..17] {
            "R" if valid_name(name) && cond.is_empty() && line[29..44].trim().is_empty() => {
                current = name.into();
                if ws
                    .formats
                    .insert(current.clone(), ScreenFormat::default())
                    .is_some()
                {
                    return Err(bad());
                }
            }
            " " if !current.is_empty() => (),
            _ => return Err(bad()),
        }
        let def = ws.formats.get_mut(&current).unwrap();
        if &line[16..17] == " " && !name.is_empty() {
            if !cond.is_empty()
                || !keyword.is_empty()
                || !valid_name(name)
                || def.fields.len() >= 256
                || def.fields.iter().any(|k| k == name)
            {
                return Err(bad());
            }
            for pos in [&line[38..41], &line[41..44]] {
                if !pos.trim().is_empty() && pos.trim().parse::<u16>().is_err() {
                    return Err(bad());
                }
            }
            let size = line[29..34].trim().parse::<u32>().map_err(|_| bad())?;
            let d = line[35..37].trim();
            let ty = match &line[34..35] {
                "A" | " " if d.is_empty() && (1..=65535).contains(&size) => {
                    Kind::Char(size as usize)
                }
                "S" | "Y" | " " if (1..=63).contains(&size) => {
                    let scale = d.parse::<u32>().map_err(|_| bad())?;
                    if scale > size {
                        return Err(bad());
                    }
                    Kind::Decimal(size, scale)
                }
                _ => return Err(bad()),
            };
            if ws
                .types
                .insert(name.into(), ty.clone())
                .is_some_and(|old| old != ty)
            {
                return Err(bad());
            }
            match &line[37..38] {
                "B" | "I" => def.input.push(name.into()),
                " " | "O" => (),
                _ => return Err(bad()),
            }
            if &line[37..38] == "I" {
                def.input_only.push(name.into())
            }
            def.fields.push(name.into());
            continue;
        }
        if !line[29..44].trim().is_empty() {
            return Err(bad());
        }
        if keyword == "SFLNXTCHG"
            && lists.contains(&current)
            && cond.len() == 2
            && line[9..11] == *cond
            && def.next_changed.is_none()
        {
            def.next_changed = Some(cond.into());
        } else if keyword == "SFLCLR"
            && cond.len() == 2
            && line[9..11] == *cond
            && def.clear.is_none()
        {
            def.clear = Some(cond.into());
        } else if !cond.is_empty() {
            return Err(bad());
        } else if keyword.is_empty() && &line[16..17] == "R" {
            continue;
        } else if keyword == "SFL" {
            if !lists.insert(current.clone()) {
                return Err(bad());
            }
        } else if let Some(sf) = arg(keyword, "SFLCTL").filter(|k| valid_name(k))
            && def.subfile.is_none()
        {
            def.subfile = Some(sf.into());
        } else if let Some(n) = arg(keyword, "SFLSIZ")
            && def.limit.is_none()
        {
            def.limit = Some(n.parse().map_err(|_| bad())?);
        } else if let Some(n) = arg(keyword, "SFLPAG")
            && def.page.is_none()
        {
            def.page = Some(n.parse().map_err(|_| bad())?);
        } else if keyword == "SFLDSP" || keyword == "SFLDSPCTL" {
            if def.subfile.is_none() {
                return Err(bad());
            }
        } else if keyword.len() == 8
            && matches!(&keyword[..2], "CF" | "CA")
            && &keyword[4..5] == "("
            && keyword.ends_with(')')
        {
            let key = format!("F{}", &keyword[2..4]);
            let response = &keyword[5..7];
            if !matches!(key[1..].parse::<u8>(), Ok(1..=24))
                || !matches!(response.parse::<u8>(), Ok(1..=99))
                || def.keys.insert(key.clone(), response.into()).is_some()
            {
                return Err(bad());
            }
            if keyword.starts_with("CA") {
                def.attention.push(key)
            }
        } else {
            return Err(bad());
        }
    }
    for def in ws.formats.values() {
        if let Some(sf) = &def.subfile
            && !lists.contains(sf)
        {
            return Err(format!("missing SFL {sf}"));
        }
    }
    let controls: BTreeSet<_> = ws
        .formats
        .values()
        .filter_map(|d| d.subfile.as_ref())
        .collect();
    if ws.formats.is_empty() || lists.iter().any(|sf| !controls.contains(sf)) {
        return Err("missing display or subfile control format".into());
    }
    Ok(ws)
}
