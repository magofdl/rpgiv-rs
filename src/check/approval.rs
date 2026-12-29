//! Fail-closed local migration gate. The trust anchors belong to the caller's protected CI.
use super::*;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, String>;
type Snapshot = Map<String, Vec<u8>>;
const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Field {
    name: String,
    kind: String,
    bytes: u32,
    digits: u32,
    scale: u32,
    position: u32,
    ccsid: u16,
    alias: Option<String>,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Object {
    qualified: String,
    format: String,
    level: String,
    base: Option<String>,
    fields: Vec<Field>,
    keys: Vec<String>,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Override {
    file: String,
    target: String,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Extraction {
    environment: String,
    job: String,
    extracted_at: u64,
    evidence: String,
    libraries: Vec<String>,
    overrides: Vec<Override>,
    ccsid: u16,
    naming: String,
    preprocessor: String,
    defined: Vec<String>,
    objects: Vec<Object>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    file: String,
    sha256: String,
    objects: Vec<Resolution>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Resolution {
    request: String,
    provider: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Member {
    file: String,
    sha256: String,
    operand: String,
    from: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u8,
    approved_by: String,
    expires_at: u64,
    catalog_sha256: String,
    catalog: Extraction,
    units: Vec<Source>,
    copies: Vec<Member>,
}
fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|e| e.to_string())
}
fn read(p: &Path) -> Result<Vec<u8>> {
    let meta = p.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > LIMIT as u64 {
        return Err("expected bounded regular file".into());
    }
    fs::read(p).map_err(|e| e.to_string())
}
fn snapshot(root: &Path) -> Result<Snapshot> {
    if !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("expected real snapshot directory".into());
    }
    let mut result = Map::new();
    let mut budget = LIMIT;
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "invalid filename")?;
        let bytes = read(&entry.path())?;
        budget = budget
            .checked_sub(bytes.len())
            .ok_or("snapshot exceeds 32 MiB")?;
        if result.len() >= 4096 || result.insert(name, bytes).is_some() {
            return Err("duplicate or excessive inputs".into());
        }
    }
    Ok(result)
}
fn ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 10
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"@#$_".contains(&b))
}
fn unique<T: Ord>(v: &[T]) -> bool {
    v.iter().collect::<Set<_>>().len() == v.len()
}
impl Object {
    fn dds(&self) -> Result<String> {
        if !ident(&self.format)
            || self.level.len() != 13
            || !self.level.bytes().all(|b| b.is_ascii_hexdigit())
            || self.fields.is_empty()
            || !unique(&self.keys)
        {
            return Err(format!("invalid format or keys for {}", self.qualified));
        }
        let mut text = format!("     A          R {}\n", self.format);
        let mut offset = 1;
        let mut names = Set::new();
        let mut aliases = Set::new();
        for f in &self.fields {
            let (w, dec) = match f.kind.as_str() {
                "A" if f.digits == 0 && f.scale == 0 && f.ccsid != 0 => (f.bytes, String::new()),
                "P" | "S"
                    if (1..=63).contains(&f.digits)
                        && f.scale <= f.digits
                        && f.bytes
                            == if f.kind == "P" {
                                f.digits / 2 + 1
                            } else {
                                f.digits
                            } =>
                {
                    (f.digits, f.scale.to_string())
                }
                _ => return Err(format!("unverified field {}.{}", self.qualified, f.name)),
            };
            if f.ccsid == 0
                || !ident(&f.name)
                || !names.insert(&f.name)
                || !aliases.insert(f.alias.as_ref().unwrap_or(&f.name))
                || !(1..=32766).contains(&w)
                || f.position != offset
            {
                return Err(format!("invalid field or position {}", f.name));
            }
            offset += f.bytes;
            let alias = match &f.alias {
                None => String::new(),
                Some(a) if ident(a) => format!("ALIAS({a})"),
                _ => return Err("invalid alias".into()),
            };
            text += &format!(
                "     A            {:11}{w:>5}{}{:>2}       {alias}\n",
                f.name, f.kind, dec
            );
        }
        for key in &self.keys {
            if !names.contains(key) {
                return Err(format!("unknown key {key}"));
            }
            text += &format!("     A          K {key}\n");
        }
        Ok(text)
    }
}
struct Directory<'a> {
    objects: Map<&'a str, &'a Object>,
    paths: Map<String, String>,
    chains: Map<String, Vec<String>>,
}
impl Extraction {
    fn directory(&self) -> Result<Directory<'_>> {
        if self.evidence != "DSPFFD+DSPFD(*RCDFMT)"
            || self.job.trim().is_empty()
            || self.libraries.is_empty()
            || !unique(&self.libraries)
            || !self.libraries.iter().all(|s| ident(s))
            || !matches!(self.ccsid, 37 | 273 | 284)
            || !unique(&self.defined)
        {
            return Err("invalid extraction provenance or compiler context".into());
        }
        let mut objects = Map::new();
        let mut libraries = Map::<_, Vec<_>>::new();
        let mut paths = Map::new();
        for o in &self.objects {
            let (lib, n) = o.qualified.split_once('/').ok_or("missing provider")?;
            if !ident(lib) || !ident(n) || objects.insert(o.qualified.as_str(), o).is_some() {
                return Err("invalid or duplicate provider".into());
            }
            o.dds()?;
            libraries.entry(lib).or_default().push((n, o));
            paths.insert(o.qualified.clone(), o.qualified.clone());
        }
        for lib in &self.libraries {
            for (n, o) in libraries.remove(lib.as_str()).unwrap_or_default() {
                paths.entry(n.into()).or_insert_with(|| o.qualified.clone());
            }
        }
        let mut seen = Set::new();
        for ov in &self.overrides {
            if !ident(&ov.file)
                || !seen.insert(&ov.file)
                || !objects.contains_key(ov.target.as_str())
            {
                return Err("invalid override".into());
            }
            paths.insert(ov.file.clone(), ov.target.clone());
        }
        let mut chains = Map::new();
        for o in &self.objects {
            let mut chain = vec![o.qualified.clone()];
            let mut cursor = o;
            while let Some(parent) = &cursor.base {
                if chain.len() >= 9 || chain.contains(parent) {
                    return Err("cyclic or deep logical file".into());
                }
                cursor = objects
                    .get(parent.as_str())
                    .ok_or("missing physical provider")?;
                if cursor.fields != o.fields {
                    return Err("unverified inherited layout".into());
                }
                chain.push(parent.clone())
            }
            chains.insert(o.qualified.clone(), chain);
        }
        Ok(Directory {
            objects,
            paths,
            chains,
        })
    }
}
impl Manifest {
    fn validate(&self, environment: &str, time: u64) -> Result<()> {
        if self.schema != 1
            || environment.trim().is_empty()
            || self.catalog.environment != environment
            || self.approved_by.trim().is_empty()
            || self.units.is_empty()
            || self.catalog.extracted_at == 0
            || self.catalog.extracted_at > time
            || time >= self.expires_at
        {
            return Err("invalid, expired or wrong-environment approval".into());
        }
        Ok(())
    }

