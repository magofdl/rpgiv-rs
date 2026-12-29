//! Deterministic host adapters. No system clock, network or database.
use super::*;
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SqlType {
    Date,
    Time,
    Timestamp,
    Text,
}
impl SqlType {
    pub(super) fn declaration(self) -> &'static str {
        match self {
            Self::Date => "DATE_TEXT",
            Self::Time => "TIME_TEXT",
            Self::Timestamp => "TIMESTAMP_TEXT",
            Self::Text => "TEXT",
        }
    }
    pub(super) fn null_text(self) -> &'static str {
        match self {
            Self::Date => "01-01-01",
            Self::Time => "00:00:00",
            Self::Timestamp => "0001-01-01-00.00.00.000000",
            Self::Text => "",
        }
    }
}
pub type Row = Map<String, String>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChainFormat {
    pub file: String,
    pub keys: Vec<String>,
}
#[derive(Default, Deserialize)]
#[serde(from = "FixtureInput")]
pub struct Fixture {
    pub read_views: Row,
    pub chain_formats: Map<String, ChainFormat>,
    pub entry: Option<String>,
    pub workstations: Map<String, Workstation>,
    pub feedback: Map<String, Vec<Row>>,
    pub members: Row,
    pub observe: Vec<String>,
    pub dds: Vec<String>,
    pub indexed: Map<String, Map<String, Row>>,
    /// Explicit SQL NULLs, indexed by table, zero-based row and column.
    pub nulls: Map<String, Map<usize, std::collections::BTreeSet<String>>>,
    pub sql_types: Map<String, Map<String, SqlType>>,
    pub tables: Map<String, Vec<Row>>,
    pub outputs: Map<String, Vec<String>>,
    pub context: Row,
    pub date: Option<String>,
    pub calls: Map<String, Row>,
    pub deny: Vec<String>,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FixtureInput {
    read_views: Row,
    chain_formats: Map<String, ChainFormat>,
    entry: Option<String>,
    workstations: Map<String, Workstation>,
    feedback: Map<String, Vec<Row>>,
    members: Row,
    observe: Vec<String>,
    dds: Vec<String>,
    indexed: Map<String, Map<String, Row>>,
    sql_types: Map<String, Map<String, SqlType>>,
    tables: Map<String, Vec<Map<String, Option<String>>>>,
    outputs: Map<String, Vec<String>>,
    context: Row,
    date: Option<String>,
    calls: Map<String, Row>,
    deny: Vec<String>,
}
impl From<FixtureInput> for Fixture {
    fn from(input: FixtureInput) -> Self {
        let mut f = Fixture {
            read_views: input.read_views,
            chain_formats: input.chain_formats,
            entry: input.entry,
            workstations: input.workstations,
            feedback: input.feedback,
            members: input.members,
            observe: input.observe,
            dds: input.dds,
            indexed: input.indexed,
            sql_types: input.sql_types,
            outputs: input.outputs,
            context: input.context,
            date: input.date,
            calls: input.calls,
            deny: input.deny,
            ..Default::default()
        };
        for (name, rows) in input.tables {
            let mut data = Vec::with_capacity(rows.len());
            for (i, row) in rows.into_iter().enumerate() {
                let mut record = Row::new();
                for (col, value) in row {
                    if value.is_none() {
                        f.nulls
                            .entry(name.clone())
                            .or_default()
                            .entry(i)
                            .or_default()
                            .insert(col.clone());
                    }
                    record.insert(col, value.unwrap_or_default());
                }
                data.push(record);
            }
            f.tables.insert(name, data);
        }
        f
    }
}
impl Fixture {
    pub(super) fn require_non_nullable(&self, name: &str) -> Res<()> {
        if self.nulls.contains_key(name) {
            return Err(format!("NULL requires relational SQL access to {name}"));
        }
        Ok(())
    }
}
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Deactivate(String),
    Descriptor {
        procedure: String,
        parameter: usize,
        bytes: usize,
    },
    StartLine {
        format: String,
        line: usize,
    },
    Device {
        file: String,
        name: String,
        acquire: bool,
    },
    Delete {
        file: String,
        row: Row,
    },
    RoutedMessage {
        kind: String,
        target: String,
        text: String,
    },
    Message {
        escape: bool,
        text: String,
    },
    Print {
        file: String,
        page: usize,
        line: usize,
        text: String,
    },
    Dump(Row),
    Display(String),
    Input {
        format: String,
        key: String,
        fields: Row,
        changes: Map<usize, Row>,
    },
    Subfile {
        format: String,
        rrn: usize,
        update: bool,
        row: Row,
    },
    ClearSubfile(String),
    Update {
        file: String,
        row: Row,
    },
    Write {
        file: String,
        row: Row,
    },
    Call {
        name: String,
        args: Vec<String>,
    },
    DataArea {
        name: String,
        value: String,
    },
    Commit(Vec<String>),
    Rollback(Vec<String>),
    Send(Vec<String>),
}
#[derive(Debug, Default, Serialize)]
pub struct Report {
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub diagnostics: Map<String, usize>,
    /// (number of earlier observable effects, diagnostic), in execution order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diagnostic_trace: Vec<(usize, String)>,
    #[serde(skip_serializing_if = "Row::is_empty")]
    pub observed: Row,
    pub effects: Vec<Effect>,
    pub error: Option<String>,
    pub line: Option<usize>,
}
impl PartialEq for Report {
    fn eq(&self, rhs: &Self) -> bool {
        self.diagnostics == rhs.diagnostics
            && self.diagnostic_trace == rhs.diagnostic_trace
            && self.observed == rhs.observed
            && self.effects == rhs.effects
            && self.error == rhs.error
    }
}
impl Report {
    pub(super) fn diagnostic(&mut self, code: &str) {
        *self.diagnostics.entry(code.into()).or_default() += 1;
        self.diagnostic_trace
            .push((self.effects.len(), code.to_owned()));
    }

