//! Conservative checks for fixed cards interleaved with free calculations.
use super::*;
use crate::check::pointers::{Shape, temporal};
use crate::{
    Kind as Ty,
    check::{
        catalog::{Layout, scalar},
        expand::Card,
    },
};

type Scope = Option<usize>;
type Scoped<T> = Map<(Scope, String), T>;
fn get<'a, T>(map: &'a Scoped<T>, scope: Scope, name: &str) -> Option<&'a T> {
    map.get(&(scope, name.into()))
        .or_else(|| map.get(&(None, name.into())))
}

pub(super) struct Input {
    pub file: String,
    pub format: String,
    pub field: String,
    pub name: String,
    pub ty: Shape,
    pub site: Tok,
}

pub(super) fn input_shape(layout: &Layout, field: &str, m: &Model) -> Option<Shape> {
    if let Some(ty) = layout.fields.get(field) {
        if let Ty::Char(n) = ty
            && layout.varying.contains(field)
        {
            return Some(Shape::Scalar(Ty::VarChar(*n)));
        }
        return Some(Shape::Scalar(ty.clone()));
    }
    if let Some(p) = layout.binary.get(field) {
        let integer = m.options.get("EXTBININT").is_some_and(|v| v == "*YES");
        return Some(Shape::Binary(p + u32::from(integer), integer));
    }
    temporal(layout.temporal.get(field)?.code, m)
}

fn conflict(a: &Shape, b: &Shape) -> Option<(&'static str, bool)> {
    use Shape::*;
    match (a, b) {
        (Scalar(x), Scalar(y)) if x.same_value_type(y) => None,
        _ if a == b => None,
        (Scalar(Ty::Char(_)), Scalar(Ty::VarChar(_))) => Some(("RNF7455", false)),
        (Scalar(Ty::VarChar(_)), Scalar(Ty::Char(_))) => Some(("RNF7456", false)),
        (Scalar(Ty::Char(_)), Scalar(Ty::Char(_))) => Some(("RNF7408", true)),
        (Scalar(Ty::Char(_)) | Temporal(..), _) | (_, Scalar(Ty::Char(_)) | Temporal(..)) => {
            Some(("RNF7406", false))
        }
        (
            Scalar(Ty::Packed(_, s) | Ty::Decimal(_, s)),
            Scalar(Ty::Packed(_, t) | Ty::Decimal(_, t)),
        ) if s != t => Some(("RNF7407", false)),
        // An implicit binary input uses its converted packed precision.
        (Binary(p, _), Scalar(Ty::Packed(q, 0) | Ty::Decimal(q, 0)))
        | (Scalar(Ty::Packed(q, 0) | Ty::Decimal(q, 0)), Binary(p, _))
            if p == q =>
        {
            None
        }
        (Binary(..), _) | (_, Binary(..)) => Some(("RNF7408", false)),
        _ => Some(("RNF7408", true)),
    }
}

#[derive(Default)]
pub(super) struct Mixed {
    pub(super) trace: crate::check::KeyTrace,
    fields: Scoped<(Ty, Tok)>,
    inherited_from: Scoped<Tok>,
    owners: Scoped<Option<String>>,
    arrays: Set<(Scope, String)>,
    lists: Scoped<Vec<Tok>>,
    keys: Scoped<Vec<Option<Ty>>>,
    compared: Set<(Position, Scope, String)>,
    reported_definitions: Set<String>,
    aliases: Map<(String, String), Tok>,
    outputs: Vec<Tok>,
    fixed: Set<(usize, usize)>,
    input_sites: Set<(usize, usize)>,
}

