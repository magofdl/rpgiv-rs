//! Optional, case-sensitive comparison of selected strong procedure definitions.
//! This does not walk a binding directory or run a native binder.
use super::{
    Unit,
    model::{Kind, Model, Type},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindInventory {
    pub providers: Vec<Provider>,
    #[serde(default)]
    pub references: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    pub name: String,
    pub strong: Vec<String>,
}
#[derive(Default, Debug, Serialize)]
pub struct Symbols {
    pub exports: BTreeSet<String>,
    pub references: BTreeSet<String>,
    pub unknown: BTreeSet<String>,
}
pub(super) fn collect(m: &Model) -> Symbols {
    let mut out = Symbols::default();
    let mut prototypes = BTreeMap::new();
    for d in &m.defs {
        if d.kind == Type::Prototype {
            prototypes.insert((d.scope, d.name.as_str()), d);
        }
    }
    let interfaces: BTreeMap<_, _> = m
        .defs
        .iter()
        .filter(|d| d.kind == Type::Interface)
        .map(|d| (d.scope, d))
        .collect();
    let mut local = BTreeSet::new();
    for (scope, name, export) in &m.procedures {
        local.insert(name.as_str());
        if !export {
            continue;
        }
        let proto = prototypes.get(&(None, name.as_str()));
        let ext = proto.and_then(|p| p.key("EXTPROC")).or_else(|| {
            interfaces
                .get(&Some(*scope))
                .and_then(|pi| pi.key("EXTPROC"))
        });
        match ext.map(|k| k.args.as_slice()) {
            Some([t]) if t.kind == Kind::Text => {
                out.exports.insert(t.text.clone());
            }
            None | Some([]) => {
                out.exports.insert(name.clone());
            }
            _ => {
                out.unknown.insert(name.clone());
            }
        }
    }
    for c in m.calcs.iter().filter(|c| !c.sql) {
        for pair in c.toks.windows(2) {
            if pair[0].kind != Kind::Word || !pair[1].is("(") {
                continue;
            }
            let name = pair[0].text.as_str();
            if local.contains(name) {
                continue;
            }
            let Some(p) = prototypes
                .get(&(c.scope, name))
                .or_else(|| prototypes.get(&(None, name)))
            else {
                continue;
            };
            let Some(k) = p.key("EXTPROC") else { continue };
            match k.args.as_slice() {
                [t] if t.kind == Kind::Text => {
                    out.references.insert(t.text.clone());
                }
                [] => {
                    out.references.insert(name.into());
                }
                _ => {
                    out.unknown.insert(name.into());
                }
            }
        }
    }
    out
}

#[derive(Debug, Serialize)]
pub struct BindReport {
    pub status: &'static str,
    pub symbols: BTreeMap<String, Resolution>,
}
#[derive(Debug, Serialize, Default)]
pub struct Resolution {
    pub providers: BTreeSet<String>,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ibm_message: Option<&'static str>,
}

pub fn assess_binding(
    units: &[Unit],
    inventory: Option<&BindInventory>,
) -> Result<BindReport, String> {
    let mut report = BindReport {
        status: "unverified",
        symbols: BTreeMap::new(),
    };
    let Some(input) = inventory else {
        return Ok(report);
    };
    let symbols = &mut report.symbols;
    let mut names = BTreeSet::new();
    for p in &input.providers {
        if p.name.trim().is_empty() || !names.insert(&p.name) {
            return Err("empty or duplicate binding provider".into());
        }
        for s in &p.strong {
            symbols
                .entry(s.clone())
                .or_default()
                .providers
                .insert(format!("provider:{}", p.name));
        }
    }
    for s in &input.references {
        symbols.entry(s.clone()).or_default();
    }
    for u in units {
        for s in &u.symbols.exports {
            symbols
                .entry(s.clone())
                .or_default()
                .providers
                .insert(format!("module:{}", u.source));
        }
        for s in &u.symbols.references {
            symbols.entry(s.clone()).or_default();
        }
    }
    report.status = "no_conflicts";
    for (name, r) in symbols {
        if name.trim().is_empty() {
            return Err("empty binding symbol".into());
        }
        r.status = match r.providers.len() {
            0 => "unresolved",
            1 => "unique",
            _ => {
                r.ibm_message = Some("CPD5D03");
                "duplicate_strong"
            }
        };
        if r.providers.len() != 1 {
            report.status = "issues";
        }
    }
    if report.status != "issues"
        && units.iter().any(|u| {
            !u.symbols.unknown.is_empty() || !u.incomplete.is_empty() || !u.findings.is_empty()
        })
    {
        report.status = "unverified";
    }
    Ok(report)
}
