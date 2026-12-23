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

pub(super) fn collect(e: &Expanded, model: &Model) -> Vec<Warning> {
    let mut defs = BTreeMap::new();
    for d in &model.defs {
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
    let mut out = vec![];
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
            let Some(width) = date_width(d) else { continue };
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
            let Some(d) = lookup(calc.scope, &file.text).filter(|d| d.kind == Type::File) else {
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
            if !input_only(source) || d.has("TEMPLATE") {
                continue;
            }
            out.push(Warning {
                rule: "input-only-no-lock",
                ibm_message: "RNF5277",
                severity: 10,
                at,
                declared_at: e.position(d.tok.at, d.tok.column),
                message: format!("{op} uses extender N on input-only file {}.", file.text),
                action: "Remove N for input-only files. Preserve other extenders.",
            });
        }
    }
    out
}

fn input_only(d: &Def) -> bool {
    if d.kind != Type::File || d.fixed || d.has("LIKEFILE") || d.has("PRINTER") || d.has("WORKSTN")
    {
        return false;
    }
    d.key("USAGE")
        .is_none_or(|k| matches!(k.args.as_slice(),[input] if input.is("*INPUT")))
}

fn date_width(d: &Def) -> Option<usize> {
    if d.kind != Type::Field {
        return None;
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
