//! External names and optional DDS scalar layouts for static checks.
use crate::Res;
use std::collections::{BTreeMap as Map, BTreeSet};

/// Record formats in file order, each with its field names.
type Formats = Vec<(String, Vec<String>)>;
#[derive(Default)]
pub struct Catalog {
    pub(super) requests: Option<std::sync::Mutex<BTreeSet<String>>>,
    files: Map<String, Source>,
    qualified_objects: BTreeSet<String>,
}
enum Source {
    Listed(Formats),
    /// Parsed on demand because a logical file can refer to its physical file.
    Dds(String),
}
impl Catalog {
    pub(super) fn traced() -> Self {
        Self {
            requests: Some(Default::default()),
            ..Default::default()
        }
    }
    /// Add `{"FILE": {"FORMAT": ["FIELD"]}}`, for example an export of DSPFFD.
    pub fn add_json(&mut self, text: &str) -> Res<()> {
        let files: Map<String, Map<String, Vec<String>>> =
            serde_json::from_str(text).map_err(|e| format!("invalid catalog: {e}"))?;
        for (file, formats) in files {
            let upper = |v: Vec<String>| v.iter().map(|s| s.to_uppercase()).collect();
            let formats = formats
                .into_iter()
                .map(|(k, v)| (k.to_uppercase(), upper(v)))
                .collect();
            self.insert(file, Source::Listed(formats))?;
        }
        Ok(())
    }
    pub fn add_dds(&mut self, file: &str, text: &str) -> Res<()> {
        self.insert(file.into(), Source::Dds(text.into()))
    }
    fn insert(&mut self, file: String, source: Source) -> Res<()> {
        let file = file.to_uppercase();
        if self.files.contains_key(&file) {
            return Err(format!("duplicate catalog entry {file}"));
        }
        if let Some((_, object)) = file.rsplit_once('/') {
            self.qualified_objects.insert(object.to_owned());
        }
        self.files.insert(file, source);
        Ok(())
    }
    // Legacy flat inventories apply only until a library-specific entry
    // exists for this object. Never substitute another library's metadata.
    fn source(&self, file: &str) -> Option<&Source> {
        if let Some(log) = &self.requests {
            log.lock().unwrap().insert(file.into());
        }
        self.files.get(file).or_else(|| {
            let (_, object) = file.rsplit_once('/')?;
            if self.qualified_objects.contains(object) {
                return None;
            }
            self.files.get(object)
        })
    }
    /// Err explains why the description is unavailable.
    pub(super) fn formats(&self, file: &str) -> Res<Formats> {
        self.lookup(file, 0)
    }
    fn lookup(&self, file: &str, depth: u8) -> Res<Formats> {
        match self.source(file) {
            None => Err("no description supplied".into()),
            Some(_) if depth > 8 => Err("circular PFILE or FORMAT reference".into()),
            Some(Source::Listed(f)) => Ok(f.clone()),
            Some(Source::Dds(text)) => self.dds(text, depth),
        }
    }
    fn dds(&self, text: &str, depth: u8) -> Res<Formats> {
        let mut out: Formats = vec![];
        // Physical file named by PFILE, JFILE or FORMAT for each record format.
        let mut based: Vec<Option<String>> = vec![];
        for raw in text.lines() {
            let line: Vec<char> = format!("{raw:<80}").to_uppercase().chars().collect();
            let part = |a: usize, b: usize| line[a..b].iter().collect::<String>();
            if line[6] == '*' || line[5] != 'A' && line[5] != ' ' {
                continue;
            }
            let name = part(18, 28).trim().to_owned();
            match line[16] {
                'R' if !name.is_empty() => {
                    out.push((name, vec![]));
                    based.push(None);
                }
                ' ' if !name.is_empty() => out
                    .last_mut()
                    .ok_or("field before the first record format")?
                    .1
                    .push(name),
                _ => (),
            }
            let keywords = part(44, 80);
            for key in ["PFILE(", "JFILE(", "FORMAT("] {
                if let Some(at) = keywords.find(key)
                    && let Some(slot) = based.last_mut()
                {
                    let args = keywords[at + key.len()..].split(')').next().unwrap_or("");
                    let first = args.split_whitespace().next().unwrap_or("");
                    *slot = Some(first.to_owned());
                }
            }
        }
        if out.is_empty() {
            return Err("the DDS has no record format".into());
        }
        for ((name, fields), based) in out.iter_mut().zip(based) {
            if fields.is_empty()
                && let Some(file) = based
            {
                let parent = self
                    .lookup(&file, depth + 1)
                    .map_err(|e| format!("based-on file {file}: {e}"))?;
                *fields = parent
                    .into_iter()
                    .find(|(k, _)| k == name)
                    .ok_or_else(|| format!("based-on file {file} has no format {name}"))?
                    .1;
            }
        }
        Ok(out)
    }
}

