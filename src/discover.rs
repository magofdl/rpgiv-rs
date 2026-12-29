//! Static dependency inventory. Never execute code or return fixture values.
use super::*;
use std::collections::BTreeSet as Set;

#[derive(Default, Serialize)]
pub struct Inventory {
    pub parsed: bool,
    #[serde(skip)]
    references: Set<String>,
    pub dependencies: Map<String, Set<String>>,
    pub missing: Set<String>,
    pub unresolved: Set<String>,
    pub operations: Map<String, Set<String>>,
    pub keys: Map<String, Vec<String>>,
    pub response_slots: Map<String, Set<String>>,
}
impl Inventory {
    fn require(&mut self, kind: &str, key: &str, supplied: bool) {
        self.dependencies
            .entry(kind.into())
            .or_default()
            .insert(if key.is_empty() {
                kind.into()
            } else {
                key.into()
            });
        if !supplied {
            self.missing.insert(if key.is_empty() {
                kind.into()
            } else {
                format!("{kind}/{key}")
            });
        }
    }
    fn operation(&mut self, kind: &str, name: &str) {
        self.operations
            .entry(kind.into())
            .or_default()
            .insert(name.into());
    }
    fn context(&mut self, key: &Expr, f: &Fixture) {
        if let Expr::Lit(Value::Text(k)) = key {
            self.require("context", k, f.context.contains_key(k))
        } else {
            self.unresolved.insert("dynamic context key".into());
        }
    }
    fn expr(&mut self, e: &Expr, f: &Fixture) {
        use Expr::*;
        match e {
            Date => self.require("date", "", f.date.is_some()),
            Context(k) => {
                self.context(k, f);
                self.expr(k, f)
            }
            Binary(_, a, b) | DiffYears(a, b) => {
                self.expr(a, f);
                self.expr(b, f)
            }
            TestNumeric(a) | IsoDate(a) | Dec(a, ..) | Trim(a, _) | Subdt(a, _) | AsText(a) => {
                self.expr(a, f)
            }
            Apply(name, args) => {
                if name == "%INFO"
                    && let [Lit(Value::Text(key))] = args.as_slice()
                {
                    self.require("context", key, f.context.contains_key(key))
                }
                if name == "%SHTDN" {
                    self.require("context", "SHTDN", f.context.contains_key("SHTDN"))
                }
                if matches!(name.as_str(), "%DATECHAR" | "%DATEDEC")
                    && matches!(args.get(1),Some(Lit(Value::Text(fmt))) if matches!(fmt.as_str(),"*JOBRUN"|"*LONGJOBRUN"))
                {
                    self.require("context", "DATFMT", f.context.contains_key("DATFMT"))
                }
                if !name.starts_with('%') {
                    self.references.insert(name.clone());
                }
                self.args(args, f)
            }
            Check(args) | Lookup(args) | Xlate(args) | Substring(args) | NaturalSubstring(args) => {
                self.args(args, f)
            }
            Address(k) => self.operation("paddr", k),
            Selected(_)
            | Lit(_)
            | Var(_)
            | Fill(_)
            | Size(_)
            | Elem(_)
            | Eof(_)
            | TemporalText(_, _)
            | Equal(_)
            | Found(_)
            | IoError => (),
        }
    }
    fn args(&mut self, args: &[Expr], f: &Fixture) {
        for e in args {
            self.expr(e, f)
        }
    }
}

// Use the parser's tokens so quoted text never introduces a table reference.
pub(crate) fn sql_sources(tokens: &[String]) -> Vec<String> {
    let mut ctes = Set::new();
    let mut tables = Set::new();
    let mut from = vec![false];
    for (i, t) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).map(String::as_str);
        let nested = from.len() > 1;
        let active = from.last_mut().unwrap();
        match t.as_str() {
            "(" => from.push(false),
            ")" if nested => {
                from.pop();
            }
            "WHERE" | "HAVING" | "ORDER" | "GROUP" | "LIMIT" | "UNION" | "EXCEPT" | "INTERSECT" => {
                *active = false
            }
            "FROM" | "JOIN" | "," if t != "," || *active => {
                *active = true;
                if let Some(name) = next
                    && name != "("
                {
                    tables.insert(name);
                }
            }
            "AS" if next == Some("(") && i > 0 => {
                let mut at = i - 1;
                if tokens[at] == ")" {
                    while at > 0 && tokens[at] != "(" {
                        at -= 1;
                    }
                    at = at.saturating_sub(1);
                }
                ctes.insert(tokens[at].as_str());
            }
            _ => (),
        }
    }
    tables.difference(&ctes).map(|k| k.to_string()).collect()
}

