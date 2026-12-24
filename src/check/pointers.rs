//! Local storage contracts. A native binder can accept incompatible data views.
use super::{
    Catalog, Certainty, Finding, Occurrence, Position, Unit,
    expand::Expanded,
    model::{Def, Model, Type},
};
use crate::Kind;
use std::collections::BTreeMap as Map;

#[derive(Debug)]
pub(super) struct Contract {
    ds: String,
    pointer: String,
    name: String,
    kind: Kind,
    at: Position,
    export: bool,
}
fn scalar(d: &Def, known: &Map<String, Kind>) -> Option<Kind> {
    if let Some(k) = d.key("LIKE") {
        let path = k.args.iter().map(|a| a.text.as_str()).collect::<String>();
        return known.get(&path).cloned();
    }
    for (keyword, code) in [("CHAR", "A"), ("ZONED", "S"), ("PACKED", "P")] {
        let Some(k) = d.key(keyword) else { continue };
        let args = k.args.iter().map(|t| t.text.as_str()).collect::<Vec<_>>();
        return match args.as_slice() {
            [n] => super::catalog::scalar(n, code, if code == "A" { "" } else { "0" }),
            [n, ":", s] => super::catalog::scalar(n, code, s),
            ["%LEN", "(", a, ")", ":", "%DECPOS", "(", b, ")"] if a == b && code == "P" => {
                match known.get(*a)? {
                    Kind::Decimal(p, s) | Kind::Packed(p, s) => Some(Kind::Packed(*p, *s)),
                    _ => None,
                }
            }
            _ => None,
        };
    }
    None
}
pub(super) fn collect(e: &Expanded, m: &Model, c: &Catalog) -> Vec<Contract> {
    let mut pointers = Map::new();
    for d in &m.defs {
        if d.scope.is_none() && d.kind == Type::Ds && (d.has("EXPORT") || d.has("IMPORT")) {
            for p in &d.members {
                if p.has("POINTER") {
                    pointers.insert(p.name.as_str(), (d.name.as_str(), d.has("EXPORT")));
                }
            }
        }
    }
    if pointers.is_empty() {
        return vec![];
    }
    let mut known = Map::new();
    let mut out = vec![];
    for d in m.defs.iter().filter(|d| d.scope.is_none()) {
        if d.kind == Type::Field {
            if let Some(kind) = scalar(d, &known) {
                known.insert(d.name.clone(), kind.clone());
                if let Some(key) = d.key("BASED")
                    && let [ptr] = key.args.as_slice()
                    && let Some(&(ds, false)) = pointers.get(ptr.text.as_str())
                {
                    out.push(Contract {
                        ds: ds.into(),
                        pointer: ptr.text.clone(),
                        name: d.name.clone(),
                        kind,
                        at: e.position(d.tok.at, d.tok.column),
                        export: false,
                    });
                }
            }
            continue;
        }
        let file = match d.kind {
            Type::File if !d.has("PREFIX") && !d.has("RENAME") => &d.name,
            Type::Ds if d.has("EXTNAME") && !d.has("PREFIX") => {
                let Some(t) = d.key("EXTNAME").and_then(|k| k.args.first()) else {
                    continue;
                };
                &t.text
            }
            _ => continue,
        };
        let Ok(formats) = c.formats(&file.to_uppercase()) else {
            continue;
        };
        for (format, _) in formats {
            for (n, mut ty) in c.layout(&file.to_uppercase(), &format, 0).fields {
                if d.kind == Type::File
                    && !m.no_cycle
                    && !d.has("QUALIFIED")
                    && let Kind::Decimal(p, s) = ty
                {
                    ty = Kind::Packed(p, s)
                }
                let path = if d.has("QUALIFIED") {
                    format!("{}.{n}", d.name)
                } else {
                    n
                };
                known.insert(path, ty);
            }
        }
    }
    for calc in &m.calcs {
        if calc.scope.is_none()
            && !calc.sql
            && let [ptr, eq, addr, l, x, r] = calc.toks.as_slice()
            && eq.is("=")
            && addr.is("%ADDR")
            && l.is("(")
            && r.is(")")
            && let Some(&(ds, true)) = pointers.get(ptr.text.as_str())
            && let Some(kind) = known.get(&x.text)
        {
            out.push(Contract {
                ds: ds.into(),
                pointer: ptr.text.clone(),
                name: x.text.clone(),
                kind: kind.clone(),
                at: e.position(x.at, x.column),
                export: true,
            })
        }
    }
    out
}
fn describe(k: &Kind) -> String {
    let ty = match k {
        Kind::Decimal(n, s) => format!("ZONED({n}:{s})"),
        Kind::Packed(n, s) => format!("PACKED({n}:{s})"),
        Kind::Char(n) => format!("CHAR({n})"),
        _ => format!("{k:?}"),
    };
    format!("{ty} ({} bytes)", k.storage_width().unwrap_or_default())
}
/// Compare the supplied compilation units as one link group.
pub fn check_shared_storage(units: &mut [Unit]) {
    let mut exports = Map::new();
    for (i, u) in units.iter().enumerate() {
        for x in u.contracts.iter().filter(|x| x.export) {
            let key = (x.ds.clone(), x.pointer.clone());
            let entry = exports.entry(key).or_insert_with(Vec::new);
            // Two different shapes suffice to prove a possible mismatch with any view.
            if entry.len() < 2 && !entry.iter().any(|(_, _, kind, _)| kind == &x.kind) {
                entry.push((i, x.name.clone(), x.kind.clone(), x.at.clone()));
            }
        }
    }
    for (i, u) in units.iter_mut().enumerate() {
        u.findings.retain(|f| f.rule != "based-storage");
        for v in u.contracts.iter().filter(|v| !v.export) {
            if let Some((_, name, ty, pos)) = exports
                .get(&(v.ds.clone(), v.pointer.clone()))
                .and_then(|targets| {
                    targets
                        .iter()
                        .find(|(owner, _, ty, _)| i != *owner && *ty != v.kind)
                })
            {
                let message = format!(
                    "Local storage risk via {}.{}: {} expects {}, but {}:{} supplies {} as {}.",
                    v.ds,
                    v.pointer,
                    v.name,
                    describe(&v.kind),
                    pos.file,
                    pos.line,
                    name,
                    describe(ty)
                );
                u.findings.push(Finding {
                    rule: "based-storage",
                    ibm_message: None,
                    certainty: Certainty::Conditional,
                    occurrence: Occurrence::Primary,
                    at: v.at.clone(),
                    declared_at: Some(pos.clone()),
                    used_at: None,
                    message,
                    action: "Match both pointer layouts, including precision and scale.".into(),
                });
            }
        }
    }
}
