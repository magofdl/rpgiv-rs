//! Narrow rewrites for single-source projections. Keep the snapshot row
//! identity across SQL selection and ordering, then reduce the original cells.
use super::*;

#[derive(Clone, Debug)]
pub(super) enum Shape {
    Direct,
    Window { partition_order: bool },
    UnionAll,
    ScalarSubquery,
}

fn column(s: &str) -> bool {
    ident(s).is_ok() && s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

fn filtered(tokens: &[String]) -> Option<&str> {
    let [from, table, rest @ ..] = tokens else {
        return None;
    };
    if from != "FROM"
        || (!rest.is_empty() && rest[0] != "WHERE")
        || rest.iter().any(|s| {
            matches!(
                s.as_str(),
                "SELECT"
                    | "FROM"
                    | "GROUP"
                    | "HAVING"
                    | "ORDER"
                    | "UNION"
                    | "EXCEPT"
                    | "INTERSECT"
                    | "WINDOW"
                    | "LIMIT"
                    | "JOIN"
            )
        })
    {
        return None;
    }
    table_ident(table.trim_matches('"')).ok()?;
    Some(table)
}

impl ExactDecimal {
    pub(crate) fn parse(sql: &[String], multiple: bool) -> Option<Self> {
        Self::direct(sql, multiple)
            .or_else(|| Self::window(sql, multiple))
            .or_else(|| Self::derived(sql, multiple))
            .or_else(|| if multiple { None } else { Self::nested(sql) })
    }

    fn window(sql: &[String], multiple: bool) -> Option<Self> {
        let over = sql.iter().position(|s| s == "OVER")?;
        if over == 0 || sql.get(1)? != "SUM" || sql[over - 1] != ")" {
            return None;
        }
        let (key, tail) = match &sql[over + 1..] {
            [a, b, tail @ ..] if a == "(" && b == ")" => (None, tail),
            [a, p, by, k, b, tail @ ..]
                if a == "(" && p == "PARTITION" && by == "BY" && column(k) && b == ")" =>
            {
                (Some(k), tail)
            }
            _ => return None,
        };
        let (source, order, ordered_key) = match tail {
            [rest @ .., o, by, k, dir]
                if o == "ORDER"
                    && by == "BY"
                    && column(k)
                    && matches!(dir.as_str(), "ASC" | "DESC") =>
            {
                (
                    rest,
                    format!(
                        "ORDER BY {k} {dir} NULLS {}",
                        if dir == "ASC" { "LAST" } else { "FIRST" }
                    ),
                    Some(k),
                )
            }
            [rest @ .., o, by, k] if o == "ORDER" && by == "BY" && column(k) => {
                (rest, format!("ORDER BY {k} ASC NULLS LAST"), Some(k))
            }
            _ => (tail, String::new(), None),
        };
        filtered(source)?;
        let direct = [&sql[..over], source].concat();
        let mut plan = Self::direct(&direct, multiple)?;
        if plan.scalar || plan.projected_key.is_some() {
            return None;
        }
        let rank = key.map_or_else(
            || "1".to_string(),
            |k| format!("dense_rank() OVER (ORDER BY {k})"),
        );
        plan.select =
            plan.select
                .replacen("SELECT _ROWID_, 1,", &format!("SELECT _ROWID_, {rank},"), 1);
        plan.select.push_str(&format!(" {order}"));
        plan.shape = Shape::Window {
            partition_order: key.is_some() && key == ordered_key,
        };
        Some(plan)
    }

    fn derived(sql: &[String], multiple: bool) -> Option<Self> {
        let [sel, fun, l, out, r, from, open, inner @ .., close, alias] = sql else {
            return None;
        };
        if sel != "SELECT"
            || fun != "SUM"
            || l != "("
            || !column(out)
            || r != ")"
            || from != "FROM"
            || open != "("
            || close != ")"
            || !column(alias)
            || inner.first()? != "SELECT"
        {
            return None;
        }
        let as_at = inner.iter().position(|s| s == "AS")?;
        if inner.get(as_at + 1)? != out {
            return None;
        }
        let expr = &inner[1..as_at];
        let tail = inner.get(as_at + 2..)?;
        if let Some(i) = tail.iter().position(|s| s == "UNION") {
            let [left] = expr else { return None };
            let first = &tail[..i];
            let [all, select, right, second @ ..] = &tail[i + 1..] else {
                return None;
            };
            if all != "ALL"
                || select != "SELECT"
                || !column(left)
                || !column(right)
                || filtered(first)? != filtered(second)?
            {
                return None;
            }
            let mut plan = Self::direct(&[&sql[..3], expr, &sql[4..5], first].concat(), multiple)?;
            plan.select = format!(
                "SELECT _ROWID_, 1, 1, {left} {} UNION ALL SELECT _ROWID_, 2, 1, {right} {}",
                first.join(" "),
                second.join(" ")
            );
            plan.shape = Shape::UnionAll;
            plan.columns.push(right.clone());
            return Some(plan);
        }
        // SUM of grouped sums has the same non-null terms when there are
        // no transformations, group filters or duplicate elimination.
        let direct = match expr {
            [fun, open, .., close] if fun == "SUM" && open == "(" && close == ")" => {
                let [src @ .., g, b, k] = tail else {
                    return None;
                };
                if g != "GROUP" || b != "BY" || !column(k) {
                    return None;
                }
                filtered(src)?;
                [&sql[..1], expr, src].concat()
            }
            _ => {
                filtered(tail)?;
                [&sql[..3], expr, &sql[4..5], tail].concat()
            }
        };
        Self::direct(&direct, multiple)
    }

    fn nested(sql: &[String]) -> Option<Self> {
        let [sel, open, inner @ ..] = sql else {
            return None;
        };
        if sel != "SELECT" || open != "(" || inner.first()? != "SELECT" {
            return None;
        }
        let close = inner.iter().position(|s| s == ")")?;
        let outer = &inner[close + 1..];
        let inner = &inner[..close];
        let from = inner.iter().position(|s| s == "FROM")?;
        if filtered(&inner[from..])? != filtered(outer)? {
            return None;
        }
        let mut plan = Self::direct(inner, false)?;
        if !plan.scalar {
            return None;
        }
        // Keep outer cardinality separate. An empty outer relation never
        // evaluates the scalar expression. Two rows suffice to detect -811.
        plan.select = format!(
            "SELECT s.rid, s.n, 1, s.x, s.y FROM (SELECT 1 {} LIMIT 2) o LEFT JOIN (SELECT _ROWID_ rid, count(*) OVER () n, {} x, {} y {} LIMIT 1) s ON 1",
            outer.join(" "),
            plan.columns[0],
            plan.columns[1],
            inner[from..].join(" ")
        );
        plan.shape = Shape::ScalarSubquery;
        Some(plan)
    }
}

#[derive(Default)]
struct Sum {
    total: Option<Value>,
    warning: bool,
}
impl Sum {
    fn add(&mut self, value: Option<Value>) -> Res<()> {
        if let Some(n) = value {
            self.total = Some(match self.total.take() {
                Some(old) => binary("+", old, n)?,
                None => n,
            });
        } else {
            self.warning = true;
        }
        Ok(())
    }
    fn row(&self) -> ResultRow {
        ResultRow {
            values: vec![self.total.as_ref().map(Value::render)],
            eliminated: self.warning,
            defaults: Map::new(),
        }
    }
}

impl ExactDecimal {
    fn amount(
        &self,
        r: &rusqlite::Row<'_>,
        records: &[Row],
        branch: Option<usize>,
    ) -> Res<Option<Value>> {
        if r.get::<_, i64>(2).map_err(db_err)? == 0
            || matches!(r.get_ref(3).map_err(db_err)?, ValueRef::Null)
        {
            return Ok(None);
        }
        let id = usize::try_from(r.get::<_, i64>(0).map_err(db_err)?)
            .map_err(|_| "invalid decimal row")?;
        let rec = id
            .checked_sub(1)
            .and_then(|i| records.get(i))
            .ok_or("invalid decimal row")?;
        let read = |i: usize| decimal(rec.get(&self.columns[i]).ok_or("missing decimal column")?);
        if let Some(i) = branch {
            return read(i).map(Some);
        }
        if self.columns.len() == 1 {
            return read(0).map(Some);
        }
        if matches!(r.get_ref(4).map_err(db_err)?, ValueRef::Null) {
            return Ok(None);
        }
        binary(&self.operator, read(0)?, read(1)?).map(Some)
    }
    pub(super) fn collect_compound(
        &self,
        c: &mut rusqlite::Rows<'_>,
        records: &[Row],
    ) -> Res<Rows> {
        let mut result = Rows {
            width: 1,
            data: Vec::new(),
            cardinality_error: false,
        };
        match self.shape {
            Shape::Direct => unreachable!(),
            Shape::ScalarSubquery => {
                if let Some(row) = c.next().map_err(db_err)? {
                    if row
                        .get::<_, Option<i64>>(1)
                        .map_err(db_err)?
                        .is_some_and(|n| n > 1)
                    {
                        result.cardinality_error = true;
                    } else {
                        result.data.push(
                            Sum {
                                total: self.amount(row, records, None)?,
                                warning: false,
                            }
                            .row(),
                        );
                        result.cardinality_error = c.next().map_err(db_err)?.is_some();
                    }
                }
            }
            Shape::UnionAll => {
                let mut seen = [false; 2];
                let mut total = Sum::default();
                while let Some(row) = c.next().map_err(db_err)? {
                    let i = match row.get::<_, i64>(1).map_err(db_err)? {
                        1 => 0,
                        2 => 1,
                        _ => return Err("invalid UNION branch".into()),
                    };
                    seen[i] = true;
                    total.add(self.amount(row, records, Some(i))?)?;
                }
                // An empty branch contributes an eliminated NULL subtotal.
                total.warning |= seen.contains(&false);
                result.data.push(total.row());
            }
            Shape::Window { partition_order } => {
                let mut bins = Map::<i64, Sum>::new();
                let mut sequence = Vec::new();
                while let Some(row) = c.next().map_err(db_err)? {
                    let rank = row.get::<_, i64>(1).map_err(db_err)?;
                    bins.entry(rank)
                        .or_default()
                        .add(self.amount(row, records, None)?)?;
                    sequence.push(rank);
                }
                let warning = bins.values().any(|s| s.warning);
                let mut previous = None;
                for rank in sequence {
                    let mut row = bins[&rank].row();
                    // Streaming in partition order reports the warning on
                    // the first fetch in each affected partition.
                    if partition_order {
                        row.eliminated &= previous != Some(rank);
                    } else {
                        row.eliminated = warning;
                    }
                    previous = Some(rank);
                    result.data.push(row);
                }
            }
        }
        Ok(result)
    }
}