fn word(card: &[char], at: (usize, usize), column: usize, end: usize) -> Option<Tok> {
    let text = card
        .iter()
        .take(end)
        .skip(column - 1)
        .collect::<String>()
        .trim()
        .to_uppercase();
    if text.is_empty() || text.starts_with(['*', '\'']) || text.contains(' ') {
        return None;
    }
    Some(Tok {
        kind: Kind::Word,
        text,
        at,
        column,
    })
}
fn declared(d: &Def, lines: &Map<(usize, usize), &str>) -> Option<Ty> {
    if d.positioned.is_some() {
        return d.positioned.clone();
    }
    if d.fixed {
        let line = format!("{:<80}", lines.get(&d.tok.at)?).to_ascii_uppercase();
        if !line.is_ascii() {
            return None;
        }
        return match &line[5..6] {
            "D" if line[25..32].trim().is_empty() => {
                scalar(&line[32..39], &line[39..40], &line[40..42])
            }
            "C" => scalar(&line[63..68], "", &line[68..70]),
            _ => None,
        };
    }
    for (key, code) in [("CHAR", "A"), ("PACKED", "P"), ("ZONED", "S")] {
        if let Some(k) = d.key(key) {
            let (n, s) = match k.args.as_slice() {
                [n] => (n, if code == "A" { "" } else { "0" }),
                [n, colon, s] if colon.is(":") => (n, s.text.as_str()),
                _ => return None,
            };
            return scalar(&n.text, code, s);
        }
    }
    None
}

