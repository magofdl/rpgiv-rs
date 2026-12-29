//! Compile-time rules. Each one cites the public rule it applies.
//!
//! IBM rules come from ILE RPG Reference SC09-2508 (keywords TEMPLATE, LIKEFILE, USROPN,
//! EXTNAME, LIKEREC) and Embedded SQL Programming (RPGPPOPT, host structure arrays).
mod eval;
mod mixed;
use super::expand::{Directive, Expanded};
use super::model::{Calc, Def, Kind, Model, Tok, Type, assigned};
use super::{Catalog, Certainty, Finding, Gap, Occurrence, Options, Position, Preprocessor};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

#[derive(Default)]
struct Name {
    prototype: bool,
    file_type: Option<(crate::Kind, usize)>,
    family: Option<eval::Family>,
    is_ds: bool,
    matching_inputs: usize,
    like_ds: Option<(Option<usize>, String)>,
    array: bool,
    eval_like: Option<(Option<usize>, Vec<Tok>)>,
    dimension: Option<u64>,
    /// Simple LIKE operand on an unambiguous visible field.
    like: Option<String>,
    /// Unresolved root after copy and catalog resolution.
    missing_like: Option<std::rc::Rc<str>>,
    template: Option<(usize, usize)>,
    /// Also declared as real storage. The compiler reports the duplicate, not this module.
    real: bool,
    seen: Vec<(usize, usize)>,
}
type Names = Map<String, Name>;
type ExternalOwners<'a> = Map<(Option<usize>, String), ((usize, usize), &'a Tok, String)>;

/// Resolve globals first. A procedure can inherit a global result, but its
/// declarations must never change the scope of a global LIKE operand.
fn resolve_likes(names: &mut Names, globals: Option<&Names>) {
    let mut dependents: Map<String, Vec<String>> = Map::new();
    let mut pending = Vec::new();
    for (field, name) in names.iter() {
        let Some(base) = &name.like else { continue };
        if names.contains_key(base) {
            dependents
                .entry(base.clone())
                .or_default()
                .push(field.clone());
        } else if let Some(global) = globals.and_then(|g| g.get(base)) {
            if let Some(root) = &global.missing_like {
                pending.push((field.clone(), root.clone()));
            }
        } else {
            pending.push((field.clone(), base.as_str().into()));
        }
    }
    // Only missing roots seed traversal. A cycle has no such root. Consume
    // each edge once, without recursing through arbitrarily long chains.
    while let Some((field, root)) = pending.pop() {
        if let Some(children) = dependents.remove(&field) {
            pending.extend(children.into_iter().map(|child| (child, root.clone())));
        }
        names.get_mut(&field).unwrap().missing_like = Some(root);
    }
}

#[derive(Default)]
struct Members {
    visible: Set<String>,
    types: Map<String, eval::Family>,
    unqualified: bool,
    ignored: Set<String>,
    complete: bool,
    external: bool,
}

struct Rules<'a> {
    structures_by_decl: Map<(usize, usize), Members>,
    // Only views whose base is demonstrably absent, keyed by expanded declaration.
    broken_views: Map<(usize, usize), Position>,
    mixed: mixed::Mixed,
    e: &'a Expanded,
    m: &'a Model,
    catalog: &'a Catalog,
    imported: Vec<(String, &'a Tok)>,
    global: Names,
    local: Map<usize, Names>,
    /// Record formats usable by LIKEREC.
    formats: Map<Option<usize>, Set<String>>,
    findings: Vec<Finding>,
    gaps: Vec<Gap>,
    /// External descriptions that were not supplied: name, reason and first use.
    absent: Map<String, (String, Position)>,
    /// First operand of each operation by name, and names passed to procedures.
    operated: Map<&'a str, Vec<(&'a Calc, &'a Tok)>>,
    passed: Map<&'a str, Vec<Option<usize>>>,
}

pub(super) fn run(
    e: &Expanded,
    m: &Model,
    catalog: &Catalog,
    options: &Options,
    target: &super::Target,
    object: Option<super::ObjectType>,
) -> (Vec<Finding>, Vec<Gap>, super::KeyTrace) {
    let mut r = Rules {
        structures_by_decl: Map::new(),
        broken_views: Map::new(),
        mixed: mixed::Mixed::new(e, m),
        e,
        m,
        catalog,
        imported: vec![],
        global: Names::new(),
        local: Map::new(),
        formats: Map::new(),
        findings: vec![],
        gaps: vec![],
        absent: Map::new(),
        operated: Map::new(),
        passed: Map::new(),
    };
    for calc in m.calcs.iter().filter(|c| !c.sql) {
        let args = operands(&calc.toks);
        if operation(&calc.toks).is_some()
            && let Some(tok) = args.first()
        {
            r.operated.entry(&tok.text).or_default().push((calc, tok));
        }
        for (tok, function) in uses(args) {
            if !function.is_empty() && !function.starts_with('%') {
                r.passed.entry(&tok.text).or_default().push(calc.scope);
            }
        }
    }
    if object == Some(super::ObjectType::Module) {
        for keyword in &m.program_only {
            r.report(
                "module-dftactgrp",
                Some("RNF1324"),
                Certainty::Definite,
                keyword,
                format!("{} applies to program creation and is invalid for a module.",keyword.text),
                "Remove program-only keywords from the module control options or guard it for program builds."
                    .into(),
                None,
            );
        }
    }
    for key in &m.invalid_keywords {
        r.report(
            "keyword-operand",
            None,
            Certainty::Definite,
            key,
            format!("Invalid operand for {}.", key.text),
            format!(
                "Check the parameter type and permitted range for {}.",
                key.text
            ),
            None,
        );
    }
    for key in &m.invalid_controls {
        r.report(
            "control-operand",
            None,
            Certainty::Definite,
            key,
            format!("Invalid control operand for {}.", key.text),
            format!(
                "Check the allowed values for {} in the ILE RPG Reference.",
                key.text
            ),
            None,
        );
    }
    for extra in &m.sql_trailing {
        r.gaps.push(Gap::new(
            "sql-trailing-code",
            "The SQL precompiler may omit code after the SQL terminator on this line.".into(),
            "Move the following code to its own line and inspect the generated RPG.",
            vec![],
            Some(r.position(extra)),
        ));
    }
    for open in &m.unclosed_fixed {
        r.report(
            "missing-right-parenthesis",
            Some("RNF0312"),
            Certainty::Definite,
            open,
            "This opening parenthesis has no matching close in the extended calculation.".into(),
            "Close the expression on this card or a continuation before the next statement.".into(),
            None,
        );
    }
    for extra in &m.trailing {
        r.report(
            "trailing-statement",
            Some("RNF5508"),
            Certainty::Conditional,
            extra,
            "Another token follows a free-form statement on the same line.".into(),
            "Place the next statement on its own line and check the target compiler.".into(),
            None,
        );
    }
    // ILE RPG Reference, Free-Form Procedure Statement. Data EXPORT has different syntax.
    for paren in &m.procedure_export_args {
        r.report(
            "procedure-export-argument",
            Some("RNF1507"),
            Certainty::Definite,
            paren,
            "EXPORT takes no argument on DCL-PROC.".into(),
            "Use plain EXPORT. Specify the external name or *DCLCASE on EXTPROC in the matching prototype.".into(),
            None,
        );
    }
    for (message, at) in &m.problems {
        r.findings.push(Finding {
            occurrence: Occurrence::Primary,
            used_at: None,
            rule: "structure",
            ibm_message: None,
            certainty: Certainty::Definite,
            message: message.clone(),
            action: "Correct the statement or block before compiling.".into(),
            at: at.clone(),
            declared_at: None,
        });
    }
    for def in &m.defs {
        if def.scope.is_none()
            && def.kind == Type::Field
            && m.page_fields.contains(&def.name)
            && (m.fractional.contains(&def.name)||def.key("PACKED").or_else(||def.key("ZONED")).is_some_and(|key|matches!(key.args.as_slice(),[_,sep,scale] if sep.is(":")&&scale.text.parse::<u32>().is_ok_and(|n|n>0))))
        {
            r.report(
                "page-scale",
                None,
                Certainty::Definite,
                &def.tok,
                format!("Output field {} has fractional digits.", def.name),
                "Use zero decimal places for page numbering.".into(),
                None,
            );
        }
        r.declare(def);
    }
    // File fields are compared with template subfields, which may come from EXTNAME.
    r.prototype_collisions();
    r.structures();
    let inputs = r.files();
    r.check_arguments();
    r.references();
    r.mixed_checks(inputs);
    resolve_likes(&mut r.global, None);
    for names in r.local.values_mut() {
        resolve_likes(names, Some(&r.global));
    }
    r.dependent_likes();
    r.eval_checks();
    for calc in &m.calcs {
        if calc.sql {
            r.sql_naming(&calc.toks, target.naming);
            r.sql(calc);
        } else {
            r.calculation(calc);
        }
    }
    r.preprocessor(options);
    r.finish();
    r.environment(target);
    (r.findings, r.gaps, r.mixed.trace)
}

/// Head words of an expression with the function that directly encloses each one.
fn uses(toks: &[Tok]) -> Vec<(&Tok, &str)> {
    let mut stack = vec![""];
    let mut out = vec![];
    for (i, t) in toks.iter().enumerate() {
        let previous = i.checked_sub(1).map(|i| &toks[i]);
        if t.is("(") {
            stack.push(match previous {
                Some(p) if p.kind == Kind::Word => p.text.as_str(),
                // A plain group belongs to the function that contains it.
                _ => stack[stack.len() - 1],
            });
        } else if t.is(")") {
            if stack.len() > 1 {
                stack.pop();
            }
        } else if t.kind == Kind::Word
            && !t.text.starts_with(['%', '*'])
            && !previous.is_some_and(|p| p.is("."))
        {
            out.push((t, stack[stack.len() - 1]));
        }
    }
    out
}
fn qualified(def: &Def) -> bool {
    ["QUALIFIED", "LIKEDS", "LIKEREC"]
        .iter()
        .any(|k| def.has(k))
}
/// Apply PREFIX(text) or PREFIX(text:n) to an external name.
pub(super) fn prefixed(def: &Def, field: &str, alias: bool) -> String {
    let Some(key) = def.key("PREFIX") else {
        return field.into();
    };
    let prefix = key.args.first().map_or("", |t| t.text.as_str());
    let drop = key
        .args
        .iter()
        .find(|t| t.kind == Kind::Number)
        .and_then(|t| t.text.parse().ok())
        .unwrap_or(0);
    let rest: String = field.chars().skip(if alias { 0 } else { drop }).collect();
    format!("{prefix}{rest}").to_uppercase()
}
/// The limit applies to implicit input names, not to RPG identifiers in general.
pub(super) fn overlong_input_prefix(d: &Def, name: &str) -> bool {
    d.kind == Type::File
        && d.scope.is_none()
        && !d.fixed
        && d.has("PREFIX")
        && !d.has("QUALIFIED")
        && !d.has("TEMPLATE")
        && !["PRINTER", "WORKSTN", "SEQ", "SPECIAL"]
            .iter()
            .any(|k| d.has(k))
        && d.key("USAGE")
            .is_none_or(|k| k.args.iter().any(|a| a.is("*INPUT") || a.is("*UPDATE")))
        && name.chars().count() > 14
}

