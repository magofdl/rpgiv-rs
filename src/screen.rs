//! Deterministic workstation sessions. No terminal, user input or persistence.
use super::*;
use std::collections::BTreeSet;

#[derive(Default, Deserialize)]
#[serde(try_from = "crate::display_dds::Definition")]
pub struct Workstation {
    pub types: Map<String, Kind>,
    pub formats: Map<String, ScreenFormat>,
    pub events: Vec<ScreenInput>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScreenFormat {
    pub fields: Vec<String>,
    pub input_only: Vec<String>,
    pub attention: Vec<String>,
    pub limit: Option<usize>,
    pub page: Option<usize>,
    pub input: Vec<String>,
    pub keys: Row,
    pub subfile: Option<String>,
    pub clear: Option<String>,
    pub next_changed: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcurrentChange {
    pub file: String,
    pub row: usize,
    #[serde(default)]
    pub fields: Row,
    #[serde(default)]
    pub delete: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenInput {
    pub device: Option<String>,
    pub concurrent: Option<ConcurrentChange>,
    pub format: String,
    pub key: String,
    #[serde(default)]
    pub fields: Row,
    #[serde(default)]
    pub changes: Map<usize, Row>,
}

#[derive(Default)]
pub(super) struct Terminal {
    requested: Row,
    active: Row,
    initial: Map<String, Snapshot>,
    snapshots: Map<(String, String), Snapshot>,
    devices: BTreeSet<(String, String)>,
    next: Map<String, usize>,
    owners: Row,
    lists: Map<String, Subfile>,
    keys: Map<String, BTreeSet<String>>,
    pub(crate) declared: BTreeSet<String>,
}

#[derive(Default)]
struct Subfile {
    limit: usize,
    rrn: String,
    // Keep hidden binary fields intact across WRITE, READC and CHAIN.
    rows: Map<usize, Map<String, Value>>,
    dirty: BTreeSet<usize>,
    deferred: BTreeSet<usize>,
    current: Option<usize>,
}

fn ind(id: &str) -> Res<String> {
    if id.len() != 2 || !id.bytes().all(|b| b.is_ascii_digit()) || id == "00" {
        return Err(format!("invalid screen indicator {id}"));
    }
    Ok(format!("*IN{id}"))
}

fn key_number(key: &str) -> Res<u8> {
    key.strip_prefix('F')
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse().ok())
        .filter(|n| (1..=24).contains(n))
        .ok_or_else(|| format!("invalid function key {key}"))
}

impl Terminal {
    pub(super) fn owner(&self, fmt: &str) -> Option<&str> {
        self.owners.get(fmt).map(String::as_str)
    }
    pub(super) fn contains(&self, fmt: &str) -> bool {
        self.owners.contains_key(fmt)
    }
    pub(super) fn list(&self, fmt: &str) -> bool {
        self.lists.contains_key(fmt)
    }
    pub(super) fn finish(&self, f: &Fixture) -> Res<()> {
        for (file, station) in &f.workstations {
            let idx = self.next.get(file).copied().unwrap_or_default();
            if idx != station.events.len() {
                return Err(format!(
                    "unused workstation input {file} at event {}",
                    idx + 1
                ));
            }
        }
        Ok(())
    }
}

impl<'a> Machine<'a> {
    pub(super) fn device(&mut self, file: &str, expr: &Expr, acquire: bool) -> Res<()> {
        if !self.terminal.next.contains_key(file) {
            return Err("device requires an open workstation".into());
        }
        let Value::Text(name) = self.eval(expr)? else {
            return Err("expected device name".into());
        };
        let name = name.trim_end();
        if !(1..=10).contains(&name.len()) || !name.is_ascii() {
            return Err("invalid device name".into());
        }
        self.permit(if acquire { "ACQ" } else { "REL" }, file)?;
        self.charge(96 + name.len() + file.len())?;
        let pair = (file.to_owned(), name.to_owned());
        if acquire {
            if self.panel(file).multiple == Some(false)
                && self.terminal.devices.iter().any(|(k, _)| k == file)
            {
                return Err("MAXDEV(*ONLY) exceeded".into());
            }
            if !self.terminal.devices.insert(pair) {
                return Err("device already acquired".into());
            }
        } else if !self.terminal.devices.remove(&pair) {
            return Err("device not acquired".into());
        }
        if !acquire {
            self.terminal.snapshots.remove(&(file.into(), name.into()));
            if self.terminal.active.get(file).is_some_and(|n| n == name) {
                self.terminal.active.remove(file);
            }
        }
        self.report.effects.push(Effect::Device {
            file: file.into(),
            name: name.into(),
            acquire,
        });
        Ok(())
    }
    pub(super) fn open_station(&mut self, file: &str, lists: &[(String, String)]) -> Res<()> {
        let ws = self
            .fixture
            .workstations
            .get(file)
            .ok_or_else(|| format!("missing workstation {file}"))?;
        if ws.formats.is_empty()
            || self.terminal.next.insert(file.into(), 0).is_some()
            || self.db.formats.contains_key(file)
        {
            return Err(format!("empty or duplicate workstation {file}"));
        }
        for (k, t) in &ws.types {
            if let Some((existing, _)) = self.vars.get(k) {
                if !existing.same_value_type(t) {
                    return Err(format!("incompatible display field {k}"));
                }
            } else {
                self.declare(k.clone(), t, t.init())?;
                self.terminal.declared.insert(k.clone());
            }
        }
        let opts = self.panel(file);
        if let Some(k) = opts.device {
            self.declare(k, &Kind::Char(10), Kind::Char(10).init())?
        }
        if let Some(k) = opts.line {
            self.declare(k, &Kind::Decimal(2, 0), Kind::Decimal(2, 0).init())?
        }
        let mut limits = Map::new();
        let mut indicators = BTreeSet::new();
        for (fmt, def) in &ws.formats {
            self.tick()?;
            self.charge(fmt.len() + file.len() + 64)?;
            if self
                .terminal
                .owners
                .insert(fmt.clone(), file.into())
                .is_some()
                || self.db.formats.values().any(|d| d.name == *fmt)
            {
                return Err(format!("ambiguous display format {fmt}"));
            }
            if def.fields.len() > 256
                || def.input_only.len() > 256
                || def.input_only.iter().any(|k| !def.input.contains(k))
                || def.attention.len() > 24
                || def.attention.iter().any(|k| !def.keys.contains_key(k))
                || ((def.page.is_some() || def.limit.is_some()) && def.subfile.is_none())
                || def.input.len() > 256
                || def.keys.len() > 24
                || def.fields.iter().collect::<BTreeSet<_>>().len() != def.fields.len()
                || def.input.iter().any(|k| !def.fields.contains(k))
                || def.input.iter().collect::<BTreeSet<_>>().len() != def.input.len()
            {
                return Err(format!("invalid screen fields {fmt}"));
            }
            for (k, v) in &def.keys {
                key_number(k)?;
                indicators.insert(ind(v)?);
            }
            if let Some(id) = &def.next_changed {
                ind(id)?;
                if !lists.iter().any(|(name, _)| name == fmt) {
                    return Err("SFLNXTCHG requires a subfile".into());
                }
            }
            if let Some(id) = &def.clear {
                ind(id)?;
                if def.subfile.is_none() {
                    return Err("clear requires a control format".into());
                }
            }
            if let Some(sf) = &def.subfile {
                let limit = def.limit.unwrap_or(9999);
                if !(1..=9999).contains(&limit)
                    || def.page.is_some_and(|p| p == 0 || p > limit)
                    || limits.insert(sf.clone(), limit).is_some()
                {
                    return Err(format!("invalid subfile control {sf}"));
                }
            }
            if let Some(sf) = &def.subfile
                && !lists.iter().any(|(k, _)| k == sf)
            {
                return Err(format!("unbound subfile {sf}"));
            }
        }
        self.terminal.keys.insert(file.into(), indicators);
        for (fmt, rrn) in lists {
            let def = ws
                .formats
                .get(fmt)
                .ok_or_else(|| format!("missing subfile {fmt}"))?;
            if def.subfile.is_some()
                || !def.input_only.is_empty()
                || !def.keys.is_empty()
                || def.fields.contains(rrn)
                || self
                    .terminal
                    .lists
                    .insert(
                        fmt.clone(),
                        Subfile {
                            limit: limits.get(fmt).copied().unwrap_or(9999),
                            rrn: rrn.clone(),
                            ..Default::default()
                        },
                    )
                    .is_some()
            {
                return Err(format!("invalid subfile {fmt}"));
            }
        }
        Ok(())
    }

    fn screen_spec(&self, fmt: &str) -> Res<(&'a str, &'a ScreenFormat)> {
        let owner = self
            .terminal
            .owners
            .get(fmt)
            .ok_or_else(|| format!("unknown display format {fmt}"))?;
        let (name, ws) = self.fixture.workstations.get_key_value(owner).unwrap();
        Ok((name, &ws.formats[fmt]))
    }

    fn screen_row(&mut self, def: &ScreenFormat) -> Res<Row> {
        let mut row = Row::new();
        for k in &def.fields {
            if def.input_only.contains(k) {
                continue;
            }
            let value = self.formatted(k)?;
            self.charge(64 + k.len() + value.len())?;
            row.insert(k.clone(), value);
        }
        Ok(row)
    }

    fn edits(&mut self, def: &ScreenFormat, row: &Row) -> Res<Vec<(String, Value)>> {
        let mut edits = vec![];
        for (k, s) in row {
            self.tick()?;
            if !def.input.contains(k) {
                return Err(format!("protected or unknown input {k}"));
            }
            self.charge(64 + k.len() + s.len())?;
            edits.push((k.clone(), self.convert(k, s)?));
        }
        Ok(edits)
    }

    pub(super) fn next_device(&mut self, file: &str, name: &str) -> Res<()> {
        if !self.terminal.next.contains_key(file)
            || self.panel(file).multiple != Some(true)
            || !self.terminal.devices.contains(&(file.into(), name.into()))
        {
            return Err("NEXT requires acquired device on multiple-device file".into());
        }
        self.permit("NEXT", file)?;
        self.terminal.requested.insert(file.into(), name.into());
        Ok(())
    }
    pub(super) fn read_panel(&mut self, file: &str) -> Res<()> {
        self.permit("READ", file)?;
        let station = &self.fixture.workstations[file];
        let index = *self.terminal.next.get(file).ok_or("unopened workstation")?;
        let Some(event) = station.events.get(index) else {
            self.terminal.requested.remove(file);
            self.eof.insert(file.into(), true);
            self.eof.insert(String::new(), true);
            return Ok(());
        };
        if let Some(expected) = self.terminal.requested.remove(file)
            && Some(&expected) != event.device.as_ref()
        {
            return Err("unexpected NEXT input device".into());
        }
        if self.terminal.owner(&event.format) != Some(file) || self.terminal.list(&event.format) {
            return Err("expected ordinary format".into());
        }
        self.permit("READ", &event.format)?;
        self.eof.insert(file.into(), false);
        self.eof.insert(String::new(), false);
        self.receive(&event.format)
    }
    pub(super) fn display_format(&mut self, fmt: &str, exchange: bool) -> Res<()> {
        let (file, def) = self.screen_spec(fmt)?;
        let op = if exchange { "EXFMT" } else { "WRITE" };
        self.permit(op, fmt)?;
        self.permit(op, file)?;
        self.charge(fmt.len() + 64)?;
        if self.terminal.list(fmt) {
            if exchange {
                return Err("EXFMT requires a control or ordinary format".into());
            }
            return self.store_subfile(fmt, false);
        }
        let opts = self.panel(file);
        if let Some(k) = &opts.line {
            let line = self
                .formatted(k)?
                .parse::<usize>()
                .map_err(|_| "invalid SLN")?;
            if !(1..=99).contains(&line) {
                return Err("invalid SLN".into());
            }
            self.report.effects.push(Effect::StartLine {
                format: fmt.into(),
                line,
            });
        }
        if let Some(width) = opts.width {
            let mut total = 0;
            for field in &def.fields {
                total += self
                    .field(field)?
                    .0
                    .storage_width()
                    .ok_or("invalid panel field")?
            }
            if total != width {
                return Err("display buffer width mismatch".into());
            }
        }
        let row = self.screen_row(def)?;
        if let Some(id) = &def.clear
            && self.panel_flag(file, id)?
        {
            let sf = def.subfile.as_ref().unwrap();
            let list = self.terminal.lists.get_mut(sf).unwrap();
            list.rows.clear();
            list.dirty.clear();
            list.deferred.clear();
            list.current = None;
            self.report.effects.push(Effect::ClearSubfile(sf.clone()));
        } else if let Some(sf) = &def.subfile {
            let list = self.terminal.lists.get_mut(sf).unwrap();
            list.dirty.append(&mut list.deferred);
        }
        self.report.effects.push(Effect::Write {
            file: fmt.into(),
            row,
        });
        if !exchange {
            return Ok(());
        }
        self.terminal.requested.remove(file);
        self.receive(fmt)
    }
    fn receive(&mut self, fmt: &str) -> Res<()> {
        let (file, def) = self.screen_spec(fmt)?;
        let opts = self.panel(file);
        let index = self.terminal.next[file];
        let event = self.fixture.workstations[file]
            .events
            .get(index)
            .ok_or_else(|| format!("missing input {fmt} at event {}", index + 1))?;
        if event.format != fmt {
            return Err(format!("expected input for {fmt}, got {}", event.format));
        }
        let response = if event.key == "ENTER" {
            None
        } else {
            Some(ind(def
                .keys
                .get(&event.key)
                .ok_or_else(|| format!("unmapped key {}", event.key))?)?)
        };
        if def.attention.contains(&event.key)
            && (!event.fields.is_empty() || !event.changes.is_empty())
        {
            return Err("attention key cannot submit data".into());
        }
        let fields = self.edits(def, &event.fields)?;
        let mut changes = vec![];
        for (&rrn, patch) in &event.changes {
            self.tick()?;
            let sf = def.subfile.as_ref().ok_or("changes require a subfile")?;
            let subdef = &self.fixture.workstations[file].formats[sf];
            if patch.is_empty() || !self.terminal.lists[sf].rows.contains_key(&rrn) {
                return Err(format!("invalid changed record {rrn}"));
            }
            let edits = self.edits(subdef, patch)?;
            let mut values = Map::new();
            for (k, v) in edits {
                let text = v.render();
                self.charge(k.len() + text.len())?;
                values.insert(k, v);
            }
            changes.push((rrn, values));
        }
        self.switch_panel(file, &opts, event.device.as_deref())?;
        if let Some(change) = &event.concurrent {
            self.concurrent_change(change)?;
        }
        for (k, v) in fields {
            self.assign(&k, v)?
        }
        if !opts.manual {
            if let Some(ds) = &opts.indicators {
                let mut raw = self.field(ds)?.1.bytes()?;
                if raw.len() != 99 || !self.views.owner.contains_key(ds) {
                    return Err("INDDS requires a 99-byte positional structure".into());
                }
                for k in &self.terminal.keys[file] {
                    let i = k[3..].parse::<usize>().map_err(|_| "invalid indicator")?;
                    raw[i - 1] = if response.as_ref() == Some(k) {
                        b'1'
                    } else {
                        b'0'
                    }
                }
                self.assign(ds, Value::image(raw))?
            } else {
                for k in self.terminal.keys[file].clone() {
                    self.assign(&k, Value::Flag(response.as_ref() == Some(&k)))?;
                }
            }
            const KEYS: &[u8] = b"ABCDEFGHIJKLMNPQRSTUVWXY";
            let pressed = if event.key == "ENTER" {
                None
            } else {
                Some(key_number(&event.key)? as usize - 1)
            };
            for (i, ch) in KEYS.iter().enumerate() {
                let k = format!("*INK{}", *ch as char);
                if pressed == Some(i) || self.vars.contains_key(&k) {
                    self.assign(&k, Value::Flag(pressed == Some(i)))?
                }
            }
        }
        if let Some(sf) = &def.subfile {
            let list = self.terminal.lists.get_mut(sf).unwrap();
            list.current = None;
            for (rrn, values) in changes {
                list.rows.get_mut(&rrn).unwrap().extend(values);
                list.dirty.insert(rrn);
            }
        }
        *self.terminal.next.get_mut(file).unwrap() += 1;
        self.report.effects.push(Effect::Input {
            format: fmt.into(),
            key: event.key.clone(),
            fields: event.fields.clone(),
            changes: event.changes.clone(),
        });
        Ok(())
    }

    pub(super) fn store_subfile(&mut self, fmt: &str, update: bool) -> Res<()> {
        let (file, def) = self.screen_spec(fmt)?;
        let list = &self.terminal.lists[fmt];
        let rrn = if update {
            self.permit("UPDATE", fmt)?;
            self.permit("UPDATE", file)?;
            list.current.ok_or("no current subfile record")?
        } else {
            if !matches!(
                self.field(&list.rrn)?.0,
                Kind::Unsigned(_)
                    | Kind::Int5
                    | Kind::Int3
                    | Kind::BinaryDecimal(..)
                    | Kind::Float(_)
                    | Kind::Int20
                    | Kind::Int
                    | Kind::Decimal(_, 0)
                    | Kind::Packed(_, 0)
            ) {
                return Err("expected integer RRN field".into());
            }
            let n = self
                .formatted(&list.rrn)?
                .parse::<usize>()
                .map_err(|_| "invalid subfile RRN")?;
            if !(1..=list.limit).contains(&n) || list.rows.contains_key(&n) {
                return Err(format!("invalid or duplicate RRN {n}"));
            }
            n
        };
        self.charge(fmt.len() + 64)?;
        let row = self.screen_row(def)?;
        let requeue = if let Some(id) = &def.next_changed {
            self.panel_flag(file, id)?
        } else {
            false
        };
        let mut stored = Map::new();
        for key in row.keys() {
            stored.insert(key.clone(), self.field(key)?.1.clone());
        }
        let list = self.terminal.lists.get_mut(fmt).unwrap();
        list.rows.insert(rrn, stored);
        list.current = None;
        list.dirty.remove(&rrn);
        if requeue {
            list.deferred.insert(rrn);
        } else {
            list.deferred.remove(&rrn);
        }
        self.report.effects.push(Effect::Subfile {
            format: fmt.into(),
            rrn,
            update,
            row,
        });
        Ok(())
    }

    pub(super) fn fetch_subfile(&mut self, fmt: &str, number: Option<usize>) -> Res<()> {
        let (file, _) = self.screen_spec(fmt)?;
        self.terminal.requested.remove(file);
        let op = if number.is_some() { "CHAIN" } else { "READC" };
        self.permit(op, fmt)?;
        self.permit(op, file)?;
        self.io_error = false;
        let list = self.terminal.lists.get_mut(fmt).ok_or("expected subfile")?;
        let rrn = match number {
            Some(i) => list.rows.contains_key(&i).then_some(i),
            None => list.dirty.pop_first(),
        };
        list.current = rrn;
        let field = list.rrn.clone();
        if let Some(i) = rrn {
            let row = list.rows[&i].clone();
            if !matches!(
                self.field(&field)?.0,
                Kind::Unsigned(_)
                    | Kind::Int5
                    | Kind::Int3
                    | Kind::BinaryDecimal(..)
                    | Kind::Float(_)
                    | Kind::Int20
                    | Kind::Int
                    | Kind::Decimal(_, 0)
                    | Kind::Packed(_, 0)
            ) {
                return Err("expected integer RRN field".into());
            }
            self.assign(&field, decimal(&i.to_string())?)?;
            for (key, value) in row {
                self.assign(&key, value)?;
            }
        }
        for k in [fmt, file, ""] {
            if number.is_some() {
                self.found.insert(k.into(), rrn.is_some());
            } else {
                self.eof.insert(k.into(), rrn.is_none());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Panel {
    pub device: Option<String>,
    pub saved: Option<String>,
    pub indicators: Option<String>,
    pub count: usize,
    pub multiple: Option<bool>,
    pub line: Option<String>,
    pub manual: bool,
    pub width: Option<usize>,
}
#[derive(Clone)]
struct Snapshot {
    flags: Vec<bool>,
    image: Option<Value>,
}
impl Machine<'_> {
    fn panel_flag(&self, file: &str, id: &str) -> Res<bool> {
        let key = ind(id)?;
        if let Some(ds) = self.panel(file).indicators {
            let raw = self.field(&ds)?.1.bytes()?;
            if raw.len() != 99 {
                return Err("invalid INDDS length".into());
            }
            return Ok(raw[id.parse::<usize>().map_err(|_| "invalid indicator")? - 1] == b'1');
        }
        Ok(matches!(self.field(&key)?.1, Value::Flag(true)))
    }
    fn panel(&self, file: &str) -> Panel {
        self.program.modules[0]
            .panels
            .get(file)
            .cloned()
            .unwrap_or_default()
    }
    fn switch_panel(&mut self, file: &str, opts: &Panel, event: Option<&str>) -> Res<()> {
        if opts.multiple != Some(true) {
            if event.is_some() {
                return Err("device event requires MAXDEV(*FILE)".into());
            }
            return Ok(());
        }
        let target = if let Some(k) = &opts.device {
            self.formatted(k)?.trim_end().to_string()
        } else {
            String::new()
        };
        let next = event.unwrap_or(&target);
        for name in [next, target.as_str()] {
            if !name.is_empty() && !self.terminal.devices.contains(&(file.into(), name.into())) {
                return Err("device not acquired".into());
            }
        }
        let previous = self.terminal.active.get(file).cloned().unwrap_or_default();
        if previous != next && (opts.count != 0 || opts.saved.is_some()) {
            let mut flags = Vec::new();
            for n in 1..=opts.count {
                flags.push(matches!(
                    self.field(&format!("*IN{n:02}"))?.1,
                    Value::Flag(true)
                ))
            }
            let image = if let Some(ds) = &opts.saved {
                if !self.views.owner.contains_key(ds) {
                    return Err("SAVEDS requires positional structure".into());
                }
                let value = self.field(ds)?.1.clone();
                self.charge(value.bytes()?.len())?;
                Some(value)
            } else {
                None
            };
            self.charge(128 + file.len() + opts.count)?;
            let snap = Snapshot { flags, image };
            self.terminal
                .initial
                .entry(file.into())
                .or_insert_with(|| snap.clone());
            self.terminal
                .snapshots
                .insert((file.into(), previous), snap);
            let restored = self
                .terminal
                .snapshots
                .get(&(file.into(), next.into()))
                .cloned()
                .unwrap_or_else(|| self.terminal.initial[file].clone());
            for (i, on) in restored.flags.iter().enumerate() {
                self.assign(&format!("*IN{:02}", i + 1), Value::Flag(*on))?
            }
            if let (Some(k), Some(v)) = (&opts.saved, restored.image) {
                self.assign(k, v)?
            }
        }
        self.terminal.active.insert(file.into(), next.into());
        if let Some(k) = &opts.device {
            self.assign(k, Value::Text(next.into()))?
        }
        Ok(())
    }
}
