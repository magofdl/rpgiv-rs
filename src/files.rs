//! A file position is the gap before the next forward record.
use super::*;
use std::cmp::Ordering;
use std::collections::BTreeSet;
#[derive(Debug)]
pub struct FileSpec {
    pub name: String,
    pub keyed: bool,
    pub update: bool,
}
#[derive(Debug)]
pub enum Search {
    Low,
    High,
    Structure(String, Option<usize>),
}
#[derive(Debug)]
pub struct Access {
    pub op: String,
    pub file: String,
    pub keys: Vec<Expr>,
    pub special: Option<Search>,
    pub handle: bool,
    pub no_lock: bool,
}
impl Access {
    pub(super) fn read(k: &str) -> Self {
        Self {
            op: "READ".into(),
            file: k.into(),
            keys: vec![],
            special: None,
            handle: false,
            no_lock: false,
        }
    }
}
#[derive(Default)]
pub(super) struct Database {
    pub(super) formats: Map<String, dds::Format>,
    globals: Vec<(String, Kind)>,
    pub files: Map<String, File>,
    pub equal: Map<String, bool>,
    aliases: Map<String, String>,
}
pub(super) struct File {
    prefix: String,
    keys: Vec<String>,
    columns: Vec<String>,
    update: bool,
    position: usize,
    current: Option<usize>,
    changes: Map<usize, Row>,
}
pub(super) fn prepare(p: &Program, f: &Fixture) -> Res<(Database, Layouts)> {
    let mut db = Database::default();
    let mut layouts = Layouts::new();
    let mut used = BTreeSet::new();
    let mut originals = vec![];
    for text in &f.dds {
        let fmt = dds::schema(text)?;
        originals.push(fmt.name.clone());
        if db.formats.insert(fmt.name.clone(), fmt).is_some() {
            return Err("duplicate DDS format".into());
        }
    }
    let mut budget = 1_000_000usize;
    let mut procedure = None;
    for s in &p.body {
        let id = match &s.op {
            Op::Begin(name, true, _) => {
                procedure = Some(name);
                continue;
            }
            Op::End(true) => {
                procedure = None;
                continue;
            }
            Op::ExternalDs(_, id, ..) => id,
            Op::File(spec) | Op::QualifiedFile(spec) => &spec.name,
            _ => continue,
        };
        if let Some(text) = f.members.get(&format!("DDS:{id}"))
            && !used.contains(id)
        {
            if db.formats.contains_key(id) {
                return Err(format!("ambiguous DDS format {id}"));
            }
            db.formats.insert(id.clone(), dds::schema(text)?);
        }
        let fmt = db
            .formats
            .get(id)
            .ok_or_else(|| format!("line {}: missing DDS format {id}", s.line))?;
        used.insert(id.clone());
        if let Op::ExternalDs(name, ..) = &s.op {
            budget = budget
                .checked_sub(fmt.fields.len() * 64)
                .ok_or("layout storage limit")?;
            let fields = fmt
                .fields
                .iter()
                .map(|(k, t)| (k.clone(), t.clone(), 0))
                .collect();
            let key = procedure.map_or_else(|| name.clone(), |proc| format!("@{proc}:{name}"));
            if p.templates.contains_key(&key) || layouts.insert(key, fields).is_some() {
                return Err(format!("duplicate template {name}"));
            }
        }
    }
    for name in originals {
        if !used.contains(&name) {
            db.globals.extend(db.formats.remove(&name).unwrap().fields)
        }
    }
    Ok((db, layouts))
}
fn compare(a: &[Value], b: &[Value]) -> Res<Ordering> {
    for (x, y) in a.iter().zip(b) {
        if matches!(binary("=", x.clone(), y.clone())?, Value::Flag(true)) {
            continue;
        }
        return Ok(
            if matches!(binary("<", x.clone(), y.clone())?, Value::Flag(true)) {
                Ordering::Less
            } else {
                Ordering::Greater
            },
        );
    }
    Ok(Ordering::Equal)
}
impl<'a> Machine<'a> {
    pub(super) fn global_fields(&mut self) -> Res<()> {
        for (k, t) in std::mem::take(&mut self.db.globals) {
            self.declare(k, &t, t.init())?
        }
        Ok(())
    }
    pub(super) fn layout(&self, name: &str) -> Option<&'a Vec<(String, Kind, u32)>> {
        self.layouts
            .get(name)
            .or_else(|| self.program.templates.get(name))
    }
    fn row_key(&self, prefix: &str, keys: &[String], row: &Row) -> Res<Vec<Value>> {
        keys.iter()
            .map(|k| {
                self.convert(
                    &format!("{prefix}{k}"),
                    row.get(k).ok_or("missing key field")?,
                )
            })
            .collect()
    }
    pub(super) fn open_file(&mut self, spec: &FileSpec, qualified: bool) -> Res<()> {
        let k = &spec.name;
        let fmt = &self.db.formats[k];
        let keys = if spec.keyed {
            if fmt.keys.is_empty() {
                return Err(format!("missing DDS keys {k}"));
            }
            fmt.keys.clone()
        } else {
            vec![]
        };
        let prefix = if qualified {
            format!("{k}.")
        } else {
            String::new()
        };
        let record = format!("{prefix}{}", fmt.name);
        let fields = fmt.fields.clone();
        let columns: Vec<_> = fields.iter().map(|(n, _)| n.clone()).collect();
        if self.db.files.contains_key(k)
            || self.db.aliases.contains_key(k)
            || self.db.files.contains_key(&record)
            || self.db.aliases.insert(record, k.clone()).is_some()
        {
            return Err("ambiguous file or format".into());
        }
        for (n, t) in fields {
            self.declare(format!("{prefix}{n}"), &t, t.init())?
        }
        let rows = self
            .fixture
            .tables
            .get(k)
            .ok_or_else(|| format!("missing table {k}"))?;
        let mut last = None::<Vec<Value>>;
        for row in rows {
            self.tick()?;
            if row.len() != columns.len() || columns.iter().any(|c| !row.contains_key(c)) {
                return Err(format!("inconsistent columns {k}"));
            }
            let key = self.row_key(&prefix, &keys, row)?;
            if let Some(prev) = last
                && compare(&prev, &key)?.is_gt()
            {
                return Err(format!("unsorted table {k}"));
            }
            last = Some(key);
        }
        self.db.files.insert(
            k.clone(),
            File {
                prefix,
                keys,
                columns,
                update: spec.update,
                position: 0,
                current: None,
                changes: Map::new(),
            },
        );
        self.eof.insert(k.clone(), false);
        Ok(())
    }
    fn search_values(&mut self, a: &Access) -> Res<Vec<Value>> {
        match &a.special {
            Some(Search::Structure(k, n)) => {
                let Kind::Record(layout) = &self.field(k)?.0 else {
                    return Err("expected key structure".into());
                };
                let fields = self.layout(layout).ok_or("unknown key layout")?;
                let len = n.unwrap_or(fields.len());
                if !(1..=32).contains(&len) || len > fields.len() {
                    return Err("invalid %KDS count".into());
                }
                fields[..len]
                    .iter()
                    .map(|(name, t, dim)| {
                        if *dim != 0 || matches!(t, Kind::Record(_)) {
                            return Err("expected scalar key".into());
                        }
                        Ok(self.field(&format!("{k}.{name}"))?.1.clone())
                    })
                    .collect()
            }
            _ => a.keys.iter().map(|e| self.eval(e)).collect(),
        }
    }
    pub(super) fn access(&mut self, a: &Access) -> Res<()> {
        self.access_into(a, None)
    }
    pub(super) fn access_into(&mut self, a: &Access, receiver: Option<&str>) -> Res<()> {
        let name = self
            .db
            .aliases
            .get(&a.file)
            .cloned()
            .unwrap_or_else(|| a.file.clone());
        let k = &name;
        self.io_error = false;
        let Some(file) = self.db.files.get_mut(k) else {
            if receiver.is_none() && a.op == "CHAIN" && a.keys.len() == 1 {
                let v = self.eval(&a.keys[0])?.render();
                return self.chain(k, v.trim_end(), a.handle);
            }
            return Err(format!("undeclared file {k}"));
        };
        file.current = None;
        let prefix = file.prefix.clone();
        let keys = file.keys.clone();
        let mut pos = file.position;
        if let Some(dest) = receiver {
            let Kind::Record(id) = &self.field(dest)?.0 else {
                return Err("expected record receiver".into());
            };
            let layout = self.layout(id).ok_or("unknown receiver layout")?;
            let schema = &self.db.formats[k].fields;
            if layout.len() != schema.len()
                || layout
                    .iter()
                    .zip(schema)
                    .any(|((n, t, d), (col, ty))| n != col || t != ty || *d != 0)
            {
                return Err("incompatible record receiver".into());
            }
        }
        let target = self.search_values(a)?;
        if target.len() > keys.len()
            || (target.is_empty()
                && a.special.is_none()
                && !matches!(a.op.as_str(), "READ" | "READP"))
        {
            return Err("invalid key arity".into());
        }
        for (name, v) in keys.iter().zip(&target) {
            binary(
                "=",
                self.field(&format!("{prefix}{name}"))?.0.init(),
                v.clone(),
            )?;
        }
        let rows = &self.fixture.tables[k];
        let op = a.op.as_str();
        let action = if matches!(op, "READP" | "READE") {
            "READ"
        } else {
            op
        };
        if let Err(e) = self.permit(action, k).and_then(|_| self.permit(op, k)) {
            if !a.handle {
                return Err(e);
            }
            self.io_error = true;
            self.flags(k, false, false, (op == "SETLL").then_some(false));
            return Ok(());
        }
        let mut equal = false;
        if matches!(a.special, Some(Search::Low)) {
            pos = 0
        } else if matches!(a.special, Some(Search::High)) {
            pos = rows.len()
        } else if matches!(op, "CHAIN" | "SETLL" | "SETGT") {
            let (mut lo, mut hi) = (0, rows.len());
            while lo < hi {
                self.tick()?;
                let mid = lo + (hi - lo) / 2;
                let cmp = compare(&self.row_key(&prefix, &keys, &rows[mid])?, &target)?;
                if cmp.is_lt() || op == "SETGT" && cmp.is_eq() {
                    lo = mid + 1
                } else {
                    hi = mid
                }
            }
            pos = lo;
            equal = pos < rows.len()
                && compare(&self.row_key(&prefix, &keys, &rows[pos])?, &target)?.is_eq();
        }
        let mut idx = None;
        let (found, eof) = match op {
            "SETLL" | "SETGT" => (pos < rows.len(), false),
            "CHAIN" => {
                if equal {
                    idx = Some(pos);
                    pos += 1
                }
                (equal, false)
            }
            "READP" => {
                if pos > 0 {
                    pos -= 1;
                    idx = Some(pos)
                }
                (idx.is_some(), idx.is_none())
            }
            "READ" | "READE" => {
                if pos < rows.len()
                    && (op == "READ"
                        || compare(&self.row_key(&prefix, &keys, &rows[pos])?, &target)?.is_eq())
                {
                    idx = Some(pos);
                    pos += 1
                }
                (idx.is_some(), idx.is_none())
            }
            _ => return Err("unsupported file operation".into()),
        };
        if let Some(i) = idx {
            let dest = receiver.map(|r| format!("{r}.")).unwrap_or(prefix);
            let mut row = Row::new();
            for (col, raw) in &rows[i] {
                let value = self.db.files[k]
                    .changes
                    .get(&i)
                    .and_then(|v| v.get(col))
                    .unwrap_or(raw);
                row.insert(format!("{dest}{col}"), value.clone());
            }
            self.load(&row)?
        }
        let file = self.db.files.get_mut(k).unwrap();
        file.position = pos;
        if file.update && !a.no_lock && receiver.is_none() {
            file.current = idx
        }
        self.flags(k, found, eof, (op == "SETLL").then_some(equal));
        Ok(())
    }
    fn flags(&mut self, k: &str, found: bool, eof: bool, equal: Option<bool>) {
        for name in [k, ""] {
            self.eof.insert(name.into(), eof);
            self.found.insert(name.into(), found);
            if let Some(value) = equal {
                self.db.equal.insert(name.into(), value);
            }
        }
    }
    pub(super) fn write(&mut self, name: &str) -> Res<()> {
        if self.db.files.contains_key(name) || self.db.aliases.contains_key(name) {
            return Err("file not declared for output".into());
        }
        self.output(name, None)
    }
    pub(super) fn update(&mut self, name: &str, cols: &[String], handle: bool) -> Res<()> {
        self.io_error = false;
        let k = self
            .db
            .aliases
            .get(name)
            .map(String::as_str)
            .unwrap_or(name)
            .to_owned();
        let Some(file) = self.db.files.get(&k) else {
            if handle && self.permit("UPDATE", name).is_err() {
                self.io_error = true;
                return Ok(());
            }
            return self.output(name, Some(cols));
        };
        let prefix = file.prefix.clone();
        let names = if cols.is_empty() {
            file.columns.clone()
        } else {
            cols.to_vec()
        };
        if names.iter().any(|n| !file.columns.contains(n)) {
            return Err("unknown update field".into());
        }
        let result = self
            .permit("UPDATE", name)
            .and_then(|_| self.permit("UPDATE", &k))
            .and_then(|_| file.current.ok_or("no updatable record".into()));
        let idx = match result {
            Ok(i) => i,
            Err(_) if handle => {
                self.io_error = true;
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        self.charge(name.len())?;
        let mut row = Row::new();
        for n in names {
            let path = format!("{prefix}{n}");
            let v = self.formatted(&path)?;
            if self.db.files[&k].keys.contains(&n)
                && !matches!(
                    binary(
                        "=",
                        self.convert(&path, &self.fixture.tables[&k][idx][&n])?,
                        self.field(&path)?.1.clone()
                    )?,
                    Value::Flag(true)
                )
            {
                return Err("key update unsupported".into());
            }
            self.charge(n.len() + v.len())?;
            if row.insert(n, v).is_some() {
                return Err("duplicate update field".into());
            }
        }
        let file = self.db.files.get_mut(&k).unwrap();
        file.current = None;
        file.changes.entry(idx).or_default().extend(row.clone());
        self.report.effects.push(Effect::Update {
            file: name.into(),
            row,
        });
        Ok(())
    }
}