fn invalid_external_name(name: &str) -> bool {
    name.is_empty()
        || name.chars().count() > 4096
        || name.chars().enumerate().any(|(i, c)| {
            c.is_ascii()
                && !(c.is_ascii_alphabetic()
                    || matches!(c, '@' | '#' | '$')
                    || i > 0 && (c.is_ascii_digit() || c == '_'))
        })
        || matches!(
            name,
            "UDATE"
                | "UMONTH"
                | "UYEAR"
                | "UDAY"
                | "PAGE"
                | "PAGE1"
                | "PAGE2"
                | "PAGE3"
                | "PAGE4"
                | "PAGE5"
                | "PAGE6"
                | "PAGE7"
        )
}
const OPERATIONS: [&str; 46] = [
    "ACQ",
    "BEGSR",
    "CALLP",
    "CHAIN",
    "CLEAR",
    "CLOSE",
    "COMMIT",
    "DEALLOC",
    "DELETE",
    "DOU",
    "DOW",
    "DSPLY",
    "DUMP",
    "ELSE",
    "ELSEIF",
    "ENDSR",
    "EVAL",
    "EVAL-CORR",
    "EVALR",
    "EXFMT",
    "EXSR",
    "FEOD",
    "FOR",
    "FOR-EACH",
    "FORCE",
    "IF",
    "IN",
    "LEAVE",
    "ON-ERROR",
    "OPEN",
    "OUT",
    "POST",
    "READ",
    "READC",
    "READE",
    "READP",
    "READPE",
    "REL",
    "RESET",
    "RETURN",
    "ROLBK",
    "SETGT",
    "SETLL",
    "SND-MSG",
    "TEST",
    "WHEN",
];
/// Operations that change or name something without evaluating it as an operand.
const NAMING: [&str; 5] = ["EXSR", "BEGSR", "ENDSR", "DEFINE", "GOTO"];
pub(super) fn operation(toks: &[Tok]) -> Option<&str> {
    let first = toks.first()?;
    let known = OPERATIONS.contains(&first.text.as_str())
        || matches!(
            first.text.as_str(),
            "UNLOCK" | "UPDATE" | "WRITE" | "DEFINE" | "GOTO"
        );
    (known && !assigned(toks)).then_some(first.text.as_str())
}
/// Operands of a calculation, without its operation and extender such as `chain(ne)`.
pub(super) fn operands(toks: &[Tok]) -> &[Tok] {
    if operation(toks).is_none() {
        return toks;
    }
    &toks[if extender(toks).is_some() { 4 } else { 1 }..]
}

pub(super) fn extender(toks: &[Tok]) -> Option<&str> {
    (toks.len() > 4
        && toks[1].at == toks[0].at
        && toks[1].column == toks[0].column + toks[0].text.len()
        && toks[1].is("(")
        && toks[3].is(")")
        && toks[2].text.chars().all(|c| "AEHKMNPRTUXDZ".contains(c)))
    .then(|| toks[2].text.as_str())
}

impl<'a> Rules<'a> {
    fn position(&self, t: &Tok) -> Position {
        self.e.position(t.at, t.column)
    }
    #[allow(clippy::too_many_arguments)]
    fn report(
        &mut self,
        rule: &'static str,
        ibm_message: Option<&'static str>,
        certainty: Certainty,
        tok: &Tok,
        message: String,
        action: String,
        declared_at: Option<(usize, usize)>,
    ) {
        let at = self.position(tok);
        self.findings.push(Finding {
            occurrence: Occurrence::Primary,
            used_at: None,
            rule,
            ibm_message,
            certainty,
            message,
            action,
            at,
            declared_at: declared_at.map(|at| self.e.position(at, 1)),
        });
    }
    /// Certainty of a claim that some statement is absent from the unit.
    fn absence(&self) -> (Certainty, String) {
        match self.e.missing.len() {
            0 => (Certainty::Definite, String::new()),
            n => (
                Certainty::Conditional,
                format!(" {n} copy members are missing and were not searched."),
            ),
        }
    }
    fn add(&mut self, scope: Option<usize>, name: &str, template: bool, at: (usize, usize)) {
        if name.is_empty() {
            return;
        }
        let names = match scope {
            None => &mut self.global,
            Some(p) => self.local.entry(p).or_default(),
        };
        let entry = names.entry(name.into()).or_default();
        entry.seen.push(at);
        if template {
            entry.template.get_or_insert(at);
        } else {
            entry.real = true;
        }
    }
    fn declare_variable(&mut self, scope: Option<usize>, def: &Def, template: bool) {
        self.add(scope, &def.name, template, def.tok.at);
        if def.kind == Type::Ds || def.has("LIKEDS") {
            let names = match scope {
                Some(id) => self.local.get_mut(&id),
                None => Some(&mut self.global),
            };
            if let Some(name) = names.and_then(|m| m.get_mut(&def.name)) {
                name.is_ds = true;
                name.array = def.has("DIM");
                if let Some(key) = def.key("LIKEDS")
                    && let [base] = key.args.as_slice()
                {
                    name.like_ds = Some((scope, base.text.clone()));
                }
            }
        }
        // Bind an explicit LIKE while only visible declarations are present.
        // Implicit file inputs added later cannot erase this dependency.
        if matches!(def.kind, Type::Field | Type::Prototype) {
            let names = match scope {
                Some(p) => self.local.get_mut(&p),
                None => Some(&mut self.global),
            };
            if let Some(name) = names.and_then(|names| names.get_mut(&def.name)) {
                name.prototype = def.kind == Type::Prototype;
                if name.prototype && (def.has("EXTPGM") || def.has("OVERLOAD") || def.has("DIM")) {
                    return;
                }
                name.array = def.has("DIM");
                name.family = eval::scalar_type(def);
                if let Some(k) = def.key("LIKE")
                    && k.args.len() <= 3
                {
                    name.eval_like = Some((scope, k.args.clone()));
                }
                if name.prototype {
                    return;
                }
                name.like = match def.key("LIKE").map(|k| k.args.as_slice()) {
                    Some([base])
                        if name.seen.len() == 1
                            && base.kind == Kind::Word
                            && !base.text.starts_with('*') =>
                    {
                        Some(base.text.clone())
                    }
                    _ => None,
                };
            }
        }
        if !template
            && matches!(def.kind, Type::Field | Type::Ds)
            && let Some(dim) = def.key("DIM")
            && let [n] = dim.args.as_slice()
            && n.kind == Kind::Number
            && let Ok(bound) = n.text.parse::<u64>()
            && bound > 0
        {
            let names = match scope {
                Some(id) => self.local.get_mut(&id),
                None => Some(&mut self.global),
            };
            if let Some(name) = names.and_then(|names| names.get_mut(&def.name)) {
                name.dimension = Some(bound);
            }
        }
    }
    fn declare(&mut self, def: &Def) {
        if def.kind == Type::File {
            return;
        }
        let template = def.has("TEMPLATE");
        // An interface repeats the procedure name. Only its parameters are variables.
        if def.kind != Type::Interface {
            self.declare_variable(def.scope, def, template);
        }
        let visible = match def.kind {
            Type::Ds | Type::Enum => !qualified(def),
            Type::Interface => true,
            _ => false,
        };
        if visible {
            for member in &def.members {
                self.declare_variable(def.scope, member, template);
            }
        }
    }
    fn lookup(&self, scope: Option<usize>, name: &str) -> Option<&Name> {
        scope
            .and_then(|p| self.local.get(&p))
            .and_then(|names| names.get(name))
            .or_else(|| self.global.get(name))
    }
    fn template(&self, scope: Option<usize>, name: &str) -> Option<(usize, usize)> {
        self.lookup(scope, name)
            .filter(|n| !n.real)
            .and_then(|n| n.template)
    }

    // External names ------------------------------------------------------------------