    fn inspect(&self, files: &Snapshot, report: &mut Value) -> Result<Vec<String>> {
        let mut issues = vec![];
        let c = &self.catalog;
        let dir = c.directory()?;
        let options = Options {
            defined: c.defined.clone(),
            preprocessor: Some(match c.preprocessor.as_str() {
                "NONE" => Preprocessor::None,
                "LVL1" => Preprocessor::Level1,
                "LVL2" => Preprocessor::Level2,
                _ => return Err("unknown preprocessor".into()),
            }),
        };
        let target = Target {
            ccsid: Some(c.ccsid),
            matching_incdir: Some(true),
            naming: Some(match c.naming.as_str() {
                "SQL" => Naming::Sql,
                "SYS" => Naming::System,
                _ => return Err("unknown naming".into()),
            }),
        };
        let mut expected = Map::from([("catalog.json", &self.catalog_sha256)]);
        for (name, digest, member) in self
            .units
            .iter()
            .map(|u| (&u.file, &u.sha256, false))
            .chain(self.copies.iter().map(|m| (&m.file, &m.sha256, true)))
        {
            if !name.is_ascii()
                || name.contains(['/', '\\'])
                || expected
                    .insert(name, digest)
                    .is_some_and(|old| !member || old != digest)
            {
                return Err("invalid or duplicate manifest path".into());
            }
        }
        let mut verified = 0;
        for (name, want) in &expected {
            match files.get(*name) {
                Some(bytes) if hash(bytes) == **want => verified += 1,
                Some(_) => issues.push(format!("SHA-256 mismatch: {name}")),
                None => issues.push(format!("missing input: {name}")),
            }
        }
        for name in files.keys() {
            if !expected.contains_key(name.as_str()) {
                issues.push(format!("unexpected input: {name}"))
            }
        }
        report["integrity"] = json!({"required":expected.len(),"verified":verified});
        if let Some(bytes) = files.get("catalog.json") {
            match serde_json::from_slice::<Extraction>(bytes) {
                Ok(candidate) if candidate == *c => (),
                Ok(candidate) => {
                    issues.push("catalog differs from approved extraction".into());
                    let mut differences = vec![];
                    differences_at("", &json!(c), &json!(candidate), &mut differences);
                    report["differences"] = json!(differences);
                }
                Err(e) => issues.push(format!("invalid candidate: {e}")),
            }
        }
        // Never let untrusted catalog values decide which diagnostics are visible.
        let mut catalog = Catalog::traced();
        for (request, provider) in &dir.paths {
            catalog.add_dds(request, &dir.objects[provider.as_str()].dds()?)?
        }
        let mut members = Map::new();
        for m in &self.copies {
            if !m.file.to_ascii_lowercase().ends_with(".rpgleinc")
                || m.operand.trim().is_empty()
                || members
                    .insert((m.from.as_str(), m.operand.as_str()), m)
                    .is_some()
            {
                return Err("ambiguous copy mapping".into());
            }
        }
        let resolve = |name: &str, from: &str| {
            let m = members.get(&(from, name))?;
            Some(Copy {
                file: m.file.clone(),
                text: String::from_utf8(files.get(&m.file)?.clone()).ok()?,
            })
        };
        let mut units = vec![];
        let mut used = Set::new();
        let mut copies = Set::new();
        let mut coverage = vec![];
        let mut edges = Set::new();
        for spec in &self.units {
            let file = &spec.file;
            let Some(text) = files.get(file).and_then(|v| std::str::from_utf8(v).ok()) else {
                issues.push(format!("unreadable unit {file}"));
                continue;
            };
            if !file.to_ascii_lowercase().ends_with(".rpgle")
                || text.trim().is_empty()
                || text.len() > 1_000_000
            {
                return Err(format!("unsupported or empty unit {file}"));
            }
            let u = check_with_object_type(
                file,
                text,
                &resolve,
                &catalog,
                &options,
                &target,
                Some(ObjectType::Module),
            );
            let requests = std::mem::take(&mut *catalog.requests.as_ref().unwrap().lock().unwrap());
            let mut resolved = Map::new();
            for r in &requests {
                if let Some(id) = dir.paths.get(r) {
                    let chain = &dir.chains[id];
                    used.extend(chain.iter().cloned());
                    resolved.insert(r, chain);
                } else {
                    issues.push(format!("{file}: unresolved description {r}"))
                }
            }
            let wanted: Map<_, _> = spec
                .objects
                .iter()
                .map(|r| (&r.request, &r.provider))
                .collect();
            if wanted.len() != spec.objects.len()
                || wanted.len() != requests.len()
                || requests
                    .iter()
                    .any(|r| wanted.get(r).copied() != dir.paths.get(r))
            {
                issues.push(format!("{file}: external inventory mismatch"))
            }
            copies.extend(u.copies.iter().cloned());
            for edge in &u.copy_trace {
                if edge.resolved.is_some() {
                    edges.insert((edge.at.file.clone(), edge.operand.clone()));
                }
            }
            let expanded = expand::expand(file, text, &options.defined, &resolve);
            let model = model::build(&expanded);
            let mut disk = Set::new();
            for d in &model.defs {
                if d.kind == model::Type::File {
                    disk.insert(d.name.clone());
                }
            }
            for d in &model.defs {
                if let Some(rename) = d.key("RENAME")
                    && let Some(new) = rename.args.last()
                {
                    disk.insert(new.text.clone());
                }
            }
            let flat = expanded
                .lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let prefix = if expanded.lines.iter().all(|l| l.card == expand::Card::Free) {
                "**free\n"
            } else {
                ""
            };
            if let Ok(program) = crate::parse(&format!("{prefix}{flat}")) {
                use crate::Op;
                for stmt in program.statements() {
                    match &stmt.op {
                        Op::ExternalDs(_, id, ..) if !requests.contains(id) => {
                            issues.push(format!("{file}: unverified DS {id}"))
                        }
                        Op::File(spec) | Op::QualifiedFile(spec)
                            if spec.table.is_some()
                                || spec.handler.is_some()
                                || spec.member.is_some()
                                || !requests
                                    .contains(spec.description.as_ref().unwrap_or(&spec.name)) =>
                        {
                            issues.push(format!("{file}: unverified file {}", spec.name))
                        }
                        Op::Access(a) | Op::Receive(a, _) if !disk.contains(&a.file) => {
                            issues.push(format!("{file}: unverified access {}", a.file))
                        }
                        Op::Read(id)
                        | Op::Chain(_, id, _)
                        | Op::FileState(id, _)
                        | Op::Unlock(id)
                        | Op::Delete(id)
                        | Op::Write(id)
                        | Op::Update(id, _)
                        | Op::UpdateHandled(id, _)
                            if !disk.contains(id) =>
                        {
                            issues.push(format!("{file}: unverified file operation {id}"))
                        }
                        Op::Sql(_)
                        | Op::ExternalCall(..)
                        | Op::Area(..)
                        | Op::Exfmt(..)
                        | Op::ReadChanged(..)
                        | Op::Device(..)
                        | Op::DataIo(..)
                        | Op::PrintBuffer(..)
                        | Op::Post(..)
                        | Op::Workstation(..)
                        | Op::Legacy(..)
                        | Op::ArrayDevice(_)
                        | Op::Printer(_)
                        | Op::LayoutOnlyIo(_) => {
                            issues.push(format!("{file}: unsupported dependency at {}", stmt.line))
                        }
                        _ => (),
                    }
                }
            } else {
                issues.push(format!("{file}: cannot establish complete syntax"))
            }
            let external = model.defs.iter().any(|d| {
                d.external || d.has("EXTNAME") || d.has("EXTDESC") || d.kind == model::Type::File
            });
            if model.defs.is_empty() && model.calcs.is_empty()
                || external && requests.is_empty()
                || model.io_specs.is_some()
                || model.calcs.iter().any(|c| c.sql)
                || model.defs.iter().any(|d| {
                    d.has("EXTFILE") || d.has("DTAARA") || d.has("EXTPGM") || d.has("EXTPROC")
                })
            {
                issues.push(format!(
                    "{file}: unsupported or unverified dependency scope"
                ));
            }
            coverage.push(json!({"unit":file,"resolved":resolved,"requested":requests,"copies":u.copy_trace,"declared_external":external}));
            units.push(u);
        }
        check_shared_storage(&mut units);
        for u in &units {
            if u.interpreter != "supported"
                || !u.findings.is_empty()
                || !u.incomplete.is_empty()
                || !u.warnings.is_empty()
                || !u.programs.is_empty()
                || !u.printers.is_empty()
                || !u.sql_risks.is_empty()
                || u.key_trace.omitted != 0
                || u.key_trace.checks.iter().any(|k| k.status != "match")
            {
                issues.push(format!("{}: diagnostics or incomplete analysis", u.source))
            }
        }
        let binding = assess_binding(
            &units,
            Some(&BindInventory {
                providers: vec![],
                references: vec![],
            }),
        )?;
        if binding.status != "no_conflicts" {
            issues.push("unverified binding".into())
        }
        if edges.len() != members.len()
            || copies != self.copies.iter().map(|m| m.file.clone()).collect()
        {
            issues.push("copy coverage mismatch".into())
        }
        if used.len() != dir.objects.len() {
            issues.push("unused or unexpected provider".into())
        }
        if c.overrides.iter().any(|ov| {
            !coverage
                .iter()
                .any(|v| v["resolved"].get(&ov.file).is_some())
        }) {
            issues.push("unused override".into())
        }
        report["binding"] = json!(binding);
        report["coverage"] = json!({"units":coverage,"providers":used,"copies":copies,"expected_units":self.units.len(),"analyzed_units":units.len()});
        report["units"] = json!(units);
        Ok(issues)
    }
}
fn differences_at(path: &str, want: &Value, got: &Value, out: &mut Vec<Value>) {
    if want == got || out.len() >= 64 {
        return;
    }
    match (want, got) {
        (Value::Object(a), Value::Object(b)) => {
            for k in a.keys().chain(b.keys()).collect::<Set<_>>() {
                differences_at(&format!("{path}/{k}"), &want[k], &got[k], out)
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for i in 0..a.len().max(b.len()) {
                differences_at(&format!("{path}/{i}"), &want[i], &got[i], out)
            }
        }
        _ => out.push(json!({"path":path,"approved":want,"candidate":got})),
    }
}
/// The digest and environment must come from protected policy outside the candidate.
pub fn audit(root: &Path, reference: &Path, pin: &str, environment: &str) -> Value {
    run(root, reference, pin, environment, || {})
}
fn run(root: &Path, reference: &Path, pin: &str, environment: &str, after: impl FnOnce()) -> Value {
    let mut report = json!({"schema":1,"scope":"local_catalog_gate","native":"not_run","tool":env!("CARGO_PKG_VERSION"),"approved":false,"rc":3,"environment":environment});
    let check = || -> Result<Vec<String>> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_hash = hash(&fs::read(&exe).map_err(|e| e.to_string())?);
        report["executable_sha256"] = json!(exe_hash);
        if reference
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(root.canonicalize().map_err(|e| e.to_string())?)
        {
            return Err("keep the approved reference outside the candidate".into());
        }
        let files = snapshot(root)?;
        report["inputs"] = json!(
            files
                .iter()
                .map(|(n, v)| (n, hash(v)))
                .collect::<Map<_, _>>()
        );
        let raw = read(reference)?;
        report["reference_sha256"] = json!(hash(&raw));
        if hash(&raw) != pin {
            return Err("missing or incorrect independent approval digest".into());
        }
        let m: Manifest =
            serde_json::from_slice(&raw).map_err(|e| format!("invalid approved manifest: {e}"))?;
        report["reference"] = json!(m);
        let time = now()?;
        m.validate(environment, time)?;
        report["provenance"] =
            json!({"trust":"external_pin","checked_at":time,"environment":environment});
        let mut issues = m.inspect(&files, &mut report)?;
        after();
        let stable = snapshot(root)? == files
            && read(reference)? == raw
            && hash(&fs::read(exe).map_err(|e| e.to_string())?) == exe_hash
            && now()? < m.expires_at;
        report["stable"] = json!(stable);
        if !stable {
            issues.push("inputs or approval changed during analysis".into())
        }
        Ok(issues)
    };
    let issues = check().unwrap_or_else(|e| vec![e]);
    if issues.is_empty() {
        report["approved"] = json!(true);
        report["rc"] = json!(0)
    }
    report["issues"] = json!(issues);
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    const PIN: &str = "f27bbe72bc29e2ad2bb8a3232bcbf85873a806c02f0e91afbbf36b3e98befb99";
    fn fixture() -> (Manifest, Snapshot) {
        let p = Path::new("examples/approval");
        let data = read(&p.join("reference.json")).unwrap();
        assert_eq!(hash(&data), PIN);
        (
            serde_json::from_slice(&data).unwrap(),
            snapshot(&p.join("candidate")).unwrap(),
        )
    }
    fn inspect(m: &Manifest, f: &Snapshot) -> Value {
        let mut r = json!({});
        let issues = m.inspect(f, &mut r).unwrap();
        r["issues"] = json!(issues);
        r
    }
    fn clean(r: &Value) -> bool {
        r["issues"] == json!([])
    }
    #[test]
    fn validity_window_and_review_are_required() {
        let (mut m, _) = fixture();
        assert!(m.validate("LAB", m.catalog.extracted_at - 1).is_err());
        assert!(m.validate("LAB", m.expires_at).is_err());
        assert!(m.validate("LAB", m.expires_at - 1).is_ok());
        m.approved_by.clear();
        assert!(m.validate("LAB", m.expires_at - 1).is_err());
    }
    #[test]
    fn trusted_scale_drives_division() {
        let (mut m, mut f) = fixture();
        let ok = inspect(&m, &f);
        assert!(clean(&ok), "{ok}");
        let code = b"**free\n/copy fields\ndcl-s total int(10);\ntotal = %div(row.qty:1);\n";
        m.units[0].sha256 = hash(code);
        f.insert("main.rpgle".into(), code.to_vec());
        let mut stale = json!(m.catalog);
        stale["objects"][0]["fields"][0]["scale"] = json!(0);
        f.insert("catalog.json".into(), serde_json::to_vec(&stale).unwrap());
        let r = inspect(&m, &f);
        assert_eq!(r["differences"][0]["path"], "/objects/0/fields/0/scale");
        assert_eq!(
            r["units"][0]["findings"][0]["ibm_message"], "RNF0551",
            "{r}"
        );
        let mut old = Catalog::default();
        old.add_dds(
            "PARTS",
            "     A          R ITEM\n     A            QTY            7P 0",
        )
        .unwrap();
        let u = check(
            "main.rpgle",
            std::str::from_utf8(code).unwrap(),
            &|_, _| {
                Some(Copy {
                    file: "fields.rpgleinc".into(),
                    text: String::from_utf8(f["fields.rpgleinc"].clone()).unwrap(),
                })
            },
            &old,
            &Options::default(),
        );
        assert!(u.findings.is_empty());
    }
    #[test]
    fn missing_and_unexpected() {
        let (m, f) = fixture();
        for k in f.keys() {
            let mut bad = f.clone();
            bad.remove(k);
            assert!(!clean(&inspect(&m, &bad)));
            let mut bad = f.clone();
            bad.get_mut(k).unwrap()[0] ^= 1;
            assert!(!clean(&inspect(&m, &bad)));
        }
        let mut bad = f.clone();
        bad.insert("extra.rpgleinc".into(), vec![]);
        assert!(!clean(&inspect(&m, &bad)));
    }
    #[test]
    fn provider_and_field_drift() {
        let (m, mut f) = fixture();
        for (path, value) in [
            ("/objects/0/qualified", json!("ALT/PARTS")),
            ("/objects/0/level", json!("123456789ABCD")),
            ("/objects/0/fields/0/name", json!("AMT")),
            ("/objects/0/fields/0/bytes", json!(5)),
            ("/objects/0/fields/0/position", json!(2)),
            ("/objects/0/fields/0/kind", json!("?")),
            ("/objects/0/keys/0", json!("BAD")),
            ("/libraries/0", json!("ALT")),
            ("/overrides", json!([{"file":"PARTS","target":"ALT/PARTS"}])),
        ] {
            let mut alt = json!(m.catalog);
            *alt.pointer_mut(path).unwrap() = value;
            f.insert("catalog.json".into(), serde_json::to_vec(&alt).unwrap());
            let r = inspect(&m, &f);
            assert!(!clean(&r));
            assert_eq!(
                r["differences"][0]["path"],
                if path == "/overrides" {
                    "/overrides/0"
                } else {
                    path
                }
            );
        }
    }
    #[test]
    fn no_findings_is_insufficient() {
        let (mut m, mut f) = fixture();
        m.units[0].objects.clear();
        let r = inspect(&m, &f);
        assert_eq!(r["units"][0]["findings"], json!([]));
        assert!(!clean(&r));
        let code = b"**free\ndsply 'OK';\n";
        m.units[0].sha256 = hash(code);
        m.copies.clear();
        m.catalog.objects.clear();
        f.remove("fields.rpgleinc");
        f.insert("main.rpgle".into(), code.to_vec());
        sync_catalog(&mut m, &mut f);
        let r = inspect(&m, &f);
        assert!(clean(&r), "{r}");
        assert_eq!(r["coverage"]["providers"], json!([]));
        let code = b"**free\n/copy missing\n";
        f.insert("two.rpgle".into(), code.to_vec());
        m.units.push(Source {
            file: "two.rpgle".into(),
            sha256: hash(code),
            objects: vec![],
        });
        let r = inspect(&m, &f);
        assert!(!clean(&r));
        assert_eq!(r["coverage"]["analyzed_units"], 2);
    }
    fn sync_catalog(m: &mut Manifest, f: &mut Snapshot) {
        let bytes = serde_json::to_vec(&m.catalog).unwrap();
        m.catalog_sha256 = hash(&bytes);
        f.insert("catalog.json".into(), bytes);
    }
    #[test]
    fn inherited_and_ambiguous() {
        let (mut m, mut f) = fixture();
        let mut base = json!(m.catalog.objects[0]);
        base["qualified"] = json!("LAB/BASE");
        m.catalog
            .objects
            .push(serde_json::from_value(base).unwrap());
        m.catalog.objects[0].base = Some("LAB/BASE".into());
        sync_catalog(&mut m, &mut f);
        assert!(clean(&inspect(&m, &f)));
        m.catalog.objects[1].fields[0].scale = 0;
        assert!(m.catalog.directory().is_err());
        m.catalog.objects[1].qualified = "LAB/PARTS".into();
        assert!(m.catalog.directory().is_err());
    }
    #[test]
    fn keyed_renamed_file() {
        let (mut m, mut f) = fixture();
        let code = b"**free\ndcl-f parts keyed rename(item:localrec);\ndcl-s k packed(7:2);\nchain k parts;\n";
        m.units[0].sha256 = hash(code);
        m.copies.clear();
        f.remove("fields.rpgleinc");
        f.insert("main.rpgle".into(), code.to_vec());
        let r = inspect(&m, &f);
        assert!(clean(&r), "{r}");
        m.catalog.objects[0].keys.clear();
        sync_catalog(&mut m, &mut f);
        assert!(!clean(&inspect(&m, &f)));
    }
    #[test]
    fn changed_during_analysis() {
        let (_, f) = fixture();
        let root = std::env::temp_dir().join(format!(
            "rpgiv-audit-{}-{}",
            std::process::id(),
            now().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        for (n, b) in f {
            fs::write(root.join(n), b).unwrap()
        }
        let r = run(
            &root,
            Path::new("examples/approval/reference.json"),
            PIN,
            "LAB",
            || fs::write(root.join("catalog.json"), "{}").unwrap(),
        );
        fs::remove_dir_all(root).unwrap();
        assert_eq!(r["stable"], false);
        assert_eq!(r["rc"], 3)
    }
}
