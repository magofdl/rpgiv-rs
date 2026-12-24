//! Simple assignments only. Never infer a compound expression from its first token.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Family {
    Numeric,
    Character,
    Time,
    Date,
    Timestamp,
}
use Family::*;

pub(super) fn declared(d: &Def) -> Option<Family> {
    if d.has("DIM") {
        return None;
    }
    d.positioned.as_ref().and_then(family).or_else(|| {
        d.keys.iter().find_map(|k| match k.name.as_str() {
            "PACKED" | "ZONED" | "INT" | "UNS" | "FLOAT" => Some(Numeric),
            "CHAR" | "VARCHAR" => Some(Character),
            "TIME" => Some(Time),
            "DATE" => Some(Date),
            "TIMESTAMP" => Some(Timestamp),
            _ => None,
        })
    })
}
pub(super) fn external(layout: &crate::check::catalog::Layout, field: &str) -> Option<Family> {
    match layout.temporal.get(field) {
        Some('L') => Some(Date),
        Some('T') => Some(Time),
        Some('Z') => Some(Timestamp),
        _ => layout.fields.get(field).and_then(family),
    }
}
pub(super) fn family(ty: &crate::Kind) -> Option<Family> {
    use crate::Kind as T;
    match ty {
        T::Packed(..) | T::Decimal(..) | T::Int | T::Int3 => Some(Numeric),
        T::Char(_) | T::VarChar(_) => Some(Character),
        _ => None,
    }
}
fn expression(tokens: &[Tok]) -> Option<Family> {
    match tokens {
        [t] if t.kind == Kind::Number => Some(Numeric),
        [t] if t.kind == Kind::Text => Some(Character),
        [t] if t.kind == Kind::Temporal('T') => Some(Time),
        [t] if t.kind == Kind::Temporal('D') => Some(Date),
        [t] if t.kind == Kind::Temporal('Z') => Some(Timestamp),
        [fun, open, rest @ ..] if open.is("(") && fun.kind == Kind::Word => {
            let mut depth = 1;
            for (i, t) in rest.iter().enumerate() {
                if t.is("(") {
                    depth += 1
                }
                if t.is(")") {
                    depth -= 1
                }
                if depth == 0 && i + 1 != rest.len() {
                    return None;
                }
            }
            if depth != 0 {
                return None;
            }
            match fun.text.as_str() {
                "%DEC" | "%DECH" | "%INT" | "%UNS" => Some(Numeric),
                "%TIME" => Some(Time),
                "%DATE" => Some(Date),
                "%TIMESTAMP" => Some(Timestamp),
                "%CHAR" => Some(Character),
                _ => None,
            }
        }
        _ => None,
    }
}
impl Rules<'_> {
    pub(super) fn bind_external(&mut self, scope: Option<usize>, name: &str, ty: Option<Family>) {
        let names = match scope {
            Some(id) => self.local.get_mut(&id),
            None => Some(&mut self.global),
        };
        if let Some(entry) = names.and_then(|map| map.get_mut(name))
            && entry.seen.len() == 1
            && entry.eval_like.is_none()
        {
            entry.family = entry.family.or(ty);
        }
    }
    fn members_of(&self, scope: Option<usize>, name: &str) -> Option<(&Members, (usize, usize))> {
        let [at] = self.lookup(scope, name)?.seen.as_slice() else {
            return None;
        };
        Some((self.structures_by_decl.get(at)?, *at))
    }
    fn operand_family<'a>(
        &'a self,
        mut scope: Option<usize>,
        mut tokens: &'a [Tok],
    ) -> Option<Family> {
        // Follow LIKE in the declaration's own scope. Bound malformed cycles.
        for _ in 0..32 {
            match tokens {
                [ds, dot, field] if dot.is(".") => {
                    let (members, _) = self.members_of(scope, &ds.text)?;
                    return members.types.get(&field.text).copied();
                }
                [t] if t.kind == Kind::Word => {
                    let name = self.lookup(scope, &t.text)?;
                    let [at] = name.seen.as_slice() else {
                        return None;
                    };
                    if let Some(ty) = name.family {
                        return Some(ty);
                    }
                    if let Some((owner, args)) = &name.eval_like {
                        scope = *owner;
                        tokens = args;
                    } else {
                        return self.mixed.scalar_at(scope, &t.text, *at).and_then(family);
                    }
                }
                _ => return expression(tokens),
            }
        }
        None
    }
    pub(super) fn eval_checks(&mut self) {
        for c in self.m.calcs.iter().filter(|c| !c.sql) {
            for (i, w) in c.toks.windows(3).enumerate() {
                if w[0].kind == Kind::Word
                    && w[1].is(".")
                    && w[2].kind == Kind::Word
                    && (i == 0 || !c.toks[i - 1].is("."))
                    && let Some((members, at)) = self.members_of(c.scope, &w[0].text)
                    && members.unqualified
                    && members.visible.contains(&w[2].text)
                {
                    self.report("unqualified-ds-access",Some("RNF7591"),Certainty::Conditional,&w[0],
                    format!("{}.{} qualifies a subfield of an unqualified data structure.",w[0].text,w[2].text),
                    "Use the subfield directly or declare the structure QUALIFIED and update its uses.".into(),Some(at));
                }
            }
            if operation(&c.toks).is_some_and(|op| op != "EVAL") {
                continue;
            }
            let args = operands(&c.toks);
            let Some(eq) = args.iter().position(|t| t.is("=")) else {
                continue;
            };
            let (lhs, rhs) = (&args[..eq], &args[eq + 1..]);
            if !matches!(lhs,[t,..] if t.kind==Kind::Word) || rhs.is_empty() {
                continue;
            }
            let (Some(to), Some(from)) = (
                self.operand_family(c.scope, lhs),
                self.operand_family(c.scope, rhs),
            ) else {
                continue;
            };
            // ILE RPG Reference, EVAL: the expression and result types must
            // match. Restrict predictions to these scalar pairs.
            if matches!(
                (to, from),
                (Time | Date | Timestamp, Numeric)
                    | (Numeric, Time | Date | Timestamp | Character)
                    | (Character, Numeric | Time)
                    | (Time, Character | Date | Timestamp)
                    | (Timestamp, Date | Time)
            ) {
                self.report(
                    "eval-type",
                    Some("RNF7416"),
                    Certainty::Conditional,
                    &rhs[0],
                    format!("Cannot directly assign a {from:?} expression to a {to:?} field."),
                    "Use a matching type or an explicit conversion with the intended format."
                        .into(),
                    None,
                );
            }
        }
    }
}
