//! Collect field and key hints without reading source text or guessing by file name.
use super::*;

#[derive(Default)]
pub(super) struct Hints {
    pub declared: Columns,
    pub fields: Columns,
    pub values: Row,
    pub searches: Map<String, Vec<Expr>>,
    pub external: Row,
    pub sql: Map<String, Columns>,
    pub formats: Set<String>,
    pub feedback: Row,
    pub input: Row,
}
pub(super) fn numeric(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Decimal(..)
            | Kind::Packed(..)
            | Kind::Unsigned(_)
            | Kind::Int
            | Kind::Int5
            | Kind::Int3
            | Kind::BinaryDecimal(..)
            | Kind::Float(_)
            | Kind::Int20
    )
}
fn literal(e: &Expr) -> Option<Kind> {
    match e {
        Expr::Lit(Value::Text(s)) => Some(Kind::Char(s.len().max(1))),
        Expr::Lit(Value::Flag(_)) => Some(Kind::Ind),
        Expr::Lit(Value::Small(_) | Value::Num(_)) => Some(Kind::Decimal(12, 0)),
        Expr::Binary(op, ..) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            Some(Kind::Decimal(12, 0))
        }
        _ => None,
    }
}
impl Hints {
    fn field(&mut self, k: &str, t: Option<Kind>) {
        if k.starts_with('*') || matches!(k, "SQLCOD" | "SQLCODE" | "SQLSTATE" | "SQLSTT") {
            return;
        }
        let hint = self.fields.entry(k.into()).or_insert(Kind::Char(16));
        if let Some(ty) = t
            && (numeric(&ty) || !numeric(hint))
        {
            *hint = ty
        }
    }
    fn expr(&mut self, e: &Expr, t: Option<Kind>) {
        use Expr::*;
        match e {
            Var(k) => self.field(k, t),
            IsoDate(x) => self.expr(x, Some(Kind::Packed(8, 0))),
            DiffYears(a, b) => {
                self.expr(a, None);
                self.expr(b, None);
            }
            Binary(op, a, b) => {
                let arith = matches!(op.as_str(), "-" | "*" | "/" | "%DIV" | "%REM")
                    .then_some(Kind::Decimal(12, 0));
                self.expr(a, self.kind(b).or(arith.clone()));
                self.expr(b, self.kind(a).or(arith));
            }
            TestNumeric(x) | Trim(x, _) | AsText(x) | Context(x) | Dec(x, ..) | Subdt(x, _) => {
                self.expr(x, None)
            }
            Lookup(args)
            | Check(args)
            | Xlate(args)
            | Apply(_, args)
            | Substring(args)
            | NaturalSubstring(args) => self.args(args),
            _ => (),
        }
    }
    fn args(&mut self, args: &[Expr]) {
        for a in args {
            self.expr(a, None)
        }
    }
    pub fn kind(&self, e: &Expr) -> Option<Kind> {
        if let Expr::Var(k) = e {
            self.declared.get(k).or_else(|| self.fields.get(k)).cloned()
        } else {
            literal(e)
        }
    }
    pub fn value(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Lit(v) => Some(v.render()),
            Expr::Var(k) => self.values.get(k).cloned(),
            _ => None,
        }
    }
    fn search(&mut self, k: &str, args: &[Expr]) {
        self.args(args);
        if self
            .searches
            .get(k)
            .is_none_or(|prev| prev.len() < args.len())
        {
            self.searches.insert(k.into(), args.to_vec());
        }
    }
    pub fn collect(p: &Program) -> Res<Self> {
        let mut h = Self::default();
        let prototypes: Map<_, _> = p
            .body
            .iter()
            .filter_map(|s| match &s.op {
                Op::Prototype(k, _, _, params) => Some((k, params)),
                _ => None,
            })
            .collect();
        for s in &p.body {
            match &s.op {
                Op::Area(k, name) => {
                    h.input.insert(format!("DTAARA:{name}"), k.clone());
                }
                Op::Constant(k, ty, value) => {
                    h.declared.insert(k.clone(), ty.clone());
                    h.values.insert(k.clone(), value.render());
                }
                Op::ResultField(k, ty) => {
                    h.declared.insert(k.clone(), ty.clone());
                }
                Op::Declare(k, ty, init) => {
                    h.declared.insert(k.clone(), ty.clone());
                    if let Some(e) = init {
                        h.expr(e, Some(ty.clone()));
                        if let Some(v) = h.value(e) {
                            h.values.insert(k.clone(), v);
                        }
                    }
                }
                Op::ExternalDs(name, id, ..) => {
                    h.external.insert(name.clone(), id.clone());
                }
                Op::Positioned(k, len, fields) => {
                    h.declared.insert(k.clone(), Kind::Char(*len));
                    for (name, t, _) in fields {
                        h.declared.insert(name.clone(), t.clone());
                    }
                }
                Op::Like(k, src, _) => {
                    h.field(src, None);
                    h.declared.insert(k.clone(), Kind::Char(16));
                }
                Op::Signature(_, params) => {
                    for param in params {
                        h.declared.insert(param.name.clone(), param.kind.clone());
                    }
                }
                Op::Sql(Sql::Values(k, e))
                | Op::Set(k, e)
                | Op::Move(k, e)
                | Op::MoveLeft(k, e) => {
                    h.field(k, h.kind(e));
                    h.expr(e, h.declared.get(k).cloned());
                    if let Some(v) = h.value(e) {
                        h.values.entry(k.clone()).or_insert(v);
                    }
                }
                Op::RightAdjust(k, e) => {
                    h.field(k, h.kind(e));
                    h.expr(e, h.declared.get(k).cloned());
                }
                Op::For(k, a, b, c, ..) => {
                    h.field(k, Some(Kind::Int));
                    for e in [a, b, c] {
                        h.expr(e, Some(Kind::Int));
                    }
                }
                Op::Display(e) | Op::Result(e) | Op::If(e, _) | Op::While(e, _) | Op::Until(e) => {
                    h.expr(e, None)
                }
                Op::Chain(e, k, _) => h.search(k, std::slice::from_ref(e)),
                Op::Access(a) | Op::Receive(a, _) => h.search(&a.file, &a.keys),
                Op::File(f) | Op::QualifiedFile(f) => {
                    if let Some(ds) = &f.feedback {
                        h.feedback.insert(f.name.clone(), ds.clone());
                    }
                }
                Op::Workstation(k, _, Some(ds)) => {
                    h.feedback.insert(k.clone(), ds.clone());
                }
                Op::Invoke(k, _, args) | Op::Procedure(k, args) | Op::ExternalCall(k, args) => {
                    if let Some(params) = prototypes.get(k) {
                        for (arg, param) in args.iter().zip(*params) {
                            h.expr(arg, Some(param.kind.clone()))
                        }
                    } else {
                        h.args(args)
                    }
                }
                Op::Legacy(op, args) => {
                    if let [Expr::Var(k), Expr::Lit(Value::Text(key))] = args.as_slice()
                        && op == "INPUT"
                    {
                        h.input.insert(key.clone(), k.clone());
                    }
                    if matches!(
                        op.as_str(),
                        "MOVEL"
                            | "MOVE"
                            | "MOVEP"
                            | "MOVELP"
                            | "INPUT"
                            | "CAT"
                            | "CATP"
                            | "TIME"
                            | "DATE"
                            | "DATEL"
                    ) {
                        h.args(args);
                        if let [Expr::Var(k), e] = args.as_slice()
                            && let Some(v) = h.value(e)
                            && op.starts_with("MOVE")
                        {
                            h.values.entry(k.clone()).or_insert(v);
                        }
                    }
                    if op == "FORMAT"
                        && let [Expr::Var(k)] = args.as_slice()
                    {
                        h.formats.insert(k.clone());
                    }
                }
                Op::Sql(Sql::Declare(_, table, cols) | Sql::Filtered(_, table, cols, ..)) => {
                    let fields = h.sql.entry(table.clone()).or_default();
                    for k in cols {
                        fields.insert(k.clone(), Kind::Decimal(9, 0));
                    }
                    if let Op::Sql(Sql::Filtered(_, _, _, col, param)) = &s.op {
                        fields.insert(
                            col.clone(),
                            h.declared.get(param).cloned().unwrap_or(Kind::Char(16)),
                        );
                    }
                }
                Op::Sql(Sql::Query(_, q) | Sql::Into(q, _)) => {
                    for (name, indicator) in &q.params {
                        h.field(name, None);
                        if let Some(k) = indicator {
                            h.field(k, Some(Kind::Int));
                        }
                    }
                    if q.sources.len() > 64 || q.projections.len() > 256 {
                        return Err("generation schema limit".into());
                    }
                    for table in &q.sources {
                        if h.sql.len() > 64 {
                            return Err("generation schema limit".into());
                        }
                        let columns = h.sql.entry(table.clone()).or_default();
                        for k in &q.projections {
                            columns.entry(k.clone()).or_insert(Kind::Decimal(9, 0));
                        }
                    }
                }
                _ => (),
            }
        }
        for s in &p.body {
            if let Op::Sql(Sql::Fetch(_, targets) | Sql::Into(_, targets)) = &s.op {
                for k in targets {
                    h.field(&k.name, None);
                    if let Some(ind) = &k.indicator {
                        h.field(ind, None);
                    }
                }
            }
        }
        h.fields
            .retain(|k, _| !h.declared.contains_key(k) && !h.external.contains_key(k));
        Ok(h)
    }
}
