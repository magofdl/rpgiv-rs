//! Local storage contracts. A native binder can accept incompatible data views.
use super::{
    Catalog, Certainty, Finding, Occurrence, Position, Unit,
    expand::Expanded,
    model::{Def, Model, Tok, Type},
    rules::{overlong_input_prefix, prefixed},
};
use crate::Kind;
use std::collections::{BTreeMap as Map, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Scalar(Kind),
    Binary(u32, bool),
    Temporal(&'static str, usize),
}
impl Shape {
    pub(super) fn describe(&self) -> String {
        let (ty, n) = match self {
            Self::Binary(p, integer) => (
                format!("{}({p}:0)", if *integer { "INT" } else { "BINARY" }),
                if *p <= 5 { 2 } else { 4 },
            ),
            Self::Temporal(label, n) => (label.to_string(), *n),
            Self::Scalar(Kind::VarChar(n)) => return format!("VARCHAR({n})"),
            Self::Scalar(k) => (
                match k {
                    Kind::Decimal(n, s) => format!("ZONED({n}:{s})"),
                    Kind::Packed(n, s) => format!("PACKED({n}:{s})"),
                    Kind::Char(n) => format!("CHAR({n})"),
                    _ => format!("{k:?}"),
                },
                k.storage_width().unwrap_or_default(),
            ),
        };
        format!("{ty} ({n} bytes)")
    }
}
// An EXTNAME subfield retains its DDS format. An implicit file field
// uses the module's control options, even when the DDS specifies a format.
fn dds_temporal(field: &super::catalog::TemporalField, disk: bool, m: &Model) -> Option<Shape> {
    if disk {
        temporal(field.code, m)
    } else {
        temporal_format(field.code, field.format.as_deref())
    }
}

pub(super) fn temporal(code: char, m: &Model) -> Option<Shape> {
    let key = if code == 'T' { "TIMFMT" } else { "DATFMT" };
    let fmt = m.options.get(key).map(String::as_str);
    temporal_format(code, fmt)
}

pub(crate) fn temporal_format(code: char, fmt: Option<&str>) -> Option<Shape> {
    let (label, n) = match code {
        'L' => match fmt {
            Some("*USA") => ("DATE(*USA/)", 10),
            Some("*EUR") => ("DATE(*EUR.)", 10),
            Some("*JIS") => ("DATE(*JIS-)", 10),
            Some("*MDY") => ("DATE(*MDY/)", 8),
            Some("*YMD") => ("DATE(*YMD/)", 8),
            Some("*DMY") => ("DATE(*DMY/)", 8),
            None | Some("*ISO") => ("DATE(*ISO-)", 10),
            _ => return None,
        },
        'T' => match fmt {
            Some("*HMS") => ("TIME(*HMS:)", 8),
            None | Some("*ISO") => ("TIME(*ISO.)", 8),
            _ => return None,
        },
        'Z' => ("TIMESTAMP", 26),
        _ => return None,
    };
    Some(Shape::Temporal(label, n))
}

#[derive(Debug)]
pub(super) struct Contract {
    group: String,
    slot: String,
    name: String,
    kind: Shape,
    at: Position,
    export: bool,
    parameter: bool,
}
fn path(t: &[Tok]) -> Option<String> {
    match t {
        [a] => Some(a.text.clone()),
        [a, d, b] if d.is(".") => Some(format!("{}.{}", a.text, b.text)),
        _ => None,
    }
}
fn scalar(d: &Def, known: &Map<String, Shape>, m: &Model) -> Option<Shape> {
    if let Some(k) = d.key("LIKE") {
        return known.get(&path(&k.args)?).cloned();
    }
    for (key, code) in [("DATE", 'L'), ("TIME", 'T'), ("TIMESTAMP", 'Z')] {
        if let Some(k) = d.key(key) {
            return match k.args.as_slice() {
                [] => temporal(code, m),
                [arg] if code != 'Z' => temporal_format(code, Some(&arg.text)),
                _ => None,
            };
        }
    }
    for (keyword, code) in [("CHAR", "A"), ("ZONED", "S"), ("PACKED", "P")] {
        let Some(k) = d.key(keyword) else { continue };
        let args = k.args.iter().map(|t| t.text.as_str()).collect::<Vec<_>>();
        return match args.as_slice() {
            [n] => super::catalog::scalar(n, code, if code == "A" { "" } else { "0" }),
            [n, ":", s] => super::catalog::scalar(n, code, s),
            ["%LEN", "(", a, ")", ":", "%DECPOS", "(", b, ")"] if a == b && code == "P" => {
                match known.get(*a)? {
                    Shape::Scalar(Kind::Decimal(p, s) | Kind::Packed(p, s)) => {
                        Some(Kind::Packed(*p, *s))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
        .map(Shape::Scalar);
    }
    None
}
fn external(
    d: &Def,
    m: &Model,
    c: &Catalog,
    known: &mut Map<String, Shape>,
    inputs: &mut BTreeSet<String>,
) {
    let disk = d.kind == Type::File;
    if disk && d.has("TEMPLATE") {
        return;
    }
    let file = d
        .key(if disk { "EXTDESC" } else { "EXTNAME" })
        .and_then(|k| k.args.first())
        .map(|t| t.text.to_uppercase())
        .unwrap_or_else(|| d.name.clone());
    let Ok(formats) = c.formats(&file) else {
        return;
    };
    let mut add = |n: String, ty: Shape| {
        let n = prefixed(d, &n, false);
        if overlong_input_prefix(d, &n) {
            return;
        }
        let name = if d.has("QUALIFIED") {
            format!("{}.{n}", d.name)
        } else {
            n
        };
        if disk {
            inputs.insert(name.clone());
        }
        known.insert(name, ty);
    };
    for (format, _) in formats {
        let layout = c.layout(&file, &format, 0);
        for (name, mut ty) in layout.fields {
            if disk
                && !d.has("QUALIFIED")
                && let Kind::Decimal(p, s) = ty
            {
                ty = Kind::Packed(p, s)
            }
            add(name, Shape::Scalar(ty))
        }
        for (name, p) in layout.binary {
            let integer = m.options.get("EXTBININT").is_some_and(|v| v == "*YES");
            let n = p + u32::from(integer);
            add(
                name,
                if disk {
                    Shape::Scalar(Kind::Packed(n, 0))
                } else {
                    Shape::Binary(n, integer)
                },
            )
        }
        for (name, field) in layout.temporal {
            if let Some(ty) = dds_temporal(&field, disk, m) {
                add(name, ty)
            }
        }
    }
}
pub(super) fn collect(
    e: &Expanded,
    m: &Model,
    c: &Catalog,
    findings: &mut Vec<Finding>,
) -> Vec<Contract> {
    let mut pointers = Map::new();
    let mut known = Map::new();
    let mut inputs = BTreeSet::new();
    let mut out = vec![];
    let mut exports = Map::new();
    for (id, name, public) in &m.procedures {
        if *public {
            exports.insert(*id, name);
        }
    }
    for d in m.defs.iter().filter(|d| d.scope.is_none()) {
        if d.kind == Type::File || (d.kind == Type::Ds && d.has("EXTNAME")) {
            external(d, m, c, &mut known, &mut inputs);
        }
        if d.kind == Type::Field
            && d.has("POINTER")
            && ["IMPORT", "EXPORT"]
                .iter()
                .any(|key| d.key(key).is_some_and(|k| k.args.is_empty()))
        {
            // Standalone symbols are distinct from members of exported structures.
            pointers.insert(d.name.as_str(), ("*STANDALONE", d.has("EXPORT")));
        }
        if d.kind == Type::Ds {
            for p in &d.members {
                if p.has("POINTER") && (d.has("IMPORT") || d.has("EXPORT")) {
                    pointers.insert(p.name.as_str(), (d.name.as_str(), d.has("EXPORT")));
                }
                if let Some(ty) = scalar(p, &known, m) {
                    let key = if d.has("QUALIFIED") {
                        format!("{}.{}", d.name, p.name)
                    } else {
                        p.name.clone()
                    };
                    known.insert(key, ty);
                }
            }
        }
        if d.kind == Type::Field
            && let Some(kind) = scalar(d, &known, m)
        {
            known.insert(d.name.clone(), kind.clone());
            if let Some(k) = d.key("BASED")
                && let [ptr] = k.args.as_slice()
                && let Some(&(ds, false)) = pointers.get(ptr.text.as_str())
            {
                out.push(Contract {
                    group: ds.into(),
                    slot: ptr.text.clone(),
                    name: d.name.clone(),
                    kind,
                    at: e.position(d.tok.at, d.tok.column),
                    export: false,
                    parameter: false,
                });
            }
        }
    }
    let provided: BTreeSet<_> = exports.values().copied().collect();
    for d in &m.defs {
        let (symbol, export) = match d.kind {
            Type::Prototype
                if d.scope.is_none()
                    && !d.has("EXTPGM")
                    && !d.has("EXTPROC")
                    && !provided.contains(&d.name) =>
            {
                (&d.name, false)
            }
            Type::Interface if d.scope.is_some() => {
                let Some(name) = exports.get(&d.scope.unwrap()) else {
                    continue;
                };
                (*name, true)
            }
            _ => continue,
        };
        for (i, param) in std::iter::once(d).chain(&d.members).enumerate() {
            if let Some(kind) = scalar(param, &known, m) {
                out.push(Contract {
                    group: symbol.clone(),
                    slot: if i == 0 {
                        "return".into()
                    } else {
                        format!("argument {i}")
                    },
                    name: param.name.clone(),
                    kind,
                    at: e.position(param.tok.at, param.tok.column),
                    export,
                    parameter: true,
                });
            }
        }
    }
    if !m.no_cycle && !inputs.is_empty() {
        for d in m
            .defs
            .iter()
            .filter(|d| d.scope.is_none())
            .flat_map(|d| std::iter::once(d).chain(&d.members))
        {
            if let Some(k) = d.key("PACKED")
                && let [len, l, a, r, colon, dec, ll, b, rr] = k.args.as_slice()
                && len.is("%LEN")
                && l.is("(")
                && r.is(")")
                && colon.is(":")
                && dec.is("%DECPOS")
                && ll.is("(")
                && rr.is(")")
                && a.text == b.text
                && inputs.contains(&a.text)
            {
                for tok in [len, dec] {
                    findings.push(Finding {
                        rule: "input-field-precision",
                        ibm_message: Some("RNF3320"),
                        certainty: Certainty::Conditional,
                        occurrence: Occurrence::Primary,
                        at: e.position(tok.at, tok.column),
                        declared_at: None,
                        used_at: None,
                        message: format!(
                            "{}({}) depends on an input field at declaration time.",
                            tok.text, a.text
                        ),
                        action: "Use a confirmed type or a standalone template.".into(),
                    });
                }
            }
        }
    }
    for calc in &m.calcs {
        if calc.scope.is_none()
            && !calc.sql
            && let [ptr, eq, addr, l, x @ .., r] = calc.toks.as_slice()
            && eq.is("=")
            && addr.is("%ADDR")
            && l.is("(")
            && r.is(")")
            && let Some(&(ds, true)) = pointers.get(ptr.text.as_str())
            && let Some(name) = path(x)
            && let Some(kind) = known.get(&name)
        {
            out.push(Contract {
                group: ds.into(),
                slot: ptr.text.clone(),
                name,
                kind: kind.clone(),
                at: e.position(x[0].at, x[0].column),
                export: true,
                parameter: false,
            })
        }
    }
    out
}
/// Compare the supplied compilation units as one link group.
pub fn check_shared_storage(units: &mut [Unit]) {
    let mut exports = Map::new();
    for (i, u) in units.iter().enumerate() {
        for x in u.contracts.iter().filter(|x| x.export) {
            let entry = exports
                .entry((x.parameter, x.group.clone(), x.slot.clone()))
                .or_insert_with(Vec::new);
            if entry.len() < 2 && !entry.iter().any(|(_, _, kind, _)| kind == &x.kind) {
                entry.push((i, x.name.clone(), x.kind.clone(), x.at.clone()));
            }
        }
    }
    for (i, u) in units.iter_mut().enumerate() {
        u.findings
            .retain(|f| !matches!(f.rule, "based-storage" | "prototype-storage"));
        for v in u.contracts.iter().filter(|v| !v.export) {
            if let Some((_, name, ty, pos)) = exports
                .get(&(v.parameter, v.group.clone(), v.slot.clone()))
                .and_then(|targets| {
                    targets
                        .iter()
                        .find(|(owner, _, ty, _)| i != *owner && *ty != v.kind)
                })
            {
                let risk = if matches!(ty, Shape::Temporal(..) | Shape::Scalar(Kind::Char(_))) {
                    "A read may silently return an incorrect value or fail with an invalid date or time."
                } else {
                    "A decimal read may fail with MCH1202."
                };
                let message = format!(
                    "Local storage risk via {}.{}: {} expects {}, but {}:{} supplies {} as {}. {risk}",
                    v.group,
                    v.slot,
                    v.name,
                    v.kind.describe(),
                    pos.file,
                    pos.line,
                    name,
                    ty.describe()
                );
                u.findings.push(Finding {
                    rule: if v.parameter {
                        "prototype-storage"
                    } else {
                        "based-storage"
                    },
                    ibm_message: None,
                    certainty: Certainty::Conditional,
                    occurrence: Occurrence::Primary,
                    at: v.at.clone(),
                    declared_at: Some(pos.clone()),
                    used_at: None,
                    message,
                    action: "Match the storage layouts and module control options.".into(),
                })
            }
        }
    }
}

/// One resolved cross-module storage pair. The owner is the pointer target
/// or exported PI. The view is the BASED declaration or caller's prototype.
pub struct StorageLink<'a> {
    owner: &'a Contract,
    view: &'a Contract,
}
/// Return unambiguous links between a provider and a consumer, including matches.
pub fn storage_links<'a>(provider: &'a Unit, consumer: &'a Unit) -> Vec<StorageLink<'a>> {
    let mut owners = Map::new();
    for c in provider.contracts.iter().filter(|x| x.export) {
        owners
            .entry((c.parameter, &c.group, &c.slot))
            .and_modify(|v| *v = None)
            .or_insert(Some(c));
    }
    consumer
        .contracts
        .iter()
        .filter(|x| !x.export)
        .filter_map(|view| {
            let owner = owners
                .get(&(view.parameter, &view.group, &view.slot))?
                .as_ref()?;
            Some(StorageLink { owner, view })
        })
        .collect()
}
impl StorageLink<'_> {
    pub fn symbol(&self) -> &str {
        &self.view.group
    }
    pub fn slot(&self) -> &str {
        &self.view.slot
    }
    pub fn view_name(&self) -> &str {
        &self.view.name
    }
    pub fn compatible(&self) -> bool {
        self.owner.kind == self.view.kind
    }
    pub fn layouts(&self) -> (String, String) {
        (self.owner.kind.describe(), self.view.kind.describe())
    }
    /// Read a temporal field with the view's byte width. Adjacent bytes must
    /// be provided explicitly. Never synthesize missing bytes or normalize dates.
    pub fn read_temporal<'b>(&self, storage: &'b [u8]) -> Result<&'b [u8], String> {
        let (Shape::Temporal(_, n), Shape::Temporal(_, width)) =
            (&self.owner.kind, &self.view.kind)
        else {
            return Err("expected temporal fields".into());
        };
        if storage.len() < *n {
            return Err("incomplete owner image".into());
        }
        storage
            .get(..*width)
            .ok_or_else(|| "view requires adjacent bytes".into())
    }
    /// Replay a numeric transfer across a prototype, or a BASED write into
    /// zero-initialized storage. This does not run procedure bodies.
    pub fn transfer_numeric(&self, value: &str) -> Result<String, String> {
        let (src, dst) = if self.view.parameter && self.slot() == "return" {
            (&self.owner.kind, &self.view.kind)
        } else {
            (&self.view.kind, &self.owner.kind)
        };
        let raw = src.encode(value)?;
        let invalid = || "MCH1202 Decimal data error".to_string();
        match dst {
            Shape::Scalar(Kind::Packed(p, s)) => {
                let mut image = crate::layout::packed(&zero(*s), *p, *s)?;
                let n = image.len().min(raw.len());
                image[..n].copy_from_slice(&raw[..n]);
                crate::layout::unpacked(&image, *p, *s).map_err(|_| invalid())
            }
            Shape::Scalar(Kind::Decimal(p, s)) => {
                if raw.len() < *p as usize {
                    return Err(invalid());
                }
                let mut digits = String::new();
                for (i, b) in raw[..*p as usize].iter().enumerate() {
                    let last = i + 1 == *p as usize;
                    if b & 15 > 9 || b >> 4 != 15 && !(last && matches!(b >> 4, 12 | 13)) {
                        return Err(invalid());
                    }
                    digits.push(char::from(b'0' + (b & 15)));
                }
                if raw[*p as usize - 1] >> 4 == 13 {
                    digits.insert(0, '-')
                }
                crate::layout::unpacked(
                    &crate::layout::packed(&insert_point(digits, *s), *p, *s)?,
                    *p,
                    *s,
                )
            }
            _ => Err("unsupported numeric receiver".into()),
        }
    }
}
fn insert_point(mut digits: String, s: u32) -> String {
    if s > 0 {
        let index = digits.len() - s as usize;
        digits.insert(index, '.');
        if index == usize::from(digits.starts_with('-')) {
            digits.insert(index, '0')
        }
    }
    digits
}
fn zero(s: u32) -> String {
    insert_point("0".repeat(s as usize + 1), s)
}
impl Shape {
    pub(crate) fn encode(&self, value: &str) -> Result<Vec<u8>, String> {
        if value.len() > 66 {
            return Err("numeric width limit".into());
        }
        match self {
            Self::Scalar(Kind::Packed(p, s)) => crate::layout::packed(value, *p, *s),
            Self::Scalar(Kind::Decimal(p, s)) => {
                let packed = crate::layout::packed(value, *p, *s)?;
                let mut digits: Vec<_> = packed
                    .iter()
                    .flat_map(|b| [b >> 4, b & 15])
                    .skip(usize::from(p.is_multiple_of(2)))
                    .take(*p as usize)
                    .map(|d| 0xf0 | d)
                    .collect();
                if value.starts_with('-') {
                    *digits.last_mut().unwrap() &= 0xdf;
                }
                Ok(digits)
            }
            Self::Binary(p, int) => {
                let n = value.parse::<i32>().map_err(|_| "invalid binary integer")?;
                if !int && n.unsigned_abs() >= 10u32.pow(*p) {
                    return Err("binary precision overflow".into());
                }
                if *p <= 5 {
                    Ok(i16::try_from(n)
                        .map_err(|_| "binary overflow")?
                        .to_be_bytes()
                        .into())
                } else {
                    Ok(n.to_be_bytes().into())
                }
            }
            _ => Err("unsupported numeric sender".into()),
        }
    }
}

/// Layout-only DDS for linked modules. Actual disk I/O still requires schema().
pub(crate) fn linked_layout(
    file: &str,
    dds: &str,
    disk: bool,
    options: &Map<String, String>,
) -> crate::Res<Map<String, Shape>> {
    let mut cat = Catalog::default();
    cat.add_dds(file, dds)?;
    let formats = cat.formats(file)?;
    let [(fmt, fields)] = formats.as_slice() else {
        return Err("expected one linked record format".into());
    };
    let layout = cat.layout(file, fmt, 0);
    let m = Model {
        options: options.clone(),
        ..Default::default()
    };
    let mut result = Map::new();
    for field in fields {
        let ty = if let Some(ty) = layout.fields.get(field) {
            Shape::Scalar(match ty {
                Kind::Decimal(p, s) if disk => Kind::Packed(*p, *s),
                _ => ty.clone(),
            })
        } else if let Some(n) = layout.binary.get(field) {
            let int = options.get("EXTBININT").is_some_and(|s| s == "*YES");
            let n = *n + u32::from(int);
            if disk {
                Shape::Scalar(Kind::Packed(n, 0))
            } else {
                Shape::Binary(n, int)
            }
        } else if let Some(description) = layout.temporal.get(field) {
            dds_temporal(description, disk, &m).ok_or("unsupported temporal format")?
        } else {
            return Err(format!("unknown linked type {field}"));
        };
        result.insert(field.clone(), ty);
    }
    Ok(result)
}