    /// File and record format named by EXTNAME or EXTDESC, reporting invalid literals.
    fn external(&mut self, def: &Def, key: &str) -> Option<(String, Option<String>)> {
        let args = match def.key(key) {
            Some(k) => &k.args,
            None => return Some((def.name.clone(), None)),
        };
        let value = |t: &Tok| -> Option<(String, bool)> {
            if t.kind == Kind::Text {
                return Some((t.text.clone(), true));
            }
            if def.fixed {
                return Some((t.text.clone(), false));
            }
            let constant = self
                .m
                .defs
                .iter()
                .find(|d| d.kind == Type::Constant && d.name == t.text)?;
            let text = constant
                .keys
                .iter()
                .flat_map(|k| &k.args)
                .find(|t| t.kind == Kind::Text)?;
            Some((text.text.clone(), true))
        };
        let first = args.first()?.clone();
        let Some((name, literal)) = value(&first) else {
            let (certainty, note) = self.absence();
            self.report(
                "external-name-constant",
                Some("RNF0202"),
                certainty,
                &first,
                format!(
                    "{key}({}) needs a literal or a named constant in free form.{note}",
                    first.text
                ),
                format!(
                    "Write {key}('{}') if that is the external object name.",
                    first.text
                ),
                None,
            );
            return None;
        };
        let format = args
            .iter()
            .skip(1)
            .find(|t| t.kind != Kind::Symbol && !t.text.starts_with('*'))
            .and_then(value)
            .map(|f| f.0);
        // Names in double quotes are extended names and may contain lowercase letters.
        if literal && !name.contains('"') && name != name.to_uppercase() {
            let upper = name.to_uppercase();
            self.report(
                "external-name-case",
                Some(if key == "EXTNAME" {
                    "RNF3523"
                } else {
                    "RNF2120"
                }),
                Certainty::Definite,
                &first,
                format!("{key}('{name}') is a literal, so the compiler looks for that exact case."),
                format!("Write {key}('{upper}'), after confirming the object name."),
                None,
            );
        }
        let file = name
            .split('/')
            .map(|part| part.trim_matches('"'))
            .collect::<Vec<_>>()
            .join("/");
        Some((file.to_uppercase(), format.map(|f| f.to_uppercase())))
    }
    fn describe(&mut self, file: &str, tok: &Tok) -> Option<Vec<(String, Vec<String>)>> {
        match self.catalog.formats(file) {
            Ok(formats) => Some(formats),
            Err(reason) => {
                let at = self.position(tok);
                self.absent
                    .entry(file.into())
                    .and_modify(|(_, prior)| {
                        if at.expansion_order().cmp(prior.expansion_order()).is_lt() {
                            *prior = at.clone();
                        }
                    })
                    .or_insert((reason, at));
                None
            }
        }
    }

    // Files ---------------------------------------------------------------------------

    fn files(&mut self) -> Vec<mixed::Input> {
        let mut inputs = Vec::new();
        let m = self.m;
        for def in m.defs.iter().filter(|d| d.kind == Type::File) {
            let template = def.has("TEMPLATE");
            if template {
                self.template_file(def);
            } else if def.has("USROPN") {
                self.user_open(def);
            }
            if def.has("LIKEFILE") {
                self.like_file(def);
                continue;
            }
            // `disk(100)` and `printer(132)` are program-described.
            let described = |k: &str| {
                def.key(k)
                    .is_none_or(|k| k.args.first().is_none_or(|t| t.is("*EXT")))
            };
            let external = if def.fixed {
                def.external
            } else {
                ["DISK", "PRINTER", "WORKSTN", "SEQ", "SPECIAL"]
                    .iter()
                    .all(|k| described(k))
            };
            if !external {
                continue;
            }
            let Some((file, _)) = self.external(def, "EXTDESC") else {
                continue;
            };
            let renamed: Vec<(&str, &str)> = def
                .keys
                .iter()
                .filter(|k| k.name == "RENAME" && k.args.len() >= 3)
                .map(|k| (k.args[0].text.as_str(), k.args[2].text.as_str()))
                .collect();
            for (_, new) in &renamed {
                self.formats
                    .entry(def.scope)
                    .or_default()
                    .insert((*new).into());
            }
            let Some(formats) = self.describe(&file, &def.tok) else {
                continue;
            };
            for (old, _) in &renamed {
                if !formats.iter().any(|(f, _)| f == old) {
                    self.report(
                        "record-format",
                        None,
                        Certainty::Definite,
                        &def.tok,
                        format!("RENAME names {old}, which is not a record format of {file}."),
                        "Correct RENAME or supply the current file description.".into(),
                        None,
                    );
                }
            }
            for (format, fields) in formats {
                let internal = renamed
                    .iter()
                    .find(|(old, _)| *old == format)
                    .map_or(format.clone(), |(_, new)| (*new).into());
                self.formats
                    .entry(def.scope)
                    .or_default()
                    .insert(internal.clone());
                let listed = |k: &str| {
                    def.key(k)
                        .map(|k| k.args.iter().any(|t| t.is(format.as_str())))
                };
                if listed("IGNORE") == Some(true) || listed("INCLUDE") == Some(false) {
                    continue;
                }
                if template {
                    continue;
                }
                let layout = self.catalog.layout(&file, &format, 0);
                self.mixed.file_keys(def, &internal, &layout);
                // Local and qualified files still have keys, but no implicit fields.
                if def.scope.is_some() || def.has("QUALIFIED") {
                    continue;
                }
                for field in fields {
                    let (visible, alias) = self.input_name(def, &internal, &field);
                    if alias.is_none() && overlong_input_prefix(def, &visible) {
                        self.report("input-prefix-length",Some("RNF4307"),Certainty::Conditional,&def.tok,
                            format!("{file}/{format}.{field} becomes {visible} after PREFIX ({} characters). The implicit input name exceeds 14 characters and is not defined.",visible.chars().count()),
                            "Shorten PREFIX or replace leading characters with PREFIX(text:n). Check every field in the format.".into(),None);
                        continue;
                    }
                    self.file_field(def, &file, &visible);
                    let ty = eval::external(&layout, &field);
                    // An explicit declaration and additional file inputs can share
                    // storage. Only retain a family when every input agrees.
                    if let Some(ty) = ty
                        && let Some(n) = self.global.get_mut(&visible)
                        && n.seen.len() == n.matching_inputs + 2
                        && n.family == Some(ty)
                        && n.file_type.is_none()
                        && n.real
                        && !n.array
                        && !n.prototype
                        && n.eval_like.is_none()
                    {
                        n.matching_inputs += 1;
                    }
                    self.bind_external(def.scope, &visible, ty);
                    if let Some(ty) = layout.fields.get(&field)
                        && let Some(n) = self.global.get_mut(&visible)
                    {
                        n.file_type = match &n.file_type {
                            None if n.seen.len() == 1 && n.real => Some((ty.clone(), 1)),
                            Some((first, count)) if first == ty && n.seen.len() == count + 1 => {
                                Some((ty.clone(), count + 1))
                            }
                            _ => None,
                        };
                    }
                    if let Some(ty) = mixed::input_shape(&layout, &field, self.m) {
                        let site = alias.unwrap_or_else(|| def.tok.clone());
                        inputs.push(mixed::Input {
                            file: def.name.clone(),
                            format: internal.clone(),
                            field,
                            name: visible,
                            ty,
                            site,
                        });
                    }
                }
            }
        }
        inputs
    }
    fn file_field(&mut self, def: &Def, file: &str, field: &str) {
        if let Some(at) = self.template(def.scope, field) {
            self.report(
                "file-field-is-template",
                Some("RNF0655"),
                Certainty::Conditional,
                &def.tok,
                format!(
                    "File {} brings field {field} from {file}, but {field} is also a template name. A template has no storage for file input or output.",
                    def.name
                ),
                "Qualify the template data structure, add PREFIX, or use a TEMPLATE file. Confirm against the compile listing.".into(),
                Some(at),
            );
        } else {
            self.add(def.scope, field, false, def.tok.at);
        }
    }
    fn template_file(&mut self, def: &Def) {
        // "Keywords that are not inherited by LIKEFILE definitions are not allowed for a
        // template file." RENAME, PREFIX, BLOCK and EXTDESC are inherited, so they are valid.
        const NOT_INHERITED: [&str; 14] = [
            "COMMIT", "DEVID", "EXTIND", "INDDS", "INFDS", "INFSR", "OFLIND", "PLIST", "PRTCTL",
            "RECNO", "SAVEDS", "SAVEIND", "SLN", "USROPN",
        ];
        for key in def.keys.iter() {
            if NOT_INHERITED.contains(&key.name.as_str()) {
                self.report(
                    "template-file-keyword",
                    None,
                    Certainty::Definite,
                    &def.tok,
                    format!("Template file {} cannot specify {}.", def.name, key.name),
                    format!(
                        "Move {} to the files that use LIKEFILE({}).",
                        key.name, def.name
                    ),
                    None,
                );
            }
        }
        let used = self.operated.get(def.name.as_str()).cloned();
        for (calc, tok) in used.unwrap_or_default() {
            if tok.kind == Kind::Word && !self.shadowed(def, calc.scope) {
                self.report(
                    "template-file-use",
                    Some("RNF0655"),
                    Certainty::Definite,
                    tok,
                    format!("{} is a template file and has no data path.", def.name),
                    format!(
                        "Declare a real file with LIKEFILE({}) and use it here.",
                        def.name
                    ),
                    Some(def.tok.at),
                );
            }
        }
    }
    /// A procedure can declare its own file with the same name.
    fn shadowed(&self, def: &Def, scope: Option<usize>) -> bool {
        if def.scope.is_some() {
            return def.scope != scope;
        }
        scope.is_some()
            && self
                .m
                .defs
                .iter()
                .any(|d| d.kind == Type::File && d.scope == scope && d.name == def.name)
    }
    fn user_open(&mut self, def: &Def) {
        let name = def.name.as_str();
        let opened = self.operated.get(name).is_some_and(|used| {
            used.iter().any(|(calc, _)| {
                operation(&calc.toks) == Some("OPEN") && !self.shadowed(def, calc.scope)
            })
        });
        if opened {
            return;
        }
        let passed = self
            .passed
            .get(name)
            .is_some_and(|scopes| scopes.iter().any(|s| !self.shadowed(def, *s)));
        let (mut certainty, mut note) = self.absence();
        if passed {
            certainty = Certainty::Conditional;
            note += " The file is passed to a procedure that may open it.";
        }
        self.report(
            "usropn-without-open",
            Some("RNF7062"),
            certainty,
            &def.tok,
            format!("File {} has USROPN, but this unit has no OPEN for it.{note}", def.name),
            "If the unit only needs its layout, replace the file with a TEMPLATE definition. If it does the I/O, open it where the design requires. Do not add an OPEN only to silence the message.".into(),
            None,
        );
    }
    fn check_arguments(&mut self) {
        let mut files = Map::new();
        let mut prototypes = Map::new();
        for d in &self.m.defs {
            match d.kind {
                Type::File => {
                    files.insert((d.scope, d.name.as_str()), d);
                }
                Type::Interface => {
                    for member in &d.members {
                        if member.has("LIKEFILE") {
                            files.insert((d.scope, member.name.as_str()), member);
                        }
                    }
                }
                Type::Prototype => {
                    prototypes.insert((d.scope, d.name.as_str()), d);
                }
                _ => (),
            }
        }
        let file = |scope, name: &str| {
            files
                .get(&(scope, name))
                .or_else(|| files.get(&(None, name)))
                .copied()
        };
        for calc in self.m.calcs.iter().filter(|c| !c.sql) {
            // Each open parenthesis tracks its own parameter index so nested
            // expressions do not shift the caller's argument positions.
            let mut stack = Vec::new();
            for (i, tok) in calc.toks.iter().enumerate() {
                if tok.is("(") {
                    let proto = i.checked_sub(1).and_then(|j| {
                        let word = &calc.toks[j];
                        if word.kind != Kind::Word {
                            return None;
                        }
                        let name = word.text.as_str();
                        prototypes
                            .get(&(calc.scope, name))
                            .or_else(|| prototypes.get(&(None, name)))
                            .copied()
                    });
                    let builtin = i.checked_sub(1).map(|j| &calc.toks[j]);
                    stack.push((proto, builtin, 0usize, i + 1));
                    continue;
                }
                if !tok.is(")") && !tok.is(":") {
                    continue;
                }
                let Some((proto, builtin, index, start)) = stack.pop() else {
                    continue;
                };
                if tok.is(":") {
                    stack.push((proto, builtin, index + 1, i + 1));
                }
                let arg = &calc.toks[start..i];
                if builtin.is_some_and(|t| t.is("%DIV")) {
                    self.div_operand(calc.scope, arg, index);
                } else if builtin.is_some_and(|t| t.is("%SUBST")) && index == 0 {
                    self.subst_operand(calc.scope, arg);
                }
                let Some(proto) = proto else { continue };
                let Some(param) = proto.members.get(index) else {
                    continue;
                };
                if param.has("CONST") && !param.has("OPTIONS") {
                    self.const_argument(calc.scope, arg, proto, param, index);
                } else if let [actual] = arg
                    && actual.kind == Kind::Word
                {
                    self.reference_width(calc.scope, actual, proto, param, index);
                }
                let Some(parent) = param.key("LIKEFILE").and_then(|k| k.args.first()) else {
                    continue;
                };
                let [arg] = &calc.toks[start..i] else {
                    continue;
                };
                if arg.kind != Kind::Word {
                    continue;
                }
                let Some(actual) = file(calc.scope, &arg.text) else {
                    continue;
                };
                let Some(expected) = file(proto.scope, &parent.text) else {
                    continue;
                };
                let passed = match actual.key("LIKEFILE") {
                    Some(k) => k.args.first().and_then(|t| file(actual.scope, &t.text)),
                    None => Some(actual),
                };
                if let Some(base) = passed
                    && base.tok.at != expected.tok.at
                {
                    let message = format!(
                        "{} does not share the LIKEFILE({}) parent required by parameter {} of {}.",
                        arg.text,
                        parent.text,
                        index + 1,
                        proto.name
                    );
                    self.report(
                        "file-parameter-parent",
                        Some("RNF7535"),
                        Certainty::Conditional,
                        arg,
                        message,
                        "Compare the RPG file parents, including the prototype.".into(),
                        Some(param.tok.at),
                    );
                }
            }
        }
    }