/// Inspect an RPG III (legacy=true) or RPG IV source against in-memory inputs.
/// Missing copy members produce a partial inventory, never a guessed expansion.
pub fn discover(src: &str, legacy: bool, f: &Fixture) -> Res<Inventory> {
    let mut out = Inventory::default();
    let expanded = source::expand_tracking(src, &f.members, legacy, &mut |key, found| {
        out.require("members", key, found);
        found
    })?;
    if !out.missing.is_empty() {
        return Ok(out);
    }
    let p = if legacy {
        parse_rpg3(&expanded)?
    } else {
        parse(&expanded)?
    };
    let mut inventory = p.dependencies(f)?;
    inventory.dependencies.extend(out.dependencies);
    Ok(inventory)
}

impl Program {
    /// Inspect a parsed or linked program. Use discover for copy-member tracking.
    pub fn dependencies(&self, f: &Fixture) -> Res<Inventory> {
        let p = self;
        let mut out = Inventory {
            parsed: true,
            ..Inventory::default()
        };
        let datetime = p.modules[0].first("CVTOPT") == Some("*DATETIME");
        let mut formats = Map::new();
        for text in &f.dds {
            let fmt = dds::schema_with(text, datetime)?;
            if formats.insert(fmt.name.clone(), fmt).is_some() {
                return Err("duplicate DDS format".into());
            }
        }
        let mut files = Set::new();
        let mut screens = Set::new();
        let mut prototypes = Set::new();
        let mut layouts = Map::new();
        let mut unknown_format = false;
        let mut unknown_screen = false;
        for s in &p.body {
            let id = match &s.op {
                Op::Prototype(alias, ..) => {
                    prototypes.insert(alias);
                    continue;
                }
                Op::ArrayDevice(dev) => {
                    if dev.input {
                        out.require("tables", &dev.name, f.tables.contains_key(&dev.name))
                    }
                    if dev.output {
                        out.operation("write", &dev.name)
                    }
                    continue;
                }
                Op::Printer(p) => {
                    out.operation("printer", &p.name);
                    continue;
                }
                Op::Workstation(k, lists, feedback) => {
                    let station = f.workstations.get(k);
                    out.require("workstations", k, station.is_some());
                    if let Some(station) = station {
                        screens.extend(station.formats.keys().cloned())
                    } else {
                        unknown_screen = true
                    }
                    for (name, _) in lists {
                        out.require(
                            "screen_formats",
                            name,
                            station.is_some_and(|st| st.formats.contains_key(name)),
                        );
                        out.operation("subfile", name)
                    }
                    if feedback.is_some() {
                        out.require("feedback", k, f.feedback.contains_key(k));
                    }
                    continue;
                }
                Op::File(spec) | Op::QualifiedFile(spec) => {
                    let k = &spec.name;
                    files.insert(k.clone());
                    let table = spec.table_key();
                    out.require("tables", &table, f.tables.contains_key(&table));
                    if let Some(handler) = &spec.handler {
                        out.require("calls", handler, f.calls.contains_key(handler))
                    }
                    if let Some(ind) = &spec.external {
                        out.require("context", ind, f.context.contains_key(ind))
                    }
                    if spec.keyed {
                        out.operation("keyed", k)
                    }
                    if spec.feedback.is_some() {
                        out.require("feedback", k, f.feedback.contains_key(k));
                    }
                    spec.description.as_ref().unwrap_or(k)
                }
                Op::ExternalDs(_, id, ..) => id,
                _ => continue,
            };
            if let Some(text) = f.members.get(&format!("DDS:{id}"))
                && !formats.contains_key(id)
            {
                let fmt = match &s.op {
                    Op::File(spec) | Op::QualifiedFile(spec) => {
                        dds::disk_schema(text, spec, datetime)?
                    }
                    _ => dds::schema_with(text, datetime)?,
                };
                formats.insert(id.clone(), fmt);
            }
            out.require("dds", id, formats.contains_key(id));
            if let Op::ExternalDs(name, ..) = &s.op {
                layouts.insert(name, id);
            } else if let Some(fmt) = formats.get(id) {
                let (file, record) = match &s.op {
                    Op::File(spec) | Op::QualifiedFile(spec) => (
                        &spec.name,
                        spec.rename.as_ref().map_or(&fmt.name, |(_, new)| new),
                    ),
                    _ => (id, &fmt.name),
                };
                files.insert(if matches!(s.op, Op::QualifiedFile(_)) {
                    format!("{file}.{record}")
                } else {
                    record.clone()
                });
                if matches!(&s.op,Op::File(spec)|Op::QualifiedFile(spec) if spec.keyed) {
                    out.require("keys", id, !fmt.keys.is_empty());
                    out.keys.insert(id.clone(), fmt.keys.clone());
                }
            } else {
                unknown_format = true
            }
        }
        for (name, path) in &f.chain_formats {
            if files.contains(&path.file) {
                files.insert(name.clone());
                out.keys.insert(name.clone(), path.keys.clone());
            }
        }
        let mut file_args = Set::new();
        for s in &p.body {
            use Op::*;
            match &s.op {
                Signature(_, args) => {
                    for param in args {
                        if matches!(param.mode, Mode::File(_)) {
                            file_args.insert(param.name.clone());
                        }
                    }
                }
                End(true) => file_args.clear(),
                Entry(None) => out.require("entry", "", f.entry.is_some()),
                Read(k) => {
                    out.operation("read", k);
                    if !files.contains(k) && !file_args.contains(k) {
                        out.require("tables", k, f.tables.contains_key(k))
                    }
                }
                Device(file, e, acquire) => {
                    out.operation(if *acquire { "acq" } else { "rel" }, file);
                    out.expr(e, f)
                }
                Sax(_, _, e) => out.expr(e, f),
                Document(op, record, doc) => {
                    out.operation(&op.to_ascii_lowercase(), record);
                    out.expr(doc, f)
                }
                Post(file) => out.operation("post", file),
                Access(a) | Receive(a, _) => {
                    out.operation(&a.op.to_ascii_lowercase(), &a.file);
                    if !files.contains(&a.file) {
                        if a.op == "CHAIN" && a.keys.len() == 1 && matches!(s.op, Access(_)) {
                            out.require("indexed", &a.file, f.indexed.contains_key(&a.file));
                        } else {
                            out.unresolved
                                .insert(format!("undeclared file or record format {}", a.file));
                        }
                    }
                    out.args(&a.keys, f)
                }
                Chain(e, k, _) => {
                    out.expr(e, f);
                    out.operation("chain", k);
                    if !files.contains(k) && !screens.contains(k) {
                        out.require("indexed", k, f.indexed.contains_key(k))
                    }
                }
                Write(k) | Update(k, _) | UpdateHandled(k, _) => {
                    out.operation(
                        if matches!(s.op, Write(_)) {
                            "write"
                        } else {
                            "update"
                        },
                        k,
                    );
                    if !files.contains(k) && !screens.contains(k) {
                        if unknown_format || unknown_screen {
                            out.unresolved.insert(format!("output format {k}"));
                        } else {
                            out.require("outputs", k, f.outputs.contains_key(k))
                        }
                    }
                }
                Delete(k) => out.operation("delete", k),
                Exfmt(k) | ReadChanged(k) => {
                    out.require("screen_formats", k, screens.contains(k));
                    out.operation(
                        if matches!(s.op, Exfmt(_)) {
                            "exfmt"
                        } else {
                            "readc"
                        },
                        k,
                    )
                }
                Sql(q) => match q {
                    crate::Sql::Values(_, e) => out.expr(e, f),
                    crate::Sql::TemporalValues(values, _) => {
                        for (_, expr, _) in values {
                            out.expr(expr, f);
                        }
                    }
                    crate::Sql::Declare(_, k, _) | crate::Sql::Filtered(_, k, ..) => {
                        out.require("tables", k, f.tables.contains_key(k))
                    }
                    crate::Sql::Into(q, _) | crate::Sql::Query(_, q) => {
                        for k in &q.sources {
                            out.require("tables", k, f.tables.contains_key(k));
                            if f.tables.get(k).is_some_and(Vec::is_empty)
                                && !f.members.contains_key(&format!("DDS:{k}"))
                                && !files.contains(k)
                            {
                                out.require("outputs", k, f.outputs.contains_key(k))
                            }
                        }
                    }
                    _ => (),
                },
                ExternalCall(k, args) => {
                    out.require("calls", k, f.calls.contains_key(k));
                    out.response_slots
                        .entry(k.clone())
                        .or_default()
                        .extend((1..=args.len()).map(|i| format!("${i}")));
                    out.args(args, f)
                }
                Invoke(k, true, args) if !p.routines.contains_key(k) && !prototypes.contains(k) => {
                    if k == "SEND" {
                        out.operation("send", k)
                    } else {
                        out.require("calls", k, f.calls.contains_key(k));
                    }
                    out.args(args, f)
                }
                Area(_, name) => {
                    let key = format!("DTAARA:{name}");
                    out.require("context", &key, f.context.contains_key(&key))
                }
                Legacy(op, args) => {
                    match op.as_str() {
                        "RAF" | "RAWFILE" => {
                            if let Some(Expr::Var(name)) = args.first() {
                                out.require("tables", name, f.tables.contains_key(name));
                                if let Some(dev) = p.modules[0].rawfiles.get(name)
                                    && let Some(target) = &dev.program
                                {
                                    out.require("calls", target, f.calls.contains_key(target))
                                }
                            }
                        }
                        "INPUT" => out.context(&args[1], f),
                        "DATE" | "DATEL" => out.require("date", "", f.date.is_some()),
                        "TIME" => {
                            out.require("context", "TIME", f.context.contains_key("TIME"));
                            out.unresolved.insert(
                                "TIME may also require date depending on field width".into(),
                            );
                        }
                        "STATUS" => {
                            if let Some(Expr::Var(k)) = args.first()
                                && let Some(fmt) = layouts.get(k).and_then(|id| formats.get(*id))
                            {
                                for (name, _) in &fmt.fields {
                                    let key = format!("PSDS:{name}");
                                    out.require("context", &key, f.context.contains_key(&key));
                                }
                            }
                        }
                        _ => (),
                    }
                    out.args(args, f)
                }
                Invoke(k, true, args) | Procedure(k, args) => {
                    out.references.insert(k.clone());
                    out.args(args, f)
                }
                ClockInit(_, _, true) => {
                    out.require("context", "JOBDATE", f.context.contains_key("JOBDATE"))
                }
                ClockInit(name, _, false) | SetClock(name) => {
                    if let Some(crate::check::pointers::Shape::Temporal(fmt, _)) =
                        p.shared.shapes.get(name)
                    {
                        if fmt.starts_with("DATE(") {
                            out.require("date", "", f.date.is_some());
                        } else {
                            let key = if *fmt == "TIMESTAMP" {
                                "TIMESTAMP"
                            } else {
                                "TIME"
                            };
                            out.require("context", key, f.context.contains_key(key));
                        }
                    }
                }
                RoutedMessage(_, args) => {
                    out.expr(&args.0, f);
                    out.expr(&args.1, f);
                    if let Some(e) = &args.2 {
                        out.expr(e, f)
                    }
                }
                BindData(_, target) => out.operation("addr", target),
                Invoke(_, false, args) => out.args(args, f),
                Declare(_, _, Some(e))
                | Nullable(_, _, Some(e), _)
                | EnumField(_, _, Some(e), _)
                | SetNull(_, e)
                | Like(_, _, Some(e))
                | Set(_, e)
                | Message(_, e)
                | Display(e)
                | ForEach(_, e, _)
                | Selector(_, e)
                | If(e, _)
                | While(e, _)
                | Until(e)
                | Result(e)
                | Move(_, e)
                | RightAdjust(_, e)
                | MoveLeft(_, e) => out.expr(e, f),
                Assert {
                    condition, message, ..
                } => {
                    out.expr(condition, f);
                    if let Some(text) = message {
                        out.expr(text, f)
                    }
                }
                For(_, a, b, c, ..) => {
                    out.expr(a, f);
                    out.expr(b, f);
                    out.expr(c, f)
                }
                StoreString(args, rhs) => {
                    out.args(args, f);
                    out.expr(rhs, f)
                }
                Substring(_, args) => out.args(args.as_slice(), f),
                SetIndex(_, a, b) => {
                    out.expr(a, f);
                    out.expr(b, f)
                }
                _ => (),
            }
        }
        for stmt in &p.body {
            let Op::Prototype(alias, ret, target, params) = &stmt.op else {
                continue;
            };
            if !out.references.contains(alias) {
                continue;
            }
            if target.starts_with("JAVA:") {
                out.require("context", target, f.context.contains_key(target));
                continue;
            }
            let bound;
            let k = if let Some(k) = target.strip_prefix("PGM:") {
                k
            } else if let Some(k) = target.strip_prefix("SYM:") {
                if p.routines.contains_key(k) {
                    continue;
                }
                bound = p.modules[0].bound_call(k, f);
                bound.as_deref().unwrap_or(k)
            } else {
                out.unresolved
                    .insert(format!("procedure pointer {alias} via {target}"));
                continue;
            };
            let response = f.calls.get(k);
            out.require("calls", k, response.is_some());
            let slots = out.response_slots.entry(k.into()).or_default();
            for (i, param) in params.iter().enumerate() {
                if param.mode.reference() {
                    slots.insert(format!("${}", i + 1));
                }
            }
            if *ret != Kind::Void {
                slots.insert("$RETURN".into());
                if response.is_some_and(|r| !r.contains_key("$RETURN")) {
                    out.missing.insert(format!("calls/{k}/$RETURN"));
                }
            }
        }
        Ok(out)
    }
}
