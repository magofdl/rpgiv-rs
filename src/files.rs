//! A file position is the gap before the next forward record.
use super::*;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeSet;
#[derive(Debug)]
pub struct FileSpec {
    pub name: String,
    pub keyed: bool,
    pub update: bool,
    pub add: bool,
    pub feedback: Option<String>,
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
    feedback: Row,
    renames: Map<String, Row>,
    pub(super) backing: BTreeSet<String>,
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
    add: bool,
    // Stable row ids preserve partial updates when inserts shift the key order.
    order: Vec<usize>,
    appended: Vec<Row>,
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
    let mut formats = Row::new();
    for stmt in &p.body {
        if let Op::File(f) = &stmt.op {
            formats.insert(db.formats[&f.name].name.clone(), f.name.clone());
        }
    }
    for stmt in &p.body {
        if let Op::Legacy(op, args) = &stmt.op {
            match (op.as_str(), args.as_slice()) {
                ("LAYOUT", [Expr::Var(k)]) => {
                    if !layouts.contains_key(k) || !db.backing.insert(k.clone()) {
                        return Err("invalid RPG III external structure".into());
                    }
                }
                ("FORMAT", [Expr::Var(fmt)]) => {
                    if !formats.contains_key(fmt) {
                        return Err(format!("missing input format {fmt}"));
                    }
                }
                ("RENAME", [Expr::Var(fmt), Expr::Var(src), Expr::Var(dst)]) => {
                    let file = formats.get(fmt).ok_or("unknown input format")?;
                    if !db.formats[file].fields.iter().any(|(n, _)| n == src)
                        || db
                            .renames
                            .entry(file.clone())
                            .or_default()
                            .insert(src.clone(), dst.clone())
                            .is_some()
                    {
                        return Err("unknown or duplicate renamed field".into());
                    }
                }
                _ => (),
            }
        }
        let (file, ds) = match &stmt.op {
            Op::File(f) | Op::QualifiedFile(f) => (&f.name, &f.feedback),
            Op::Workstation(k, _, ds) => (k, ds),
            _ => continue,
        };
        if let Some(ds) = ds {
            if !layouts.contains_key(ds) || !f.feedback.contains_key(file) {
                return Err(format!(
                    "INFDS requires external layout {ds} and scripted feedback for {file}"
                ));
            }
            db.feedback.insert(file.clone(), ds.clone());
        }
    }
    if let Some((file, fmt)) = &p.primary_format
        && db.formats.get(file).is_none_or(|d| d.name != *fmt)
    {
        return Err(format!("primary format mismatch {file} {fmt}"));
    }
    for name in originals {
        if !used.contains(&name) {
            db.globals.extend(db.formats.remove(&name).unwrap().fields)
        }
    }
    Ok((db, layouts))
}
// Validate common DDS keys without constructing owned Values for every row.
// On any unsupported value or invalid row, replay the general validator so
// conversion errors, sort errors and the step limit retain their exact order.
fn ordered_rows(rows: &[Row], keys: &[String], fields: &[(String, Kind)]) -> bool {
    enum Column<'a> {
        Other,
        Byte(u8),
        Text(usize, &'a str),
        Integer(usize, u64),
    }
    let mut plan = Vec::with_capacity(fields.len());
    for (name, kind) in fields {
        let rank = keys.iter().position(|k| k == name);
        let column = match (rank, kind) {
            (None, _) => Column::Other,
            (Some(_), Kind::Char(1)) => Column::Byte(0),
            (Some(_), Kind::Char(w)) => Column::Text(*w, ""),
            (Some(_), Kind::Decimal(p, 0)) if *p <= 18 => Column::Integer(*p as usize, 0),
            _ => return false,
        };
        plan.push((name, rank.unwrap_or(keys.len()), column));
    }
    plan.sort_unstable_by_key(|(name, ..)| *name);
    for row in rows {
        if row.len() != plan.len() {
            return false;
        }
        // Row iterates in column-name order. The earliest differing DDS
        // key takes precedence, even if its column sorts last.
        let mut first = keys.len();
        let mut order = Ordering::Equal;
        for ((name, raw), (expected, rank, column)) in row.iter().zip(&mut plan) {
            if name != *expected {
                return false;
            }
            let cmp = match column {
                Column::Other => continue,
                Column::Byte(previous) => {
                    if !raw.is_ascii() {
                        return false;
                    }
                    // A blank compares as the empty string, below even NUL.
                    let value = match raw.as_bytes().first() {
                        None | Some(b' ') => 0,
                        Some(b) => b + 1,
                    };
                    value.cmp(&std::mem::replace(previous, value))
                }
                Column::Text(width, previous) => {
                    if !raw.is_ascii() {
                        return false;
                    }
                    let text = raw[..raw.len().min(*width)].trim_end_matches(' ');
                    text.cmp(std::mem::replace(previous, text))
                }
                Column::Integer(width, previous) => {
                    if raw.len() > *width || raw.is_empty() {
                        return false;
                    }
                    let mut value = 0u64;
                    for b in raw.bytes() {
                        if !b.is_ascii_digit() {
                            return false;
                        }
                        value = value * 10 + u64::from(b - b'0');
                    }
                    value.cmp(&std::mem::replace(previous, value))
                }
            };
            if *rank < first && !cmp.is_eq() {
                first = *rank;
                order = cmp;
            }
        }
        if order.is_lt() {
            return false;
        }
    }
    true
}
fn compare(a: &[Value], b: &[Value]) -> Res<Ordering> {
    for (x, y) in a.iter().zip(b) {
        if let (Value::Text(x), Value::Text(y)) = (x, y) {
            let cmp = x.trim_end_matches(' ').cmp(y.trim_end_matches(' '));
            if cmp.is_eq() {
                continue;
            }
            return Ok(cmp);
        }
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
    fn disk_path<'b>(&'b self, file: &str, prefix: &str, col: &'b str) -> Cow<'b, str> {
        if let Some(path) = self.db.renames.get(file).and_then(|map| map.get(col)) {
            Cow::Borrowed(path)
        } else if prefix.is_empty() {
            Cow::Borrowed(col)
        } else {
            Cow::Owned(format!("{prefix}{col}"))
        }
    }
    fn row_key(&self, file: &str, prefix: &str, keys: &[String], row: &Row) -> Res<Vec<Value>> {
        keys.iter()
            .map(|k| {
                self.convert(
                    &self.disk_path(file, prefix, k),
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
            let path = self.disk_path(k, &prefix, &n).into_owned();
            if self.terminal.declared.remove(&path) {
                if self.field(&path)?.0 != t {
                    return Err(format!("incompatible display field {path}"));
                }
            } else {
                self.declare(path, &t, t.init())?
            }
        }
        let rows = self
            .fixture
            .tables
            .get(k)
            .ok_or_else(|| format!("missing table {k}"))?;
        if rows.len() <= self.remaining && ordered_rows(rows, &keys, &self.db.formats[k].fields) {
            self.remaining -= rows.len();
        } else {
            let mut last = None::<Vec<Value>>;
            for row in rows {
                self.tick()?;
                if row.len() != columns.len() || columns.iter().any(|c| !row.contains_key(c)) {
                    return Err(format!("inconsistent columns {k}"));
                }
                let key = self.row_key(k, &prefix, &keys, row)?;
                if let Some(prev) = last
                    && compare(&prev, &key)?.is_gt()
                {
                    return Err(format!("unsorted table {k}"));
                }
                last = Some(key);
            }
        }
        self.db.files.insert(
            k.clone(),
            File {
                prefix,
                keys,
                columns,
                update: spec.update,
                add: spec.add,
                order: (0..rows.len()).collect(),
                appended: vec![],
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
    fn stored(&self, k: &str, index: usize) -> &Row {
        let file = &self.db.files[k];
        let rows = &self.fixture.tables[k];
        let id = file.order[index];
        rows.get(id)
            .unwrap_or_else(|| &file.appended[id - rows.len()])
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
        let keys = if a.keys.is_empty() && a.special.is_none() {
            vec![]
        } else {
            file.keys.clone()
        };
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
                self.field(&self.disk_path(k, &prefix, name))?.0.init(),
                v.clone(),
            )?;
        }
        let len = self.db.files[k].order.len();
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
            pos = len
        } else if matches!(op, "CHAIN" | "SETLL" | "SETGT") {
            let (mut lo, mut hi) = (0, len);
            while lo < hi {
                self.tick()?;
                let mid = lo + (hi - lo) / 2;
                let cmp = compare(
                    &self.row_key(k, &prefix, &keys, self.stored(k, mid))?,
                    &target,
                )?;
                if cmp.is_lt() || op == "SETGT" && cmp.is_eq() {
                    lo = mid + 1
                } else {
                    hi = mid
                }
            }
            pos = lo;
            equal = pos < len
                && compare(
                    &self.row_key(k, &prefix, &keys, self.stored(k, pos))?,
                    &target,
                )?
                .is_eq();
        }
        let mut idx = None;
        let (found, eof) = match op {
            "SETLL" | "SETGT" => (pos < len, false),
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
                if pos < len
                    && (op == "READ"
                        || compare(
                            &self.row_key(k, &prefix, &keys, self.stored(k, pos))?,
                            &target,
                        )?
                        .is_eq())
                {
                    idx = Some(pos);
                    pos += 1
                }
                (idx.is_some(), idx.is_none())
            }
            _ => return Err("unsupported file operation".into()),
        };
        if let Some(i) = idx
            && receiver.is_none()
            && prefix.is_empty()
            && !self.db.renames.contains_key(k)
            && let id = self.db.files[k].order[i]
            && let Some(row) = self.fixture.tables[k].get(id)
            && !self.db.files[k].changes.contains_key(&id)
        {
            self.load(row)?;
        } else if let Some(i) = idx {
            let dest = receiver.map(|r| format!("{r}.")).unwrap_or(prefix);
            let mut row = Row::new();
            for (col, raw) in self.stored(k, i) {
                let value = self.db.files[k]
                    .changes
                    .get(&self.db.files[k].order[i])
                    .and_then(|v| v.get(col))
                    .unwrap_or(raw);
                row.insert(
                    if receiver.is_some() {
                        format!("{dest}{col}")
                    } else {
                        self.disk_path(k, &dest, col).into_owned()
                    },
                    value.clone(),
                );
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
            host::set_flag(&mut self.eof, name, eof);
            host::set_flag(&mut self.found, name, found);
            if let Some(value) = equal {
                self.db.equal.insert(name.into(), value);
            }
        }
    }
    pub(super) fn write(&mut self, name: &str) -> Res<()> {
        let k = self.db.aliases.get(name).map_or(name, String::as_str);
        let Some(file) = self.db.files.get(k) else {
            return self.output(name, None);
        };
        let k = k.to_owned();
        if !file.add {
            return Err("file not declared for output".into());
        }
        self.permit("WRITE", name)?;
        self.permit("WRITE", &k)?;
        let (prefix, keys, columns) =
            (file.prefix.clone(), file.keys.clone(), file.columns.clone());
        let mut row = Row::new();
        self.charge(64 + name.len())?;
        for n in columns {
            let text = self.formatted(&self.disk_path(&k, &prefix, &n))?;
            self.charge(n.len() + text.len())?;
            row.insert(n, text);
        }
        let target = self.row_key(&k, &prefix, &keys, &row)?;
        let (mut lo, mut hi) = (0, self.db.files[&k].order.len());
        while lo < hi {
            self.tick()?;
            let mid = lo + (hi - lo) / 2;
            if compare(
                &self.row_key(&k, &prefix, &keys, self.stored(&k, mid))?,
                &target,
            )?
            .is_gt()
            {
                hi = mid
            } else {
                lo = mid + 1
            }
        }
        let file = self.db.files.get_mut(&k).unwrap();
        self.remaining = self
            .remaining
            .checked_sub(file.order.len() - lo)
            .ok_or("step limit")?;
        file.order
            .insert(lo, self.fixture.tables[&k].len() + file.appended.len());
        file.appended.push(row.clone());
        if file.position > lo {
            file.position += 1
        }
        file.current = None;
        self.report.effects.push(Effect::Write {
            file: name.into(),
            row,
        });
        Ok(())
    }
    pub(super) fn release_record(&mut self, name: &str, delete: bool) -> Res<()> {
        let k = self
            .db
            .aliases
            .get(name)
            .map_or(name, String::as_str)
            .to_owned();
        let file = self.db.files.get(&k).ok_or("undeclared disk file")?;
        if !file.update {
            return Err("expected update file".into());
        }
        let op = if delete { "DELETE" } else { "UNLOCK" };
        self.permit(op, name)?;
        self.permit(op, &k)?;
        if !delete {
            self.db.files.get_mut(&k).unwrap().current = None;
            return Ok(());
        }
        let idx = file.current.ok_or("no updatable record")?;
        let id = file.order[idx];
        let mut row = self.stored(&k, idx).clone();
        if let Some(changes) = file.changes.get(&id) {
            row.extend(changes.clone())
        }
        self.charge(name.len() + row.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>())?;
        let file = self.db.files.get_mut(&k).unwrap();
        self.remaining = self
            .remaining
            .checked_sub(file.order.len() - idx - 1)
            .ok_or("step limit")?;
        file.current = None;
        file.order.remove(idx);
        if file.position > idx {
            file.position -= 1
        }
        self.report.effects.push(Effect::Delete {
            file: name.into(),
            row,
        });
        Ok(())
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
            let path = self.disk_path(&k, &prefix, &n);
            let v = self.formatted(&path)?;
            if self.db.files[&k].keys.contains(&n)
                && !matches!(
                    binary(
                        "=",
                        self.convert(&path, &self.stored(&k, idx)[&n])?,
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
        file.changes
            .entry(file.order[idx])
            .or_default()
            .extend(row.clone());
        self.report.effects.push(Effect::Update {
            file: name.into(),
            row,
        });
        Ok(())
    }
}

// Script one typed feedback row per successful file operation. Never fabricate
// device bytes or silently substitute a default operating-system status.
impl Machine<'_> {
    pub(super) fn after_io(&mut self, op: &Op) -> Res<()> {
        if self.db.feedback.is_empty() {
            return Ok(());
        }
        let name = match op {
            Op::Access(a) | Op::Receive(a, _) => &a.file,
            Op::Read(k)
            | Op::ReadChanged(k)
            | Op::Write(k)
            | Op::Exfmt(k)
            | Op::Delete(k)
            | Op::Unlock(k)
            | Op::Chain(_, k, _)
            | Op::Update(k, _)
            | Op::UpdateHandled(k, _) => k,
            _ => return Ok(()),
        };
        let file = self
            .terminal
            .owner(name)
            .or_else(|| self.db.aliases.get(name).map(String::as_str))
            .unwrap_or(name);
        let Some(ds) = self.db.feedback.get(file) else {
            return Ok(());
        };
        let idx = self.feedback_cursor.entry(file.to_owned()).or_default();
        let row = self.fixture.feedback[file]
            .get(*idx)
            .ok_or_else(|| format!("missing INFDS event {file}"))?;
        *idx += 1;
        let fields = &self.layouts[ds];
        if row.len() != fields.len() {
            return Err("incomplete INFDS event".into());
        }
        let mut edits = vec![];
        for (key, ty, _) in fields {
            let value = row.get(key).ok_or("wrong INFDS column")?;
            let dst = if self.vars.contains_key(ds) && !self.db.backing.contains(ds) {
                format!("{ds}.{key}")
            } else {
                key.clone()
            };
            edits.push((dst, Self::convert_as(ty, key, value)?));
        }
        for (key, v) in edits {
            self.tick()?;
            self.assign(&key, v)?
        }
        Ok(())
    }
    pub(super) fn finish_feedback(&self) -> Res<()> {
        for (k, events) in &self.fixture.feedback {
            if !self.db.feedback.contains_key(k)
                || self.feedback_cursor.get(k).copied().unwrap_or(0) != events.len()
            {
                return Err(format!("unused INFDS events {k}"));
            }
        }
        Ok(())
    }
}