#[derive(Clone)]
pub(super) struct TemporalField {
    pub code: char,
    pub format: Option<String>,
}
impl TemporalField {
    fn parse(code: char, keywords: &str) -> Self {
        let prefix = match code {
            'L' => "DATFMT(",
            'T' => "TIMFMT(",
            _ => return Self { code, format: None },
        };
        let format = keywords
            .split_ascii_whitespace()
            .find_map(|word| word.strip_prefix(prefix)?.strip_suffix(')'))
            .map(str::to_owned);
        Self { code, format }
    }
}

#[derive(Clone, Default)]
pub(super) struct Layout {
    pub fields: Map<String, crate::Kind>,
    pub temporal: Map<String, TemporalField>,
    pub varying: BTreeSet<String>,
    pub binary: Map<String, u32>,
    pub keys: Vec<String>,
    pub aliases: Map<String, String>,
    pub aliases_known: bool,
}
impl Catalog {
    // Keep the tolerant name catalog usable even when only a subset has a known type.
    pub(super) fn layout(&self, file: &str, format: &str, depth: u8) -> Layout {
        let mut out = Layout::default();
        if depth > 8 {
            return out;
        }
        let Some(Source::Dds(text)) = self.source(file) else {
            return out;
        };
        out.aliases_known = true;
        let mut active = false;
        let mut parent = None;
        for line in text.lines() {
            let card = format!("{line:<80}").to_ascii_uppercase();
            if !card.is_char_boundary(80)
                || !card[..80].is_ascii()
                || !matches!(&card[5..7], "A " | "  ")
            {
                if !card.is_char_boundary(80) || !card[..80].is_ascii() {
                    out.aliases_known = false;
                }
                continue;
            }
            let name = card[18..28].trim();
            if &card[16..17] == "R" {
                active = name == format;
            }
            if !active {
                continue;
            }
            for keyword in ["PFILE(", "FORMAT("] {
                if let Some((_, rest)) = card[44..].split_once(keyword)
                    && let Some((arg, _)) = rest.split_once(')')
                    && !arg.contains(' ')
                {
                    parent = Some(arg.to_owned());
                }
            }
            let keywords = card[44..80].trim();
            if let Some(alias) = keywords.strip_prefix("ALIAS(")
                && let Some((value, _)) = alias.split_once(')')
                && !value.is_empty()
                && !name.is_empty()
                && &card[16..17] == " "
            {
                // Quoted aliases are not used as RPG names.
                if !value.starts_with('"') {
                    out.aliases.insert(name.to_owned(), value.to_owned());
                }
            } else if keywords.contains("ALIAS(") || keywords.contains("JFILE(") {
                out.aliases_known = false;
            }
            if name.is_empty() {
                continue;
            }
            match &card[16..17] {
                "K" => out.keys.push(name.to_owned()),
                " " => {
                    if let Some(kind) = scalar(&card[29..34], &card[34..35], &card[35..37]) {
                        if matches!(kind, crate::Kind::Char(_))
                            && keywords
                                .split_ascii_whitespace()
                                .any(|word| word == "VARLEN" || word.starts_with("VARLEN("))
                        {
                            out.varying.insert(name.to_owned());
                        }
                        out.fields.insert(name.to_owned(), kind);
                    } else if &card[34..35] == "B"
                        && card[35..37].trim() == "0"
                        && let Ok(n @ (4 | 9)) = card[29..34].trim().parse::<u32>()
                    {
                        out.binary.insert(name.to_owned(), n);
                    } else if matches!(card.as_bytes()[34], b'L' | b'T' | b'Z') {
                        out.temporal.insert(
                            name.to_owned(),
                            TemporalField::parse(card.as_bytes()[34] as char, keywords),
                        );
                    }
                }
                _ => (),
            }
        }
        if let Some(base) = parent {
            let inherited = self.layout(&base, format, depth + 1);
            out.aliases_known &= inherited.aliases_known;
            for (name, alias) in inherited.aliases {
                out.aliases.entry(name).or_insert(alias);
            }
            out.binary.extend(inherited.binary);
            for (name, code) in inherited.temporal {
                if !out.fields.contains_key(&name) {
                    out.temporal.entry(name).or_insert(code);
                }
            }
            for (name, kind) in inherited.fields {
                if out.temporal.contains_key(&name) {
                    continue;
                }
                if !out.fields.contains_key(&name) && inherited.varying.contains(&name) {
                    out.varying.insert(name.clone());
                }
                out.fields.entry(name).or_insert(kind);
            }
        }
        out
    }
}

pub(super) fn scalar(width: &str, code: &str, scale: &str) -> Option<crate::Kind> {
    let n = width.trim().parse::<u32>().ok().filter(|n| *n > 0)?;
    let dec = scale.trim();
    match code.trim() {
        "A" | "" if dec.is_empty() => Some(crate::Kind::Char(n as usize)),
        "S" | "P" | "" => {
            let s = dec.parse::<u32>().ok().filter(|s| *s <= n)?;
            Some(if code.trim() == "S" {
                crate::Kind::Decimal(n, s)
            } else {
                crate::Kind::Packed(n, s)
            })
        }
        _ => None,
    }
}
