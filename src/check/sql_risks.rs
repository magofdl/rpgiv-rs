//! Targeted runtime risks. SQL syntax and nullability are not inferred from DDS.
use super::{
    Position,
    expand::Expanded,
    model::{Kind, Model, Tok},
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct SqlRisk {
    pub ibm_message: &'static str,
    pub target: String,
    #[serde(flatten)]
    pub at: Position,
}

fn outer(t: &[Tok], word: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, x) in t.iter().enumerate() {
        if x.is("(") {
            depth += 1;
        } else if x.is(")") {
            depth = depth.checked_sub(1)?;
        } else if depth == 0 && x.is(word) {
            return Some(i);
        }
    }
    None
}
fn items(mut t: &[Tok]) -> impl Iterator<Item = &[Tok]> {
    std::iter::from_fn(move || {
        if t.is_empty() {
            return None;
        }
        let n = outer(t, ",").unwrap_or(t.len());
        let item = &t[..n];
        t = t.get(n + 1..).unwrap_or_default();
        Some(item)
    })
}
pub(super) fn collect(e: &Expanded, m: &Model) -> Vec<SqlRisk> {
    let mut risks = vec![];
    for c in m.calcs.iter().filter(|c| c.sql) {
        let Some(sel) = outer(&c.toks, "SELECT") else {
            continue;
        };
        let t = &c.toks[sel + 1..];
        let Some(i) = outer(t, "INTO") else { continue };
        let targets = &t[i + 1..];
        let end = outer(targets, "FROM").unwrap_or(targets.len());
        for (expr, host) in items(&t[..i]).zip(items(&targets[..end])) {
            let [sum, open, ..] = expr else { continue };
            let [colon, name, tail @ ..] = host else {
                continue;
            };
            if !sum.is("SUM")
                || !open.is("(")
                || !colon.is(":")
                || name.kind != Kind::Word
                || tail.iter().any(|x| x.is(":"))
            {
                continue;
            }
            risks.push(SqlRisk {
                ibm_message: "SQL0305",
                target: host[1..].iter().map(|x| x.text.as_str()).collect(),
                at: e.position(sum.at, sum.column),
            });
        }
    }
    risks
}
