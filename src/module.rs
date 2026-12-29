//! Per-unit contracts retained when multiple modules are assembled.
use super::*;
use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Default)]
pub struct ModuleInfo {
    pub(crate) arrays: array_io::Arrays,
    pub(crate) attributes: Map<String, Vec<String>>,
    pub(crate) exempt: BTreeSet<String>,
    pub(crate) selected: Map<String, bool>,
    pub(crate) serialized: Map<String, Mutex<()>>,
    gate: Option<Mutex<()>>,
    interfaces: BTreeSet<String>,
    warnings: Vec<String>,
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
        if self.first("PRFDTA") == Some("*COL") && self.first("OPTIMIZE") != Some("*FULL") {
            return Err("PRFDTA(*COL) requires OPTIMIZE(*FULL)".into());
        }
        if !self.serialized.is_empty() && self.first("THREAD") != Some("*CONCURRENT") {
            return Err("SERIALIZE requires THREAD(*CONCURRENT)".into());
        }
        if self.first("THREAD") == Some("*SERIALIZE") {
            self.gate = Some(Mutex::new(()))
        }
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
