//! Forward-only cursors on deterministic fixture rows.
use super::*;
#[derive(Debug)]
pub enum Sql {
    Declare(String, String, Vec<String>),
    Filtered(String, String, Vec<String>, String, String),
    Open(String),
    Fetch(String, Vec<String>),
    Close(String),
}
pub(super) struct Cursor {
    table: String,
    columns: Vec<String>,
    position: Option<usize>,
    filter: Option<(String, String)>,
    bound: Option<Value>,
}
pub(super) type Cursors = Map<String, Cursor>;
impl Machine<'_> {
    pub(super) fn sql_step(&mut self, stmt: &Sql) -> Res<()> {
        use Sql::*;
        let code = match stmt {
            Declare(name, table, cols) | Filtered(name, table, cols, ..) => {
                self.charge(
                    name.len() + table.len() + cols.iter().map(String::len).sum::<usize>(),
                )?;
                if self
                    .sql
                    .insert(
                        name.clone(),
                        Cursor {
                            table: table.clone(),
                            columns: cols.clone(),
                            position: None,
                            bound: None,
                            filter: match stmt {
                                Filtered(_, _, _, col, k) => Some((col.clone(), k.clone())),
                                _ => None,
                            },
                        },
                    )
                    .is_some()
                {
                    return Err(format!("duplicate cursor {name}"));
                }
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
                let Cursor {
                    table,
                    columns: cols,
                    position: pos,
                    filter,
                    bound,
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
                self.sql
                    .get_mut(name)
                    .ok_or("unknown cursor")?
                    .position
                    .take()
                    .ok_or("cursor not open")?;
                0
            }
        };
        self.assign("SQLCODE", decimal(&code.to_string())?)
    }
}