    fn like_file(&mut self, def: &Def) {
        let Some(parent) = def.key("LIKEFILE").and_then(|k| k.args.first()).cloned() else {
            return;
        };
        for key in &def.keys {
            if matches!(key.name.as_str(), "RENAME" | "PREFIX") {
                self.report(
                    "likefile-keyword",
                    Some("RNF2577"),
                    Certainty::Definite,
                    &def.tok,
                    format!(
                        "{} is inherited from LIKEFILE({}) and cannot be specified here.",
                        key.name, parent.text
                    ),
                    "Review the parent file definition before changing inherited names.".into(),
                    None,
                );
            }
        }
        let known = self.m.defs.iter().any(|d| {
            d.kind == Type::File
                && d.name == parent.text
                && (d.scope.is_none() || d.scope == def.scope)
        });
        if !known {
            self.undefined("LIKEFILE", &parent, false);
        }
    }

    // Data structures and references --------------------------------------------------

    fn declaration_conflicts(&mut self, external: &ExternalOwners) {
        let mut explicit = Map::new();
        let mut likes = Map::new();
        let mut subfields = Map::new();
        let templates: Set<_> = self
            .m
            .defs
            .iter()
            .filter(|d| d.kind == Type::Ds && d.has("TEMPLATE"))
            .map(|d| d.tok.at)
            .collect();
        for owner in &self.m.defs {
            let visible =
                owner.kind == Type::Interface || owner.kind == Type::Ds && !qualified(owner);
            let fields = std::iter::once(owner).chain(owner.members.iter().filter(|_| visible));
            for (index, def) in fields.enumerate() {
                if def.name.is_empty() || def.name.starts_with('*') {
                    continue;
                }
                let key = (owner.scope, &def.name);
                // A fixed *LIKE DEFINE is modeled as a field with LIKE.
                // Only the result binds a name, never the operand.
                let is_like = def.kind == Type::Field && def.has("LIKE");
                let standalone = index == 0
                    && matches!(def.kind, Type::Field | Type::Ds | Type::Constant)
                    && (!def.fixed || def.tok.column == 7);
                // Fixed C results are in columns 50–63. A D specification
                // with LIKE is still a separate explicit declaration.
                fn define_base(d: &Def) -> Option<&str> {
                    if d.fixed && (50..=63).contains(&d.tok.column) {
                        return d.key("LIKE")?.args.first().map(|t| t.text.as_str());
                    }
                    None
                }
                let prior_like = likes.get(&key).copied().filter(|_| is_like);
                let prior = explicit.get(&key).copied().filter(|_| standalone);
                if is_like {
                    likes.entry(key).or_insert(def);
                }
                if standalone {
                    explicit.entry(key).or_insert(&def.tok);
                }
                let member = index > 0
                    && owner.kind == Type::Ds
                    && !owner.has("EXTNAME")
                    && !owner.has("EXT");
                if (member || (standalone && def.kind == Type::Field))
                    && owner.has("TEMPLATE")
                    && !is_like
                    && prior.is_none()
                    && let Some((ds, imported, origin)) =
                        external.get(&(owner.scope, def.name.clone()))
                    && templates.contains(ds)
                {
                    let explicit_at = self.position(&def.tok);
                    let external_at = self.position(imported);
                    let (later, first, code) = if explicit_at
                        .expansion_order()
                        .lt(external_at.expansion_order())
                    {
                        (*imported, explicit_at, "RNF3804")
                    } else {
                        (
                            &def.tok,
                            external_at,
                            if member { "RNF3315" } else { "RNF3316" },
                        )
                    };
                    self.report(
                        "external-template-collision",
                        Some(code),
                        Certainty::Conditional,
                        later,
                        format!(
                            "{} is declared explicitly and imported from {origin}.",
                            def.name
                        ),
                        "Qualify a structure or rename one of the fields.".into(),
                        None,
                    );
                    self.findings.last_mut().unwrap().declared_at = Some(first);
                }
                let collision = if member {
                    let first = subfields.entry(key).or_insert((owner, def));
                    (first.0.tok.at != owner.tok.at
                        && first.0.has("TEMPLATE")
                        && owner.has("TEMPLATE"))
                    .then_some((first.1, "RNF3315"))
                } else if standalone && def.kind == Type::Field && def.has("TEMPLATE") {
                    subfields.get(&key).map(|(_, field)| (*field, "RNF3316"))
                } else {
                    None
                };
                if prior_like.is_none()
                    && prior.is_none()
                    && let Some((first, code)) = collision
                {
                    self.report(
                        "duplicate-declaration",
                        Some(code),
                        Certainty::Conditional,
                        &def.tok,
                        format!(
                            "{} is already visible as an unqualified subfield.",
                            def.name
                        ),
                        "Qualify the structure or rename the duplicate field.".into(),
                        None,
                    );
                    self.findings.last_mut().unwrap().declared_at = Some(self.position(&first.tok));
                    continue;
                }
                let Some(first) = prior_like.map(|d| &d.tok).or(prior) else {
                    // A matching result is a possible conflict. The imported
                    // field is not itself evidence of a prior LIKE declaration.
                    if is_like
                        && standalone
                        && let Some((_, first, origin)) =
                            external.get(&(owner.scope, def.name.clone()))
                    {
                        let earlier = self.position(first);
                        let current = self.position(&def.tok);
                        if earlier
                            .expansion_order()
                            .cmp(current.expansion_order())
                            .is_lt()
                        {
                            self.report(
                                "external-like-collision",
                                Some("RNF3316"),
                                Certainty::Conditional,
                                &def.tok,
                                format!("The LIKE result {} shares a name with an earlier unqualified subfield of {origin}.",def.name),
                                "Verify the first binding in the compiler listing. Check QUALIFIED, PREFIX and EXTFLD before renaming the result.".into(),
                                None,
                            );
                            self.findings.last_mut().unwrap().declared_at = Some(earlier);
                        }
                    }
                    continue;
                };
                if let Some(base) = prior_like.and_then(define_base)
                    && define_base(def) == Some(base)
                {
                    self.report(
                        "duplicate-declaration",
                        None,
                        Certainty::Conditional,
                        &def.tok,
                        format!(
                            "{} repeats *LIKE DEFINE with the same base {base}.",
                            def.name
                        ),
                        "Check the native compile listing before removing a repeated definition."
                            .into(),
                        None,
                    );
                    self.findings.last_mut().unwrap().declared_at = Some(self.position(first));
                    continue;
                }
                let (code, message) = if prior_like.is_some() {
                    (
                        Some("RNF3316"),
                        format!(
                            "{} already has a LIKE or *LIKE DEFINE declaration in this scope.",
                            def.name
                        ),
                    )
                } else {
                    (
                        None,
                        format!("{} is declared twice in this scope.", def.name),
                    )
                };
                self.report(
                    "duplicate-declaration",
                    code,
                    Certainty::Definite,
                    &def.tok,
                    message,
                    "Compare both inclusion paths. Remove the duplicate or guard the shared copy."
                        .into(),
                    None,
                );
                self.findings.last_mut().unwrap().declared_at = Some(self.position(first));
            }
        }
    }

