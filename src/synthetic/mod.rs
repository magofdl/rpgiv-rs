//! Deterministic, provisional inputs for characterization tests.
use super::*;
use serde_json::{Value as Json, json};
use std::collections::BTreeSet as Set;
mod infer;
use infer::{Hints, numeric};
type Columns = Map<String, Kind>;

pub struct GenerateOptions {
    pub rows: usize,
    pub key: String,
    /// File name to record format when several files could own a format.
    pub formats: Row,
}
impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            rows: 3,
            key: "F03".into(),
            formats: Row::new(),
        }
    }
}
#[derive(Serialize)]
pub struct Generated {
    pub fixture: Json,
    pub spy: Report,
    pub coverage: BranchReport,
    pub inventory: Inventory,
    pub assumptions: Set<String>,
    pub attempts: usize,
}
fn valid(k: &str) -> bool {
    k.len() <= 10
        && k.starts_with(|c: char| c.is_ascii_alphabetic())
        && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn layout(record: &str, cols: &Columns, keys: &[String], screen: bool) -> Res<String> {
    if !valid(record) || cols.is_empty() || cols.len() > 256 {
        return Err(format!("provide a DDS layout for {record}"));
    }
    let mut s = format!("     A          R {record}");
    for (name, t) in cols {
        if !valid(name) {
            return Err(format!("provide DDS for field {name}"));
        }
        let spec = match t {
            Kind::Packed(w, d) if screen => format!("{w:5}S{d:2}"),
            Kind::Packed(w, d) => format!("{w:5}P{d:2}"),
            Kind::Decimal(w, d) => format!("{w:5}S{d:2}"),
            Kind::Int20 => "   20S 0".into(),
            Kind::Int3 => "    3S 0".into(),
            Kind::Int5 => "    5S 0".into(),
            Kind::Int => "   10S 0".into(),
            Kind::Char(w) | Kind::VarChar(w) => format!("{w:5}A"),
            Kind::Ind => "    1A".into(),
            _ => return Err(format!("cannot synthesize DDS type for {name}")),
        };
        s += &format!("\n     A            {name:11}{spec}");
    }
    for k in keys {
        s += &format!("\n     A          K {k}")
    }
    dds::schema(&s)?;
    Ok(s)
}
fn sample(ty: &Kind, i: usize) -> String {
    match ty {
        Kind::Decimal(w, d) | Kind::Packed(w, d) if w == d => "0".into(),
        Kind::Decimal(w, d) | Kind::Packed(w, d) if w - d == 1 => (i % 10).to_string(),
        Kind::Int3 => (i % 127 + 1).to_string(),
        Kind::Int5 => (i % 32767 + 1).to_string(),
        Kind::BinaryDecimal(..)
        | Kind::Float(_)
        | Kind::Int20
        | Kind::Int
        | Kind::Decimal(..)
        | Kind::Packed(..) => (i + 1).to_string(),
        Kind::Ind => "0".into(),
        _ => char::from(b'A' + (i % 26) as u8).to_string(),
    }
}
fn names<'a>(map: &'a Map<String, Set<String>>, k: &str) -> impl Iterator<Item = &'a String> {
    map.get(k).into_iter().flatten()
}
fn add_screens(
    p: &Program,
    inv: &Inventory,
    f: &Fixture,
    raw: &mut Json,
    key: &str,
    display: &Columns,
    disk: &Set<&String>,
) -> Res<Set<String>> {
    let mut generated = Set::new();
    let stations: Vec<_> = p
        .body
        .iter()
        .filter_map(|s| {
            if let Op::Workstation(k, lists, _) = &s.op {
                Some((k, lists))
            } else {
                None
            }
        })
        .collect();
    for (file, lists) in &stations {
        if f.workstations.contains_key(*file) {
            continue;
        }
        if stations.len() > 1 || lists.len() > 1 {
            return Err("provide workstation formats for multiple screens or subfiles".into());
        }
        let mut formats = Set::new();
        let mut control = None;
        for s in &p.body {
            if let Op::Exfmt(k) = &s.op {
                control.get_or_insert(k);
                formats.insert(k);
            }
        }
        for k in names(&inv.operations, "write") {
            if !disk.contains(k) && !names(&inv.operations, "update").any(|u| u == k) {
                formats.insert(k);
            }
        }
        let mut text = String::new();
        let mut lines = String::new();
        if !display.is_empty() {
            for col in layout("SCREEN", display, &[], true)?.lines().skip(1) {
                lines += &format!("{col:37}O\n");
            }
        }
        if let Some((list, _)) = lists.first() {
            if !valid(list) || control.is_none() {
                return Err(format!("supply display DDS for {file}"));
            }
            formats.remove(list);
            text += &format!("     A          R {list:26}SFL\n{lines}");
        }
        for fmt in formats {
            if !valid(fmt) {
                return Err(format!("supply display DDS for {file}"));
            }
            text += &format!("     A          R {fmt:26}");
            if control == Some(fmt)
                && let Some((list, _)) = lists.first()
            {
                text += &format!("SFLCTL({list})");
            }
            text.push('\n');
            if lists.is_empty() && control == Some(fmt) {
                text += &lines;
            }
            if names(&inv.operations, "exfmt").any(|k| k == fmt) && key != "ENTER" {
                text += &format!(
                    "     A                                      CF{0}({0})\n",
                    &key[1..]
                );
            }
        }
        if text.is_empty() {
            return Err(format!("provide workstation formats for {file}"));
        }
        parse_display_dds(&text)?;
        raw["workstations"][*file] = json!({"dds":text,"events":[]});
        generated.insert((*file).clone());
    }
    Ok(generated)
}

