//! Per-unit contracts retained when multiple modules are assembled.
use super::*;
use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Default)]
pub struct ModuleInfo {
    pub(crate) field_names: Map<(String, usize), dds::Names>,
    pub(crate) collation: Map<u8, u8>,
    pub(crate) normal: BTreeSet<String>,
    pub(crate) noopt: BTreeSet<String>,
    pub(crate) psds: Option<String>,
    pub(crate) calls: overload::Calls,
    pub(crate) rawfiles: Map<String, rawfile::Device>,
    pub(crate) lists: Map<String, Vec<String>>,
    pub(crate) panels: Map<String, screen::Panel>,
    pub(crate) arrays: array_io::Arrays,
    pub(crate) attributes: Map<String, Vec<String>>,
    pub(crate) exempt: BTreeSet<String>,
    pub(crate) selected: Map<String, bool>,
    pub(crate) serialized: Map<String, Mutex<()>>,
    gate: Option<Mutex<()>>,
    interfaces: BTreeSet<String>,
    pub(crate) warnings: Vec<String>,
}
impl ModuleInfo {
    pub fn attributes(&self) -> &Map<String, Vec<String>> {
        &self.attributes
    }
    pub fn interfaces(&self) -> &BTreeSet<String> {
        &self.interfaces
    }
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
    pub(crate) fn first(&self, k: &str) -> Option<&str> {
        self.attributes.get(k)?.first().map(String::as_str)
    }
    pub fn allocation_model(&self) -> &str {
        match self.first("ALLOC") {
            Some("*STGMDL") | None => self.first("STGMDL").unwrap_or("*INHERIT"),
            Some(v) => v,
        }
    }
    pub(super) fn finish(&mut self, p: &Program) -> Res<()> {
        if self
            .attributes
            .get("FIXNBR")
            .is_some_and(|v| v.iter().any(|s| s == "*INPUTPACKED"))
        {
            return Err("FIXNBR(*INPUTPACKED) requires physical input specifications".into());
        }
        if self.collation.is_empty() == (self.first("ALTSEQ") == Some("*SRC")) {
            return Err("ALTSEQ(*SRC) requires matching **ALTSEQ data".into());
        }
        if self.first("ALTSEQ") == Some("*EXT") {
            match (self.first("SRTSEQ"), self.first("LANGID")) {
                (Some("*LANGIDSHR"), Some("ENU")) => {
                    for c in b'a'..=b'z' {
                        self.collation.insert(c, c.to_ascii_uppercase());
                    }
                }
                (Some("*HEX"), None) => (),
                _ => return Err("unsupported external collation".into()),
            }
        } else if self.first("LANGID").is_some() || self.first("SRTSEQ").is_some() {
            return Err("sort options require ALTSEQ(*EXT)".into());
        }
        if self.first("PRFDTA") == Some("*COL") && self.first("OPTIMIZE") != Some("*FULL") {
            return Err("PRFDTA(*COL) requires OPTIMIZE(*FULL)".into());
        }
        if !self.serialized.is_empty() && self.first("THREAD") != Some("*CONCURRENT") {
            return Err("SERIALIZE requires THREAD(*CONCURRENT)".into());
        }
        if self.first("THREAD") == Some("*SERIALIZE") {
            self.gate = Some(Mutex::new(()))
        }
        if self
            .attributes
            .get("CVTOPT")
            .is_some_and(|v| v.len() != 1 || !matches!(v[0].as_str(), "*DATETIME" | "*NODATETIME"))
            || self.attributes.get("OPENOPT").is_some_and(|v| {
                v.len() != 1 || !matches!(v[0].as_str(), "*CVTDATA" | "*NOCVTDATA")
            })
        {
            return Err("unsupported file conversion mode".into());
        }
        if self.first("CCSIDCVT") == Some("*LIST") {
            for (name, dev) in &self.rawfiles {
                if dev.cvt != Some(false) {
                    self.warnings
                        .push(format!("{name}: possible CCSID37 to local conversion"))
                }
            }
        }
        for name in self.lists.keys() {
            if !self
                .rawfiles
                .values()
                .any(|f| f.list.as_ref() == Some(name))
            {
                return Err("unbound SPECIAL PLIST".into());
            }
        }
        if self.first("DFTACTGRP") == Some("*YES") && self.first("ACTGRP").is_some() {
            return Err("ACTGRP requires DFTACTGRP(*NO)".into());
        }
        self.calls.validate(p)?;
        let mut visible = p.exports.clone();
        let mut prototypes = BTreeSet::new();
        for stmt in &p.body {
            match &stmt.op {
                Op::Entry(Some(k)) => {
                    visible.insert(k.clone());
                }
                Op::Prototype(_, _, ptr, _) => {
                    if let Some(name) = ptr.strip_prefix("SYM:") {
                        prototypes.insert(name);
                    }
                }
                _ => (),
            }
        }
        let include = self.selected.values().any(|v| *v);
        if include && self.selected.values().any(|v| !*v) {
            return Err("conflicting procedure PGMINFO settings".into());
        }
        for k in self.selected.keys().chain(&self.exempt) {
            if !visible.contains(k) {
                return Err(format!("expected exported procedure or MAIN: {k}"));
            }
        }
        for k in visible {
            if !prototypes.contains(k.as_str()) && !self.exempt.contains(&k) {
                match self.first("REQPREXP") {
                    Some("*REQUIRE") => return Err(format!("required prototype missing for {k}")),
                    Some("*WARN") => {
                        if self
                            .first("GENLVL")
                            .is_some_and(|n| n.parse::<u8>().unwrap_or(20) < 10)
                        {
                            return Err(format!("missing prototype for {k} exceeds GENLVL"));
                        }
                        self.warnings
                            .push(format!("severity 10: missing prototype for {k}"));
                    }
                    _ => (),
                }
            }
            if self.first("PGMINFO").is_some_and(|v| v != "*NO")
                && self.selected.get(&k).copied().unwrap_or(!include)
            {
                self.interfaces.insert(k);
            }
        }
        Ok(())
    }
}
impl Program {
    /// Entry unit first, then service units in link order.
    pub fn modules(&self) -> &[ModuleInfo] {
        &self.modules
    }
    pub(super) fn root_lock(&self) -> Option<MutexGuard<'_, ()>> {
        self.modules
            .first()?
            .gate
            .as_ref()
            .map(|g| g.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(super) fn procedure_lock(
        &self,
        name: &str,
        stack: &[Frame],
    ) -> Res<Option<MutexGuard<'_, ()>>> {
        let owner = self.owners.get(name).copied().unwrap_or(0);
        let Some(module) = self.modules.get(owner) else {
            return Ok(None);
        };
        let key = name.split_once(':').map_or(name, |(_, id)| id);
        let lock = if let Some(g) = &module.gate {
            if owner == 0 || stack.iter().any(|f| f.unit == owner) {
                return Ok(None);
            }
            g
        } else if let Some(g) = module.serialized.get(key) {
            if stack.iter().any(|f| f.procedure == name) {
                return Ok(None);
            }
            g
        } else {
            return Ok(None);
        };
        // A nested wait could deadlock with another execution acquiring two gates in reverse order.
        if self.modules[0].gate.is_some()
            || stack.iter().any(|f| {
                self.modules.get(f.unit).is_some_and(|m| {
                    m.gate.is_some()
                        || m.serialized.contains_key(
                            f.procedure
                                .split_once(':')
                                .map_or(f.procedure.as_str(), |(_, id)| id),
                        )
                })
            })
        {
            return lock
                .try_lock()
                .map(Some)
                .map_err(|_| "nested serialization conflict".into());
        }
        Ok(Some(lock.lock().unwrap_or_else(|e| e.into_inner())))
    }
}

