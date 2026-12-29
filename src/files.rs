//! A file position is the gap before the next forward record.
use super::*;
use std::cmp::Ordering;
use std::collections::BTreeSet;
#[derive(Debug)]
pub struct FileSpec {
    pub description: Option<String>,
    pub table: Option<String>,
    pub rename: Option<(String, String)>,
    pub template: Option<String>,
    pub name: String,
    pub keyed: bool,
    pub update: bool,
    pub add: bool,
    pub feedback: Option<String>,
    pub recno: Option<String>,
    pub member: Option<String>,
    pub alias: bool,
    pub formats: Option<(bool, Vec<String>)>,
    pub block: Option<bool>,
    pub static_file: bool,
    pub external: Option<String>,
    pub on_error: Option<String>,
    pub handler: Option<String>,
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
    pub(super) disabled: BTreeSet<String>,
    pub(super) handlers: Row,
    pub(super) errors: Row,
    pub(super) local: Row,
    pub(super) force: Option<String>,
    pub(super) cycle: Vec<String>,
    pub(super) active_programs: BTreeSet<String>,
    pub(super) formats: Map<String, dds::Format>,
    pub(super) null_flags: Map<String, bool>,
    feedback: Row,
    renames: Map<String, Row>,
    pub(super) backing: BTreeSet<String>,
    pub(super) unqualified_fields: Map<String, BTreeSet<String>>,
    globals: Vec<(String, Kind)>,
    pub files: Map<String, File>,
    pub(super) areas: Row,
    area_values: Row,
    locks: BTreeSet<String>,
    committed: Map<String, File>,
    pub(super) closed: BTreeSet<String>,
    pub equal: Map<String, bool>,
    aliases: Map<String, String>,
}
impl Database {
    pub(super) fn file_name<'a>(&'a self, name: &'a str) -> &'a str {
        self.aliases.get(name).map_or(name, String::as_str)
    }
}
#[derive(Clone)]
pub(super) struct File {
    table: String,
    recno: Option<String>,
    blocked: bool,
    prefix: String,
    keys: Vec<String>,
    columns: Vec<String>,
    update: bool,
    add: bool,
    // Stable row ids preserve partial updates when inserts shift the key order.
    order: Vec<usize>,
    appended: Vec<Row>,
    position: usize,
    needs_position: bool,
    current: Option<usize>,
    changes: Map<usize, Row>,
}
pub(super) fn prepare(p: &Program, f: &Fixture) -> Res<(Database, Layouts)> {
    let mut db = Database::default();
    let datetime = p
        .modules
        .first()
        .is_some_and(|m| m.first("CVTOPT") == Some("*DATETIME"));
    let mut layouts = Layouts::new();
    let mut used = BTreeSet::new();
    let mut originals = vec![];
    for text in &f.dds {
        let fmt = dds::schema_with(text, datetime)?;
        originals.push(fmt.name.clone());
        if db.formats.insert(fmt.name.clone(), fmt).is_some() {
            return Err("duplicate DDS format".into());
        }
    }
    let mut budget = 1_000_000usize;
    let mut records = Map::<String, Option<String>>::new();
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
            Op::LikeRecord(_, format, _) => records
                .get(format)
                .and_then(Option::as_ref)
                .ok_or_else(|| format!("unknown or ambiguous record format {format}"))?,
            Op::ExternalDs(_, id, ..) => id,
            Op::File(spec) | Op::QualifiedFile(spec) => &spec.name,
            _ => continue,
        };
        let id = id.clone();
        let id = &id;
        let description = match &s.op {
            Op::File(spec) | Op::QualifiedFile(spec) => spec.description.as_ref().unwrap_or(id),
            _ => id,
        };
        if let Some(text) = f.members.get(&format!("DDS:{description}"))
            && !used.contains(id)
        {
            if db.formats.contains_key(id) {
                return Err(format!("ambiguous DDS format {id}"));
            }
            let mut format = match &s.op {
                Op::File(spec) | Op::QualifiedFile(spec) => dds::disk_schema(text, spec, datetime)?,
                _ => dds::schema_with(text, datetime)?,
            };
            if let Op::File(spec) | Op::QualifiedFile(spec) = &s.op
                && let Some((old, new)) = &spec.rename
            {
                if format.name != *old {
                    return Err("unknown record to rename".into());
                }
                format.name = new.clone();
            }
            db.formats.insert(id.clone(), format);
        }
        if let Op::File(spec) | Op::QualifiedFile(spec) = &s.op
            && (spec.alias
                || spec.formats.is_some()
                || spec.description.is_some()
                || spec.rename.is_some())
            && !f.members.contains_key(&format!("DDS:{description}"))
        {
            return Err("file selection requires DDS member".into());
        }
        let fmt = db
            .formats
            .get(id)
            .ok_or_else(|| format!("line {}: missing DDS format {id}", s.line))?;
        used.insert(id.clone());
        if matches!(s.op, Op::File(_) | Op::QualifiedFile(_)) {
            let key = if matches!(s.op, Op::QualifiedFile(_)) {
                format!("{id}.{}", fmt.name)
            } else {
                fmt.name.clone()
            };
            records
                .entry(key)
                .and_modify(|value| *value = None)
                .or_insert_with(|| Some(id.clone()));
        }
        if let Op::ExternalDs(name, ..) | Op::LikeRecord(name, ..) = &s.op {
            budget = budget
                .checked_sub(fmt.fields.len() * 64)
                .ok_or("layout storage limit")?;
            let owner = procedure
                .and_then(|proc| p.owners.get(proc))
                .copied()
                .unwrap_or(0);
            let fields =
                if let Some(names) = p.modules[owner].field_names.get(&(name.clone(), s.line)) {
                    names.layout(fmt)?
                } else {
                    fmt.fields
                        .iter()
                        .map(|(k, t)| (k.clone(), t.clone(), 0))
                        .collect()
                };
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
    let specs: Map<_, _> = p
        .body
        .iter()
        .filter_map(|s| match &s.op {
            Op::File(spec) => Some((spec.name.as_str(), spec)),
            _ => None,
        })
        .collect();
    for (view, base) in &f.read_views {
        let Some(reader) = specs.get(view.as_str()) else {
            return Err(format!("unknown read view {view}"));
        };
        if reader.update
            || reader.add
            || !reader.keyed
            || !specs
                .get(base.as_str())
                .is_some_and(|s| s.update && s.keyed)
            || db.formats[view].fields != db.formats[base].fields
            || db.formats[view].keys != db.formats[base].keys
            || f.tables.get(view) != f.tables.get(base)
        {
            return Err(format!("incompatible read view {view}"));
        }
    }
    // An alternate format describes another keyed lookup over the same input rows.
    for (name, path) in &f.chain_formats {
        let Some(fmt) = db.formats.get(&path.file) else {
            return Err(format!("unknown CHAIN file {}", path.file));
        };
        if !specs
            .get(path.file.as_str())
            .is_some_and(|spec| spec.keyed && !spec.update && !spec.add)
            || f.read_views.contains_key(&path.file)
            || name.is_empty()
            || name.len() > 64
            || db.formats.contains_key(name)
            || formats.contains_key(name)
            || path.keys.is_empty()
            || path.keys.len() > 32
            || path.keys.iter().collect::<BTreeSet<_>>().len() != path.keys.len()
            || path
                .keys
                .iter()
                .any(|key| !fmt.fields.iter().any(|(col, _)| col == key))
        {
            return Err(format!("invalid alternate CHAIN format {name}"));
        }
        db.aliases.insert(name.clone(), path.file.clone());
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
    fn disk_path(&self, file: &str, prefix: &str, col: &str) -> String {
        self.db
            .renames
            .get(file)
            .and_then(|map| map.get(col))
            .cloned()
            .unwrap_or_else(|| format!("{prefix}{col}"))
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
        if spec.static_file {
            let owner = self
                .frames
                .last()
                .ok_or("local file requires procedure")?
                .procedure
                .clone();
            if let Some(original) = self.db.local.get(k) {
                if original != &owner {
                    return Err("conflicting local files".into());
                }
                for (name, t) in self.db.formats[k].fields.clone() {
                    self.declare(format!("{k}.{name}"), &t, t.init())?
                }
                return Ok(());
            }
            self.db.local.insert(k.clone(), owner);
        }
        if let Some(sub) = &spec.on_error {
            if !matches!(self.program.routines.get(sub), Some((_, false))) {
                return Err("missing INFSR".into());
            }
            self.db.errors.insert(k.clone(), sub.clone());
        }
        if let Some(ind) = &spec.external {
            match self
                .fixture
                .context
                .get(ind)
                .map(String::as_str)
                .unwrap_or("0")
            {
                "0" => {
                    self.db.disabled.insert(k.clone());
                    self.db.closed.insert(k.clone());
                }
                "1" => (),
                _ => return Err("invalid external indicator state".into()),
            }
        }
        if let Some(handler) = &spec.handler
            && !self.db.disabled.contains(k)
        {
            self.db.handlers.insert(k.clone(), handler.clone());
            self.io_callback(k, "OPEN")?;
        }
        let fmt = &self.db.formats[k];
        let table = spec.table_key();
        if fmt.nullable.is_empty() {
            self.fixture.require_non_nullable(&table)?;
        } else {
            if !self.program.user_nulls
                || spec.add
                || spec.update
                || self.fixture.read_views.contains_key(k)
                || self.fixture.chain_formats.values().any(|f| f.file == *k)
                || fmt.keys.iter().any(|col| fmt.nullable.contains(col))
            {
                return Err(format!(
                    "nullable input requires ALWNULL(*USRCTL), read-only file and non-null keys {k}"
                ));
            }
            if let Some(nulls) = self.fixture.nulls.get(&table) {
                let count = self.fixture.tables.get(&table).map_or(0, Vec::len);
                if nulls
                    .iter()
                    .any(|(i, cols)| *i >= count || !cols.is_subset(&fmt.nullable))
                {
                    return Err(format!("NULL in non-nullable or unknown column of {k}"));
                }
            }
        }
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
        if spec.alias {
            let map = self.db.renames.entry(k.clone()).or_default();
            for (n, alias) in &fmt.aliases {
                if map.insert(n.clone(), format!("{prefix}{alias}")).is_some() {
                    return Err("conflicting rename".into());
                }
            }
        }
        let record = format!("{prefix}{}", fmt.name);
        let nullable = fmt.nullable.clone();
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
            let path = self.disk_path(k, &prefix, &n);
            if self.db.null_flags.contains_key(&path)
                || (nullable.contains(&n) && self.vars.contains_key(&path))
            {
                return Err(format!("ambiguous nullable field {path}"));
            }
            if nullable.contains(&n) {
                self.charge(path.len() + 32)?;
                self.db.null_flags.insert(path.clone(), false);
            }
            // Only original, unqualified DDS names participate in disk sharing.
            // Renamed targets and ordinary declarations still require fresh storage.
            if !qualified && path == n {
                self.charge(k.len() + path.len() + 64)?;
                let owners = self.db.unqualified_fields.entry(path.clone()).or_default();
                if let Some(first) = owners.first() {
                    if self.vars[&path].0 != t {
                        return Err(format!(
                            "incompatible shared field {path} in {first} and {k}"
                        ));
                    }
                    owners.insert(k.clone());
                    continue;
                }
                owners.insert(k.clone());
            }
            if self.terminal.declared.remove(&path) {
                if !self.field(&path)?.0.same_value_type(&t) {
                    return Err(format!("incompatible display field {path}"));
                }
                self.vars.get_mut(&path).unwrap().0 = t;
            } else {
                self.declare(path, &t, t.init())?
            }
        }
        let rows = if self.db.disabled.contains(k) {
            &[][..]
        } else {
            self.fixture
                .tables
                .get(&table)
                .ok_or_else(|| format!("missing table {k}"))?
                .as_slice()
        };
        if spec.block == Some(true) && self.fixture.read_views.contains_key(k) {
            return Err("blocking requires independent input".into());
        }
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
        self.db.files.insert(
            k.clone(),
            File {
                table,
                recno: spec.recno.clone(),
                blocked: spec.block == Some(true),
                prefix,
                keys,
                columns,
                update: spec.update,
                add: spec.add,
                order: (0..rows.len()).collect(),
                appended: vec![],
                position: 0,
                needs_position: false,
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
    // File positions refer to gaps. A change before the gap shifts it.
    fn shift_views(&mut self, base: &str, index: usize, insert: bool) {
        for (view, source) in &self.fixture.read_views {
            if source == base
                && let Some(f) = self.db.files.get_mut(view)
                && f.position > index
            {
                if insert {
                    f.position += 1
                } else {
                    f.position -= 1
                }
            }
        }
    }
    fn remove_row(&mut self, k: &str, idx: usize) -> Res<()> {
        let file = self.db.files.get_mut(k).unwrap();
        self.remaining = self
            .remaining
            .checked_sub(file.order.len() - idx - 1)
            .ok_or("step limit")?;
        file.current = None;
        file.order.remove(idx);
        if file.position > idx {
            file.position -= 1
        }
        self.shift_views(k, idx, false);
        Ok(())
    }
    pub(super) fn concurrent_change(&mut self, change: &ConcurrentChange) -> Res<()> {
        let k = &change.file;
        if self.db.committed.contains_key(k) {
            return Err("concurrent change under commitment control unsupported".into());
        }
        let file = self.db.files.get(k).ok_or("unknown concurrent file")?;
        if !file.update
            || file.current.is_some()
            || change.row == 0
            || change.row > file.order.len()
            || change.delete != change.fields.is_empty()
        {
            return Err("invalid concurrent change or locked file".into());
        }
        let idx = change.row - 1;
        if change.delete {
            return self.remove_row(k, idx);
        }
        let mut size = 0;
        for (name, value) in &change.fields {
            if !file.columns.contains(name) || file.keys.contains(name) {
                return Err("invalid concurrent column or key".into());
            }
            self.convert(&self.disk_path(k, &file.prefix, name), value)?;
            size += 64 + name.len() + value.len();
        }
        self.charge(size)?;
        let file = self.db.files.get_mut(k).unwrap();
        file.changes
            .entry(file.order[idx])
            .or_default()
            .extend(change.fields.clone());
        Ok(())
    }
    fn stored(&self, k: &str, index: usize) -> &Row {
        let file = &self.db.files[k];
        let rows = &self.fixture.tables[&file.table];
        let id = file.order[index];
        rows.get(id)
            .unwrap_or_else(|| &file.appended[id - rows.len()])
    }
    pub(super) fn change_file_state(&mut self, k: &str, open: bool) -> Res<()> {
        if !self.db.files.contains_key(k) {
            return Err(format!("unknown disk file {k}"));
        }
        if self.db.disabled.contains(k) {
            return Err("file disabled by EXTIND".into());
        }
        if self.db.closed.contains(k) != open {
            return Err(format!(
                "file {k} already {}",
                if open { "open" } else { "closed" }
            ));
        }
        self.permit(if open { "OPEN" } else { "CLOSE" }, k)?;
        self.io_callback(k, if open { "OPEN" } else { "CLOSE" })?;
        let f = self.db.files.get_mut(k).ok_or("unknown disk file")?;
        f.position = 0;
        f.needs_position = false;
        f.current = None;
        if open {
            self.db.closed.remove(k);
        } else {
            self.db.closed.insert(k.into());
        }
        self.flags(k, false, false, Some(false));
        self.io_error = false;
        Ok(())
    }
    fn is_closed(&mut self, k: &str, handle: bool) -> Res<bool> {
        if !self.db.closed.contains(k) {
            return Ok(false);
        }
        if !handle {
            return Err(format!("closed file {k}"));
        }
        self.io_error = true;
        Ok(true)
    }
    // SQL snapshots must include earlier native file operations. Unchanged
    // tables can keep borrowing the immutable fixture, even for open cursors.
    pub(super) fn changed_rows(&mut self, table: &str) -> Res<Option<Vec<Row>>> {
        let name = self
            .fixture
            .read_views
            .get(table)
            .map_or(table, String::as_str);
        let mut changed = self.db.files.iter().filter(|(_, f)| {
            f.table == name
                && (!f.changes.is_empty()
                    || !f.appended.is_empty()
                    || self
                        .fixture
                        .tables
                        .get(name)
                        .is_some_and(|rows| f.order.len() != rows.len()))
        });
        let Some((name, file)) = changed.next() else {
            return Ok(None);
        };
        if changed.next().is_some() {
            return Err("multiple modified handles for SQL table".into());
        }
        let handle = name.clone();
        let name = &handle;
        let mut rows = Vec::new();
        for i in 0..file.order.len() {
            let mut row = self.stored(name, i).clone();
            if let Some(values) = self.db.files[name]
                .changes
                .get(&self.db.files[name].order[i])
            {
                row.extend(values.clone());
            }
            self.charge(
                32 + row
                    .iter()
                    .map(|(k, v)| k.len() + v.len() + 8)
                    .sum::<usize>(),
            )?;
            rows.push(row);
        }
        Ok(Some(rows))
    }
    pub(super) fn access(&mut self, a: &Access) -> Res<()> {
        self.access_into(a, None)
    }
    pub(super) fn access_into(&mut self, a: &Access, receiver: Option<&str>) -> Res<()> {
        let name = self.disk_name(&a.file).to_owned();
        let k = &name;
        self.io_error = false;
        if self.db.disabled.contains(k) {
            return Ok(());
        }
        if self
            .db
            .local
            .get(k)
            .is_some_and(|x| self.frames.last().is_none_or(|f| f.procedure != *x))
        {
            return Err("file outside procedure scope".into());
        }
        if self.is_closed(k, a.handle)? {
            return Ok(());
        }
        if a.op == "FEOD" {
            self.permit("FEOD", k)?;
            let file = self
                .db
                .files
                .get_mut(k)
                .ok_or("FEOD requires an open disk file")?;
            file.current = None;
            file.needs_position = true;
            return Ok(());
        }
        let Some(file) = self.db.files.get_mut(k) else {
            if receiver.is_none() && a.op == "CHAIN" && a.keys.len() == 1 {
                let v = self.eval(&a.keys[0])?.render();
                return self.chain(k, v.trim_end(), a.handle);
            }
            return Err(format!("undeclared file {k}"));
        };
        if file.blocked && a.op != "READ" {
            return Err("blocked file requires sequential READ".into());
        }
        if file.needs_position && a.op.starts_with("READ") {
            if a.handle {
                self.io_error = true;
                return Ok(());
            }
            return Err("sequential read requires repositioning after FEOD".into());
        }
        file.current = None;
        let prefix = file.prefix.clone();
        let alternate = self.fixture.chain_formats.get(&a.file);
        let keys = if let Some(path) = alternate {
            if a.op != "CHAIN" || a.special.is_some() || a.keys.len() != path.keys.len() {
                return Err("alternate format requires full CHAIN key".into());
            }
            path.keys.clone()
        } else {
            file.keys.clone()
        };
        let mut pos = file.position;
        if let Some(dest) = receiver {
            if !self.db.formats[k].nullable.is_empty() {
                return Err("nullable record receivers are unsupported".into());
            }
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
        if self.current_module().first("EXPROPTS") == Some("*STRICTKEYS") {
            for (expr, column) in a.keys.iter().zip(&keys) {
                let Expr::Var(v) = expr else {
                    return Err("*STRICTKEYS requires typed fields".into());
                };
                if self.field(v)?.0 != self.field(&self.disk_path(k, &prefix, column))?.0 {
                    return Err("strict key type mismatch".into());
                }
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
        let source = self.fixture.read_views.get(k).unwrap_or(k);
        let len = self
            .db
            .files
            .get(source)
            .ok_or("read view source not open")?
            .order
            .len();
        let op = a.op.as_str();
        let action = if matches!(op, "READP" | "READE" | "READPE") {
            "READ"
        } else {
            op
        };
        if let Err(e) = self
            .permit(action, k)
            .and_then(|_| self.permit(op, k))
            .and_then(|_| self.permit(op, &a.file))
        {
            if !a.handle {
                return Err(e);
            }
            self.report.diagnostic(&e);
            self.io_error = true;
            self.flags(k, false, false, (op == "SETLL").then_some(false));
            return Ok(());
        }
        self.io_callback(k, op)?;
        let mut equal = false;
        if alternate.is_some() {
            // The base file is sorted on its own key, not the alternate one.
            for i in 0..len {
                self.tick()?;
                if compare(
                    &self.row_key(k, &prefix, &keys, self.stored(source, i))?,
                    &target,
                )?
                .is_eq()
                {
                    pos = i;
                    equal = true;
                    break;
                }
            }
        } else if matches!(a.special, Some(Search::Low)) {
            pos = 0
        } else if matches!(a.special, Some(Search::High)) {
            pos = len
        } else if matches!(op, "CHAIN" | "SETLL" | "SETGT") {
            let (mut lo, mut hi) = (0, len);
            while lo < hi {
                self.tick()?;
                let mid = lo + (hi - lo) / 2;
                let cmp = compare(
                    &self.row_key(k, &prefix, &keys, self.stored(source, mid))?,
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
                    &self.row_key(k, &prefix, &keys, self.stored(source, pos))?,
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
            "READP" | "READPE" => {
                if pos > 0
                    && (op == "READP"
                        || compare(
                            &self.row_key(k, &prefix, &keys, self.stored(source, pos - 1))?,
                            &target,
                        )?
                        .is_eq())
                {
                    pos -= 1;
                    idx = Some(pos)
                }
                (idx.is_some(), idx.is_none())
            }
            "READ" | "READE" => {
                if pos < len
                    && (op == "READ"
                        || compare(
                            &self.row_key(k, &prefix, &keys, self.stored(source, pos))?,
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
        if let Some(i) = idx {
            let dest = receiver.map(|r| format!("{r}.")).unwrap_or(prefix);
            if self.db.files[k].blocked && i % 16 == 0 {
                for j in i..len.min(i + 16) {
                    self.tick()?;
                    let file = &self.db.files[source];
                    let missing = self
                        .fixture
                        .nulls
                        .get(&file.table)
                        .and_then(|r| r.get(&file.order[j]));
                    for (col, value) in self.stored(source, j) {
                        if missing.is_some_and(|cols| cols.contains(col)) {
                            continue;
                        }
                        self.convert(&self.disk_path(k, &self.db.files[k].prefix, col), value)?;
                    }
                }
            }
            // Resolve nulls by physical row. Stage the whole record so a bad
            // conversion cannot publish data without its matching indicators.
            let id = self.db.files[source].order[i];
            let nulls = self
                .fixture
                .nulls
                .get(&self.db.files[source].table)
                .and_then(|r| r.get(&id));
            let mut values = Vec::new();
            for (col, raw) in self.stored(source, i) {
                let value = self.db.files[source]
                    .changes
                    .get(&self.db.files[source].order[i])
                    .and_then(|v| v.get(col))
                    .unwrap_or(raw);
                let name = if receiver.is_some() {
                    format!("{dest}{col}")
                } else {
                    self.disk_path(k, &dest, col)
                };
                let missing = nulls.is_some_and(|s| s.contains(col));
                let value = if missing {
                    self.field(&name)?.0.init()
                } else {
                    self.convert(&name, value)?
                };
                values.push((name, value, missing));
            }
            for (name, value, missing) in values {
                self.assign(&name, value)?;
                if let Some(flag) = self.db.null_flags.get_mut(&name) {
                    *flag = missing;
                }
            }
        }
        let file = self.db.files.get_mut(k).unwrap();
        if alternate.is_none() {
            file.position = pos;
            if matches!(op, "SETLL" | "SETGT") || op == "CHAIN" && found {
                file.needs_position = false;
            }
        }
        if file.update && !a.no_lock && receiver.is_none() {
            file.current = idx
        }
        if let Some(rrn) = file.recno.clone() {
            let id = idx
                .or_else(|| (found && matches!(op, "SETLL" | "SETGT")).then_some(pos))
                .map(|i| file.order[i] + 1);
            if !matches!(
                self.slot(&rrn)?.0,
                Kind::Int
                    | Kind::Int3
                    | Kind::Int20
                    | Kind::Unsigned(_)
                    | Kind::Packed(_, 0)
                    | Kind::Decimal(_, 0)
                    | Kind::BinaryDecimal(_, 0)
            ) {
                return Err("RECNO requires zero decimals".into());
            }
            if let Some(id) = id {
                self.assign(&rrn, Value::Num(Number::from_integer(id.into())))?
            }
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
        let k = self
            .db
            .aliases
            .get(name)
            .map_or(name, String::as_str)
            .to_owned();
        if self.is_closed(&k, false)? {
            return Ok(());
        }
        let Some(file) = self.db.files.get(&k) else {
            return self.output(name, None);
        };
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
        file.order.insert(
            lo,
            self.fixture.tables[&file.table].len() + file.appended.len(),
        );
        file.appended.push(row.clone());
        if file.position > lo {
            file.position += 1
        }
        file.current = None;
        self.shift_views(&k, lo, true);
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
        if self.is_closed(&k, false)? {
            return Ok(());
        }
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
        self.remove_row(&k, idx)?;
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
        if self.is_closed(&k, handle)? {
            return Ok(());
        }
        let Some(file) = self.db.files.get(&k) else {
            if handle && let Err(e) = self.permit("UPDATE", name) {
                self.report.diagnostic(&e);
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
            Err(e) if handle => {
                self.report.diagnostic(&e);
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
    pub(super) fn post(&mut self, file: &str) -> Res<()> {
        self.permit("POST", file)?;
        if !self.db.feedback.contains_key(file) || self.db.closed.contains(file) {
            return Err("POST requires an open file with INFDS".into());
        }
        Ok(())
    }
    pub(super) fn after_io(&mut self, op: &Op) -> Res<()> {
        if self.db.feedback.is_empty() {
            return Ok(());
        }
        let name = match op {
            Op::Access(a) | Op::Receive(a, _) => &a.file,
            Op::Post(k)
            | Op::Read(k)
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

impl Machine<'_> {
    pub(super) fn data_io(&mut self, op: &str, k: &str, lock: bool) -> Res<()> {
        let key = self.db.areas.get(k).ok_or("undeclared data area")?.clone();
        self.permit(op, &key)?;
        let held = self.db.locks.contains(&key);
        match op {
            "IN" => {
                let raw = self
                    .db
                    .area_values
                    .get(&key)
                    .or_else(|| self.fixture.context.get(&format!("DTAARA:{key}")))
                    .ok_or("missing data area")?;
                self.assign(k, self.convert(k, raw)?)?;
                if lock {
                    self.db.locks.insert(key);
                }
            }
            "OUT" if held => {
                let value = self.formatted(k)?;
                self.charge(128 + key.len() * 2 + value.len() * 2)?;
                self.db.area_values.insert(key.clone(), value.clone());
                if !lock {
                    self.db.locks.remove(&key);
                }
                self.report
                    .effects
                    .push(Effect::DataArea { name: key, value })
            }
            "UNLOCK" if held => {
                self.db.locks.remove(&key);
            }
            _ => return Err("data area not locked".into()),
        }
        Ok(())
    }
    fn file_snapshot(&mut self, k: &str, live: bool) -> Res<File> {
        let f = if live {
            &self.db.files[k]
        } else {
            &self.db.committed[k]
        };
        let size = 256
            + f.order.len() * 8
            + f.appended
                .iter()
                .chain(f.changes.values())
                .map(|r| 128 + r.iter().map(|(k, v)| k.len() + v.len() + 80).sum::<usize>())
                .sum::<usize>();
        self.charge(size)?;
        Ok(if live {
            self.db.files[k].clone()
        } else {
            self.db.committed[k].clone()
        })
    }
    pub(super) fn enroll(&mut self, k: &str) -> Res<()> {
        if !self.db.files.contains_key(k)
            || self
                .fixture
                .read_views
                .iter()
                .any(|(a, b)| a == k || b == k)
        {
            return Err("COMMIT requires an independent disk file".into());
        }
        let snapshot = self.file_snapshot(k, true)?;
        self.db.committed.insert(k.into(), snapshot);
        Ok(())
    }
    pub(super) fn transaction(&mut self, commit: bool) -> Res<()> {
        let files: Vec<_> = self.db.committed.keys().cloned().collect();
        if files.is_empty() {
            return Err("no files under commitment control".into());
        }
        let mut next = Map::new();
        for k in &files {
            self.tick()?;
            self.permit(if commit { "COMMIT" } else { "ROLBK" }, k)?;
            let mut f = self.file_snapshot(k, commit)?;
            f.current = None;
            next.insert(k.clone(), f);
        }
        if commit {
            for k in &files {
                self.db.files.get_mut(k).unwrap().current = None;
            }
            self.db.committed = next;
            self.report.effects.push(Effect::Commit(files))
        } else {
            for (k, f) in next {
                self.flags(&k, false, false, Some(false));
                self.db.files.insert(k, f);
            }
            self.report.effects.push(Effect::Rollback(files))
        }
        Ok(())
    }
}

impl Machine<'_> {
    fn io_callback(&mut self, file: &str, operation: &str) -> Res<()> {
        let Some(name) = self.db.handlers.get(file).cloned() else {
            return Ok(());
        };
        self.permit("CALL", &name)?;
        let reply = self
            .fixture
            .calls
            .get(&name)
            .ok_or("missing local file handler")?;
        if reply.keys().any(|k| {
            !matches!(
                k.as_str(),
                "OPEN"
                    | "READ"
                    | "READP"
                    | "READE"
                    | "READPE"
                    | "CHAIN"
                    | "SETLL"
                    | "SETGT"
                    | "CLOSE"
            )
        }) {
            return Err("unknown file handler action".into());
        }
        self.charge(96 + file.len() + name.len())?;
        self.report.effects.push(Effect::Call {
            name,
            args: vec![operation.into(), file.into()],
        });
        if let Some(code) = reply.get(operation)
            && code != "0"
        {
            return Err(format!("file handler error {code}"));
        }
        Ok(())
    }
    pub(super) fn file_exception(&mut self, pc: usize, error: &str) -> Option<usize> {
        if !self.frames.is_empty()
            || !(error.starts_with("permission denied ")
                || error.starts_with("closed file ")
                || error.starts_with("file handler error "))
        {
            return None;
        }
        let key = match &self.program.body[pc].op {
            Op::Read(k) | Op::Chain(_, k, false) | Op::FileState(k, _) => k,
            Op::Access(a) | Op::Receive(a, _) if !a.handle => &a.file,
            _ => return None,
        };
        let k = self.db.errors.get(self.db.file_name(key))?;
        let &(start, false) = self.program.routines.get(k)? else {
            return None;
        };
        self.frames.push(Frame {
            procedure: k.clone(),
            resume: pc + 1,
            ..Frame::default()
        });
        self.io_error = true;
        Some(start)
    }
}

impl Machine<'_> {
    pub(super) fn address_file(&mut self, addresses: &str, base: &str) -> Res<()> {
        self.permit("READ", addresses)?;
        let file = self
            .db
            .files
            .get(base)
            .ok_or("RAFDATA requires preceding file")?;
        if file.update || file.add || !file.keys.is_empty() || file.position != 0 {
            return Err("expected sequential RAFDATA input".into());
        }
        let len = file.order.len();
        let mut order = vec![];
        for row in self
            .fixture
            .tables
            .get(addresses)
            .ok_or("missing address table")?
        {
            self.tick()?;
            let s = row
                .get("HEX")
                .filter(|s| {
                    row.len() == 1 && s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .ok_or("expected four-byte address")?;
            let n = u32::from_str_radix(s, 16).map_err(|_| "invalid address")?;
            if n != u32::MAX {
                if n == 0 || n as usize > len {
                    return Err("address outside file".into());
                }
                self.charge(8)?;
                order.push(n as usize - 1)
            }
        }
        self.db.files.get_mut(base).unwrap().order = order;
        Ok(())
    }
}
impl FileSpec {
    pub(super) fn table_key(&self) -> String {
        let base = self.table.as_ref().unwrap_or(&self.name);
        self.member
            .as_ref()
            .map_or_else(|| base.clone(), |m| format!("{base}({m})"))
    }
}
impl Machine<'_> {
    pub(super) fn disk_name<'a>(&'a self, name: &'a str) -> &'a str {
        let actual = self
            .frames
            .last()
            .and_then(|f| f.files.get(name))
            .map_or(name, String::as_str);
        self.db.file_name(actual)
    }
}