struct Model {
    record: String,
    columns: Columns,
    keys: Vec<String>,
    seed: Row,
}
fn infer_model(
    id: &str,
    idx: usize,
    record: String,
    keyed: bool,
    h: &Hints,
    unqualified: bool,
    first: Option<&Row>,
) -> Res<Model> {
    let mut cols = h.sql.get(id).cloned().unwrap_or_default();
    for (k, t) in &h.fields {
        if let Some((prefix, field)) = k.split_once('.') {
            let source = h.declared.get(prefix).and_then(|kind| {
                if let Kind::Record(layout) = kind {
                    h.external.get(layout)
                } else {
                    None
                }
            });
            if prefix == id
                || h.external.get(prefix).is_some_and(|x| x == id)
                || source.is_some_and(|x| x == id)
            {
                cols.insert(field.into(), t.clone());
            }
        } else if unqualified {
            cols.insert(k.clone(), t.clone());
        }
    }
    if let Some(row) = first {
        for (k, v) in row {
            cols.entry(k.clone())
                .or_insert(if v.parse::<i64>().is_ok() {
                    Kind::Decimal(15, 0)
                } else {
                    Kind::Char(v.len().clamp(1, 65535))
                });
        }
    }
    // A caller-supplied table fixes the column set. Never add phantom columns
    // that would make its rows invalid.
    if let Some(row) = first {
        cols.retain(|k, _| row.contains_key(k));
    }
    let mut keys = vec![];
    let mut seed = Row::new();
    if keyed {
        let search = h.searches.get(id).or_else(|| h.searches.get(&record));
        if let Some(args) = search {
            for (j, e) in args.iter().enumerate() {
                let key = if let Expr::Var(k) = e
                    && cols.contains_key(k)
                    && !keys.contains(k)
                {
                    k.clone()
                } else if let Some(row) = first {
                    cols.iter()
                        .find(|(k, t)| {
                            !keys.contains(k)
                                && h.kind(e).is_none_or(|ty| {
                                    numeric(t) == numeric(&ty)
                                        || (numeric(&ty) && row[*k].parse::<i64>().is_ok())
                                })
                        })
                        .map(|(k, _)| k.clone())
                        .ok_or_else(|| format!("supply key DDS for {id}"))?
                } else {
                    format!("K{idx}X{j}")
                };
                let kind = h.kind(e).unwrap_or(Kind::Char(16));
                if let Some(value) = h.value(e) {
                    seed.insert(key.clone(), value);
                }
                if first.is_some() && numeric(&kind) && !numeric(&cols[&key]) {
                    cols.insert(key.clone(), Kind::Decimal(15, 0));
                }
                cols.entry(key.clone()).or_insert(kind);
                keys.push(key);
            }
        }
        if keys.is_empty() {
            let key = first
                .and_then(|r| r.keys().next())
                .cloned()
                .unwrap_or_else(|| format!("K{idx}X0"));
            cols.entry(key.clone()).or_insert(Kind::Decimal(9, 0));
            keys.push(key);
        }
    }
    if cols.is_empty() {
        cols.insert(format!("DATA{idx}"), Kind::Char(16));
    }
    Ok(Model {
        record,
        columns: cols,
        keys,
        seed,
    })
}
fn rows(cols: &Columns, keys: &[String], seed: &Row, n: usize) -> Vec<Row> {
    let mut rows = vec![];
    for i in 0..n {
        let mut r = Row::new();
        for (k, t) in cols {
            let value = if let Some(v) = seed.get(k) {
                v.clone()
            } else if keys.contains(k) && !numeric(t) {
                format!("{:03}", i + 1)
                    .chars()
                    .take(match t {
                        Kind::Char(w) => *w,
                        _ => 3,
                    })
                    .collect()
            } else if keys.contains(k) && matches!(t,Kind::Decimal(w,d)|Kind::Packed(w,d) if w-d<=2)
            {
                "0".into()
            } else {
                sample(t, i)
            };
            r.insert(k.clone(), value);
        }
        rows.push(r)
    }
    rows
}
fn parse_fixture(raw: &Json) -> Res<Fixture> {
    Fixture::deserialize(raw).map_err(|e| format!("invalid fixture: {e}"))
}