    /// One-based position of the first changed, missing or extra event.
    pub fn first_effect_difference(&self, other: &Self) -> Option<usize> {
        let a = &self.effects;
        let b = &other.effects;
        a.iter()
            .zip(b)
            .position(|(x, y)| x != y)
            .map(|i| i + 1)
            .or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len()) + 1))
    }
    pub fn output(&self) -> Vec<&str> {
        self.effects
            .iter()
            .filter_map(|e| {
                if let Effect::Display(s) = e {
                    Some(s.as_str())
                } else {
                    None
                }
            })
            .collect()
    }
}
impl Machine<'_> {
    pub(super) fn permit(&self, action: &str, k: &str) -> Res<()> {
        let request = format!("{action}:{k}");
        let profile = self.program.modules[0].first("USRPRF").unwrap_or("*USER");
        if self.fixture.deny.contains(&request)
            || self.fixture.deny.contains(&format!("{profile}:{request}"))
        {
            Err(format!("permission denied {request}"))
        } else {
            Ok(())
        }
    }
    pub(super) fn convert(&self, k: &str, raw: &str) -> Res<Value> {
        Self::convert_as(&self.field(k)?.0, k, raw)
    }
    pub(super) fn convert_as(t: &Kind, k: &str, raw: &str) -> Res<Value> {
        let v = match t {
            Kind::Timestamp => Value::Text(raw.to_owned()),
            Kind::Object(_) => return Err("cannot load object handle".into()),
            Kind::HeapPointer | Kind::Pointer => return Err("cannot load pointer".into()),
            Kind::Wide(w) => Value::Wide(w.encoding, raw.to_owned()),
            Kind::Temporal(_) | Kind::Char(_) | Kind::VarChar(_) => Value::Text(raw.to_owned()),
            Kind::Void | Kind::Record(_) => return Err("expected scalar".into()),
            Kind::Unsigned(_)
            | Kind::Int5
            | Kind::Int3
            | Kind::BinaryDecimal(..)
            | Kind::Float(_)
            | Kind::Int20
            | Kind::Int
            | Kind::Decimal(..)
            | Kind::Packed(..) => decimal(raw)?,
            Kind::Ind => Value::Flag(match raw {
                "1" => true,
                "0" => false,
                _ => return Err(format!("invalid indicator {k}")),
            }),
        };
        t.cast(v)
    }
    pub(super) fn load(&mut self, row: &Row) -> Res<()> {
        for (k, raw) in row {
            let v = self.convert(k, raw)?;
            self.assign(k, v)?
        }
        Ok(())
    }
    pub(super) fn read(&mut self, k: &str) -> Res<()> {
        self.permit("READ", k)?;
        self.fixture.require_non_nullable(k)?;
        let rows = self
            .fixture
            .tables
            .get(k)
            .ok_or_else(|| format!("missing table {k}"))?;
        let index = self.cursors.entry(k.into()).or_default();
        let row = rows.get(*index);
        self.eof.insert(k.into(), row.is_none());
        self.eof.insert(String::new(), row.is_none());
        if let Some(row) = row {
            if row.keys().ne(rows[0].keys()) {
                return Err(format!("inconsistent columns {k}"));
            }
            *index += 1;
            self.load(row)?
        }
        Ok(())
    }
    pub(super) fn chain(&mut self, file: &str, key: &str, handle: bool) -> Res<()> {
        let table = self
            .fixture
            .indexed
            .get(file)
            .ok_or_else(|| format!("missing index {file}"))?;
        self.io_error = false;
        if let Err(e) = self.permit("CHAIN", file) {
            if !handle {
                return Err(e);
            }
            self.report.diagnostic(&e);
            self.io_error = true;
        }
        let row = if self.io_error { None } else { table.get(key) };
        self.found.insert(file.into(), row.is_some());
        self.found.insert(String::new(), row.is_some());
        if let Some(row) = row {
            self.load(row)?
        }
        Ok(())
    }
    pub(super) fn formatted(&self, name: &str) -> Res<String> {
        let (t, v) = self.field(name)?;
        let text = match (t, v) {
            (Kind::Decimal(..) | Kind::Packed(..), Value::Small(n)) => n.render(true),
            (Kind::Decimal(_, s) | Kind::Packed(_, s), Value::Num(n)) => format_num(n, *s),
            _ => v.render(),
        };
        Ok(text)
    }
    pub(super) fn output(&mut self, k: &str, update: Option<&[String]>) -> Res<()> {
        self.permit(if update.is_some() { "UPDATE" } else { "WRITE" }, k)?;
        let fields = self
            .fixture
            .outputs
            .get(k)
            .ok_or_else(|| format!("missing output schema {k}"))?;
        let names = update.filter(|v| !v.is_empty()).unwrap_or(fields);
        let mut row = Row::new();
        self.charge(k.len())?;
        for name in names {
            if update.is_some() && !fields.contains(name) {
                return Err("unknown update field".into());
            }
            let text = self.formatted(name)?;
            self.charge(name.len() + text.len())?;
            if row.insert(name.clone(), text).is_some() {
                return Err(format!("duplicate output column {name}"));
            }
        }
        self.report.effects.push(if update.is_some() {
            Effect::Update {
                file: k.into(),
                row,
            }
        } else {
            Effect::Write {
                file: k.into(),
                row,
            }
        });
        Ok(())
    }
    pub(super) fn external(&mut self, k: &str, params: &[Expr]) -> Res<()> {
        self.permit("CALL", k)?;
        self.profile_external();
        self.charge(k.len())?;
        let mut args = vec![];
        for e in params {
            let v = self.eval(e)?.render();
            self.charge(v.len())?;
            args.push(v)
        }
        if k == "SEND" {
            self.report.effects.push(Effect::Send(args))
        } else {
            let response = self
                .fixture
                .calls
                .get(k)
                .ok_or_else(|| format!("unknown external call {k}"))?;
            self.db.active_programs.insert(k.into());
            self.report.effects.push(Effect::Call {
                name: k.into(),
                args,
            });
            self.load(response)?
        }
        Ok(())
    }
}