    fn prototype_collisions(&mut self) {
        let mut first = Map::new();
        for def in &self.m.defs {
            let prototype = def.kind == Type::Prototype && def.has("EXTPGM");
            let fields = if prototype {
                std::slice::from_ref(def)
            } else if def.kind == Type::Ds && !qualified(def) {
                &def.members[..]
            } else {
                continue;
            };
            for field in fields {
                if field.name.is_empty() {
                    continue;
                }
                let (prior, at) = *first
                    .entry((def.scope, &field.name))
                    .or_insert((prototype, field.tok.at));
                if prior != prototype {
                    self.report(
                        "prototype-field-collision",
                        Some("RNF0516"),
                        Certainty::Definite,
                        &field.tok,
                        format!(
                            "{} names both an EXTPGM prototype and an unqualified subfield.",
                            field.name
                        ),
                        "Qualify the data structure or rename its subfield.".into(),
                        Some(at),
                    );
                }
            }
        }
    }

    fn structures(&mut self) {
        let m = self.m;
        // Only DS subfields introduce names here. File input buffers have
        // different sharing rules and are checked separately in files().
        let mut owners = Map::new();
        for def in m.defs.iter().filter(|d| d.kind == Type::Ds) {
            if !(def.has("EXTNAME") || def.has("EXT") || def.external) {
                if !def.has("LIKEDS") && !def.has("LIKEREC") {
                    self.structures_by_decl.insert(
                        def.tok.at,
                        Members {
                            unqualified: !qualified(def),
                            types: def
                                .members
                                .iter()
                                .filter_map(|f| eval::declared(f).map(|ty| (f.name.clone(), ty)))
                                .collect(),
                            visible: def.members.iter().map(|m| m.name.clone()).collect(),
                            complete: self.e.missing.is_empty(),
                            ..Members::default()
                        },
                    );
                }
                continue;
            }
            let mut members = Members {
                external: true,
                unqualified: !qualified(def),
                ..Members::default()
            };
            self.structures_by_decl
                .insert(def.tok.at, Members::default());
            let Some((file, format)) = self.external(def, "EXTNAME") else {
                continue;
            };
            let Some(formats) = self.describe(&file, &def.tok) else {
                continue;
            };
            let found = match &format {
                Some(name) => formats.iter().find(|(f, _)| f == name),
                None => formats.first(),
            };
            let Some((record, fields)) = found else {
                self.report(
                    "record-format",
                    None,
                    Certainty::Definite,
                    &def.tok,
                    format!(
                        "{file} has no record format {}.",
                        format.unwrap_or_default()
                    ),
                    "Correct EXTNAME or supply the current file description.".into(),
                    None,
                );
                continue;
            };
            let layout = self.catalog.layout(&file, record, 0);
            if def.has("ALIAS") && !layout.aliases_known {
                self.gaps.push(Gap::new(
                    "external-alias",
                    format!("Alias metadata unavailable for {file}/{record}."),
                    "Supply DDS with simple field-level ALIAS keywords.",
                    vec![file],
                    Some(self.position(&def.tok)),
                ));
                continue;
            }
            let alias = |field: &str| layout.aliases.get(field).filter(|_| def.has("ALIAS"));
            let key_only = def
                .key("EXTNAME")
                .is_some_and(|k| k.args.iter().any(|t| t.is("*KEY")));
            if fields.is_empty() || (key_only && layout.keys.is_empty()) {
                let at = self.position(&def.tok);
                self.absent
                    .entry(file.clone())
                    .or_insert(("missing fields or key metadata for EXTNAME".into(), at));
                continue;
            }
            if let Some(member) = def.members.iter().find(|f| f.has("EXTFIELD")) {
                self.gaps.push(Gap::new(
                    "external-rename",
                    "EXTFIELD is not a recognized RPG subfield rename.".into(),
                    "Check the EXTFLD keyword and supply the external field name.",
                    vec![member.name.clone()],
                    Some(self.position(&member.tok)),
                ));
                continue;
            }
            members.complete = self.e.missing.is_empty();
            let mut renamed = Map::new();
            for member in &def.members {
                let Some(arg) = member.key("EXTFLD").and_then(|k| k.args.first()) else {
                    continue;
                };
                let external = arg.text.to_uppercase();
                if !fields.iter().any(|f| alias(f).unwrap_or(f) == &external) {
                    members.complete = false;
                    self.gaps.push(Gap::new(
                        "external-rename",
                        format!("Cannot resolve EXTFLD({external}) in {file}/{record}."),
                        "Check the rename and supply a complete external description.",
                        vec![external],
                        Some(self.position(arg)),
                    ));
                    continue;
                }
                renamed.insert(external, member);
            }
            let mut seen = Set::new();
            for field in fields {
                if !seen.insert(field) {
                    continue;
                }
                if key_only && !layout.keys.contains(field) {
                    continue;
                }
                // Explicit subfields have already been declared. Only inherit the type.
                let alternate = alias(field);
                let external = alternate.unwrap_or(field);
                let member = renamed.get(external);
                let (name, tok) = if let Some(member) = member {
                    (member.name.clone(), &member.tok)
                } else {
                    let name = prefixed(def, external, alternate.is_some());
                    if invalid_external_name(&name) {
                        members.ignored.insert(name.clone());
                        let ds = &def.name;
                        let literal = external.replace("'", "''");
                        self.report(
                            "invalid-external-subfield",
                            Some("RNF3804"),
                            Certainty::Conditional,
                            &def.tok,
                            format!("{ds} imports {file}/{record}.{field} as invalid RPG name '{name}'. The subfield is ignored."),
                            format!("Use a valid subfield name with EXTFLD('{literal}') or adjust PREFIX."),
                            None,
                        );
                        continue;
                    }
                    if !name.is_ascii() {
                        self.gaps.push(Gap::new(
                            "external-name-ccsid",
                            format!("Unverified national characters in {file}/{record}.{field}."),
                            "Verify the external name and target CCSID in the native listing.",
                            vec![name.clone()],
                            Some(self.position(&def.tok)),
                        ));
                    }
                    if name.contains(['@', '$', '#']) {
                        self.imported.push((name.clone(), &def.tok));
                    }
                    (name, &def.tok)
                };
                if let Some(ty) = eval::external(&layout, field) {
                    members.types.insert(name.clone(), ty);
                }
                members.visible.insert(name.clone());
                if qualified(def) {
                    continue;
                }
                if member.is_none() {
                    self.add(def.scope, &name, def.has("TEMPLATE"), def.tok.at);
                }
                self.bind_external(def.scope, &name, members.types.get(&name).copied());
                let ty = layout.fields.get(field);
                let origin = format!(
                    "{} ({file}/{record}.{field}, {})",
                    def.name,
                    ty.map_or_else(|| "type unknown".into(), mixed::describe)
                );
                let (prior_ds, prior_tok, prior_origin) = owners
                    .entry((def.scope, name.clone()))
                    .or_insert_with(|| (def.tok.at, tok, origin.clone()));
                if *prior_ds != def.tok.at {
                    self.report(
                        "external-subfield-collision",
                        Some("RNF3804"),
                        Certainty::Conditional,
                        tok,
                        format!("{name} is visible in both {prior_origin} and {origin}."),
                        "Qualify a data structure or give the subfield a distinct name with PREFIX or EXTFLD.".into(),
                        Some(prior_tok.at),
                    );
                    self.findings.last_mut().unwrap().declared_at = Some(self.position(prior_tok));
                }
                if let Some(ty) = ty {
                    self.mixed.structure_field(def.scope, name, ty, tok);
                }
            }
            self.structures_by_decl.insert(def.tok.at, members);
        }
        self.declaration_conflicts(&owners);
    }
    fn references(&mut self) {
        let m = self.m;
        for def in &m.defs {
            if def.kind == Type::File {
                self.file_operands(def);
                continue;
            }
            self.definition(def, def.scope, &[]);
            for member in &def.members {
                self.definition(member, def.scope, &def.members);
            }
        }
    }
    /// File keywords whose parameter is a program variable.
    fn file_operands(&mut self, def: &Def) {
        if def.has("IGNORE") && def.has("INCLUDE") {
            self.report(
                "format-selection",
                None,
                Certainty::Definite,
                &def.tok,
                "INCLUDE and IGNORE cannot be combined.".into(),
                "Select formats with one of the two keywords.".into(),
                None,
            );
        }
        let number = |name: &str| def.key(name)?.args.first()?.text.parse::<u32>().ok();
        if let (Some(length), Some(overflow)) = (number("FORMLEN"), number("FORMOFL"))
            && overflow > length
        {
            self.report(
                "form-overflow",
                None,
                Certainty::Definite,
                &def.tok,
                "FORMOFL exceeds FORMLEN.".into(),
                "Choose an overflow line within the form.".into(),
                None,
            );
        }
        for key in &def.keys {
            if matches!(
                key.name.as_str(),
                "INFDS" | "INDDS" | "RECNO" | "EXTFILE" | "EXTMBR" | "OFLIND" | "COMMIT"
            ) {
                self.template_uses(&key.args, def.scope, false);
            }
        }
    }
    // A local template derived from a global field still depends on the
    // global definition. A concrete local declaration shadows it.
    fn global_scale_source(&self, proc_id: usize, field: &str) -> Option<&Name> {
        let locals = self.local.get(&proc_id);
        let Some(local) = locals.and_then(|names| names.get(field)) else {
            return self.global.get(field);
        };
        if local.real || local.template.is_none() {
            return None;
        }
        let base = local.like.as_ref()?;
        if locals.is_some_and(|names| names.contains_key(base)) {
            return None;
        }
        self.global.get(base)
    }

