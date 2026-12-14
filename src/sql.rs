//! Forward-only cursors on deterministic fixture rows.
use super::*;
#[derive(Debug)]
pub enum Sql {
    Declare(String, String, Vec<String>),
    Open(String),
    Fetch(String, Vec<String>),
    Close(String),
}
pub(super) struct Cursor {
    table: String,
    columns: Vec<String>,
    position: Option<usize>,
}
pub(super) type Cursors = Map<String, Cursor>;
impl Machine<'_> {
    pub(super) fn sql_step(&mut self, stmt: &Sql) -> Res<()> {
        use Sql::*;
        let code = match stmt {
            Declare(name, table, cols) => {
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
                self.sql.get_mut(name).unwrap().position = Some(0);
                0
            }
            Fetch(name, targets) => {
                self.permit("FETCH", name)?;
                let Cursor {
                    table,
                    columns: cols,
                    position: pos,
                } = self.sql.get(name).ok_or("unknown cursor")?;
                let index = pos.ok_or("cursor not open")?;
                if cols.len() != targets.len() {
                    return Err("FETCH arity".into());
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
