//! Read-only relational queries on an isolated, bounded in-memory snapshot.
use super::*;
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params_from_iter,
    types::{Value as Bind, ValueRef},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Clone, Debug)]
pub struct Query {
    pub(super) text: String,
    pub(super) sources: Vec<String>,
    pub(super) projections: Vec<String>,
    pub(super) params: Vec<String>,
    pub(super) sum: bool,
    pub(super) indicator: Option<String>,
}
pub(super) struct Rows {
    pub width: usize,
    pub null_sum: bool,
    pub data: Vec<Vec<String>>,
}

fn db_err(e: rusqlite::Error) -> String {
    format!("SQL: {e}")
}
fn ident(s: &str) -> Res<String> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(format!("invalid SQL identifier {s}"));
    }
    Ok(format!("\"{s}\""))
}
pub(super) fn table_ident(s: &str) -> Res<String> {
    if let Some((lib, table)) = s.split_once('/') {
        ident(lib)?;
        ident(table)?;
        Ok(format!("\"{s}\""))
    } else {
        ident(s)
    }
}
fn authorize(ctx: AuthContext<'_>) -> Authorization {
    use AuthAction::*;
    match ctx.action {
        Select | Recursive => Authorization::Allow,
        Read { table_name, .. } if !table_name.to_ascii_uppercase().starts_with("SQLITE_") => {
            Authorization::Allow
        }
        Function { function_name }
            if matches!(
                function_name.to_ascii_lowercase().as_str(),
                "abs"
                    | "avg"
                    | "coalesce"
                    | "count"
                    | "ifnull"
                    | "length"
                    | "like"
                    | "lower"
                    | "ltrim"
                    | "max"
                    | "min"
                    | "nullif"
                    | "replace"
                    | "round"
                    | "rtrim"
                    | "substr"
                    | "substring"
                    | "sum"
                    | "trim"
                    | "upper"
                    | "row_number"
                    | "rank"
                    | "dense_rank"
            ) =>
        {
            Authorization::Allow
        }
        _ => Authorization::Deny,
    }
}
impl Machine<'_> {
    fn snapshot(&mut self, q: &Query) -> Res<Connection> {
        let mut db = Connection::open_in_memory().map_err(db_err)?;
        db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;")
            .map_err(db_err)?;
        db.set_limit(Limit::SQLITE_LIMIT_LENGTH, 1_000_000)
            .map_err(db_err)?;
        db.set_limit(Limit::SQLITE_LIMIT_COLUMN, 256)
            .map_err(db_err)?;
        db.set_limit(Limit::SQLITE_LIMIT_EXPR_DEPTH, 64)
            .map_err(db_err)?;
        db.set_limit(Limit::SQLITE_LIMIT_COMPOUND_SELECT, 16)
            .map_err(db_err)?;
        for (name, rows) in &self.fixture.tables {
            if !q
                .text
                .split_ascii_whitespace()
                .any(|token| token.trim_matches('"') == name)
            {
                continue;
            }
            self.permit("READ", name)?;
            let schema = if let Some(src) = self.fixture.members.get(&format!("DDS:{name}")) {
                Some(dds::schema(src)?)
            } else {
                self.db.formats.get(name).cloned()
            };
            let columns: Vec<_> = if let Some(fmt) = &schema {
                fmt.fields.iter().map(|(n, _)| n.clone()).collect()
            } else if let Some(first) = rows.first() {
                first.keys().cloned().collect()
            } else {
                self.fixture
                    .outputs
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("empty SQL table {name} requires DDS or outputs"))?
            };
            if columns.is_empty() || columns.len() > 256 {
                return Err("SQL column limit".into());
            }
            let mut defs = vec![];
            for col in &columns {
                let numeric = schema
                    .as_ref()
                    .and_then(|fmt| fmt.fields.iter().find(|(k, _)| k == col))
                    .map_or_else(
                        || {
                            rows.first().is_some_and(|r| {
                                r.get(col).is_some_and(|s| {
                                    s.parse::<i64>().is_ok_and(|i| i.to_string() == *s)
                                })
                            })
                        },
                        |(_, t)| {
                            matches!(
                                t,
                                Kind::Decimal(..)
                                    | Kind::Packed(..)
                                    | Kind::Unsigned(_)
                                    | Kind::Int
                                    | Kind::Int3
                                    | Kind::BinaryDecimal(..)
                                    | Kind::Float(_)
                                    | Kind::Int20
                            )
                        },
                    );
                defs.push(format!(
                    "{} {}",
                    ident(col)?,
                    if numeric { "NUMERIC" } else { "TEXT" }
                ))
            }
            let table = table_ident(name)?;
            db.execute(&format!("CREATE TABLE {table} ({})", defs.join(",")), [])
                .map_err(db_err)?;
            let mut insert = db
                .prepare(&format!(
                    "INSERT INTO {table} VALUES ({})",
                    vec!["?"; columns.len()].join(",")
                ))
                .map_err(db_err)?;
            for row in rows {
                self.tick()?;
                if row.len() != columns.len() || columns.iter().any(|k| !row.contains_key(k)) {
                    return Err(format!("inconsistent columns {name}"));
                }
                self.charge(row.values().map(|v| v.len() + 8).sum())?;
                insert
                    .execute(params_from_iter(columns.iter().map(|k| &row[k])))
                    .map_err(db_err)?;
            }
        }
        db.execute_batch("PRAGMA query_only=ON;").map_err(db_err)?;
        db.authorizer(Some(authorize)).map_err(db_err)?;
        Ok(db)
    }
    pub(super) fn query(&mut self, q: &Query) -> Res<Rows> {
        let mut db = self.snapshot(q)?;
        let mut args = vec![];
        for k in &q.params {
            let v = match &self.field(k)?.1 {
                Value::Text(s) => Bind::Text(s.clone()),
                Value::Flag(b) => Bind::Integer(i64::from(*b)),
                v @ (Value::Num(_) | Value::Small(_)) => {
                    let s = v.render();
                    if let Ok(n) = s.parse::<i64>() {
                        Bind::Integer(n)
                    } else {
                        Bind::Real(s.parse().map_err(|_| "bad numeric parameter")?)
                    }
                }
                _ => return Err("unsupported SQL parameter".into()),
            };
            args.push(v)
        }
        let left = Arc::new(AtomicUsize::new(self.remaining));
        let budget = left.clone();
        db.progress_handler(
            32,
            Some(move || {
                budget
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_sub(1))
                    .is_err()
            }),
        )
        .map_err(db_err)?;
        let result = (|| {
            let mut stmt = db.prepare(&q.text).map_err(db_err)?;
            if !stmt.readonly() || stmt.column_count() == 0 {
                return Err("SQL read-only SELECT required".into());
            }
            let width = stmt.column_count();
            let mut cursor = stmt.query(params_from_iter(args)).map_err(db_err)?;
            let mut data = vec![];
            let mut null_sum = false;
            while let Some(row) = cursor.next().map_err(db_err)? {
                let mut values = vec![];
                for i in 0..width {
                    let s = match row.get_ref(i).map_err(db_err)? {
                        ValueRef::Null if q.sum && width == 1 => {
                            self.charge(24)?;
                            null_sum = true;
                            continue;
                        }
                        ValueRef::Integer(n) => n.to_string(),
                        ValueRef::Real(n) if n.is_finite() => n.to_string(),
                        ValueRef::Text(t) => std::str::from_utf8(t)
                            .map_err(|_| "invalid SQL text")?
                            .to_owned(),
                        _ => return Err("unsupported SQL NULL, blob or non-finite result".into()),
                    };
                    self.charge(s.len() + 24)?;
                    values.push(s)
                }
                data.push(values)
            }
            Ok(Rows {
                width,
                data,
                null_sum,
            })
        })();
        self.remaining = left.load(Ordering::Relaxed);
        if self.remaining == 0 && result.is_err() {
            return Err("step limit".into());
        }
        result
    }
}