    // Count downstream declarations once, after LIKE chains have been resolved
    // in their defining scopes. Never synthesize extra messages at the root.
    fn dependent_likes(&mut self) {
        for def in &self.m.defs {
            if def.kind != Type::Field {
                continue;
            }
            let Some([base]) = def.key("LIKE").map(|k| k.args.as_slice()) else {
                continue;
            };
            let Some(symbol) = self.lookup(def.scope, &def.name) else {
                continue;
            };
            if symbol.seen.as_slice() != [def.tok.at] || symbol.like.as_ref() != Some(&base.text) {
                continue;
            }
            let Some(root) = symbol.missing_like.as_deref().filter(|s| s.contains('.')) else {
                continue;
            };
            let prior = self
                .lookup(def.scope, &base.text)
                .and_then(|n| n.seen.first())
                .copied();
            self.report(
                "dependent-like",
                Some("RNF7030"),
                Certainty::Conditional,
                base,
                format!("LIKE({}) depends on unresolved LIKE({root}).", base.text),
                "Correct the qualified reference before changing this dependent declaration."
                    .into(),
                prior,
            );
            self.findings.last_mut().unwrap().occurrence = Occurrence::Derived;
        }
    }
    fn qualified_like(&mut self, def: &Def, scope: Option<usize>, base: &Tok, field: &Tok) {
        let Some(owner) = self.lookup(scope, &base.text) else {
            return;
        };
        let [at] = owner.seen.as_slice() else { return };
        let at = *at;
        let Some(members) = self.structures_by_decl.get(&at) else {
            return;
        };
        if members.visible.contains(&field.text) {
            return;
        }
        let path = format!("{}.{}", base.text, field.text);
        if !members.complete {
            self.gaps.push(Gap::new(
                "qualified-like",
                format!("Cannot verify LIKE({path}) with an incomplete structure description."),
                "Supply the missing copies, record format, fields and rename metadata.",
                vec![path],
                Some(self.position(field)),
            ));
            return;
        }
        let ignored = members.ignored.contains(&field.text);
        let reason = if ignored {
            "was ignored because its imported name is invalid"
        } else {
            "is absent from the supplied structure"
        };
        let based = def.kind == Type::Field
            && def.has("BASED")
            && self
                .lookup(scope, &def.name)
                .is_some_and(|n| n.seen.as_slice() == [def.tok.at]);
        let action = "Check this structure's format, PREFIX and EXTFLD names before changing dependent declarations.";
        self.report(
            "qualified-like",
            Some("RNF7030"),
            if members.external {
                Certainty::Conditional
            } else {
                Certainty::Definite
            },
            if based { base } else { field },
            format!(
                "LIKE({path}) cannot resolve its subfield. {} {reason}.",
                field.text
            ),
            action.into(),
            Some(at),
        );
        if ignored {
            self.findings.last_mut().unwrap().occurrence = Occurrence::Derived;
        }
        if based {
            self.broken_view(def, base, &path, action);
        }
        // Keep the qualified dependency intact for downstream SQL host checks.
        let names = match scope {
            Some(id) => self.local.get_mut(&id),
            None => Some(&mut self.global),
        };
        if let Some(entry) = names.and_then(|n| n.get_mut(&def.name))
            && entry.seen.as_slice() == [def.tok.at]
        {
            entry.like = Some(path);
        }
    }
    fn definition(&mut self, def: &Def, scope: Option<usize>, siblings: &[Def]) {
        for key in &def.keys {
            if key.name == "BASED"
                && let [pointer, open, _, close] = key.args.as_slice()
                && pointer.kind == Kind::Word
                && !pointer.text.starts_with('%')
                && open.is("(")
                && close.is(")")
            {
                self.report(
                    "based-index",
                    Some("RNF3453"),
                    Certainty::Conditional,
                    pointer,
                    format!("BASED uses an indexed reference to {}.", pointer.text),
                    "Name a scalar basing pointer and assign the selected pointer to it before use.".into(),
                    self.lookup(scope,&pointer.text).and_then(|n|n.seen.first().copied()),
                );
            }
            self.check_digits(&key.args);
            self.decpos_fields(&key.args, scope, siblings);
            if matches!(key.name.as_str(), "PACKED" | "ZONED")
                && let [_, colon, fun, open, field, close] = key.args.as_slice()
                && colon.is(":")
                && fun.is("%DECPOS")
                && open.is("(")
                && close.is(")")
                && field.kind == Kind::Word
                && !siblings.iter().any(|d| d.name == field.text)
            {
                if let Some(source) = scope.and_then(|id| self.global_scale_source(id, &field.text))
                {
                    let message = format!(
                        "Local {} scale uses %DECPOS({}) with a global type dependency. IBM i 7.5 may ignore the keyword.",
                        key.name, field.text
                    );
                    self.report(
                        "global-decpos-scale", Some("RNF3320"), Certainty::Conditional, field,
                        message, "Compute the scale in a global constant or use a confirmed literal. Verify the listing.".into(),
                        source.seen.first().copied(),
                    );
                } else if self.lookup(scope, &field.text).is_none() {
                    let reason = format!(
                        "Cannot evaluate %DECPOS({}) for {} at declaration time (possible RNF3320).",
                        field.text, key.name
                    );
                    self.gaps.push(Gap::new(
                        "decimal-scale",
                        reason,
                        "Supply the numeric definition and check the keyword in the RPG listing.",
                        vec![field.text.clone()],
                        Some(self.position(fun)),
                    ));
                }
            }
            let Some(target) = key.args.first() else {
                continue;
            };
            match key.name.as_str() {
                "LIKE" | "LIKEDS" => {
                    let known = target.kind != Kind::Word
                        || target.text.starts_with('*')
                        || self.lookup(scope, &target.text).is_some()
                        || siblings.iter().any(|d| d.name == target.text);
                    if !known {
                        // Only DDS fields can hide behind a missing description, never a DS name.
                        if key.name == "LIKE"
                            && key.args.len() == 1
                            && def.kind == Type::Field
                            && def.has("BASED")
                            && siblings.is_empty()
                            && self.e.missing.is_empty()
                            && self.absent.is_empty()
                            && self
                                .lookup(scope, &def.name)
                                .is_some_and(|n| n.seen.as_slice() == [def.tok.at])
                        {
                            self.missing_view_base(def, target);
                        } else {
                            self.undefined(&key.name, target, key.name == "LIKE");
                        }
                    } else if key.name == "LIKE"
                        && let [base, dot, field] = key.args.as_slice()
                        && dot.is(".")
                        && field.kind == Kind::Word
                        && !siblings.iter().any(|d| d.name == base.text)
                    {
                        self.qualified_like(def, scope, base, field);
                    }
                }
                "LIKEREC" => {
                    // `file.format` is validated through the format name.
                    let format = match key.args.get(1) {
                        Some(dot) if dot.is(".") => key.args.get(2).unwrap_or(target),
                        _ => target,
                    };
                    if ![scope, None].iter().any(|s| {
                        self.formats
                            .get(s)
                            .is_some_and(|names| names.contains(&format.text))
                    }) {
                        self.undefined("LIKEREC", &format.clone(), true);
                    }
                }
                "LIKEFILE" | "EXTNAME" | "EXTFLD" | "PREFIX" | "EXTPROC" | "EXTPGM" | "DTAARA"
                | "OVERLAY" | "SAMEPOS" | "OPTIONS" | "CCSID" | "DATE" | "TIME" | "TIMESTAMP"
                | "OVERLOAD" | "EXPORT" | "IMPORT" | "CLASS" | "OBJECT" | "SQLTYPE" | "PGMINFO"
                | "ALT" | "STATIC" | "ALIGN" => (),
                _ => self.template_uses(&key.args, scope, true),
            }
        }
    }
    fn missing_view_base(&mut self, def: &Def, base: &Tok) {
        let action = "Declare the base or qualify it with the structure that supplies the field.";
        self.report(
            "undefined-reference",
            Some("RNF7030"),
            Certainty::Definite,
            base,
            format!(
                "LIKE({}) has no visible declaration in this scope.",
                base.text
            ),
            action.into(),
            None,
        );
        self.broken_view(def, base, &base.text, action);
    }

    fn broken_view(&mut self, def: &Def, base: &Tok, path: &str, action: &str) {
        self.report(
            "based-like",
            Some("RNF7030"),
            Certainty::Conditional,
            &def.tok,
            format!(
                "The based field {} has no resolved type because LIKE({path}) failed.",
                def.name
            ),
            action.into(),
            None,
        );
        let origin = self.position(base);
        let view = self.findings.last_mut().unwrap();
        view.occurrence = Occurrence::Derived;
        view.declared_at = Some(origin);
        self.broken_views.insert(def.tok.at, view.at.clone());
    }

