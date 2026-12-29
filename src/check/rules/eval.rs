//! Simple assignments only. Never infer a compound expression from its first token.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Family {
    Numeric, // scale unknown
    Whole,
    Scaled,
    Floating,
    Character,
    Time,
    Date,
    Timestamp,
}
use Family::*;
impl Family {
    fn base(self) -> Self {
        match self {
            Whole | Scaled | Floating => Numeric,
            other => other,
        }
    }
}

pub(super) fn declared(d: &Def) -> Option<Family> {
    if d.has("DIM") {
        return None;
    }
    scalar_type(d)
}
pub(super) fn scalar_type(d: &Def) -> Option<Family> {
    d.positioned.as_ref().and_then(family).or_else(|| {
        d.keys.iter().find_map(|k| match k.name.as_str() {
            "INT" | "UNS" => Some(Whole),
            "FLOAT" => Some(Floating),
            "PACKED" | "ZONED" => Some(match k.args.as_slice() {
                [_] => Whole,
                [_, colon, n] if colon.is(":") && n.kind == Kind::Number => {
                    match n.text.parse::<u32>() {
                        Ok(0) => Whole,
                        Ok(_) => Scaled,
                        Err(_) => Numeric,
                    }
                }
                _ => Numeric,
            }),
            "CHAR" | "VARCHAR" => Some(Character),
            "TIME" => Some(Time),
            "DATE" => Some(Date),
            "TIMESTAMP" => Some(Timestamp),
            _ => None,
        })
    })
}
pub(super) fn external(layout: &crate::check::catalog::Layout, field: &str) -> Option<Family> {
    match layout.temporal.get(field).map(|t| t.code) {
        Some('L') => Some(Date),
        Some('T') => Some(Time),
        Some('Z') => Some(Timestamp),
        _ => layout.fields.get(field).and_then(family),
    }
}
pub(super) fn family(ty: &crate::Kind) -> Option<Family> {
    use crate::Kind as T;
    match ty {
        T::Packed(_, 0) | T::Decimal(_, 0) | T::Int | T::Int5 | T::Int3 => Some(Whole),
        T::Packed(..) | T::Decimal(..) => Some(Scaled),
        T::Char(_) | T::VarChar(_) => Some(Character),
        _ => None,
    }
}
// The opening parenthesis was consumed. The matching close must end the expression.
fn complete_call(rest: &[Tok]) -> bool {
    let mut depth = 1;
    for (i, t) in rest.iter().enumerate() {
        if t.is("(") {
            depth += 1
        }
        if t.is(")") {
            depth -= 1
        }
        if depth == 0 {
            return i + 1 == rest.len();
        }
    }
    false
}
fn expression(tokens: &[Tok]) -> Option<Family> {
    // Accept a concatenation only if every term is independently character.
    // Do not split additions nested in function arguments or quoted text.
    let mut start = 0;
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate() {
        if t.kind == Kind::Text {
            continue;
        }
        if t.is("(") {
            depth += 1;
        }
        if t.is(")") {
            depth = depth.checked_sub(1)?;
        }
        if depth == 0 && t.is("+") {
            if simple(&tokens[start..i]) != Some(Character) {
                return None;
            }
            start = i + 1;
        }
    }
    let result = simple(&tokens[start..])?;
    (start == 0 || result == Character).then_some(result)
}
fn simple(tokens: &[Tok]) -> Option<Family> {
    match tokens {
        [t] if t.kind == Kind::Number => Some(if t.text.bytes().all(|c| c.is_ascii_digit()) {
            Whole
        } else if t.text.contains('.') {
            Scaled
        } else {
            Numeric
        }),
        [t] if t.kind == Kind::Text => Some(Character),
        [t] if t.kind == Kind::Temporal('T') => Some(Time),
        [t] if t.kind == Kind::Temporal('D') => Some(Date),
        [t] if t.kind == Kind::Temporal('Z') => Some(Timestamp),
        [fun, open, rest @ ..] if open.is("(") && fun.kind == Kind::Word => {
            if !complete_call(rest) {
                return None;
            }
            match fun.text.as_str() {
                "%DEC" | "%DECH" => Some(Numeric),
                "%INT" | "%UNS" | "%LEN" | "%DIV" | "%SIZE" => Some(Whole),
                "%TIME" => Some(Time),
                "%DATE" => Some(Date),
                "%TIMESTAMP" => Some(Timestamp),
                "%CHAR" | "%EDITC" | "%EDITW" | "%TRIM" | "%TRIML" | "%TRIMR" => Some(Character),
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
    // Resolve the shape in the scope where each LIKEDS was declared.
    // A whole array is not a scalar, even if its elements are structures.
    fn structure_type<'b>(
        &'b self,
        mut scope: Option<usize>,
        mut name: &'b str,
        indexed: bool,
    ) -> Option<&'b Members> {
        for depth in 0..32 {
            let entry = self.lookup(scope, name)?;
            let [at] = entry.seen.as_slice() else {
                return None;
            };
            if !entry.is_ds || (depth == 0 && entry.array != indexed) {
                return None;
            }
            if let Some(members) = self.structures_by_decl.get(at) {
                return members.complete.then_some(members);
            }
            let (owner, base) = entry.like_ds.as_ref()?;
            name = base;
            scope = *owner;
        }
        None
    }
    fn operand_family<'a>(
        &'a self,
        mut scope: Option<usize>,
        mut tokens: &'a [Tok],
    ) -> Option<Family> {
        let mut via_like = false;
        // Follow LIKE in the declaration's own scope. Bound malformed cycles.
        for _ in 0..32 {
            // A prototype determines the result even when argument checking
            // lacks a description. Resolve LIKE in the prototype's scope.
            if let [fun, open, rest @ ..] = tokens
                && fun.kind == Kind::Word
                && open.is("(")
                && let Some(name) = self.lookup(scope, &fun.text)
                && name.prototype
            {
                if name.seen.len() != 1 || !complete_call(rest) {
                    return None;
                }
                if let Some(ty) = name.family {
                    return Some(ty);
                }
                let (owner, args) = name.eval_like.as_ref()?;
                scope = *owner;
                tokens = args;
                continue;
            }
            let mut indexed = false;
            if let [array, open, index, close] = tokens
                && array.kind == Kind::Word
                && !array.text.starts_with('%')
                && open.is("(")
                && close.is(")")
                && matches!(index.kind, Kind::Number | Kind::Word)
            {
                indexed = true;
                tokens = &tokens[..1];
            }
            match tokens {
                [ds, open, index, close, dot, field]
                    if open.is("(")
                        && close.is(")")
                        && dot.is(".")
                        && matches!(index.kind, Kind::Word | Kind::Number) =>
                {
                    return self
                        .structure_type(scope, &ds.text, true)?
                        .types
                        .get(&field.text)
                        .copied();
                }
                [ds, dot, field] if dot.is(".") => {
                    let members = self.structure_type(scope, &ds.text, false)?;
                    return members.types.get(&field.text).copied();
                }
                [t] if t.kind == Kind::Word => {
                    let name = self.lookup(scope, &t.text)?;
                    if name.prototype || (!via_like && name.array != indexed) {
                        return None;
                    }
                    let [at] = name.seen.as_slice() else {
                        if name.matching_inputs > 0 && name.matching_inputs + 1 == name.seen.len() {
                            return name.family;
                        }
                        let (kind, count) = name.file_type.as_ref()?;
                        return (*count == name.seen.len()).then(|| family(kind)).flatten();
                    };
                    if let Some(ty) = name.family {
                        return Some(ty);
                    }
                    if let Some((owner, args)) = &name.eval_like {
                        // LIKE(array) inherits the element type, not DIM.
                        via_like = true;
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
    fn unknown_operand(&mut self, rule: &'static str, arg: &[Tok], context: &str) {
        let Some(first) = arg.first() else { return };
        let label = arg
            .iter()
            .take(12)
            .map(|t| t.text.as_str())
            .collect::<String>();
        self.gaps.push(Gap::new(rule,format!("Cannot establish the operand type for {context}."),
            "Supply typed DDS and the relevant declarations or verify the expression in the compiler listing.",
            vec![label],Some(self.position(first))));
    }
    pub(super) fn div_operand(&mut self, scope: Option<usize>, arg: &[Tok], index: usize) {
        match self.operand_family(scope, arg) {
            Some(Whole) => (),
            Some(Numeric) | None => self.unknown_operand(
                "div-operand", arg, "%DIV (requires zero decimal positions)",
            ),
            Some(ty) => self.report(
                "div-operand",
                (ty == Scaled).then_some("RNF0551"),
                Certainty::Conditional,
                &arg[0],
                format!("Operand {} of %DIV requires a non-floating numeric value with zero decimal positions.",index+1),
                "Verify the operand type and scale before choosing integer division.".into(),
                None,
            ),
        }
    }
    pub(super) fn subst_operand(&mut self, scope: Option<usize>, arg: &[Tok]) {
        // RPG allows substring access to the storage of a complete DS.
        if let [ds] = arg
            && self.structure_type(scope, &ds.text, false).is_some()
        {
            return;
        }
        match self.operand_family(scope, arg).map(Family::base) {
            Some(Numeric) => self.report(
                "subst-operand",
                Some("RNF0361"),
                Certainty::Conditional,
                &arg[0],
                "The first operand of %SUBST is numeric.".into(),
                "Verify the external type and use character storage for substring operations."
                    .into(),
                None,
            ),
            None => self.unknown_operand("subst-operand", arg, "%SUBST"),
            _ => (),
        }
    }
    pub(super) fn const_argument(
        &mut self,
        scope: Option<usize>,
        arg: &[Tok],
        proto: &Def,
        param: &Def,
        index: usize,
    ) {
        let Some(expected @ (Character | Numeric)) = declared(param).map(Family::base) else {
            return;
        };
        let context = format!("parameter {} of {}", index + 1, proto.name);
        match self.operand_family(scope, arg).map(Family::base) {
            Some(actual @ (Numeric | Character)) if actual != expected => self.report(
                "argument-type",
                None,
                Certainty::Conditional,
                &arg[0],
                format!("The {actual:?} argument conflicts with {context} ({expected:?} CONST)."),
                "Check the prototype and the argument's declared type before converting the value."
                    .into(),
                Some(param.tok.at),
            ),
            None => self.unknown_operand("argument-type", arg, &context),
            _ => (),
        }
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
                (to.base(), from.base()),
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
                    format!(
                        "Cannot directly assign a {:?} expression to a {:?} field.",
                        from.base(),
                        to.base()
                    ),
                    "Use a matching type or an explicit conversion with the intended format."
                        .into(),
                    None,
                );
            }
        }
    }
}