#[derive(Default)]
pub(super) struct Profile {
    pub steps: usize,
    pub procedures: usize,
    pub external: usize,
}
impl Machine<'_> {
    pub(super) fn profile_external(&mut self) {
        let unit = self.frames.last().map_or(0, |f| f.unit);
        if self.program.modules[unit].first("ENBPFRCOL") == Some("*FULL") {
            self.profile.external += 1
        }
    }
}
impl Machine<'_> {
    pub(super) fn message_target(&mut self, target: &Expr, offset: Option<&Expr>) -> Res<String> {
        let name = match target {
            Expr::Fill(k) if k == "*EXT" => return Ok(k.clone()),
            Expr::Fill(_) => None,
            _ => {
                let Value::Text(name) = self.eval(target)? else {
                    return Err("expected character message target".into());
                };
                Some(name.trim_end().to_ascii_uppercase())
            }
        };
        let distance = if let Some(expr) = offset {
            let n = self.eval(expr)?;
            if !matches!(n, Value::Small(_) | Value::Num(_)) {
                return Err("expected numeric target offset".into());
            }
            n.render()
                .parse::<usize>()
                .map_err(|_| "invalid target offset")?
        } else {
            0
        };
        let mut stack = vec!["*PEP"];
        if self.program.cycle {
            stack.push(self.program.modules[0].first("DFTNAME").unwrap_or("*MAIN"))
        }
        for frame in &self.frames {
            if frame.locals.is_some() {
                stack.push(
                    frame
                        .procedure
                        .split_once(':')
                        .map_or(frame.procedure.as_str(), |(_, n)| n),
                )
            }
        }
        let index = match target {
            Expr::Fill(k) if k == "*CALLER" => stack.len().checked_sub(2),
            Expr::Fill(k) if k == "*SELF" => stack.len().checked_sub(1),
            Expr::Fill(_) => Some(0),
            _ => stack.iter().rposition(|k| Some(*k) == name.as_deref()),
        };
        index
            .and_then(|i| i.checked_sub(distance))
            .map(|i| stack[i].to_owned())
            .ok_or_else(|| "message target outside local call stack".into())
    }
}