    fn based_if(&mut self, calc: &Calc) {
        if self.broken_views.is_empty() || operation(&calc.toks) != Some("IF") {
            return;
        }
        let mut seen = Set::new();
        for (tok, _) in uses(operands(&calc.toks)) {
            let Some(name) = self.lookup(calc.scope, &tok.text) else {
                continue;
            };
            let [at] = name.seen.as_slice() else { continue };
            let Some(view) = self.broken_views.get(at).cloned() else {
                continue;
            };
            let Some(root) = name.missing_like.as_deref() else {
                continue;
            };
            if !seen.insert(*at) {
                continue;
            }
            self.report(
                "based-like-if",
                Some("RNF7503"),
                Certainty::Conditional,
                tok,
                format!(
                    "IF uses {} whose based declaration depends on unresolved LIKE({root}).",
                    tok.text
                ),
                "Resolve the based field's LIKE operand before revisiting the condition.".into(),
                None,
            );
            let finding = self.findings.last_mut().unwrap();
            finding.occurrence = Occurrence::Derived;
            finding.declared_at = Some(view);
        }
    }
    fn undefined(&mut self, keyword: &str, tok: &Tok, external: bool) {
        // A missing copy or description can declare any name. Do not guess.
        if !self.e.missing.is_empty() || external && !self.absent.is_empty() {
            let at = self.position(tok);
            match self.gaps.iter_mut().find(|g| g.check == "undefined-names") {
                Some(gap) => gap.items.push(format!("{keyword}({})", tok.text)),
                None => self.gaps.push(Gap::new(
                    "undefined-names",
                    "These names are not declared in the supplied source. They may come from the missing copies or descriptions.".into(),
                    "Supply the missing inputs, then repeat the check.",
                    vec![format!("{keyword}({})", tok.text)],
                    Some(at),
                )),
            }
            return;
        }
        self.report(
            "undefined-reference",
            None,
            Certainty::Definite,
            tok,
            format!(
                "{keyword}({}) refers to a name that this unit does not declare.",
                tok.text
            ),
            "Declare it, include its copy member, or correct the name.".into(),
            None,
        );
    }
    /// Report template names outside the uses that TEMPLATE allows.
    fn template_uses(&mut self, toks: &[Tok], scope: Option<usize>, definition: bool) {
        for (tok, function) in uses(toks) {
            let allowed = match function {
                "%SIZE" | "%ELEM" | "%FIELDS" => true,
                "%LEN" | "%DECPOS" => definition,
                _ => false,
            };
            if allowed {
                continue;
            }
            if let Some(at) = self.template(scope, &tok.text) {
                let within = if function.is_empty() {
                    String::new()
                } else {
                    format!(" in {function}")
                };
                self.report(
                    "template-use",
                    Some("RNF0655"),
                    Certainty::Definite,
                    tok,
                    format!(
                        "{} is a template and cannot be used{within} here.",
                        tok.text
                    ),
                    "Use a variable defined with LIKE or LIKEDS from the template.".into(),
                    Some(at),
                );
            }
        }
    }
    // The interpreter implements only a subset of RPG built-ins. Diagnose
    // this specific token independently of interpreter support.
    fn check_digits(&mut self, toks: &[Tok]) {
        for tok in toks
            .iter()
            .filter(|t| t.kind == Kind::Word && t.is("%DIGITS"))
        {
            self.report(
                "invalid-rpg-digits",
                Some("RNF0604"),
                Certainty::Definite,
                tok,
                "%DIGITS is not a valid RPG built-in on IBM i 7.5.".into(),
                "For zero-padded numeric text, consider %EDITC(value:'X') and verify the width and sign.".into(),
                None,
            );
        }
    }
    fn field_operand(&mut self, tok: &Tok, scope: Option<usize>, op: &str) {
        if tok.kind != Kind::Word
            || tok.text.starts_with(['*', '%'])
            || self.lookup(scope, &tok.text).is_some()
        {
            return;
        }
        if !self.e.missing.is_empty() || !self.absent.is_empty() {
            self.undefined(op, tok, true);
            return;
        }
        self.report(
            "undefined-field",
            Some("RNF7030"),
            Certainty::Conditional,
            tok,
            format!(
                "{} is not declared as a field for {op} in this scope.",
                tok.text
            ),
            "Check the declaration, scope and external field names in the compiler listing.".into(),
            None,
        );
    }
    fn decpos_fields(&mut self, toks: &[Tok], scope: Option<usize>, siblings: &[Def]) {
        for w in toks.windows(4) {
            if w[0].is("%DECPOS")
                && w[1].is("(")
                && w[3].is(")")
                && !siblings.iter().any(|d| d.name == w[2].text)
            {
                self.field_operand(&w[2], scope, "%DECPOS");
            }
        }
    }
    fn key_fields(&mut self, calc: &Calc, op: &str) {
        // Fixed-form factor 1 can name a KLIST rather than a field.
        if calc
            .toks
            .get(1)
            .is_some_and(|t| t.at == calc.toks[0].at && t.column < calc.toks[0].column)
        {
            return;
        }
        let args = operands(&calc.toks);
        match args {
            [key, file, ..] if key.kind == Kind::Word && file.kind == Kind::Word => {
                if !self.mixed.is_list(calc.scope, &key.text) {
                    self.field_operand(key, calc.scope, op)
                }
            }
            [open, rest @ ..] if open.is("(") => {
                let Some(end) = rest.iter().position(|t| t.is(")")) else {
                    return;
                };
                if rest[..end].iter().any(|t| t.is("(")) {
                    return;
                }
                for component in rest[..end].split(|t| t.is(":")) {
                    if let [key] = component {
                        self.field_operand(key, calc.scope, op);
                    }
                }
            }
            _ => (),
        }
    }
    fn array_indices(&mut self, calc: &Calc) {
        for (i, tokens) in calc.toks.windows(4).enumerate() {
            let [array, left, index, right] = tokens else {
                continue;
            };
            if array.kind != Kind::Word
                || !left.is("(")
                || !right.is(")")
                || index.kind != Kind::Number
                || (i > 0 && calc.toks[i - 1].is("."))
            {
                continue;
            }
            let Some(name) = self.lookup(calc.scope, &array.text) else {
                continue;
            };
            let (Some(bound), [decl]) = (name.dimension, name.seen.as_slice()) else {
                continue;
            };
            if let Ok(value) = index.text.parse::<u64>()
                && !(1..=bound).contains(&value)
            {
                self.report(
                    "array-index",
                    Some("RNF0530"),
                    Certainty::Definite,
                    index,
                    format!(
                        "Array index {value} is outside 1 through {bound} for {}.",
                        array.text
                    ),
                    "Use a one-based index within the declared DIM limit.".into(),
                    Some(*decl),
                );
            }
        }
    }
    fn calculation(&mut self, calc: &Calc) {
        if let Some(tok) = super::operands::invalid(&calc.toks) {
            self.report(
                "operation-operand",
                None,
                Certainty::Definite,
                tok,
                format!("Invalid operand list or placement for {}.", tok.text),
                "Check argument counts and the order of operation-specific built-ins.".into(),
                None,
            )
        }
        self.based_if(calc);
        self.array_indices(calc);
        self.check_digits(&calc.toks);
        self.decpos_fields(&calc.toks, calc.scope, &[]);
        if let Some(op @ ("CHAIN" | "SETLL")) = operation(&calc.toks) {
            self.key_fields(calc, op);
        }
        if operation(&calc.toks).is_some_and(|op| NAMING.contains(&op)) {
            return;
        }
        self.template_uses(operands(&calc.toks), calc.scope, false);
    }

    // SQL -----------------------------------------------------------------------------

    // Track each SELECT separately so FROM in SUBSTRING and commas in expressions
    // cannot turn a division into a table qualifier.
    fn sql_naming(&mut self, toks: &[Tok], naming: Option<super::Naming>) {
        use super::Naming;
        if naming == Some(Naming::System) {
            return;
        }
        #[derive(Clone, Copy, PartialEq)]
        enum Phase {
            Other,
            Projection,
            Tables,
        }
        use Phase::*;
        let mut phase = Other;
        let mut stack = Vec::new();
        let identifier = |t: &Tok| t.kind == Kind::Word && !t.text.starts_with(['*', '%']);
        for (i, tok) in toks.iter().enumerate().skip(2) {
            if tok.is("(") {
                stack.push(phase);
                phase = Other;
                continue;
            }
            if tok.is(")") {
                phase = stack.pop().unwrap_or(Other);
                continue;
            }
            let prev = &toks[i - 1];
            if prev.is(":") || prev.is(".") || tok.kind == Kind::Text {
                continue;
            }
            match tok.text.as_str() {
                "SELECT" => phase = Projection,
                "FROM" if phase == Projection && !prev.is("DISTINCT") => phase = Tables,
                "JOIN" | "," if phase == Tables => (),
                "WHERE" | "GROUP" | "HAVING" | "ORDER" | "FETCH" | "FOR" | "OFFSET" | "LIMIT"
                | "UNION" | "EXCEPT" | "INTERSECT" => phase = Other,
                _ => continue,
            }
            if phase != Tables {
                continue;
            }
            let [schema, slash, table, ..] = &toks[i + 1..] else {
                continue;
            };
            if !identifier(schema) || !slash.is("/") || !identifier(table) {
                continue;
            }
            let name = format!("{}/{}", schema.text, table.text);
            let action = "Use schema.table under *SQL or confirm *SYS in CRTSQLRPGI OPTION. Pass the effective convention with --naming.";
            if naming == Some(Naming::Sql) {
                self.report(
                    "sql-naming",
                    Some("SQL5016"),
                    Certainty::Definite,
                    schema,
                    format!("Table {name} uses system qualification under *SQL."),
                    action.into(),
                    None,
                );
            } else {
                self.gaps.push(Gap::new(
                    "sql-naming",
                    format!(
                        "Table {name} requires system naming. The SQL naming convention is unknown."
                    ),
                    action,
                    vec![name],
                    Some(self.position(schema)),
                ));
            }
        }
    }