impl Mixed {
    pub(super) fn new(e: &Expanded, m: &Model) -> Self {
        let mut out = Self::default();
        let mut lines = Map::new();
        let mut format = String::new();
        for l in &e.lines {
            match l.card {
                Card::Spec('F')
                    if matches!(l.text.chars().nth(16), Some('I' | 'U' | 'i' | 'u')) =>
                {
                    out.input_sites.insert(l.at);
                }
                Card::Spec('C' | 'D') => {
                    lines.insert(l.at, l.text.as_str());
                    if l.card == Card::Spec('C') {
                        out.fixed.insert(l.at);
                    }
                }
                Card::Spec('I' | 'O') => {
                    let card: Vec<_> = l.text.chars().take(80).collect();
                    if l.card == Card::Spec('I') {
                        if let Some(t) = word(&card, l.at, 7, 16) {
                            format = t.text;
                        } else if let (Some(old), Some(new)) =
                            (word(&card, l.at, 21, 30), word(&card, l.at, 49, 62))
                        {
                            out.input_sites.insert(l.at);
                            out.aliases.insert((format.clone(), old.text), new);
                        }
                    } else if word(&card, l.at, 7, 16).is_none()
                        && let Some(t) = word(&card, l.at, 30, 43)
                    {
                        let mut field = t;
                        if let Some((base, index)) = field.text.split_once('(')
                            && !base.is_empty()
                            && index.ends_with(')')
                        {
                            field.text = base.to_owned();
                        }
                        out.outputs.push(field);
                    }
                }
                _ => (),
            }
        }
        for d in &m.defs {
            if d.kind == Type::File
                && !d.fixed
                && !d.has("PRINTER")
                && !d.has("WORKSTN")
                && d.key("USAGE")
                    .is_none_or(|k| k.args.iter().any(|a| a.is("*INPUT") || a.is("*UPDATE")))
            {
                out.input_sites.insert(d.tok.at);
            }
            let mut add = |f: &Def| {
                if f.kind == Type::Field
                    && let Some(ty) = declared(f, &lines)
                {
                    let k = (f.scope, f.name.clone());
                    if f.has("DIM") {
                        out.arrays.insert(k.clone());
                    }
                    out.fields.insert(k, (ty, f.tok.clone()));
                }
            };
            add(d);
            if d.kind == Type::Interface || d.kind == Type::Ds && !qualified(d) {
                for member in &d.members {
                    add(member);
                }
            }
        }
        let mut current = None;
        for c in &m.calcs {
            match c.toks.as_slice() {
                [op, name] if op.is("KLIST") => {
                    let id = (c.scope, name.text.clone());
                    out.lists.insert(id.clone(), vec![]);
                    current = Some(id);
                }
                [op, ..] if op.is("KFLD") && out.fixed.contains(&op.at) => {
                    // Factor 2 can hold a null indicator. Only the result names the key.
                    if let Some(field) = c.toks.iter().find(|t| t.column >= 50)
                        && let Some(id) = &current
                        && id.0 == c.scope
                        && let Some(list) = out.lists.get_mut(id)
                    {
                        list.push(field.clone());
                    }
                }
                _ => current = None,
            }
        }
        out
    }
    fn select_inputs(&mut self, inputs: &[Input], globals: &Names) {
        // Recovery heuristic for inconsistent external descriptions only.
        // Do not widen a declared scalar or change representation or scale.
        let mut chosen = Map::new();
        for Input {
            name,
            ty: shape,
            site: tok,
            ..
        } in inputs
        {
            let Shape::Scalar(ty) = shape else { continue };
            if globals.get(name).is_some_and(|n| n.like.is_some()) {
                continue;
            }
            let slot = chosen.entry(name).or_insert((ty, tok));
            // Keep output-only declarations available to LIKE as a fallback.
            if !self.input_sites.contains(&tok.at) {
                continue;
            }
            if !self.input_sites.contains(&slot.1.at) {
                *slot = (ty, tok);
                continue;
            }
            let wider = match (ty, slot.0) {
                (Ty::Char(a), Ty::Char(b)) => a > b,
                (Ty::Packed(a, s), Ty::Packed(b, t)) | (Ty::Decimal(a, s), Ty::Decimal(b, t)) => {
                    s == t && a > b
                }
                _ => false,
            };
            if wider {
                *slot = (ty, tok);
            }
        }
        for (name, (ty, tok)) in chosen {
            self.structure_field(None, name.clone(), ty, tok);
        }
    }
    pub(super) fn scalar_at(&self, scope: Scope, name: &str, at: (usize, usize)) -> Option<&Ty> {
        let (ty, t) = get(&self.fields, scope, name)?;
        (t.at == at && !self.arrays.contains(&(scope, name.into()))).then_some(ty)
    }
    pub(super) fn is_list(&self, scope: Scope, name: &str) -> bool {
        get(&self.lists, scope, name).is_some()
    }
    pub(super) fn structure_field(&mut self, scope: Scope, name: String, ty: &Ty, tok: &Tok) {
        self.fields
            .entry((scope, name))
            .or_insert_with(|| (ty.clone(), tok.clone()));
    }
    pub(super) fn file_keys(&mut self, d: &Def, format: &str, layout: &Layout) {
        let keys: Vec<_> = layout
            .keys
            .iter()
            .map(|k| layout.fields.get(k).cloned())
            .collect();
        for name in [&d.name, format] {
            let key = (d.scope, name.to_string());
            self.owners
                .entry(key.clone())
                .and_modify(|owner| {
                    if owner.as_ref() != Some(&d.name) {
                        *owner = None;
                    }
                })
                .or_insert_with(|| Some(d.name.clone()));
            let entry = self.keys.entry(key);
            entry
                .and_modify(|old| {
                    if *old != keys {
                        old.clear()
                    }
                })
                .or_insert_with(|| keys.clone());
        }
    }
}
pub(super) fn describe(ty: &Ty) -> String {
    match ty {
        Ty::Char(n) => format!("CHAR({n})"),
        Ty::Decimal(n, s) => format!("ZONED({n}:{s})"),
        Ty::Packed(n, s) => format!("PACKED({n}:{s})"),
        _ => format!("{ty:?}"),
    }
}
// Parenthesized expressions are converted to the target key type. The
// stricter option still allows shorter values that fit without truncation.
fn convertible(actual: &Ty, expected: &Ty, strict: bool) -> bool {
    match (actual, expected) {
        (Ty::Char(n), Ty::Char(m)) => !strict || n <= m,
        (Ty::Decimal(n, s) | Ty::Packed(n, s), Ty::Decimal(m, t) | Ty::Packed(m, t)) => {
            !strict || (s <= t && n - s <= m - t)
        }
        _ => false,
    }
}