impl ModuleInfo {
    pub(super) fn collation_cards<'a>(&mut self, src: &'a str) -> Res<&'a str> {
        let mut offset = 0;
        for raw in src.split_inclusive('\n') {
            if raw.trim_end().eq_ignore_ascii_case("**ALTSEQ") {
                for card in src[offset + raw.len()..].lines() {
                    let card = card.trim_end();
                    if !card.is_ascii()
                        || card.len() < 14
                        || !card[..10].eq_ignore_ascii_case("ALTSEQ    ")
                        || !(card.len() - 10).is_multiple_of(4)
                    {
                        return Err("invalid ALTSEQ card".into());
                    }
                    let byte = |i: usize| {
                        u8::from_str_radix(&card[i..i + 2], 16).map_err(|_| "invalid ALTSEQ weight")
                    };
                    for i in (10..card.len()).step_by(4) {
                        if self.collation.insert(byte(i)?, byte(i + 2)?).is_some() {
                            return Err("duplicate ALTSEQ weight".into());
                        }
                    }
                }
                if self.collation.is_empty() {
                    return Err("empty ALTSEQ".into());
                }
                return Ok(&src[..offset]);
            }
            offset += raw.len();
        }
        Ok(src)
    }
}
impl Machine<'_> {
    pub(super) fn current_module(&self) -> &ModuleInfo {
        &self.program.modules[self.frames.last().map_or(0, |f| f.unit)]
    }
    pub(super) fn module_binary(
        &self,
        op: &str,
        l: &Expr,
        r: &Expr,
        a: Value,
        b: Value,
    ) -> Res<Value> {
        let m = self.current_module();
        if op == "/" && m.first("FLTDIV") == Some("*YES") {
            let float = |x| Kind::Float(8).cast(x);
            return float(binary("/", float(a)?, float(b)?)?);
        }
        if !m.collation.is_empty()
            && matches!(op, "=" | "<>" | "<" | ">" | "<=" | ">=")
            && matches!((&a, &b), (Value::Text(_), Value::Text(_)))
            && ![l, r]
                .iter()
                .any(|x| matches!(x,Expr::Var(k) if m.normal.contains(k)))
        {
            let width = a.bytes()?.len().max(b.bytes()?.len());
            let weights = |value: Value| -> Res<Value> {
                let mut data = value.bytes()?;
                data.resize(width, b' ');
                for c in &mut data {
                    *c = m.collation.get(c).copied().unwrap_or(*c)
                }
                Ok(Value::Bytes(data))
            };
            return binary(op, weights(a)?, weights(b)?);
        }
        binary(op, a, b)
    }
    pub(super) fn fixed_result(&self, k: &str, v: Value) -> Res<Value> {
        let t = &self.field(k)?.0;
        if self.current_module().first("TRUNCNBR") == Some("*YES")
            && let Kind::Packed(p, s) | Kind::Decimal(p, s) = t
        {
            let Value::Num(n) = v.promote() else {
                return Err("expected numeric calculation".into());
            };
            let units = (n * pow(*s)).to_integer() % pow(*p);
            return t.cast(Value::Num(Number::new(units, pow(*s))));
        }
        t.cast(v)
    }
    pub(super) fn repair_zoned(&self) -> bool {
        self.current_module()
            .attributes
            .get("FIXNBR")
            .is_some_and(|v| v.iter().any(|s| s == "*ZONED"))
    }
    pub(super) fn decode_local(&self, t: &Kind, key: &str, raw: &[u8]) -> Res<Value> {
        if matches!(t, Kind::Decimal(..)) && self.repair_zoned() {
            let mut data = raw.to_vec();
            for (i, c) in data.iter_mut().enumerate() {
                if !(c.is_ascii_digit() || i + 1 == raw.len() && b"}JKLMNOPQR".contains(c)) {
                    *c = b'0'
                }
            }
            return layout::decode(t, key, &data);
        }
        layout::decode(t, key, raw)
    }
}

