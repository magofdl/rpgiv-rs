//! Call sites, independent of compile-time file descriptions and local execution.
use super::{
    Position,
    expand::{Card, Expanded},
    model::{Kind, Model, Tok, Type},
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProgramAvailability {
    #[default]
    Unverified,
    Missing,
    Available,
}

#[derive(Debug, Serialize)]
pub struct ProgramCall {
    pub name: Option<String>,
    pub dynamic_target: Option<String>,
    pub prototype: Option<String>,
    pub conditional: bool,
    pub in_procedure: bool,
    pub availability: ProgramAvailability,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risk: Option<&'static str>,
    #[serde(flatten)]
    pub at: Position,
}

impl ProgramCall {
    pub fn assess(&mut self, state: ProgramAvailability) {
        if self.name.is_none() {
            return;
        }
        self.availability = state;
        self.risk=(state==ProgramAvailability::Missing).then_some(
            "If reached, this call may fail with MCH3401 (type X'0201'). Check the job library list for a *PGM. A *FILE of the same name cannot satisfy the call.");
    }
}

// EXTPGM calls have no return value. Only consider statement-level invocations.
fn invocation(t: &[Tok]) -> Option<&Tok> {
    let mut args = t;
    if t.first()?.is("CALLP") {
        args = &t[1..];
        if let [open, ext, close, rest @ ..] = args
            && open.is("(")
            && ext.is("E")
            && close.is(")")
        {
            args = rest;
        }
    }
    let [name, open, ..] = args else { return None };
    (name.kind == Kind::Word && open.is("(")).then_some(name)
}

pub(super) fn collect(e: &Expanded, m: &Model) -> Vec<ProgramCall> {
    let mut defs = BTreeMap::new();
    for d in &m.defs {
        if d.kind != Type::Interface {
            defs.insert((d.scope, d.name.as_str()), d);
        }
    }
    let fixed: BTreeMap<_, _> = e
        .lines
        .iter()
        .filter(|l| l.card == Card::Spec('C'))
        .map(|l| {
            (
                l.at,
                l.text.chars().skip(6).take(5).any(|ch| !ch.is_whitespace()),
            )
        })
        .collect();
    let mut result = vec![];
    for c in m.calcs.iter().filter(|c| !c.sql) {
        let Some(first) = c.toks.first() else {
            continue;
        };
        let indicator = fixed.get(&first.at);
        let (site, prototype, args) = if let [op, target, ..] = c.toks.as_slice()
            && op.is("CALL")
            && target.column >= 36
            && indicator.is_some()
        {
            (target, None, std::slice::from_ref(target))
        } else {
            let Some(site) = invocation(&c.toks) else {
                continue;
            };
            let key = site.text.as_str();
            let Some(d) = defs.get(&(c.scope, key)).or_else(|| defs.get(&(None, key))) else {
                continue;
            };
            if d.kind != Type::Prototype {
                continue;
            }
            let Some(k) = d.key("EXTPGM") else { continue };
            (site, Some(d.name.clone()), k.args.as_slice())
        };
        let (name, dynamic_target) = match args {
            [] => (prototype.clone(), None),
            [literal] if literal.kind == Kind::Text => {
                (Some(literal.text.trim_end().to_uppercase()), None)
            }
            _ => (None, Some(args.iter().map(|t| t.text.as_str()).collect())),
        };
        result.push(ProgramCall {
            name,
            dynamic_target,
            prototype,
            conditional: c.conditional || indicator == Some(&true),
            in_procedure: c.scope.is_some(),
            availability: ProgramAvailability::Unverified,
            risk: None,
            at: e.position(site.at, site.column),
        });
    }
    result
}