impl Rules<'_> {
    pub(super) fn input_name(&self, d: &Def, format: &str, field: &str) -> (String, Option<Tok>) {
        let normal = prefixed(d, field, false);
        let alias = self
            .mixed
            .aliases
            .get(&(format.into(), field.into()))
            .or_else(|| self.mixed.aliases.get(&(format.into(), normal.clone())))
            .cloned();
        let name = alias.as_ref().map_or(normal, |a| a.text.clone());
        (name, alias)
    }
    pub(super) fn reference_width(
        &mut self,
        scope: Scope,
        actual: &Tok,
        proto: &Def,
        param: &Def,
        index: usize,
    ) {
        if param.fixed
            || ["CONST", "VALUE", "DIM", "VARYING", "CCSID"]
                .iter()
                .any(|k| param.has(k))
            || param
                .key("OPTIONS")
                .is_some_and(|k| k.args.iter().any(|t| t.is("*VARSIZE")))
        {
            return;
        }
        let Some([len]) = param.key("CHAR").map(|k| k.args.as_slice()) else {
            return;
        };
        let Ok(required) = len.text.parse::<usize>() else {
            return;
        };
        let Some(name) = self.lookup(scope, &actual.text) else {
            return;
        };
        let [at] = name.seen.as_slice() else { return };
        if !name.array
            && name.real
            && let Some(Ty::Char(width)) = self.mixed.scalar_at(scope, &actual.text, *at)
            && *width < required
        {
            self.report("short-reference-argument", None, Certainty::Definite, actual,
                format!("{} has CHAR({width}). Parameter {} of {} requires at least CHAR({required}) by reference.", actual.text,index+1,proto.name),
                "Pass a sufficiently large field and verify the called program's parameter layout.".into(),
                Some(param.tok.at));
        }
    }

    fn input_type(&mut self, input: Input, roots: &mut Map<String, (Shape, Tok)>) {
        let Input {
            file,
            format,
            field,
            name,
            ty,
            site: t,
        } = input;
        if !self.mixed.input_sites.contains(&t.at) {
            return;
        }
        let (other, prior) = roots.entry(name.clone()).or_insert_with(|| {
            match self.mixed.fields.get(&(None, name.clone())) {
                Some((scalar, site))
                    if !self.mixed.input_sites.contains(&site.at)
                        || matches!(ty, Shape::Scalar(_)) =>
                {
                    (Shape::Scalar(scalar.clone()), site.clone())
                }
                _ => (ty.clone(), t.clone()),
            }
        });
        if let Some((code, derived)) = conflict(other, &ty) {
            let msg = format!(
                "{file}/{format}.{field} is {} but {name} is {}.",
                ty.describe(),
                other.describe()
            );
            let prior = prior.clone();
            // One shared definition can invalidate several input specifications.
            if derived && self.mixed.reported_definitions.insert(name.clone()) {
                self.report(
                    "input-rename-conflict",
                    Some("RNF6033"),
                    Certainty::Conditional,
                    &prior,
                    format!("The definition of {name} conflicts with an external input. {msg}"),
                    "Compare the shared field with all of its external descriptions.".into(),
                    Some(t.at),
                );
            }
            self.report(
                match code {
                    "RNF7455" | "RNF7456" => "input-field-varying",
                    "RNF7406" => "input-field-type",
                    "RNF7407" => "input-field-scale",
                    _ => "input-field-length",
                },
                Some(code),
                Certainty::Conditional,
                &t,
                format!("Input field conflicts with the shared definition. {msg}"),
                "Check this input mapping against the related declaration.".into(),
                Some(prior.at),
            );
            if derived {
                self.findings.last_mut().unwrap().occurrence = Occurrence::Derived;
            }
        }
    }
    fn compare(&mut self, scope: Scope, t: &Tok, expected: &Ty, code: &'static str, context: &str) {
        if let Some((actual, def)) = get(&self.mixed.fields, scope, &t.text)
            && !actual.same_value_type(expected)
        {
            self.report("operand-layout",Some(code),Certainty::Conditional,t,
                format!("{context} expects {} but {} is {}.",describe(expected),t.text,describe(actual)),
                "Verify the field type, length and decimal positions against the current definitions.".into(),Some(def.at));
        }
    }
    // Follow dependencies from typed roots, without recursion or a declaration-order requirement.
    fn inherit_types(&mut self) {
        let mut dependents: Scoped<Vec<(Scope, Tok)>> = Map::new();
        let visible = self.m.defs.iter().flat_map(|d| {
            let members = d.kind == Type::Interface || d.kind == Type::Ds && !qualified(d);
            std::iter::once(d).chain(d.members.iter().filter(move |_| members))
        });
        for d in visible {
            if d.kind != Type::Field {
                continue;
            }
            let Some(base) = self.lookup(d.scope, &d.name).and_then(|n| n.like.as_ref()) else {
                continue;
            };
            let scope = d.scope.filter(|id| {
                self.local
                    .get(id)
                    .is_some_and(|names| names.contains_key(base))
            });
            dependents
                .entry((scope, base.clone()))
                .or_default()
                .push((d.scope, d.tok.clone()));
        }
        let mut ready: Vec<_> = dependents
            .keys()
            .filter(|k| self.mixed.fields.contains_key(*k))
            .cloned()
            .collect();
        while let Some(key) = ready.pop() {
            let Some(children) = dependents.remove(&key) else {
                continue;
            };
            let (ty, decl) = &self.mixed.fields[&key];
            let ty = ty.clone();
            let root = self.mixed.inherited_from.get(&key).unwrap_or(decl).clone();
            for (scope, t) in children {
                let id = (scope, t.text.clone());
                if let std::collections::btree_map::Entry::Vacant(slot) =
                    self.mixed.fields.entry(id.clone())
                {
                    self.mixed.inherited_from.insert(id.clone(), root.clone());
                    slot.insert((ty.clone(), t));
                    ready.push(id);
                }
            }
        }
    }
    fn check_key(
        &mut self,
        scope: Scope,
        op: &Tok,
        key: &Tok,
        file: &Tok,
        expressions: Option<&[Tok]>,
    ) {
        let site = self.position(op);
        let list = expressions
            .is_none()
            .then(|| get(&self.mixed.lists, scope, &key.text).cloned())
            .flatten();
        let keys = get(&self.mixed.keys, scope, &file.text).cloned();
        let items = expressions
            .or(list.as_deref())
            .unwrap_or_else(|| std::slice::from_ref(key));
        let mut mismatch_seen = false;
        let context = if list.is_some() {
            format!(
                "{} via {} at {}:{}",
                file.text, key.text, site.file, site.line
            )
        } else {
            file.text.clone()
        };
        for (i, t) in items.iter().enumerate() {
            let expected = keys
                .as_ref()
                .and_then(|v| v.get(i))
                .and_then(Option::as_ref);
            let actual = get(&self.mixed.fields, scope, &t.text);
            let status = match (actual, expected) {
                _ if keys.is_none() => "unknown_target",
                (_, None) => "unknown_key_type",
                (None, _) => "unknown_operand_type",
                (Some((ty, _)), Some(want)) if ty.same_value_type(want) => "match",
                (Some((ty, _)), Some(want))
                    if expressions.is_some() && convertible(ty, want, self.m.strict_keys) =>
                {
                    "convertible"
                }
                _ => "mismatch",
            };
            let first_klist_mismatch = list.is_some() && status == "mismatch" && !mismatch_seen;
            if first_klist_mismatch {
                self.mixed.trace.klist_mismatch_uses += 1;
                mismatch_seen = true;
            } else if list.is_some() && status == "mismatch" {
                self.mixed.trace.klist_additional_mismatches += 1;
            }
            if self.mixed.trace.checks.len() < 4096 {
                let like_source = self.lookup(scope, &t.text).and_then(|n| n.like.clone());
                let type_origin = actual.map(|(_, decl)| {
                    let id = if self.mixed.fields.contains_key(&(scope, t.text.clone())) {
                        scope
                    } else {
                        None
                    };
                    self.position(
                        self.mixed
                            .inherited_from
                            .get(&(id, t.text.clone()))
                            .unwrap_or(decl),
                    )
                });
                self.mixed.trace.checks.push(crate::check::KeyCheck {
                    target_file: get(&self.mixed.owners, scope, &file.text)
                        .cloned()
                        .flatten(),
                    type_origin,
                    first_klist_mismatch,
                    like_source,
                    parenthesized: expressions.is_some(),
                    strict_keys: self.m.strict_keys,
                    operation: op.text.clone(),
                    at: site.clone(),
                    target: file.text.clone(),
                    key: if expressions.is_some() {
                        t.text.clone()
                    } else {
                        key.text.clone()
                    },
                    component: list.as_ref().map(|_| t.text.clone()),
                    ordinal: i + 1,
                    actual: actual.map(|(ty, _)| describe(ty)),
                    expected: expected.map(describe),
                    declared_at: actual.map(|(_, d)| self.position(d)),
                    status,
                });
            } else {
                self.mixed.trace.omitted += 1;
            }
            if let Some(ty) = expected
                && status == "mismatch"
            {
                let code = if list.is_some() { "RNF7073" } else { "RNF7078" };
                self.compare(scope, t, ty, code, &context);
                if list.is_some()
                    && let Some(f) = self.findings.last_mut()
                {
                    f.used_at = Some(site.clone());
                    if !self
                        .mixed
                        .compared
                        .insert((f.at.clone(), scope, file.text.clone()))
                    {
                        f.occurrence = Occurrence::Repeated;
                    }
                }
            }
        }
    }
    pub(super) fn mixed_checks(&mut self, inputs: Vec<Input>) {
        // External roots must be available before resolving DEFINE/LIKE, but
        // each file mapping is validated only after the aliases have types.
        self.mixed.select_inputs(&inputs, &self.global);
        self.inherit_types();
        let mut roots = Map::new();
        for input in inputs {
            self.input_type(input, &mut roots);
        }
        for t in self.mixed.outputs.clone() {
            self.field_operand(&t, None, "O specification");
        }
        for c in self.m.calcs.iter().filter(|c| !c.sql) {
            let Some(op) = c.toks.first() else { continue };
            let fixed = self.mixed.fixed.contains(&op.at);
            let scope = c.scope;
            if fixed && op.is("KFLD") {
                if let Some(t) = c.toks.iter().find(|t| t.column >= 50) {
                    self.field_operand(t, scope, "KFLD");
                }
            } else if fixed && op.is("TIME") {
                if let Some(t) = c.toks.iter().find(|t| t.column >= 50)
                    && let Some((ty @ (Ty::Packed(n, s) | Ty::Decimal(n, s)), def)) =
                        get(&self.mixed.fields, scope, &t.text)
                    && (*s != 0 || !matches!(n, 6 | 12 | 14))
                {
                    self.report(
                        "time-result",
                        Some("RNF7056"),
                        Certainty::Definite,
                        t,
                        format!("TIME result {} is {}.", t.text, describe(ty)),
                        "Use a numeric result with 6, 12 or 14 digits and no decimal places."
                            .into(),
                        Some(def.at),
                    );
                }
            } else if fixed && op.is("LOOKUP") {
                if let [_, arg, array, ..] = c.toks.as_slice()
                    && arg.column < 26
                    && array.column >= 36
                    && let Some((ty, _)) = get(&self.mixed.fields, scope, &array.text)
                    && self.mixed.arrays.contains(&(
                        if self.mixed.fields.contains_key(&(scope, array.text.clone())) {
                            scope
                        } else {
                            None
                        },
                        array.text.clone(),
                    ))
                {
                    let ty = ty.clone();
                    self.compare(scope, arg, &ty, "RNF7021", &array.text);
                }
            } else if operation(&c.toks).is_some_and(|op| {
                matches!(
                    op,
                    "CHAIN" | "SETLL" | "SETGT" | "READE" | "READPE" | "DELETE"
                )
            }) {
                match operands(&c.toks) {
                    [left, rest @ ..] if left.is("(") && !fixed => {
                        let Some(end) = rest.iter().position(|t| t.is(")")) else {
                            continue;
                        };
                        let Some(file) = rest.get(end + 1).filter(|t| t.kind == Kind::Word) else {
                            continue;
                        };
                        // Only a list of plain names has statically known types here.
                        let names: Option<Vec<_>> = rest[..end]
                            .split(|t| t.is(":"))
                            .map(|part| match part {
                                [t] if t.kind == Kind::Word => Some(t.clone()),
                                _ => None,
                            })
                            .collect();
                        if let Some(names) = names
                            && let Some(key) = names.first()
                        {
                            self.check_key(scope, op, key, file, Some(&names));
                        }
                    }
                    [key, file, ..] if key.kind == Kind::Word && file.kind == Kind::Word => {
                        self.check_key(scope, op, key, file, None)
                    }
                    _ => continue,
                }
            }
        }
    }
}
