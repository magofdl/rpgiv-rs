//! Deterministic host adapters. No system clock, network or database.
use super::*;
pub type Row = Map<String, String>;
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fixture {
    pub entry: Option<String>,
    pub workstations: Map<String, Workstation>,
    pub feedback: Map<String, Vec<Row>>,
    pub members: Row,
    pub observe: Vec<String>,
    pub dds: Vec<String>,
    pub indexed: Map<String, Map<String, Row>>,
    pub tables: Map<String, Vec<Row>>,
    pub outputs: Map<String, Vec<String>>,
    pub context: Row,
    pub date: Option<String>,
    pub calls: Map<String, Row>,
    pub deny: Vec<String>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Delete {
        file: String,
        row: Row,
    },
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
    Send(Vec<String>),
}
#[derive(Debug, Default, Serialize)]
pub struct Report {
    #[serde(skip_serializing_if = "Row::is_empty")]
    pub observed: Row,
    pub effects: Effects,
    pub error: Option<String>,
    pub line: Option<usize>,
}
impl PartialEq for Report {
    fn eq(&self, rhs: &Self) -> bool {
        self.observed == rhs.observed && self.effects == rhs.effects && self.error == rhs.error
    }
}
impl Report {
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
pub(super) fn set_flag(flags: &mut Map<String, bool>, name: &str, value: bool) {
    if let Some(slot) = flags.get_mut(name) {
        *slot = value;
    } else {
        flags.insert(name.into(), value);
    }
}
impl Machine<'_> {
    pub(super) fn permit(&self, action: &str, k: &str) -> Res<()> {
        if self.fixture.deny.is_empty() {
            return Ok(());
        }
        let request = format!("{action}:{k}");
        if self.fixture.deny.contains(&request) {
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
            Kind::Pointer => return Err("cannot load pointer".into()),
            Kind::Char(_) | Kind::VarChar(_) => Value::Text(raw.to_owned()),
            Kind::Void | Kind::Record(_) => return Err("expected scalar".into()),
            Kind::Int | Kind::Decimal(..) => decimal(raw)?,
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
            // convert_as already casts to the destination type. Only direct
            // globals can skip the alias, view and CONST handling in assign.
            if self.frames.is_empty()
                && self.views.owner.is_empty()
                && k != "SQLCOD"
                && let Some((kind, dest)) = self.vars.get_mut(k)
            {
                if let (Kind::Char(width), Value::Text(text)) = (&*kind, &mut *dest) {
                    if !raw.is_ascii() {
                        return Err("non-ASCII field".into());
                    }
                    text.clear();
                    text.push_str(&raw[..raw.len().min(*width)]);
                    text.extend(std::iter::repeat_n(' ', *width - text.len()));
                } else {
                    *dest = Self::convert_as(kind, k, raw)?;
                }
            } else {
                let v = self.convert(k, raw)?;
                self.assign(k, v)?
            }
        }
        Ok(())
    }
    pub(super) fn read(&mut self, pc: usize, k: &str) -> Res<()> {
        self.permit("READ", k)?;
        let rows = self
            .fixture
            .tables
            .get(k)
            .ok_or_else(|| format!("missing table {k}"))?;
        let pos = self.cursors.get(k).copied().unwrap_or_default();
        let skipped = self.replay(pc, k, rows, pos);
        let index = match self.cursors.get_mut(k) {
            Some(index) => index,
            None => self.cursors.entry(k.into()).or_default(),
        };
        *index += skipped;
        let row = rows.get(*index);
        set_flag(&mut self.eof, k, row.is_none());
        set_flag(&mut self.eof, "", row.is_none());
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
            (Kind::Decimal(..), Value::Small(n)) => n.render(true),
            (Kind::Decimal(_, s), Value::Num(n)) => format_num(n, *s),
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
        self.charge(k.len())?;
        let mut args = Vec::with_capacity(params.len());
        for e in params {
            let v = match self.eval(e)? {
                Value::Text(s) => s,
                value => value.render(),
            };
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
                let v = p.kind.cast(self.eval(e)?)?.render();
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
        self.report.effects.push(Effect::Call {
            name: name.into(),
            args: inputs,
        });
        Ok(result)
    }
}