impl Machine<'_> {
    pub(super) fn date_number(&self, y: u32, m: u32, d: u32, short: bool) -> u32 {
        let year = if short { y % 100 } else { y };
        let base = if short { 100 } else { 10000 };
        match self.current_module().first("DATEDIT") {
            Some("*YMD") => year * 10000 + m * 100 + d,
            Some("*DMY") => (d * 100 + m) * base + year,
            _ => (m * 100 + d) * base + year,
        }
    }
    pub(super) fn init_status(&mut self, fields: &[(String, Kind, usize)]) -> Res<()> {
        for (k, t, pos) in fields {
            let value = match (pos, t) {
                (1, Kind::Char(10)) => Value::Text(
                    self.fixture
                        .context
                        .get("PGM")
                        .map(String::as_str)
                        .or_else(|| self.current_module().first("DFTNAME"))
                        .ok_or("missing PSDS program name")?
                        .into(),
                ),
                (11 | 16, Kind::Decimal(5, 0)) => t.init(),
                (244 | 254, Kind::Char(10)) | (264, Kind::Decimal(6, 0)) => {
                    let job = self.fixture.context.get("JOB").ok_or("missing PSDS job")?;
                    let parts: Vec<_> = job.split('/').collect();
                    let [id, user, name] = parts.as_slice() else {
                        return Err("invalid PSDS job".into());
                    };
                    if !job.is_ascii()
                        || name.len() > 10
                        || user.len() > 10
                        || id.len() != 6
                        || !id.bytes().all(|x| x.is_ascii_digit())
                    {
                        return Err("invalid PSDS job".into());
                    }
                    match pos {
                        244 => Value::Text(name.to_string()),
                        254 => Value::Text(user.to_string()),
                        _ => decimal(id)?,
                    }
                }
                (270, Kind::Decimal(6, 0)) => {
                    let (y, m, d) =
                        functions::components(self.fixture.date.as_deref().ok_or("missing date")?)?;
                    decimal(&self.date_number(y, m, d, true).to_string())?
                }
                _ => return Err(format!("unsupported PSDS subfield {k} at {pos}")),
            };
            self.assign(k, value)?
        }
        Ok(())
    }
}

impl Program {
    /// Replace an assembled local program, respecting the original update policy.
    pub fn update_local(&mut self, replacement: Self) -> Result<(), String> {
        if self
            .modules
            .iter()
            .any(|m| m.first("ALWUPD") == Some("*NO"))
        {
            return Err("local update disabled by ALWUPD".into());
        }
        *self = replacement;
        Ok(())
    }
    pub(super) fn public_access(&self, f: &Fixture) -> Res<()> {
        if f.context.get("AUTHORITY").is_none_or(|v| v != "*PUBLIC") {
            return Ok(());
        }
        let authority = match self.modules[0].first("AUT") {
            None | Some("*LIBRCRTAUT") => f
                .context
                .get("CRTAUT")
                .map(String::as_str)
                .ok_or("missing CRTAUT")?,
            Some(v) => v,
        };
        match authority {
            "*USE" | "*CHANGE" | "*ALL" => Ok(()),
            "*EXCLUDE" => Err("public execution excluded".into()),
            list if f
                .context
                .get(&format!("AUTL:{list}"))
                .is_some_and(|v| matches!(v.as_str(), "*USE" | "*CHANGE" | "*ALL")) =>
            {
                Ok(())
            }
            _ => Err("public execution requires authorization list grant".into()),
        }
    }
    /// Statement line numbers with nesting markers for a compact local listing.
    pub fn statement_listing(&self) -> Vec<String> {
        use Op::*;
        let marker = self.modules[0]
            .first("INDENT")
            .filter(|v| *v != "*NONE")
            .unwrap_or("");
        let mut level = 0usize;
        self.body
            .iter()
            .map(|s| {
                if matches!(s.op, EndIf | Else(_) | EndDo(_) | EndFor(_) | End(_)) {
                    level = level.saturating_sub(1)
                }
                let line = format!("{}{}", marker.repeat(level.min(128)), s.line);
                if matches!(
                    s.op,
                    Begin(..) | If(..) | Else(_) | While(..) | Until(..) | For(..) | ForEach(..)
                ) {
                    level += 1
                }
                line
            })
            .collect()
    }
}
impl ModuleInfo {
    pub(super) fn bound_call(&self, name: &str, fixture: &Fixture) -> Option<String> {
        if fixture.calls.contains_key(name) {
            return Some(name.to_owned());
        }
        self.attributes
            .get("BNDDIR")?
            .iter()
            .map(|dir| format!("{dir}/{name}"))
            .find(|key| fixture.calls.contains_key(key))
    }
}
