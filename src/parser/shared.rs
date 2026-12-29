//! Restricted linked data pointers. Imported structures share named members,
//! never host addresses. Layouts must agree before execution.
use super::*;
use crate::check::pointers::Shape;
#[derive(Default, Debug)]
pub(crate) struct Shared {
    pub(crate) signatures: Map<usize, Prototypes>,
    pub(crate) shapes: Map<String, Shape>,
    pub(crate) next: Row,
    exports: Map<String, Vec<(String, Kind)>>,
    imports: Map<String, Vec<(String, Kind)>>,
    pub(crate) views: Map<String, (String, bool)>,
    pointers: std::collections::BTreeSet<String>,
}
impl Shared {
    pub(crate) fn merge(&mut self, other: Self) -> Res<()> {
        if !other.exports.is_empty() || !self.imports.is_empty() {
            return Err("only driver exports supported for shared data".into());
        }
        self.signatures.extend(other.signatures);
        self.shapes.extend(other.shapes);
        self.next.extend(other.next);
        for (name, fields) in other.imports {
            if self.exports.get(&name) != Some(&fields) {
                return Err(format!("missing or incompatible shared structure {name}"));
            }
        }
        for (name, v) in other.views {
            if !self.pointers.contains(&v.0) || self.views.insert(name, v).is_some() {
                return Err("missing pointer or duplicate based view".into());
            }
        }
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct State {
    pub(super) layout: shared_layout::Layout,
    private: Row,
    implicit: std::collections::BTreeSet<String>,
    pub shared: Shared,
    block: Option<(String, bool)>,
    interface: bool,
    procedure: bool,
    external: Vec<String>,
    templates: Map<String, VecDeque<String>>,
}
impl State {
    pub fn finish(self) -> Res<Shared> {
        self.layout.finish()?;
        if self.block.is_some() || self.interface {
            return Err("unfinished shared declaration".into());
        }
        Ok(self.shared)
    }
    pub fn adapt(
        &mut self,
        t: &mut Tokens,
        body: &mut Block,
        line: usize,
        members: &Row,
    ) -> Res<bool> {
        if !self.interface
            && self.block.is_none()
            && !self.procedure
            && self
                .layout
                .adapt(t, body, line, members, &mut self.shared)?
        {
            return Ok(true);
        }
        let a = t.0.iter().map(String::as_str).collect::<Vec<_>>();
        let mut emit = |op| body.push(Statement { line, op });
        if let Some((ds, export)) = &self.block {
            if a == ["END-DS"] {
                self.block = None;
                return Ok(true);
            }
            let name = t.name()?;
            let ty = match t.get()?.as_str() {
                "POINTER" => Kind::Pointer,
                "IND" => Kind::Ind,
                _ => return Err("shared DS supports only pointers and indicators".into()),
            };
            if !t.0.is_empty() {
                return Err("unsupported shared member keywords".into());
            }
            if ty == Kind::Pointer && !self.shared.pointers.insert(name.clone()) {
                return Err("duplicate shared pointer".into());
            }
            let map = if *export {
                &mut self.shared.exports
            } else {
                &mut self.shared.imports
            };
            map.get_mut(ds).unwrap().push((name.clone(), ty.clone()));
            if *export {
                emit(Op::Declare(name, ty, None))
            }
            return Ok(true);
        }
        if self.interface {
            if a == ["END-PI"] {
                self.interface = false;
                return Ok(true);
            }
            let name = t.name()?;
            let ty = t.kind()?;
            if !matches!(ty, Kind::Char(_)) || !t.0.is_empty() {
                return Err("linked cycle PI requires simple CHAR inputs".into());
            }
            emit(Op::Declare(
                name.clone(),
                ty,
                Some(Expr::Context(Box::new(Expr::Lit(Value::Text(name))))),
            ));
            return Ok(true);
        }
        if let ["DCL-S", name, ty @ ..] = a.as_slice()
            && matches!(ty.first(), Some(&"DATE" | &"TIME"))
            && !self.procedure
            && let (base, init) = (match ty {
                [base @ .., "INZ", "(", "*SYS", ")"] => (base, Some(false)),
                ["DATE", rest @ .., "INZ", "(", "*JOB", ")"] => (&ty[..1 + rest.len()], Some(true)),
                _ => (ty, None),
            })
            && let Some(shape @ Shape::Temporal(_, width)) = self.layout.resolve(base)
        {
            let mut decl = Tokens(t.0.clone());
            decl.need("DCL-S")?;
            decl.name()?;
            self.shared.shapes.insert(name.to_string(), shape.clone());
            self.layout.fields.insert(name.to_string(), shape);
            if let Some(job) = init {
                emit(Op::ClockInit(name.to_string(), Kind::Char(width), job))
            } else {
                let kind = match base {
                    ["DATE", "(", "*ISO", ")"] => Kind::Temporal(Temporal::IsoDate),
                    ["TIME", "(", "*HMS", ")"] => Kind::Temporal(Temporal::HmsTime),
                    _ => Kind::Char(width),
                };
                emit(Op::Declare(name.to_string(), kind, None));
            }
            return Ok(true);
        }
        let clock = match a.as_slice() {
            [ds, ".", member, "=", fun, "(", ")"] => Some((format!("{ds}.{member}"), fun)),
            [field, "=", fun, "(", ")"] => Some((field.to_string(), fun)),
            _ => None,
        };
        if let Some((k, fun)) = clock
            && let Some(Shape::Temporal(fmt, _)) = self.shared.shapes.get(&k)
        {
            let compatible = match *fun {
                "%DATE" => fmt.starts_with("DATE("),
                "%TIME" => fmt.starts_with("TIME("),
                "%TIMESTAMP" => *fmt == "TIMESTAMP",
                _ => false,
            };
            if !compatible {
                return Err("incompatible temporal assignment".into());
            }
            emit(Op::SetClock(k));
            return Ok(true);
        }
        match a.as_slice() {
            [op @ ("OPEN" | "CLOSE"), file] if self.layout.type_files.contains(*file) => {
                emit(Op::LayoutOnlyIo(format!("{op} {file}")));
                return Ok(true);
            }
            ["DCL-PROC", ..] => self.procedure = true,
            ["DCL-PI", name] if !self.procedure && *name != "*N" => {
                self.interface = true;
                return Ok(true);
            }
            ["DCL-DS", name, "ALIGN", mode @ ("IMPORT" | "EXPORT")] if !self.procedure => {
                let export = *mode == "EXPORT";
                let map = if export {
                    &mut self.shared.exports
                } else {
                    &mut self.shared.imports
                };
                if map.insert(name.to_string(), vec![]).is_some() {
                    return Err("duplicate shared DS".into());
                }
                self.block = Some((name.to_string(), export));
                return Ok(true);
            }
            ["DCL-DS", name, rest @ ..]
                if rest.contains(&"EXTNAME") && rest.contains(&"TEMPLATE") =>
            {
                if !rest.contains(&"QUALIFIED") {
                    self.external.push(name.to_string())
                }
                if rest.last() == Some(&"END-DS") {
                    t.0.pop_back();
                    let mut d = Declarations::default();
                    emit(
                        d.statement(Tokens(t.0.clone()))?
                            .ok_or("invalid external template")?,
                    );
                    return Ok(true);
                }
            }
            ["DCL-PR", name, "PACKED" | "ZONED", ..] if !a.contains(&"EXTPROC") => {
                let n = name.to_string();
                self.implicit.insert(n.clone());
                t.0.extend(["EXTPROC".into(), "(".into(), format!("'{n}"), ")".into()]);
                return Ok(false);
            }
            ["DCL-PR", name] => {
                self.implicit.insert(name.to_string());
                let n = name.to_string();
                t.0.extend(["EXTPROC".into(), "(".into(), format!("'{n}"), ")".into()]);
                return Ok(false);
            }
            ["DCL-PR", name, "END-PR"] => {
                emit(Op::Prototype(
                    name.to_string(),
                    Kind::Void,
                    format!("SYM:{name}"),
                    vec![],
                ));
                return Ok(true);
            }
            ["DCL-S", name, .., "TEMPLATE"] if !self.procedure => {
                let ty: VecDeque<_> = t.0.iter().skip(2).take(a.len() - 3).cloned().collect();
                let mut spec = Tokens(ty.clone());
                if spec.eat("LIKE") {
                    spec.need("(")?;
                    let base = spec.field_name()?;
                    if let Some(field) = self.layout.fields.get(&base).cloned() {
                        self.layout.fields.insert(name.to_string(), field);
                    }
                    spec.need(")")?;
                } else {
                    let kind = spec.kind()?;
                    self.layout
                        .fields
                        .insert(name.to_string(), Shape::Scalar(kind));
                }
                if !spec.0.is_empty() {
                    return Err("unsupported scalar template keywords".into());
                }
                if self.templates.insert(name.to_string(), ty).is_some() {
                    return Err("duplicate scalar template".into());
                }
                return Ok(true);
            }
            ["DCL-S", name, ty @ .., "BASED", "(", ptr, ")"] if !self.procedure => {
                if !self.shared.pointers.contains(*ptr) {
                    return Err(format!("unknown shared pointer {ptr}"));
                }
                let resolved = if let Some(shape) = self.layout.resolve(ty) {
                    Some(shape)
                } else if matches!(ty.first(), Some(&"PACKED" | &"ZONED" | &"CHAR"))
                    && !ty.contains(&"%LEN")
                {
                    let mut spec = Tokens(ty.iter().map(|s| s.to_string()).collect());
                    let k = spec.kind()?;
                    if !spec.0.is_empty() {
                        return Err("trailing BASED keywords".into());
                    }
                    Some(Shape::Scalar(k))
                } else {
                    None
                };
                if let Some(shape) = resolved {
                    if self
                        .shared
                        .views
                        .insert(name.to_string(), (ptr.to_string(), false))
                        .is_some()
                    {
                        return Err("duplicate view".into());
                    }
                    emit(Op::Declare(
                        name.to_string(),
                        shared_layout::kind(&shape),
                        None,
                    ));
                    self.shared.shapes.insert(name.to_string(), shape);
                    return Ok(true);
                }
                let (src, packed) = match ty {
                    ["LIKE", "(", s, ")"] => (*s, false),
                    [
                        "PACKED",
                        "(",
                        "%LEN",
                        "(",
                        s,
                        ")",
                        ":",
                        "%DECPOS",
                        "(",
                        b,
                        ")",
                        ")",
                    ] if s == b => (*s, true),
                    _ => return Err("unsupported BASED type".into()),
                };
                let mut spec = Tokens(
                    self.templates
                        .get(src)
                        .ok_or("missing scalar template")?
                        .clone(),
                );
                let op = if spec.eat("LIKE") {
                    spec.need("(")?;
                    let mut path = spec.field_name()?;
                    spec.need(")")?;
                    if !path.contains('.') {
                        let [ds] = self.external.as_slice() else {
                            return Err("expected one unqualified EXTNAME template".into());
                        };
                        path = format!("{ds}.{path}")
                    }
                    Op::Like(name.to_string(), path, None)
                } else {
                    let kind = spec.kind()?;
                    if packed {
                        return Err("expected LIKE template for packed projection".into());
                    }
                    Op::Declare(name.to_string(), kind, None)
                };
                if !spec.0.is_empty()
                    || self
                        .shared
                        .views
                        .insert(name.to_string(), (ptr.to_string(), packed))
                        .is_some()
                {
                    return Err("invalid based template or duplicate view".into());
                }
                emit(op);
                return Ok(true);
            }
            [ptr, "=", "%ADDR", "(", ds, ".", field, ")"]
                if self.shared.pointers.contains(*ptr) =>
            {
                emit(Op::BindData(ptr.to_string(), format!("{ds}.{field}")));
                return Ok(true);
            }
            [ptr, "=", "%ADDR", "(", target, ")"] if self.shared.pointers.contains(*ptr) => {
                emit(Op::BindData(ptr.to_string(), target.to_string()));
                return Ok(true);
            }
            [ptr, "=", ..] if self.shared.pointers.contains(*ptr) => {
                return Err("shared data pointer requires %ADDR(global)".into());
            }
            _ => (),
        }
        Ok(false)
    }
}

impl Machine<'_> {
    pub(crate) fn temporal_value(&self, k: &str) -> Res<Value> {
        self.clock_value(k, false)
    }
    pub(crate) fn clock_value(&self, k: &str, job: bool) -> Res<Value> {
        let shared = &self.program.shared;
        let Shape::Temporal(fmt, width) = shared.shapes[k] else {
            return Err("expected temporal field".into());
        };
        if let Some((ptr, _)) = shared.views.get(k) {
            let mut name = self.addresses.get(ptr).ok_or("unbound temporal pointer")?;
            let mut bytes = Vec::new();
            while bytes.len() < width {
                let data = self
                    .vars
                    .get(name)
                    .ok_or("missing temporal field")?
                    .1
                    .bytes()?;
                bytes.extend_from_slice(&data[..data.len().min(width - bytes.len())]);
                if bytes.len() < width {
                    name = shared
                        .next
                        .get(name)
                        .ok_or("temporal read requires adjacent field")?;
                }
            }
            return Ok(Value::image(bytes));
        }
        let value = match fmt {
            label if label.starts_with("DATE(") => {
                let date = if job {
                    self.fixture
                        .context
                        .get("JOBDATE")
                        .ok_or("missing JOBDATE")?
                        .as_str()
                } else {
                    self.fixture.date.as_deref().ok_or("missing date")?
                };
                let (y, m, d) = functions::components(date)?;
                if width == 8 && !(1940..=2039).contains(&y) {
                    return Err("two-digit RPG date requires a year from 1940 to 2039".into());
                }
                match label {
                    "DATE(*DMY/)" => format!("{d:02}/{m:02}/{:02}", y % 100),
                    "DATE(*MDY/)" => format!("{m:02}/{d:02}/{:02}", y % 100),
                    "DATE(*YMD/)" => format!("{:02}/{m:02}/{d:02}", y % 100),
                    "DATE(*USA/)" => format!("{m:02}/{d:02}/{y:04}"),
                    "DATE(*EUR.)" => format!("{d:02}.{m:02}.{y:04}"),
                    "DATE(*ISO-)" | "DATE(*JIS-)" => date.to_owned(),
                    _ => return Err("unsupported date layout".into()),
                }
            }
            "TIME(*HMS:)" | "TIME(*ISO.)" => {
                let time = self.fixture.context.get("TIME").ok_or("missing TIME")?;
                if !time.is_ascii()
                    || time.len() != 8
                    || time.split(':').count() != 3
                    || time.split(':').zip([24, 60, 60]).any(|(v, max)| {
                        v.len() != 2
                            || !v.bytes().all(|b| b.is_ascii_digit())
                            || v.parse::<u32>().unwrap() >= max
                    })
                {
                    return Err("invalid TIME".into());
                }
                if fmt == "TIME(*ISO.)" {
                    time.replace(':', ".")
                } else {
                    time.clone()
                }
            }
            _ => self
                .fixture
                .context
                .get("TIMESTAMP")
                .ok_or("missing TIMESTAMP")?
                .clone(),
        };
        if value.len() != width || !value.is_ascii() {
            return Err("invalid temporal width".into());
        }
        Ok(Value::Text(value))
    }
}

impl State {
    // Resolve decimal LIKE before the ordinary declaration parser, while
    // the module's own file and template names still have distinct meanings.
    pub fn prepare(&mut self, t: &mut Tokens, block: Option<&Declaration>, unit: usize) -> Res<()> {
        let signature = matches!(
            block,
            Some(Declaration::Prototype(..) | Declaration::Interface(..))
        );
        let decl = matches!(t.peek(), "DCL-PR" | "DCL-PI" | "DCL-S");
        let i = if decl { 2 } else { 1 };
        if (signature || decl)
            && t.0.get(i).is_some_and(|x| x == "LIKE")
            && t.0.len() >= i + 4
            && !t.0.iter().any(|x| x == "BASED" || x == "TEMPLATE")
            && let Some(Shape::Scalar(k @ (Kind::Packed(p, s) | Kind::Decimal(p, s)))) =
                self.layout.resolve(
                    &t.0.iter()
                        .skip(i)
                        .take(4)
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                )
        {
            let keyword = if matches!(k, Kind::Packed(..)) {
                "PACKED"
            } else {
                "ZONED"
            };
            let tail = t.0.split_off(i + 4);
            t.0.truncate(i);
            t.0.extend([
                keyword.into(),
                "(".into(),
                p.to_string(),
                ":".into(),
                s.to_string(),
                ")".into(),
            ]);
            t.0.extend(tail);
            if unit != 0 && !self.procedure && t.peek() == "DCL-S" {
                let name = t.0[1].clone();
                let scoped = format!("#U{unit}_{name}");
                self.private.insert(name, scoped.clone());
                t.0[1] = scoped;
            }
        }
        if !decl && block.is_none() && self.procedure {
            for tok in &mut t.0 {
                if let Some(key) = self.private.get(tok) {
                    *tok = key.clone()
                }
            }
        }
        Ok(())
    }
    pub fn collect(&mut self, body: &mut Block, unit: usize) -> Res<()> {
        let mut signatures = Map::new();
        for stmt in body.iter() {
            if let Op::Prototype(name, ty, ptr, params) = &stmt.op
                && self.implicit.contains(name)
                && signatures
                    .insert(name.clone(), (ty.clone(), ptr.clone(), params.clone()))
                    .is_some()
            {
                return Err(format!("duplicate prototype {name}"));
            }
        }
        if !signatures.is_empty() {
            body.retain(|s| !matches!(&s.op,Op::Prototype(k,..) if signatures.contains_key(k)));
            self.shared.signatures.insert(unit, signatures);
        }
        Ok(())
    }
}
