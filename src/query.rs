//! Read-only relational queries on an isolated, bounded in-memory snapshot.
use super::*;
mod compound;
use compound::Shape;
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
    pub(super) params: Vec<(String, Option<String>)>,
    pub(super) warning_sql: Option<String>,
    pub(super) exact_decimal: Option<ExactDecimal>,
}
// SQLite determines which rows match, but never rounds the amounts. Snapshot
// inserts are in fixture order, with no deletes or user-provided row ids.
#[derive(Clone, Debug)]
pub(super) struct ExactDecimal {
    table: String,
    columns: Vec<String>,
    select: String,
    shape: Shape,
    grouped: bool,
    projected_key: Option<String>,
    scalar: bool,
    multiple: bool,
    operator: String,
    zero_if_empty: bool,
}
impl ExactDecimal {
    fn direct(tokens: &[String], multiple: bool) -> Option<Self> {
        // Recognize a projected group key only for a direct, single-key SUM.
        let projection;
        let (tokens, projected_key) = match tokens {
            [sel, key, comma, fun, ..]
                if sel == "SELECT"
                    && comma == ","
                    && matches!(fun.as_str(), "SUM" | "COALESCE") =>
            {
                projection = std::iter::once(sel.clone())
                    .chain(tokens[3..].iter().cloned())
                    .collect::<Vec<_>>();
                (projection.as_slice(), Some(key.clone()))
            }
            _ => (tokens, None),
        };
        let (start, zero_if_empty) = match tokens {
            [sel, fun, o, ..] if sel == "SELECT" && fun == "SUM" && o == "(" => (3, false),
            [sel, co, a, fun, b, ..]
                if sel == "SELECT" && co == "COALESCE" && a == "(" && fun == "SUM" && b == "(" =>
            {
                (5, true)
            }
            [sel, ..] if sel == "SELECT" => (1, false),
            _ => return None,
        };
        let scalar = start == 1;
        let end = tokens
            .iter()
            .position(|s| if scalar { s == "FROM" } else { s == ")" })?;
        let mut args = tokens.get(start..end)?;
        let mut condition = "1".to_string();
        if scalar && matches!(args,[a,..,b] if a=="(" && b==")") {
            args = &args[1..args.len() - 1];
        }
        if !scalar && matches!(args,[a,b,..,z] if a=="CASE" && b=="WHEN" && z=="END") {
            let then = args.iter().position(|s| s == "THEN")?;
            if then <= 2 || args.iter().skip(1).any(|s| s == "CASE") {
                return None;
            }
            condition = format!("CASE WHEN {} THEN 1 ELSE 0 END", args[2..then].join(" "));
            args = &args[then + 1..args.len() - 1];
        }
        let (columns, operator) = match args {
            [a] if !scalar => (vec![a.clone()], String::new()),
            [a, op, b] if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
                (vec![a.clone(), b.clone()], op.clone())
            }
            _ => return None,
        };
        if columns.iter().any(|s| {
            s == "NULL"
                || ident(s).is_err()
                || !s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        }) {
            return None;
        }
        let mut suffix = &tokens[end + usize::from(!scalar)..];
        if zero_if_empty {
            let [comma, zero, close, rest @ ..] = suffix else {
                return None;
            };
            if comma != "," || zero != "0" || close != ")" {
                return None;
            }
            suffix = rest;
        }
        let column = |s: &str| {
            ident(s).is_ok() && s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        };
        let order = match suffix {
            [prefix @ .., o, b, k, dir]
                if o == "ORDER"
                    && b == "BY"
                    && column(k)
                    && matches!(dir.as_str(), "ASC" | "DESC") =>
            {
                suffix = prefix;
                Some((k, dir.as_str()))
            }
            [prefix @ .., o, b, k] if o == "ORDER" && b == "BY" && column(k) => {
                suffix = prefix;
                Some((k, "ASC"))
            }
            _ => None,
        };
        let group = match suffix {
            [prefix @ .., g, b, col] if g == "GROUP" && b == "BY" && column(col) => {
                suffix = prefix;
                Some(col)
            }
            _ => None,
        };
        if (scalar && group.is_some()) || projected_key.as_ref().is_some_and(|k| Some(k) != group) {
            return None;
        }
        if let Some((k, _)) = order
            && ((!scalar && group != Some(k)) || (scalar && !multiple))
        {
            return None;
        }
        let [from, table, rest @ ..] = suffix else {
            return None;
        };
        // Rank and order by the same key so each group's original decimal
        // cells can be reduced consecutively, without SQLite REAL arithmetic.
        let ordering = order
            .or_else(|| group.map(|k| (k, "ASC")))
            .map_or_else(String::new, |(k, dir)| format!("ORDER BY {k} {dir}"));
        let rank = if group.is_some() {
            format!("dense_rank() OVER ({ordering})")
        } else {
            "1".to_owned()
        };
        let key_col = projected_key
            .as_ref()
            .map_or_else(String::new, |k| format!(", {k}"));
        if from != "FROM"
            || (!rest.is_empty() && rest[0] != "WHERE")
            || rest.iter().any(|s| {
                s == "ORDER"
                    || matches!(
                        s.as_str(),
                        "SELECT"
                            | "GROUP"
                            | "HAVING"
                            | "LIMIT"
                            | "UNION"
                            | "EXCEPT"
                            | "INTERSECT"
                            | "WINDOW"
                    )
            })
        {
            return None;
        }
        let name = table.trim_matches('"');
        table_ident(name).ok()?;
        Some(Self {
            table: name.to_owned(),
            grouped: group.is_some(),
            shape: Shape::Direct,
            scalar,
            multiple,
            operator,
            zero_if_empty,
            projected_key,
            select: format!(
                "SELECT _ROWID_, {rank}, {condition}, {}{key_col} {} {ordering}",
                columns.join(", "),
                suffix.join(" ")
            ),
            columns,
        })
    }
    fn collect(&self, cursor: &mut rusqlite::Rows<'_>, rows: &[Row]) -> Res<Rows> {
        if !matches!(self.shape, Shape::Direct) {
            return self.collect_compound(cursor, rows);
        }
        let mut cardinality_error = false;
        let mut sum = None;
        let mut eliminated = false;
        let mut rank = 0;
        let mut key = None;
        let mut data = Vec::new();
        let width = 1 + usize::from(self.projected_key.is_some());
        let result_row = |key: Option<String>, value: Option<Value>| {
            let mut values = Vec::with_capacity(width);
            if width == 2 {
                values.push(key);
            }
            let mut amount = value.as_ref().map(Value::render);
            if amount.is_none() && self.zero_if_empty {
                amount = Some("0".to_owned());
            }
            values.push(amount);
            ResultRow {
                values,
                eliminated: false,
                defaults: Map::new(),
            }
        };
        'records: while let Some(row) = cursor.next().map_err(db_err)? {
            let current = row.get::<_, i64>(1).map_err(db_err)?;
            if rank != 0 && !self.multiple && (self.scalar || current != rank) {
                cardinality_error = true;
                break;
            }
            let id = usize::try_from(row.get::<_, i64>(0).map_err(db_err)?)
                .map_err(|_| "invalid SUM row")?;
            let record = id
                .checked_sub(1)
                .and_then(|i| rows.get(i))
                .ok_or("invalid SUM row")?;
            if current != rank {
                if rank != 0 {
                    data.push(result_row(key.take(), sum.take()));
                }
                rank = current;
                if let Some(col) = &self.projected_key
                    && !matches!(
                        row.get_ref(self.columns.len() + 3).map_err(db_err)?,
                        ValueRef::Null
                    )
                {
                    key = Some(record.get(col).ok_or("missing group key")?.clone());
                }
            }
            if row.get::<_, i64>(2).map_err(db_err)? == 0 {
                eliminated = true;
                continue;
            }
            // SUM(a+b) skips the entire expression when either operand is NULL.
            for i in 0..self.columns.len() {
                if matches!(row.get_ref(i + 3).map_err(db_err)?, ValueRef::Null) {
                    if self.scalar {
                        data.push(result_row(None, None));
                    } else {
                        eliminated = true;
                    }
                    continue 'records;
                }
            }
            let operand = |col: &str| {
                decimal(
                    record
                        .get(col)
                        .ok_or_else(|| format!("missing decimal column {col}"))?,
                )
            };
            let mut value = operand(&self.columns[0])?;
            if let Some(second) = self.columns.get(1) {
                value = binary(&self.operator, value, operand(second)?)?;
            }
            if self.scalar {
                data.push(result_row(None, Some(value)));
                continue;
            }
            sum = Some(match sum {
                None => value,
                Some(total) => binary("+", total, value)?,
            });
        }
        if !self.scalar && (rank != 0 || !self.grouped) {
            data.push(result_row(key, sum));
        }
        if eliminated {
            for r in &mut data {
                r.eliminated = true;
            }
        }
        Ok(Rows {
            width,
            data,
            cardinality_error,
        })
    }
}
#[derive(Clone)]
pub(super) struct ResultRow {
    pub values: Vec<Option<String>>,
    pub eliminated: bool,
    pub defaults: Map<usize, &'static str>,
}
pub(super) struct Rows {
    pub width: usize,
    pub cardinality_error: bool,
    pub data: Vec<ResultRow>,
}

