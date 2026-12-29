//! Nonblocking listing diagnostics. These never enter the error or gap counts.
use super::{
    Position,
    expand::Expanded,
    model::{Def, Kind, Model, Tok, Type},
    rules::{extender, operation},
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Warning {
    pub rule: &'static str,
    pub ibm_message: &'static str,
    pub severity: u8,
    pub message: String,
    pub action: &'static str,
    #[serde(flatten)]
    pub at: Position,
    pub declared_at: Position,
}

pub(super) fn collect(e: &Expanded, model: &Model, catalog: &super::Catalog) -> Vec<Warning> {
    let mut formats = BTreeMap::new();
    let fixed_input: std::collections::BTreeSet<_> = e
        .lines
        .iter()
        .filter(|l| {
            l.card == super::expand::Card::Spec('F')
                && matches!(l.text.chars().nth(16), Some('I' | 'i'))
                && l.text
                    .chars()
                    .skip(35)
                    .take(7)
                    .collect::<String>()
                    .trim()
                    .eq_ignore_ascii_case("DISK")
        })
        .map(|l| l.at)
        .collect();
    let mut defs = BTreeMap::new();
    for d in &model.defs {
        if d.kind == Type::File && !d.has("TEMPLATE") && !d.has("QUALIFIED") {
            let source = match d.key("EXTDESC") {
                None => Some(&d.name),
                Some(key) => key
                    .args
                    .first()
                    .filter(|t| t.kind == Kind::Text || d.fixed)
                    .map(|t| &t.text),
            };
            if let Some(records) = source.and_then(|s| catalog.formats(s).ok()) {
                for (format, _) in records {
                    let visible = d
                        .keys
                        .iter()
                        .find(|k| k.name == "RENAME" && k.args.len() >= 3 && k.args[0].is(&format))
                        .map_or(format, |k| k.args[2].text.clone());
                    formats
                        .entry((d.scope, visible))
                        .and_modify(|v| *v = None)
                        .or_insert(Some(d));
                }
            }
        }
        if d.kind != Type::Interface {
            defs.insert((d.scope, d.name.as_str()), d);
        }
        if d.kind == Type::Interface || (d.kind == Type::Ds && !d.has("QUALIFIED")) {
            for m in &d.members {
                defs.insert((d.scope, m.name.as_str()), m);
            }
        }
    }
    let lookup = |scope, name: &str| {
        defs.get(&(scope, name))
            .or_else(|| defs.get(&(None, name)))
            .copied()
    };
    let mut widths = BTreeMap::new();
    let mut out = vec![];
    let mut opened = BTreeMap::new();
    let mut closed = std::collections::BTreeSet::new();
    for calc in model.calcs.iter().filter(|c| !c.sql) {
        let Some(op @ ("OPEN" | "CLOSE")) = operation(&calc.toks) else {
            continue;
        };
        let Some(tok) = super::rules::operands(&calc.toks).first() else {
            continue;
        };
        let Some(d) = lookup(calc.scope, &tok.text) else {
            continue;
        };
        if d.kind != Type::File || !d.has("USROPN") || d.has("TEMPLATE") {
            continue;
        }
        if op == "OPEN" {
            opened.entry(d.tok.at).or_insert((d, tok));
        } else {
            closed.insert(d.tok.at);
        }
    }
    for (at, (d, t)) in opened {
        if !closed.contains(&at) {
            out.push(Warning {
                rule: "open-without-close",
                ibm_message: "RNF7534",
                severity: 10,
                message: format!("File {} has an OPEN without a CLOSE.", d.name),
                action: "Check the intended file lifetime.",
                at: e.position(t.at, t.column),
                declared_at: e.position(at, d.tok.column),
            });
        }
    }
    for calc in model.calcs.iter().filter(|c| !c.sql) {
        let Some(op) = operation(&calc.toks) else {
            continue;
        };
        let Some(ext) = extender(&calc.toks) else {
            continue;
        };
        let args = &calc.toks[4..];
        let start = &calc.toks[0];
        let at = e.position(start.at, start.column);
        if op == "TEST" && ext.contains('D') {
            let [format, field] = args else { continue };
            let Some(d) = lookup(calc.scope, &field.text) else {
                continue;
            };
            let Some(width) = date_width(d, &lookup, &mut widths) else {
                continue;
            };
            if !format.is("*YMD") || field.kind != Kind::Word || width <= 6 {
                continue;
            }
            out.push(Warning {
                rule: "test-date-width",
                ibm_message: "RNF5287",
                severity: 10,
                at,
                declared_at: e.position(d.tok.at, d.tok.column),
                message: format!(
                    "{} has {width} digits. Numeric *YMD expects six.",
                    field.text
                ),
                action: "Check the intended year width and date format before changing the field.",
            });
        } else if ext.contains('N') && matches!(op, "READ" | "READP" | "CHAIN" | "READE" | "READPE")
        {
            let Some(file) = file_operand(op, args) else {
                continue;
            };
            let resolve = |scope| {
                defs.get(&(scope, file.text.as_str()))
                    .copied()
                    .map(Some)
                    .or_else(|| formats.get(&(scope, file.text.clone())).copied())
            };
            let Some(d) = resolve(calc.scope)
                .or_else(|| resolve(None))
                .flatten()
                .filter(|d| d.kind == Type::File)
            else {
                continue;
            };
            let source = if let Some(key) = d.key("LIKEFILE") {
                let Some(parent) = key.args.first().and_then(|p| lookup(d.scope, &p.text)) else {
                    continue;
                };
                parent
            } else {
                d
            };
            let input = if source.fixed {
                fixed_input.contains(&source.tok.at)
            } else {
                reads_without_update(source)
            };
            if !input || d.has("TEMPLATE") {
                continue;
            }
            out.push(Warning {
                rule: "input-only-no-lock",
                ibm_message: "RNF5277",
                severity: 10,
                at,
                declared_at: e.position(d.tok.at, d.tok.column),
                message: format!(
                    "{op} uses extender N on {} without update access.",
                    file.text
                ),
                action: "Remove N when reading without update access. Preserve other extenders.",
            });
        }
    }
    out
}

fn reads_without_update(d: &Def) -> bool {
    if d.kind != Type::File || d.fixed || d.has("LIKEFILE") || d.has("PRINTER") || d.has("WORKSTN")
    {
        return false;
    }
    d.key("USAGE").is_none_or(|key| {
        key.args.iter().any(|arg| arg.is("*INPUT")) && !key.args.iter().any(|arg| arg.is("*UPDATE"))
    })
}

// Cache by declaration, since a procedure can shadow a global field. Mark
// each declaration unresolved before following LIKE to stop cyclic chains.
type Widths = BTreeMap<((usize, usize), usize), Option<usize>>;

fn date_width<'a>(
    mut d: &'a Def,
    lookup: &impl Fn(Option<usize>, &str) -> Option<&'a Def>,
    widths: &mut Widths,
) -> Option<usize> {
    let mut path = Vec::new();
    let width = loop {
        let id = (d.tok.at, d.tok.column);
        if let Some(width) = widths.get(&id) {
            break *width;
        }
        widths.insert(id, None);
        path.push(id);
        let Some(like) = d.key("LIKE") else {
            break literal_width(d);
        };
        let [target] = like.args.as_slice() else {
            return None;
        };
        if d.kind != Type::Field || target.kind != Kind::Word {
            return None;
        }
        d = lookup(d.scope, &target.text)?;
    };
    for id in path {
        widths.insert(id, width);
    }
    width
}