impl Machine<'_> {
    pub(super) fn by_ref(
        &mut self,
        name: &str,
        args: &[Expr],
        params: Option<&[Parameter]>,
        ret: &Kind,
    ) -> Res<Value> {
        self.permit("CALL", name)?;
        self.profile_external();
        if params.is_some_and(|params| {
            params.iter().any(|p| {
                matches!(
                    p.mode,
                    Mode::File(_) | Mode::VarSize(_) | Mode::NullRef(_) | Mode::Optional { .. }
                )
            })
        }) {
            return Err("optional external parameters unsupported".into());
        }
        if params.is_some_and(|p| p.len() != args.len()) {
            return Err("wrong argument count".into());
        }
        let response = self
            .fixture
            .calls
            .get(name)
            .ok_or_else(|| format!("unknown external call {name}"))?;
        let mut inputs = vec![];
        let mut changes = vec![];
        let mut consumed = 0;
        for (i, e) in args.iter().enumerate() {
            let position = format!("${}", i + 1);
            let param = params.map(|p| &p[i]);
            if let Some(p) = param
                && p.mode != Mode::Ref
                && !matches!(p.kind, Kind::Record(_))
            {
                if response.contains_key(&position) {
                    return Err("assignment to CONST or VALUE argument".into());
                }
                if matches!(p.mode, Mode::CString { .. }) {
                    return Err("temporary string pointers require local procedures".into());
                }
                self.check_exact(p, e)?;
                let v = p.input(self.eval(e)?)?.render();
                self.charge(v.len())?;
                inputs.push(v);
                continue;
            }
            let Expr::Var(k) = e else {
                return Err("reference requires a field".into());
            };
            let ty = self.field(k)?.0.clone();
            if let Some(p) = param {
                if p.mode != Mode::Value {
                    self.reference(e, p)?;
                } else if p.kind != ty {
                    return Err("incompatible VALUE argument".into());
                }
            }
            let mut paths = vec![];
            self.leaves(k, &mut paths)?;
            let mut object = Row::new();
            let mut scalar = None;
            for path in paths {
                let suffix = &path[k.len()..];
                let v = self.formatted(&path)?;
                self.charge(path.len() + v.len())?;
                if suffix.is_empty() {
                    scalar = Some(v)
                } else {
                    object.insert(suffix[1..].to_owned(), v);
                }
                if let Some(raw) = response.get(&format!("{position}{suffix}")) {
                    if param.is_some_and(|p| p.mode != Mode::Ref) {
                        return Err("assignment to CONST or VALUE argument".into());
                    }
                    let dest = Parameter {
                        name: String::new(),
                        kind: self.field(&path)?.0.clone(),
                        mode: Mode::Ref,
                    };
                    let target = self.reference(&Expr::Var(path.clone()), &dest)?;
                    changes.push((target, self.convert(&path, raw)?));
                    consumed += 1;
                }
            }
            inputs.push(scalar.unwrap_or_else(|| serde_json::to_string(&object).unwrap()));
        }
        let result = if *ret == Kind::Void {
            Value::Unit
        } else {
            consumed += 1;
            Self::convert_as(
                ret,
                "$RETURN",
                response.get("$RETURN").ok_or("missing external return")?,
            )?
        };
        if consumed != response.len() {
            return Err("invalid positional response".into());
        }
        self.charge(name.len())?;
        for (target, value) in changes {
            self.store_bound(&target, value)?
        }
        self.db.active_programs.insert(name.into());
        self.report.effects.push(Effect::Call {
            name: name.into(),
            args: inputs,
        });
        Ok(result)
    }
}