impl Program {
    /// Build a draft fixture, run it locally and record the final attempt.
    /// Existing fixture entries are authoritative, including empty tables.
    pub fn generate(&self, mut raw: Json, options: &GenerateOptions) -> Res<Generated> {
        if options.rows > 100
            || !(options.key == "ENTER" || (1..=24).any(|i| options.key == format!("F{i:02}")))
        {
            return Err("use 0..100 rows and a key from F01..F24 or ENTER".into());
        }
        if !raw.is_object() {
            return Err("expected a fixture object".into());
        }
        let base = parse_fixture(&raw)?;
        let inv = self.dependencies(&base)?;
        let mut h = Hints::collect(self)?;
        let mut notes = Set::new();

        if h.declared.len() > 4096 || h.sql.len() > 64 || h.fields.len() > 1024 {
            return Err("generation schema limit".into());
        }
        let mut files = Map::new();
        let mut loose = Set::new();
        for s in &self.body {
            if let Op::File(spec) | Op::QualifiedFile(spec) = &s.op {
                files.insert(spec.name.clone(), spec.keyed);
                if matches!(s.op, Op::File(_)) {
                    loose.insert(spec.name.clone());
                }
            } else if let Op::ExternalDs(_, id, false, false) = &s.op {
                loose.insert(id.clone());
            }
        }
        for k in options.formats.keys() {
            if !files.contains_key(k) {
                return Err(format!("unknown file {k}"));
            }
        }
        let mut formats = Map::new();
        for text in &base.dds {
            let fmt = dds::schema(text)?;
            formats.insert(fmt.name.clone(), fmt);
        }
        let mut remaining = vec![];
        for id in names(&inv.dependencies, "dds") {
            if let Some(text) = base.members.get(&format!("DDS:{id}"))
                && formats.insert(id.clone(), dds::schema(text)?).is_some()
            {
                return Err(format!("ambiguous DDS format {id}"));
            }
            if !formats.contains_key(id) && files.contains_key(id) {
                remaining.push(id.clone())
            }
        }
        if remaining.len() == 1 {
            for op in [
                "update", "delete", "read", "setll", "setgt", "reade", "readp", "chain",
            ] {
                for k in names(&inv.operations, op) {
                    if !files.contains_key(k)
                        && !names(&inv.operations, "subfile").any(|sf| sf == k)
                        && !formats.values().any(|v| v.name == *k)
                    {
                        h.formats.insert(k.clone());
                    }
                }
            }
            if !files.is_empty() && !inv.dependencies.contains_key("workstations") {
                h.formats.extend(
                    names(&inv.operations, "write")
                        .filter(|k| !files.contains_key(*k))
                        .cloned(),
                );
            }
        }
        let mut seeds = Map::new();
        let mut entities: Set<_> = names(&inv.dependencies, "dds").cloned().collect();
        entities.extend(h.sql.keys().cloned());
        if entities.len() > 64 {
            return Err("generation schema limit".into());
        }
        let mut budget = 32768usize;
        let unqualified = remaining
            .iter()
            .find(|id| loose.contains(*id))
            .or_else(|| loose.iter().find(|id| !formats.contains_key(*id)));
        if remaining.len() > 1 {
            notes.insert("Unqualified fields are assigned to the first inferred disk file. Supply DDS to disambiguate.".into());
        }
        for (idx, id) in entities.iter().enumerate() {
            if !formats.contains_key(id)
                && let Some(text) = base.members.get(&format!("DDS:{id}"))
            {
                formats.insert(id.clone(), dds::schema(text)?);
            }
            if formats.contains_key(id) {
                if let Some(name) = options.formats.get(id)
                    && *name != formats[id].name
                {
                    return Err(format!("format conflicts with supplied DDS for {id}"));
                }
                continue;
            }
            let record = options
                .formats
                .get(id)
                .cloned()
                .or_else(|| {
                    self.primary_format
                        .as_ref()
                        .filter(|(file, _)| file == id)
                        .map(|(_, fmt)| fmt.clone())
                })
                .or_else(|| {
                    if remaining.len() == 1 && remaining.first() == Some(id) && h.formats.len() == 1
                    {
                        h.formats.first().cloned()
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| format!("REC{idx}"));
            let model = infer_model(
                id,
                idx,
                record,
                files.get(id) == Some(&true),
                &h,
                unqualified == Some(id),
                base.tables.get(id).and_then(|v| v.first()),
            )?;
            let text = layout(&model.record, &model.columns, &model.keys, false)?;
            notes.insert(format!(
                "Synthetic DDS {id} uses record {}. Review fields, types and key order.",
                model.record
            ));
            formats.insert(id.clone(), dds::schema(&text)?);
            raw["members"][format!("DDS:{id}")] = json!(text);
            seeds.insert(id.clone(), model.seed);
        }
        let mut display = Columns::new();
        if files.len() == 1
            && let Some(fmt) = files.keys().next().and_then(|k| formats.get(k))
        {
            display.extend(fmt.fields.iter().cloned());
        } else if files.is_empty() {
            display.extend(
                h.fields
                    .iter()
                    .filter(|(k, _)| valid(k))
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
        }
        let stations = add_screens(
            self,
            &inv,
            &base,
            &mut raw,
            &options.key,
            &display,
            &files
                .keys()
                .chain(formats.values().map(|fmt| &fmt.name))
                .collect(),
        )?;
        for file in &stations {
            notes.insert(format!(
                "Logical display DDS for {file} uses inferred output fields. EXFMT submits {}.",
                options.key
            ));
        }
        let f = parse_fixture(&raw)?;
        let needs = self.dependencies(&f)?;
        for k in names(&needs.dependencies, "tables") {
            if base.tables.contains_key(k) {
                continue;
            }
            let (columns, keys) = if let Some(fmt) = formats.get(k) {
                (
                    fmt.fields.iter().cloned().collect::<Columns>(),
                    fmt.keys.as_slice(),
                )
            } else {
                (scalar_fields(&h), &[][..])
            };
            budget = budget
                .checked_sub(columns.len().max(1) * options.rows)
                .ok_or("generation cell limit")?;
            let seed = seeds.get(k).cloned().unwrap_or_default();
            raw["tables"][k] = json!(rows(&columns, keys, &seed, options.rows));
            notes.insert(format!(
                "Generated {} rows for {k}. Key values may repeat.",
                options.rows
            ));
        }
        for k in names(&needs.dependencies, "outputs") {
            if !base.outputs.contains_key(k) && !h.sql.contains_key(k) {
                raw["outputs"][k] = json!(scalar_fields(&h).keys().collect::<Vec<_>>());
                notes.insert(format!("Output {k} uses declared scalar fields."));
            }
        }
        for k in names(&needs.dependencies, "indexed") {
            if !base.indexed.contains_key(k) {
                raw["indexed"][k] = json!({});
                notes.insert(format!("Empty index {k} simulates a miss."));
            }
        }
        for k in names(&needs.dependencies, "calls") {
            if !base.calls.contains_key(k) {
                raw["calls"][k] = if needs
                    .response_slots
                    .get(k)
                    .is_some_and(|s| s.contains("$RETURN"))
                {
                    json!({"$RETURN":"0"})
                } else {
                    json!({})
                };
                notes.insert(format!(
                    "Stub {k} preserves arguments and returns zero when required."
                ));
            }
        }
        for k in names(&needs.dependencies, "context") {
            if !base.context.contains_key(k) {
                let ty = h.input.get(k).and_then(|x| h.declared.get(x));
                let value = if k == "TIME" {
                    "120000"
                } else if ty.is_some_and(numeric) || k.starts_with("PSDS:") {
                    "0"
                } else {
                    " "
                };
                raw["context"][k] = json!(value);
                notes.insert(format!("Default context value for {k}."));
            }
        }
        if base.date.is_none()
            && (needs.dependencies.contains_key("date") || raw["context"].get("TIME").is_some())
        {
            raw["date"] = json!("2000-01-01");
            notes.insert("Fixed synthetic date.".into());
        }
        let mut feedback = Map::new();
        for (file, ds) in &h.feedback {
            if !base.feedback.contains_key(file) {
                let fmt = h
                    .external
                    .get(ds)
                    .and_then(|k| formats.get(k))
                    .ok_or_else(|| format!("provide feedback layout for {file}"))?;
                let row: Row = fmt
                    .fields
                    .iter()
                    .map(|(k, t)| (k.clone(), if numeric(t) { "0" } else { " " }.into()))
                    .collect();
                feedback.insert(file.clone(), row);
                raw["feedback"][file] = json!([]);
                notes.insert(format!("Synthetic status events for {file}."));
            }
        }
        // Only retry requests for generated input. An application error is evidence.
        for attempts in 1..=64 {
            let f = parse_fixture(&raw)?;
            let mut coverage = self.coverage();
            let spy = coverage.run(&f);
            let error = spy.error.as_deref().unwrap_or("");
            if attempts < 64 {
                if let Some(file) = error.strip_prefix("missing INFDS event ")
                    && let Some(row) = feedback.get(file)
                {
                    raw["feedback"][file]
                        .as_array_mut()
                        .unwrap()
                        .push(json!(row));
                    continue;
                }
                if let Some((fmt, _)) = error
                    .strip_prefix("missing input ")
                    .and_then(|s| s.split_once(" at event "))
                    && let Some(k) = stations
                        .iter()
                        .find(|k| f.workstations[*k].formats.contains_key(fmt))
                {
                    raw["workstations"][k]["events"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"format":fmt,"key":options.key}));
                    continue;
                }
            }
            return Ok(Generated {
                inventory: self.dependencies(&f)?,
                fixture: raw,
                spy,
                coverage: coverage.report(),
                assumptions: notes,
                attempts,
            });
        }
        unreachable!()
    }
}
fn scalar_fields(h: &Hints) -> Columns {
    h.declared
        .iter()
        .filter(|(_, t)| {
            !matches!(
                t,
                Kind::Record(_) | Kind::HeapPointer | Kind::Pointer | Kind::Void
            )
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

// Simple projected names, including those in subqueries. Quoted strings stay
// single tokens, so SQL-like text inside a literal cannot add fields.
pub(crate) fn projections(tokens: &[String]) -> Vec<String> {
    let mut columns = Set::new();
    let mut select = vec![false];
    for (i, t) in tokens.iter().enumerate() {
        match t.as_str() {
            "(" => select.push(false),
            ")" if select.len() > 1 => {
                select.pop();
            }
            "SELECT" => *select.last_mut().unwrap() = true,
            "FROM" => *select.last_mut().unwrap() = false,
            _ if *select.last().unwrap()
                && valid(t)
                && !matches!(
                    t.as_str(),
                    "AS" | "DISTINCT" | "ALL" | "CASE" | "WHEN" | "THEN" | "ELSE" | "END" | "NULL"
                )
                && !tokens.get(i + 1).is_some_and(|x| x == "." || x == "(")
                && i.checked_sub(1).is_none_or(|n| tokens[n] != "AS") =>
            {
                columns.insert(t.clone());
            }
            _ => (),
        }
    }
    columns.into_iter().collect()
}
