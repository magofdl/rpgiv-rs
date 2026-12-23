//! Names of external files, record formats and fields. Types are not needed by the checks.
use crate::Res;
use std::collections::BTreeMap as Map;

/// Record formats in file order, each with its field names.
type Formats = Vec<(String, Vec<String>)>;
#[derive(Default)]
pub struct Catalog {
    files: Map<String, Source>,
}
enum Source {
    Listed(Formats),
    /// Parsed on demand because a logical file can refer to its physical file.
    Dds(String),
}
impl Catalog {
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
        self.files.insert(file, source);
        Ok(())
    }
    /// Err explains why the description is unavailable.
    pub(super) fn formats(&self, file: &str) -> Res<Formats> {
        self.lookup(file, 0)
    }
    fn lookup(&self, file: &str, depth: u8) -> Res<Formats> {
        match self.files.get(file) {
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
                    let file = first.rsplit('/').next().unwrap_or("");
                    *slot = Some(file.to_owned());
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