    fn sql(&mut self, calc: &Calc) {
        let toks = &calc.toks;
        if toks.get(2).is_some_and(|t| t.is("INCLUDE")) {
            if let Some(name) = toks.get(3).filter(|t| !t.is("SQLCA") && !t.is("SQLDA")) {
                let at = self.position(name);
                self.gaps.push(Gap::new(
                    "sql-include",
                    format!(
                        "SQL INCLUDE {} is expanded by the precompiler, not here.",
                        name.text
                    ),
                    "Review that member separately.",
                    vec![name.text.clone()],
                    Some(at),
                ));
            }
            return;
        }
        let blocked = toks.get(2).is_some_and(|t| t.is("FETCH"))
            && toks
                .iter()
                .enumerate()
                .any(|(i, tok)| tok.is("FOR") && row_count(&toks[i + 1..]));
        for host in hosts(calc) {
            let Some(name) = self.lookup(calc.scope, &host.text) else {
                if !host.text.starts_with("SQL") {
                    self.undefined_host(host);
                }
                continue;
            };
            if let Some(at) = name.template.filter(|_| !name.real) {
                self.report(
                    "template-host-variable",
                    Some("SQL0312"),
                    Certainty::Definite,
                    host,
                    format!(":{} is a template and has no storage for SQL.", host.text),
                    "Use a variable defined with LIKE or LIKEDS from the template.".into(),
                    Some(at),
                );
            } else if let Some(dependency) = &name.missing_like {
                let qualified_root = dependency.contains('.');
                self.report(
                    "sql-host-like",
                    Some("SQL0312"),
                    Certainty::Conditional,
                    host,
                    format!(":{} depends on unresolved LIKE({dependency}). The SQL precompiler may report SQL0312 reason 1.", host.text),
                    "Supply the defining copy or external description and verify that the SQL precompiler sees the declaration.".into(),
                    name.seen.first().copied(),
                );
                if qualified_root {
                    self.findings.last_mut().unwrap().occurrence = Occurrence::Derived;
                }
            }
        }
        if !blocked {
            return;
        }
        if let Some(i) = toks
            .windows(3)
            .position(|w| w[0].is("INTO") && w[1].is(":"))
        {
            let mut target = &toks[i + 2];
            let Some(mut def) = self
                .m
                .defs
                .iter()
                .filter(|d| d.name == target.text && (d.scope.is_none() || d.scope == calc.scope))
                .max_by_key(|d| d.scope.is_some())
            else {
                return;
            };
            // The outer DS does not determine the array shape of a member.
            let mut tail = &toks[i + 3..];
            while let [dot, member, rest @ ..] = tail {
                if !dot.is(".") {
                    break;
                }
                let Some(child) = def.members.iter().find(|d| d.name == member.text) else {
                    self.gaps.push(Gap::new(
                        "fetch-target",
                        "Cannot resolve the qualified FETCH target.".into(),
                        "Check the member layout with the SQL precompiler.",
                        vec![member.text.clone()],
                        Some(self.position(member)),
                    ));
                    return;
                };
                target = member;
                def = child;
                tail = rest;
            }
            if def.kind != Type::Ds || !(def.has("DIM") || def.has("OCCURS")) {
                self.report(
                    "host-structure-array",
                    Some("SQL5011"),
                    Certainty::Definite,
                    target,
                    format!("A multiple-row FETCH requires a data structure array. {} is not a DS with DIM or OCCURS (reason 21).", target.text),
                    "Declare the target as a data structure array with at least that many rows.".into(),
                    Some(def.tok.at),
                );
            } else if def
                .key("DIM")
                .is_some_and(|dim| dim.args.iter().any(|t| t.is("%ELEM")))
            {
                // In ILE RPG this is a valid dimension. The IBM i 7.5 SQL
                // precompiler rejected it with SQL5011 reason 22 in a blocked FETCH.
                self.report(
                    "host-array-elem-dimension",
                    Some("SQL5011"),
                    Certainty::Conditional,
                    target,
                    format!("The SQL precompiler may not resolve DIM(%ELEM(...)) on {} for a multiple-row FETCH (reason 22).", target.text),
                    "Verify the allocated capacity. Use the same literal or an earlier numeric constant for both dimensions and recompile with CRTSQLRPGI.".into(),
                    Some(def.tok.at),
                );
            }
        }
    }
    fn undefined_host(&mut self, tok: &Tok) {
        if self.e.missing.is_empty() && self.absent.is_empty() {
            self.report(
                "undefined-host-variable",
                Some("SQL0312"),
                Certainty::Definite,
                tok,
                format!(":{} is not declared in this unit.", tok.text),
                "Declare the host variable in a scope visible to the statement.".into(),
                None,
            );
        } else {
            self.undefined("SQL", tok, true);
        }
    }
    /// The precompiler reads declarations from copies only with some RPGPPOPT values.
    fn preprocessor(&mut self, options: &Options) {
        let m = self.m;
        let mut hidden = vec![];
        for calc in m.calcs.iter().filter(|c| c.sql) {
            for host in hosts(calc) {
                let Some(name) = self.lookup(calc.scope, &host.text) else {
                    continue;
                };
                // Least powerful option that lets SQL see each declaration.
                let needed = name
                    .seen
                    .iter()
                    .map(|at| self.needed(at.0))
                    .min()
                    .unwrap_or(Need::Nothing);
                let short = match options.preprocessor {
                    Some(option) => needed > Need::Option(option) && needed != Need::Member,
                    None => needed != Need::Nothing,
                };
                let doubtful =
                    options.preprocessor == Some(Preprocessor::None) && needed == Need::Member;
                if short || doubtful {
                    hidden.push((host, doubtful));
                }
            }
        }
        let mut names = Set::new();
        for (host, doubtful) in &hidden {
            if options.preprocessor.is_some() && !doubtful {
                self.report(
                    "sql-preprocessor",
                    Some("SQL0312"),
                    Certainty::Definite,
                    host,
                    format!(":{} is declared in a copy that the SQL precompiler does not expand with this RPGPPOPT value.", host.text),
                    "Use RPGPPOPT(*LVL2), or *LVL1 when every copy uses /COPY.".into(),
                    None,
                );
            } else {
                names.insert(host.text.clone());
            }
        }
        if let Some((host, _)) = hidden.iter().find(|h| names.contains(&h.0.text)) {
            let at = self.position(host);
            self.gaps.push(Gap::new(
                "sql-preprocessor",
                "These host variables are declared in copies. Without RPGPPOPT, SQL ignores nested copies, /INCLUDE, and every directive of a stream file.".into(),
                "Confirm RPGPPOPT(*LVL1) or (*LVL2) in the CRTSQLRPGI command and pass --rpgppopt.",
                names.into_iter().collect(),
                Some(at),
            ));
        }
    }
    fn needed(&self, mut at: usize) -> Need {
        let mut need = Need::Nothing;
        while let Some((parent, _)) = self.e.inclusions[at].parent {
            need = need.max(if self.e.requests[at] == Some(Directive::Include) {
                Need::Option(Preprocessor::Level2)
            } else if need == Need::Nothing {
                Need::Member
            } else {
                Need::Option(Preprocessor::Level1)
            });
            at = parent;
        }
        need
    }

    fn environment(&mut self, target: &super::Target) {
        let mut uncertain = Map::new();
        for (name, tok, implicit) in self
            .m
            .defs
            .iter()
            .flat_map(|d| std::iter::once(d).chain(&d.members))
            .map(|d| (&d.name, &d.tok, false))
            .chain(
                std::mem::take(&mut self.imported)
                    .iter()
                    .map(|(name, tok)| (name, *tok, true)),
            )
        {
            if !name.contains(['@', '$', '#']) {
                continue;
            }
            match target.ccsid {
                Some(37) => (),
                // IBM284 preserves @ and $ at 7C and 5B. The mapping of #
                // to 69 alone does not establish a native compiler error.
                Some(284) if !name.contains('#') => (),
                Some(273) if implicit && name.contains('@') => {
                    uncertain.entry(name.clone()).or_insert(tok);
                }
                Some(273) if name.contains('@') => self.report(
                    "target-ccsid",
                    Some("RNF3301"),
                    Certainty::Conditional,
                    tok,
                    format!(
                        "{} uses @ under TGTCCSID(273), risking RNF3301 or RNF0604.",
                        name
                    ),
                    "Check listing severity. Compare TGTCCSID(37) with the same UTF-8 source."
                        .into(),
                    None,
                ),
                Some(273) => (),
                _ => {
                    uncertain.entry(name.clone()).or_insert(tok);
                }
            }
        }
        if let Some(first) = uncertain.values().min_by(|a, b| {
            self.position(a)
                .expansion_order()
                .cmp(self.position(b).expansion_order())
        }) {
            let (reason, action) = if target.ccsid == Some(284) {
                (
                    "Under TGTCCSID(284), # maps to X'69' instead of X'7B'. Its use in RPG names is unverified.",
                    "Check the listed names in the native compiler listing at TGTCCSID(284).",
                )
            } else {
                (
                    "RPG names contain @, $ or # and the target CCSID is unknown or unmodeled.",
                    "Check the RPG listing and pass the effective --tgtccsid. Modeled values include 37, 273 and 284.",
                )
            };
            self.gaps.push(Gap::new(
                "target-ccsid",
                reason.into(),
                action,
                uncertain.keys().cloned().collect(),
                Some(self.position(first)),
            ));
        }
        if !self.m.calcs.iter().any(|c| c.sql) || target.matching_incdir == Some(true) {
            return;
        }
        let action = "Inspect the inner RPG listing. If needed, pass INCDIR through CRTSQLRPGI COMPILEOPT('INCDIR(''/root'')') with your IFS root. Outer INCDIR alone may not reach RPG.";
        for (path, at) in &self.e.relative_paths {
            if target.matching_incdir == Some(false) {
                self.findings.push(Finding {
                    occurrence: Occurrence::Primary,
                    used_at: None,
                    rule: "compile-incdir",
                    ibm_message: Some("RNF0273"),
                    certainty: Certainty::Conditional,
                    message: format!("RPG may miss {path} without INCDIR (possible SQL9019)."),
                    action: action.into(),
                    at: at.clone(),
                    declared_at: None,
                });
            } else {
                self.gaps.push(Gap::new(
                    "compile-incdir",
                    format!("Resolved {path} locally, but the RPG compiler's INCDIR is unknown."),
                    action,
                    vec![path.clone()],
                    Some(at.clone()),
                ));
            }
        }
    }
    fn finish(&mut self) {
        for (file, (reason, at)) in &self.absent {
            self.gaps.push(Gap::new(
                "external-description",
                format!("Fields, types and record formats of {file} were not checked."),
                "Supply its DDS or an exported field list with --catalog DIR.",
                vec![format!("{file}: {reason}")],
                Some(at.clone()),
            ));
        }
        if let Some(at) = &self.m.io_specs {
            self.gaps.push(Gap::new(
                "io-specifications",
                "Input and output specifications are only partially analyzed.".into(),
                "Review their field names manually.",
                vec![],
                Some(at.clone()),
            ));
        }
        if self.m.calcs.iter().any(|c| c.sql) {
            self.gaps.push(Gap::new(
                "sql-precompiler",
                "SQL syntax, tables and column types were not validated.".into(),
                "Run CRTSQLRPGI on IBM i. Local checks cover selected host variables and naming rules.",
                vec![],
                None,
            ));
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    Nothing,
    /// A direct /COPY. Expanded without the preprocessor only for source members.
    Member,
    Option(Preprocessor),
}
fn row_count(tokens: &[Tok]) -> bool {
    let mut tail = match tokens {
        [count, rest @ ..] if count.kind == Kind::Number => rest,
        [colon, host, rest @ ..] if colon.is(":") && host.kind == Kind::Word => rest,
        _ => return false,
    };
    while let [dot, member, rest @ ..] = tail {
        if !dot.is(".") || member.kind != Kind::Word {
            break;
        }
        tail = rest;
    }
    tail.first().is_some_and(|t| t.is("ROWS") || t.is("ROW"))
}
fn hosts(calc: &Calc) -> impl Iterator<Item = &Tok> {
    calc.toks.windows(2).filter_map(|w| {
        (w[0].kind != Kind::SqlLabelColon
            && w[0].is(":")
            && w[1].kind == Kind::Word
            && !w[1].text.starts_with(['*', '%']))
        .then_some(&w[1])
    })
}