// A second count on the same expression detects dropped nulls per group.
// Numbered parameters keep repeated expressions bound to the original inputs.
pub(super) fn warning_sql(tokens: &[String]) -> Option<String> {
    // Ignore SELECTs inside a CTE when locating the outer projection.
    let mut depth = 0usize;
    let outer = tokens.iter().position(|t| match t.as_str() {
        "(" => {
            depth += 1;
            false
        }
        ")" => {
            depth = depth.saturating_sub(1);
            false
        }
        "SELECT" => depth == 0,
        _ => false,
    })?;
    if tokens.iter().any(|t| {
        matches!(
            t.as_str(),
            "OVER" | "FILTER" | "UNION" | "EXCEPT" | "INTERSECT"
        )
    }) {
        return None;
    }
    let mut flags = Vec::new();
    let mut i = outer + 1;
    while tokens.get(i)? != "FROM" {
        let func = tokens.get(i)?.as_str();
        if matches!(func, "MIN" | "MAX" | "AVG" | "COUNT" | "SUM") && tokens.get(i + 1)? == "(" {
            let start = i + 2;
            i = start;
            let mut depth = 1;
            while depth > 0 {
                match tokens.get(i)?.as_str() {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    "SELECT" | "OVER" | "FILTER" => return None,
                    "," if depth == 1 => return None,
                    _ => (),
                }
                i += 1;
            }
            let mut args = &tokens[start..i - 1];
            if matches!(args.first()?.as_str(), "DISTINCT" | "ALL") {
                args = &args[1..];
            }
            if !matches!(args,[x] if x=="*") {
                flags.push(format!("COUNT(*) > COUNT({})", args.join(" ")));
            }
        } else {
            if func == "SELECT" {
                return None;
            }
            i += 1;
        }
    }
    if flags.is_empty() {
        return None;
    }
    Some(format!(
        "{} , ({}) {}",
        tokens[..i].join(" "),
        flags.join(" OR "),
        tokens[i..].join(" ")
    ))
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
    fn snapshot(&mut self, q: &Query) -> Res<(Connection, Option<Vec<Row>>)> {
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
        let mut sum_rows = None;
        for (name, original) in &self.fixture.tables {
            if !q
                .text
                .split_ascii_whitespace()
                .any(|token| token.trim_matches('"') == name)
            {
                continue;
            }
            self.permit("READ", name)?;
            let changed = self.changed_rows(name)?;
            let rows = changed.as_ref().unwrap_or(original);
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
            if let Some(sum) = &q.exact_decimal
                && sum.table == *name
                && (columns.iter().any(|c| c.eq_ignore_ascii_case("_ROWID_"))
                    || sum.columns.iter().any(|c| !columns.contains(c)))
            {
                return Err(format!("invalid SUM columns in {name}"));
            }
            let mut defs = vec![];
            let mut typed_numbers = vec![];
            for (index, col) in columns.iter().enumerate() {
                if let Some(ty) = self.fixture.sql_types.get(name).and_then(|m| m.get(col)) {
                    defs.push(format!(
                        "{} {} COLLATE RTRIM",
                        ident(col)?,
                        ty.declaration()
                    ));
                    continue;
                }
                let field = schema.as_ref().map(|fmt| &fmt.fields[index].1);
                let numeric = field.map_or_else(
                    || {
                        rows.first().is_some_and(|r| {
                            r.get(col).is_some_and(|s| {
                                s.parse::<i64>().is_ok_and(|i| i.to_string() == *s)
                            })
                        })
                    },
                    |t| {
                        matches!(
                            t,
                            Kind::Decimal(..)
                                | Kind::Packed(..)
                                | Kind::Int
                                | Kind::Unsigned(_)
                                | Kind::BinaryDecimal(..)
                                | Kind::Float(_)
                                | Kind::Int20
                                | Kind::Int5
                                | Kind::Int3
                        )
                    },
                );
                if numeric && let Some(ty) = field {
                    typed_numbers.push((col, ty));
                }
                defs.push(format!(
                    "{} {}",
                    ident(col)?,
                    if numeric {
                        "NUMERIC"
                    } else {
                        "TEXT COLLATE RTRIM"
                    }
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
            let nulls = self.fixture.nulls.get(name);
            for (index, row) in rows.iter().enumerate() {
                let is_null = |col: &str| {
                    nulls
                        .and_then(|m| m.get(&index))
                        .is_some_and(|cols| cols.contains(col))
                };
                self.tick()?;
                if row.len() != columns.len() || columns.iter().any(|k| !row.contains_key(k)) {
                    return Err(format!("inconsistent columns {name}"));
                }
                self.charge(row.values().map(|v| v.len() + 8).sum())?;
                for (col, ty) in &typed_numbers {
                    if is_null(col) {
                        continue;
                    }
                    let raw = &row[*col];
                    let n =
                        decimal(raw).map_err(|_| format!("invalid SQL decimal {name}.{col}"))?;
                    let stored = ty
                        .cast(n.clone())
                        .map_err(|e| format!("SQL {name}.{col}: {e}"))?;
                    if !matches!(binary("=", n, stored)?, Value::Flag(true)) {
                        return Err(format!("SQL decimal scale loss {name}.{col}"));
                    }
                }
                insert
                    .execute(params_from_iter(
                        columns.iter().map(|k| (!is_null(k)).then_some(&row[k])),
                    ))
                    .map_err(db_err)?;
            }
            if q.exact_decimal.as_ref().is_some_and(|s| s.table == *name) {
                sum_rows = changed;
            }
        }
        db.execute_batch("PRAGMA query_only=ON;").map_err(db_err)?;
        db.authorizer(Some(authorize)).map_err(db_err)?;
        Ok((db, sum_rows))
    }
    pub(super) fn query(&mut self, q: &Query) -> Res<Rows> {
        let (mut db, sum_rows) = self.snapshot(q)?;
        let mut args = vec![];
        for (k, indicator) in &q.params {
            if let Some(ind) = indicator {
                self.field(k)?;
                let (kind, value) = self.field(ind)?;
                if !matches!(kind, Kind::Int | Kind::Int5) || ind == k {
                    return Err("input indicator requires a separate INT field".into());
                }
                if value.render().starts_with('-') {
                    args.push(Bind::Null);
                    continue;
                }
            }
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
            let sql = q.exact_decimal.as_ref().map_or_else(
                || q.warning_sql.as_ref().unwrap_or(&q.text),
                |sum| &sum.select,
            );
            if q.exact_decimal.is_some() {
                // Check the original identifiers and syntax even if a
                // rewrite can elide a key or alias from its projection.
                db.prepare(&q.text).map_err(db_err)?;
            }
            let mut stmt = db.prepare(sql).map_err(db_err)?;
            if !stmt.readonly() || stmt.column_count() == 0 {
                return Err("SQL read-only SELECT required".into());
            }
            let width = stmt.column_count();
            let defaults: Map<_, _> = stmt
                .columns()
                .enumerate()
                .filter_map(|(i, c)| {
                    let ty = match c.decl_type()? {
                        "DATE_TEXT" => SqlType::Date,
                        "TIME_TEXT" => SqlType::Time,
                        "TIMESTAMP_TEXT" => SqlType::Timestamp,
                        _ => return None,
                    };
                    Some((i, ty.null_text()))
                })
                .collect();
            let mut cursor = stmt.query(params_from_iter(args)).map_err(db_err)?;
            if let Some(sum) = &q.exact_decimal {
                let result = sum.collect(
                    &mut cursor,
                    sum_rows
                        .as_ref()
                        .or_else(|| self.fixture.tables.get(&sum.table))
                        .ok_or("missing SUM table")?,
                )?;
                for row in &result.data {
                    for cell in &row.values {
                        self.charge(24 + cell.as_ref().map_or(0, String::len))?;
                    }
                }
                return Ok(result);
            }
            let mut data = vec![];
            let width = width - usize::from(q.warning_sql.is_some());
            while let Some(row) = cursor.next().map_err(db_err)? {
                let mut values = vec![];
                for i in 0..width {
                    let s = match row.get_ref(i).map_err(db_err)? {
                        ValueRef::Null => {
                            self.charge(24)?;
                            values.push(None);
                            continue;
                        }
                        ValueRef::Integer(n) => n.to_string(),
                        ValueRef::Real(n) if n.is_finite() => n.to_string(),
                        ValueRef::Text(t) => std::str::from_utf8(t)
                            .map_err(|_| "invalid SQL text")?
                            .to_owned(),
                        _ => return Err("unsupported SQL blob or non-finite result".into()),
                    };
                    self.charge(s.len() + 24)?;
                    values.push(Some(s))
                }
                let eliminated =
                    q.warning_sql.is_some() && row.get::<_, i64>(width).map_err(db_err)? != 0;
                self.charge(defaults.len() * 32)?;
                data.push(ResultRow {
                    values,
                    eliminated,
                    defaults: defaults.clone(),
                })
            }
            // The native cursor reports an eliminated NULL on every successful
            // fetch, even when the affected group is fetched last.
            if data.iter().any(|row| row.eliminated) {
                for row in &mut data {
                    row.eliminated = true;
                }
            }
            Ok(Rows {
                width,
                data,
                cardinality_error: false,
            })
        })();
        self.remaining = left.load(Ordering::Relaxed);
        if self.remaining == 0 && result.is_err() {
            return Err("step limit".into());
        }
        result
    }
}