fn literal_width(d: &Def) -> Option<usize> {
    if d.kind != Type::Field {
        return None;
    }
    if let Some(crate::Kind::Decimal(n, 0) | crate::Kind::Packed(n, 0)) = d.positioned {
        return Some(n as usize);
    }
    let key = d.key("ZONED").or_else(|| d.key("PACKED"))?;
    match key.args.as_slice() {
        [n] if n.kind == Kind::Number => n.text.parse().ok(),
        [n, colon, zero] if n.kind == Kind::Number && colon.is(":") && zero.is("0") => {
            n.text.parse().ok()
        }
        _ => None,
    }
}

// Skip a single key or a balanced key list without mistaking a key or
// result structure for the file. Leave unsupported expressions unchecked.
fn file_operand<'a>(op: &str, args: &'a [Tok]) -> Option<&'a Tok> {
    let file = if matches!(op, "READ" | "READP") {
        args.first()?
    } else {
        let mut rest = args;
        if !rest.first()?.is("(") {
            rest = &rest[1..];
            while let [dot, member, tail @ ..] = rest {
                if !dot.is(".") || member.kind != Kind::Word {
                    break;
                }
                rest = tail;
            }
        }
        if rest.first()?.is("(") {
            let mut depth = 0;
            let end = rest.iter().position(|t| {
                if t.is("(") {
                    depth += 1;
                }
                if t.is(")") {
                    depth -= 1;
                }
                depth == 0
            })?;
            rest = &rest[end + 1..];
        }
        rest.first()?
    };
    (file.kind == Kind::Word).then_some(file)
}
