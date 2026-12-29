//! Forward-only cursors on deterministic fixture rows.
use super::*;
#[derive(Debug)]
pub enum Sql {
    Query(String, crate::Query),
    Into(crate::Query, Vec<String>),
    Declare(String, String, Vec<String>),
    Filtered(String, String, Vec<String>, String, String),
    Open(String),
    Fetch(String, Vec<String>),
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
}
pub(super) type Cursors = Map<String, Cursor>;
impl Machine<'_> {
    fn sql_code(&mut self, code: i32) -> Res<()> {
        if !self.vars.contains_key("SQLCODE") {
            self.vars
                .insert("SQLCODE".into(), (Kind::Int, Kind::Int.init()));
        }
        self.assign("SQLCODE", decimal(&code.to_string())?)
    }
    fn write_targets(&mut self, targets: &[String], values: &[String]) -> Res<()> {
        if targets.len() != values.len() {
            return Err("FETCH arity".into());
        }
        let converted = targets
            .iter()
            .zip(values)
            .map(|(k, v)| self.convert(k, v))
            .collect::<Res<Vec<_>>>()?;
        for (k, value) in targets.iter().zip(converted) {
            self.assign(k, value)?
        }
        Ok(())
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
                    },
                );
                0
            }
            Into(q, targets) => {
                if let Some(ind) = &q.indicator
                    && (!matches!(self.field(ind)?.0, Kind::Int) || targets.contains(ind))
                {
                    return Err("SUM indicator requires a separate INT field".into());
                }
                let rows = self.query(q)?;
                if rows.width != targets.len() {
                    return Err("SELECT INTO arity".into());
                }
                match rows.data.as_slice() {
                    [] => 100,
                    [_] if rows.null_sum => {
                        self.field(&targets[0])?;
                        if let Some(ind) = &q.indicator {
                            self.assign(ind, decimal("-1")?)?;
                            0
                        } else {
                            *self.report.diagnostics.entry("SQL0305".into()).or_default() += 1;
                            -305
                        }
                    }
                    [values] => {
                        self.write_targets(targets, values)?;
                        if let Some(ind) = &q.indicator {
                            self.assign(ind, decimal("0")?)?;
                        }
                        0
                    }
                    _ => return Err("SELECT INTO returned multiple rows".into()),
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
                        filter: match stmt {
                            Filtered(_, _, _, col, k) => Some((col.clone(), k.clone())),
                            _ => None,
                        },
                    },
                );
                if !self.vars.contains_key("SQLCODE") {
                    self.vars
                        .insert("SQLCODE".into(), (Kind::Int, Kind::Int.init()));
                }
                return Ok(());
            }
            Open(name) => {
                let Cursor {
                    table,
                    position: pos,
                    ..
                } = self.sql.get(name).ok_or("unknown cursor")?;
                if pos.is_some() {
                    return Err("cursor already open".into());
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
                let cursor = self.sql.get_mut(name).unwrap();
                cursor.bound = bound;
                cursor.position = Some(0);
                0
            }
            Fetch(name, targets) => {
                self.permit("FETCH", name)?;
                if let Some(cursor) = self.sql.get(name)
                    && let Some(rows) = &cursor.rows
                {
                    if rows.width != targets.len() {
                        return Err("FETCH arity".into());
                    }
                    let pos = cursor.position.ok_or("cursor not open")?;
                    let Some(values) = rows.data.get(pos).cloned() else {
                        return self.sql_code(100);
                    };
                    self.write_targets(targets, &values)?;
                    self.sql.get_mut(name).unwrap().position = Some(pos + 1);
                    return self.sql_code(0);
                }
                let Cursor {
                    table,
                    columns: cols,
                    position: pos,
                    filter,
                    bound,
                    ..
                } = self.sql.get(name).ok_or("unknown cursor")?;
                let mut index = pos.ok_or("cursor not open")?;
                if cols.len() != targets.len() {
                    return Err("FETCH arity".into());
                }
                if let (Some((column, _)), Some(value)) = (filter, bound) {
                    while let Some(row) = self.fixture.tables[table].get(index) {
                        self.remaining = self.remaining.checked_sub(1).ok_or("step limit")?;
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
                if let Some(row) = self.fixture.tables[table].get(index) {
                    let mut values = vec![];
                    for (col, dest) in cols.iter().zip(targets) {
                        values.push(
                            self.convert(
                                dest,
                                row.get(col)
                                    .ok_or_else(|| format!("missing SQL column {col}"))?,
                            )?,
                        )
                    }
                    for (dest, v) in targets.iter().zip(values) {
                        self.assign(dest, v)?
                    }
                    self.sql.get_mut(name).unwrap().position = Some(index + 1);
                    0
                } else {
                    self.sql.get_mut(name).unwrap().position = Some(index);
                    100
                }
            }
            Close(name) => {
                self.permit("CLOSE", name)?;
                self.sql.get_mut(name).ok_or("unknown cursor")?.rows = None;
                self.sql
                    .get_mut(name)
                    .ok_or("unknown cursor")?
                    .position
                    .take()
                    .ok_or("cursor not open")?;
                0
            }
        };
        self.sql_code(code)
    }
}
