//! Forward-only cursors on deterministic fixture rows.
use super::*;
#[derive(Debug)]
pub struct Target {
    pub name: String,
    pub indicator: Option<String>,
}
#[derive(Debug)]
pub enum Sql {
    Values(String, Expr),
    TemporalValues(Vec<(Temporal, Expr, i64)>, Vec<Target>),
    Query(String, crate::Query),
    Into(crate::Query, Vec<Target>),
    Declare(String, String, Vec<String>),
    Filtered(String, String, Vec<String>, String, String),
    Open(String),
    Fetch(String, Vec<Target>),
    Close(String),
}
pub(super) struct Cursor {
    declaration: usize,
    table: String,
    columns: Vec<String>,
    position: Option<usize>,
    filter: Option<(String, String)>,
    bound: Option<Value>,
    query: Option<Query>,
    rows: Option<query::Rows>,
    changed: Option<Vec<Row>>,
}
pub(super) type Cursors = Map<String, Cursor>;
impl Machine<'_> {
    fn sql_code(&mut self, code: i32) -> Res<()> {
        let state = match code {
            0 => "00000",
            100 => "02000",
            -181 => "22007",
            -304 => "22003",
            304 => "01515",
            -305 => "22002",
            -501 => "24501",
            -502 => "24502",
            -811 => "21000",
            _ => return Err(format!("unsupported SQLCODE {code}")),
        };
        self.set_status(code, state)
    }
    fn set_status(&mut self, code: i32, state: &str) -> Res<()> {
        if !self.vars.contains_key("SQLCODE") {
            self.vars
                .insert("SQLCODE".into(), (Kind::Int, Kind::Int.init()));
        }
        self.assign("SQLCODE", decimal(&code.to_string())?)?;
        self.vars.insert(
            "SQLSTATE".into(),
            (Kind::Char(5), Value::Text(state.into())),
        );
        Ok(())
    }
    // DECLARE does not execute a query or clear a previous diagnostic.
    fn declare_status(&mut self) -> Res<()> {
        if !self.vars.contains_key("SQLCODE") {
            self.sql_code(0)?;
        }
        Ok(())
    }
    fn write_targets(&mut self, targets: &[Target], row: &query::ResultRow) -> Res<()> {
        self.write_result(targets, row, false)
    }
    fn write_result(&mut self, targets: &[Target], row: &query::ResultRow, extra: bool) -> Res<()> {
        if targets.len() != row.values.len() {
            return Err("SQL target arity".into());
        }
        let mut writes = Vec::new();
        let mut truncated = false;
        let mut protected_overflow = false;
        for (i, (target, cell)) in targets.iter().zip(&row.values).enumerate() {
            let name = &target.name;
            let kind = &self.field(name)?.0;
            let length = match (kind, cell) {
                (Kind::Char(width) | Kind::VarChar(width), Some(s)) if s.len() > *width => {
                    Some(s.len())
                }
                _ => None,
            };
            truncated |= length.is_some();
            if let Some(ind) = &target.indicator
                && (!matches!(self.field(ind)?.0, Kind::Int | Kind::Int5)
                    || targets.iter().any(|t| t.name == *ind))
            {
                return Err("indicator requires a separate INT field".into());
            }
            let mut status = if cell.is_none() {
                -1
            } else {
                length.unwrap_or(0) as i64
            };
            let value = match cell {
                None if target.indicator.is_none() => {
                    self.report.diagnostic("SQL0305");
                    return self.sql_code(-305);
                }
                None if matches!(kind, Kind::Temporal(_)) => kind.init(),
                None => match row.defaults.get(&i) {
                    Some(text) => self.convert(name, text)?,
                    None => kind.init(),
                },
                Some(raw) => match self.convert(name, raw) {
                    Err(e) if e == temporal::INVALID => {
                        self.report.diagnostic("SQL0181");
                        return self.sql_code(-181);
                    }
                    Err(e) if e == "decimal overflow" && target.indicator.is_some() => {
                        protected_overflow = true;
                        status = -2;
                        kind.init()
                    }
                    Err(e) if e == "decimal overflow" => {
                        self.report.diagnostic("SQL0304");
                        return self.sql_code(-304);
                    }
                    other => other?,
                },
            };
            if let Some(ind) = &target.indicator {
                let flag = self.field(ind)?.0.cast(decimal(&status.to_string())?)?;
                writes.push((ind, flag));
            }
            writes.push((name, value));
        }
        for (name, value) in writes {
            self.assign(name, value)?;
        }
        if extra {
            self.report.diagnostic("SQL0811");
            return self.sql_code(-811);
        }
        if protected_overflow {
            self.report.diagnostic("SQLSTATE01515");
            return self.sql_code(304);
        }
        if truncated {
            self.report.diagnostic("SQLSTATE01004");
            return self.set_status(0, "01004");
        }
        if row.eliminated {
            self.report.diagnostic("SQLSTATE01003");
            self.set_status(0, "01003")
        } else {
            self.sql_code(0)
        }
    }
    pub(super) fn sql_step(&mut self, pc: usize, stmt: &Sql) -> Res<()> {
        use Sql::*;
        if let Declare(name, ..) | Filtered(name, ..) | Query(name, ..) = stmt
            && let Some(cursor) = self.sql.get(name)
        {
            if cursor.declaration != pc || cursor.position.is_some() {
                return Err(format!("duplicate cursor {name}"));
            }
            return Ok(());
        }
        let code = match stmt {
            TemporalValues(values, targets) => {
                let mut list = Vec::with_capacity(values.len());
                for ((kind, input, micros), target) in values.iter().zip(targets) {
                    let host = &self.field(&target.name)?.0;
                    if *host != Kind::Temporal(*kind)
                        && !matches!((host, kind), (Kind::Timestamp, Temporal::Timestamp))
                    {
                        return Err("SQL temporal host type mismatch".into());
                    }
                    let Value::Text(raw) = self.eval(input)? else {
                        return Err("SQL temporal text required".into());
                    };
                    match kind.convert(&raw, *micros) {
                        Ok(s) => list.push(Some(s)),
                        Err(e) if e == temporal::INVALID => {
                            self.report.diagnostic("SQL0181");
                            return self.sql_code(-181);
                        }
                        Err(e) => return Err(e),
                    }
                }
                return self.write_targets(
                    targets,
                    &query::ResultRow {
                        values: list,
                        eliminated: false,
                        defaults: Map::new(),
                    },
                );
            }
            Values(target, expr) => {
                let value = self.eval(expr)?;
                self.assign(target, value)?;
                0
            }
            Query(name, q) => {
                self.charge(name.len() + q.text.len())?;
                self.sql.insert(
                    name.clone(),
                    Cursor {
                        declaration: pc,
                        table: String::new(),
                        columns: vec![],
                        position: None,
                        filter: None,
                        bound: None,
                        query: Some(q.clone()),
                        rows: None,
                        changed: None,
                    },
                );
                return self.declare_status();
            }
            Into(q, targets) => {
                let rows = self.query(q)?;
                if rows.width != targets.len() {
                    return Err("SELECT INTO arity".into());
                }
                // The first outer row is assigned before -811. A scalar
                // subquery with excess rows fails before any assignment.
                if let Some(row) = rows.data.first() {
                    return self.write_result(
                        targets,
                        row,
                        rows.cardinality_error || rows.data.len() > 1,
                    );
                }
                if rows.cardinality_error {
                    self.report.diagnostic("SQL0811");
                    -811
                } else {
                    100
                }
            }
            Declare(name, table, cols) | Filtered(name, table, cols, ..) => {
                self.charge(
                    name.len() + table.len() + cols.iter().map(String::len).sum::<usize>(),
                )?;
                self.sql.insert(
                    name.clone(),
                    Cursor {
                        declaration: pc,
                        table: table.clone(),
                        columns: cols.clone(),
                        position: None,
                        bound: None,
                        query: None,
                        rows: None,
                        changed: None,
                        filter: match stmt {
                            Filtered(_, _, _, col, k) => Some((col.clone(), k.clone())),
                            _ => None,
                        },
                    },
                );
                return self.declare_status();
            }
            Open(name) => {
                let Cursor {
                    table,
                    position: pos,
                    ..
                } = self.sql.get(name).ok_or("unknown cursor")?;
                if pos.is_some() {
                    self.report.diagnostic("SQL0502");
                    return self.sql_code(-502);
                }
                self.permit("OPEN", name)?;
                if let Some(q) = self.sql[name].query.clone() {
                    let rows = self.query(&q)?;
                    let cursor = self.sql.get_mut(name).unwrap();
                    cursor.rows = Some(rows);
                    cursor.position = Some(0);
                    return self.sql_code(0);
                }
                self.permit("READ", table)?;

                if !self.fixture.tables.contains_key(table) {
                    return Err(format!("missing table {table}"));
                }
                let bound = if let Some((_, k)) = &self.sql[name].filter {
                    Some(self.field(k)?.1.clone())
                } else {
                    None
                };
                let table = table.clone();
                let changed = self.changed_rows(&table)?;
                let cursor = self.sql.get_mut(name).unwrap();
                cursor.changed = changed;
                cursor.bound = bound;
                cursor.position = Some(0);
                0
            }
            Fetch(name, targets) => {
                self.permit("FETCH", name)?;
                let cursor = self.sql.get(name).ok_or("unknown cursor")?;
                let Some(pos) = cursor.position else {
                    self.report.diagnostic("SQL0501");
                    return self.sql_code(-501);
                };
                if let Some(rows) = &cursor.rows {
                    if rows.width != targets.len() {
                        return Err("FETCH arity".into());
                    }
                    let Some(values) = rows.data.get(pos).cloned() else {
                        return self.sql_code(100);
                    };
                    self.sql.get_mut(name).unwrap().position = Some(pos + 1);
                    return self.write_targets(targets, &values);
                }
                let Cursor {
                    table,
                    columns: cols,
                    filter,
                    bound,
                    changed,
                    ..
                } = self.sql.get(name).ok_or("unknown cursor")?;
                let mut index = pos;
                let input = changed.as_ref().unwrap_or(&self.fixture.tables[table]);
                let nulls = self.fixture.nulls.get(table);
                let is_null = |i: usize, col: &str| {
                    nulls
                        .and_then(|m| m.get(&i))
                        .is_some_and(|s| s.contains(col))
                };
                if cols.len() != targets.len() {
                    return Err("FETCH arity".into());
                }
                if let (Some((column, _)), Some(value)) = (filter, bound) {
                    while let Some(row) = input.get(index) {
                        self.remaining = self.remaining.checked_sub(1).ok_or("step limit")?;
                        if is_null(index, column) {
                            index += 1;
                            continue;
                        }
                        let raw = row
                            .get(column)
                            .ok_or_else(|| format!("missing SQL column {column}"))?;
                        let actual = match value {
                            Value::Text(_) => Value::Text(raw.clone()),
                            Value::Small(_) | Value::Num(_) => decimal(raw)?,
                            _ => return Err("unsupported SQL parameter".into()),
                        };
                        if matches!(binary("=", actual, value.clone())?, Value::Flag(true)) {
                            break;
                        }
                        index += 1
                    }
                }
                if let Some(row) = input.get(index) {
                    let mut values = vec![];
                    let mut defaults = Map::new();
                    for col in cols {
                        if let Some(ty) = self.fixture.sql_types.get(table).and_then(|m| m.get(col))
                        {
                            defaults.insert(values.len(), ty.null_text());
                        }
                        let raw = row
                            .get(col)
                            .ok_or_else(|| format!("missing SQL column {col}"))?;
                        values.push((!is_null(index, col)).then(|| raw.clone()));
                    }
                    self.sql.get_mut(name).unwrap().position = Some(index + 1);
                    return self.write_targets(
                        targets,
                        &query::ResultRow {
                            values,
                            eliminated: false,
                            defaults,
                        },
                    );
                } else {
                    self.sql.get_mut(name).unwrap().position = Some(index);
                    100
                }
            }
            Close(name) => {
                self.permit("CLOSE", name)?;
                let cursor = self.sql.get_mut(name).ok_or("unknown cursor")?;
                if cursor.position.take().is_none() {
                    self.report.diagnostic("SQL0501");
                    return self.sql_code(-501);
                }
                cursor.rows = None;
                cursor.changed = None;
                cursor.bound = None;
                0
            }
        };
        self.sql_code(code)
    }
}
