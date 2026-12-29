//! Scalar built-ins operate on exact numbers and single-byte text.
use super::*;
use functions::positive;
use num_traits::Signed;

pub(super) fn arity(k: &str) -> Option<std::ops::RangeInclusive<usize>> {
    Some(match k {
        "%TLOOKUP" | "%TLOOKUPGE" | "%TLOOKUPGT" | "%TLOOKUPLE" | "%TLOOKUPLT" | "%TLOOKUPNE" => {
            2..=3
        }
        "%EDITW" => 2..=2,
        "%FLOAT" | "%EDITFLT" | "%NULLIND" | "%OCCUR" | "%ALLOC" => 1..=1,
        "%REALLOC" => 2..=2,
        "%STR" => 1..=2,
        "%OMITTED" | "%PARMNUM" | "%PASSED" | "%HIVAL" | "%LOVAL" | "%OPEN" | "%ABS" | "%INT"
        | "%INTH" | "%UNS" | "%UNSH" | "%LEN" | "%DECPOS" | "%BITNOT" | "%XFOOT" => 1..=1,
        "%GRAPH" | "%UCS2" => 1..=2,
        "%CHARCOUNT" | "%SQRT" | "%TIMESTAMP" => 1..=1,
        "%CONCAT" => 3..=64,
        "%LEFT" | "%RIGHT" | "%CONCATARR" => 2..=2,
        "%LOOKUPNE" | "%LOOKUPGE" | "%LOOKUPGT" | "%LOOKUPLE" | "%LOOKUPLT" => 2..=4,
        "%MIN" | "%MAX" => 2..=64,
        "%TRIML" => 1..=2,
        "%UPPER" | "%LOWER" | "%MINARR" | "%MAXARR" => 1..=3,
        "%BITAND" | "%BITOR" | "%BITXOR" => 2..=2,
        "%CHECKR" => 2..=3,
        "%SCAN" | "%SCANR" | "%REPLACE" => 2..=4,
        "%SCANRPL" => 3..=5,
        _ => return None,
    })
}
fn number(v: Value) -> Res<Number> {
    if let Value::Num(n) = v.promote() {
        Ok(n)
    } else {
        Err("expected number".into())
    }
}
fn integer(n: usize) -> Value {
    Value::Num(Number::from_integer(n.into()))
}
fn count(v: &Value) -> Res<usize> {
    let n = number(v.clone())?;
    if n.is_integer() {
        usize::try_from(n.to_integer()).map_err(|_| "invalid length".into())
    } else {
        Err("expected integer length".into())
    }
}
fn text(v: &Value) -> Res<&str> {
    if let Value::Text(s) = v
        && s.is_ascii()
    {
        Ok(s)
    } else {
        Err("expected single-byte text".into())
    }
}
fn window(args: &[Value], len: usize, default: Option<usize>) -> Res<std::ops::Range<usize>> {
    let start = args
        .first()
        .cloned()
        .map(positive)
        .transpose()?
        .unwrap_or(1)
        - 1;
    if start > len {
        return Err(functions::SUBSTRING_BOUNDS.into());
    }
    let size = args
        .get(1)
        .map(count)
        .transpose()?
        .or(default)
        .unwrap_or(len - start);
    Ok(start..start + size.min(len - start))
}
fn better(k: &str, a: &Value, b: &Value) -> Res<bool> {
    let op = if k.starts_with("%MAX") { ">" } else { "<" };
    Ok(matches!(
        binary(op, a.clone(), b.clone())?,
        Value::Flag(true)
    ))
}
impl Machine<'_> {
    // Materialize once so expressions in the source are not re-evaluated per iteration.
    pub(super) fn collection(&mut self, expr: &Expr) -> Res<Vec<Value>> {
        let mut out = Vec::new();
        let (name, first, count) = match expr {
            Expr::Var(name) => (name, 1, None),
            Expr::Apply(op, args) if op == "%LIST" => {
                for arg in args {
                    self.tick()?;
                    let value = self.eval(arg)?;
                    self.charge(64 + value.render().len())?;
                    out.push(value)
                }
                return Ok(out);
            }
            Expr::Apply(op, args) if op == "%SPLIT" => {
                let input = self.eval(&args[0])?;
                let input = text(&input)?;
                let mut delimiters = [false; 128];
                if let Some(sep) = args.get(1) {
                    for b in text(&self.eval(sep)?)?.bytes() {
                        delimiters[b as usize] = true
                    }
                } else {
                    delimiters[b' ' as usize] = true
                }
                for part in input
                    .split(|ch: char| delimiters[ch as usize])
                    .filter(|s| !s.is_empty())
                {
                    self.tick()?;
                    self.charge(64 + part.len())?;
                    out.push(Value::Text(part.into()))
                }
                return Ok(out);
            }
            Expr::Apply(op, args) if op == "%SUBARR" => {
                let Expr::Var(name) = &args[0] else {
                    return Err("expected array".into());
                };
                let start = positive(self.eval(&args[1])?)?;
                let count = args.get(2).map(|n| positive(self.eval(n)?)).transpose()?;
                (name, start, count)
            }
            _ => return Err("expected collection".into()),
        };
        if first > 65535 || count.is_some_and(|n| n > 65536 - first) {
            return Err("array bounds".into());
        }
        for index in first..first + count.unwrap_or(65536 - first) {
            self.tick()?;
            let key = format!("{name}({index})");
            if count.is_none() && index > first && self.slot(&key).is_err() {
                break;
            }
            let value = self.field(&key)?.1.clone();
            self.charge(64 + value.render().len())?;
            out.push(value)
        }
        Ok(out)
    }
    pub(super) fn builtin_scalar(&mut self, k: &str, args: &[Expr]) -> Res<Value> {
        if matches!(k, "%UCS2" | "%GRAPH") {
            let text = match self.eval(&args[0])? {
                Value::Text(s) | Value::Wide(_, s) => s,
                _ => return Err("expected character expression".into()),
            };
            if args.len() == 2 && count(&self.eval(&args[1])?)? != 13488 {
                return Err("unsupported double-byte CCSID".into());
            }
            if text.chars().any(|c| c.len_utf16() != 1) {
                return Err("supplementary characters unsupported".into());
            }
            return Ok(Value::Wide(
                if k == "%GRAPH" {
                    Encoding::Graphic
                } else {
                    Encoding::Ucs2
                },
                text,
            ));
        }
        if matches!(k, "%FLOAT" | "%EDITFLT") {
            use num_traits::ToPrimitive;
            let separator = self.program.edit.decimal.unwrap_or(('.', false)).0;
            let n = match self.eval(&args[0])? {
                Value::Text(raw) if k == "%FLOAT" => {
                    let text = raw.replace(' ', "");
                    if separator != '.' && text.contains('.') {
                        return Err("invalid decimal".into());
                    }
                    text.replace(separator, ".")
                        .parse::<f64>()
                        .map_err(|_| "invalid decimal")?
                }
                value => number(value)?.to_f64().ok_or("float overflow")?,
            };
            if !n.is_finite() {
                return Err("invalid decimal".into());
            }
            if k == "%FLOAT" {
                return Ok(Value::Num(Number::from_float(n).ok_or("float overflow")?));
            }
            let rendered = format!("{n:+.15E}");
            let (significand, exponent) = rendered.split_once('E').ok_or("invalid float")?;
            let exp = exponent
                .parse::<i32>()
                .map_err(|_| "invalid float exponent")?;
            return Ok(Value::Text(
                format!("{significand}E{exp:+04}").replace('.', &separator.to_string()),
            ));
        }
        if k == "%INFO" {
            let [Expr::Lit(Value::Text(key))] = args else {
                return Err("invalid %INFO".into());
            };
            let value = self
                .fixture
                .context
                .get(key)
                .or_else(|| {
                    let unit = match key.as_str() {
                        "MODULE" => self.frames.last().map_or(0, |f| f.unit),
                        "PGM" => 0,
                        _ => return None,
                    };
                    self.program
                        .modules
                        .get(unit)?
                        .attributes
                        .get("DFTNAME")?
                        .first()
                })
                .ok_or_else(|| format!("missing context {key}"))?;
            let valid = match key.as_str() {
                "OBJTYPE" => matches!(value.as_str(), "*PGM" | "*SRVPGM"),
                "JOBTYPE" => value.len() == 1,
                "OBJ" => value.split_once('/').is_some_and(|(lib, obj)| {
                    (1..=10).contains(&lib.len())
                        && (1..=10).contains(&obj.len())
                        && !obj.contains('/')
                }),
                "JOB" => value.len() <= 28 && value.matches('/').count() == 2,
                _ => (1..=10).contains(&value.len()),
            };
            if !valid || !value.is_ascii() {
                return Err("invalid %INFO context".into());
            }
            return Ok(Value::Text(value.clone()));
        }
        if k == "%EDITW" {
            return self.edit_word(args);
        }
        if k == "%NULLIND" {
            let [Expr::Var(key)] = args else {
                return Err("expected null-capable variable".into());
            };
            return Ok(Value::Flag(self.null_flag(key, None)?));
        }
        if k == "%OCCUR" {
            let Expr::Var(key) = &args[0] else {
                return Err("expected multiple occurrence DS".into());
            };
            return Ok(integer(
                self.views
                    .occurrences
                    .get(key)
                    .ok_or("expected multiple occurrence DS")?
                    .0,
            ));
        }
        if matches!(k, "%ALLOC" | "%REALLOC" | "%STR") {
            return self.heap_builtin(k, args);
        }
        if matches!(k, "%DATECHAR" | "%DATEDEC") {
            let value = self.eval(&args[0])?;
            let Expr::Lit(Value::Text(fmt)) = &args[1] else {
                return Err("expected date format".into());
            };
            let default = self.fixture.context.get("DATFMT").map(String::as_str);
            let effective = match fmt.as_str() {
                "*JOBRUN" => default.ok_or("missing DATFMT")?,
                "*LONGJOBRUN" => match default {
                    Some("*DMY") => "*DMYY",
                    Some("*MDY") => "*MDYY",
                    Some("*YMD") => "*YYMD",
                    Some("*JUL") => "*LONGJUL",
                    _ => return Err("invalid DATFMT".into()),
                },
                _ => fmt,
            };
            let rendered = calendar::format_date(text(&value)?, effective)?;
            if k == "%DATEDEC" {
                return decimal(&rendered.replace(['-', '/', '.'], ""));
            }
            return Ok(Value::Text(rendered));
        }
        if k == "%TIMESTAMP" {
            let v = self.eval(&args[0])?;
            return calendar::shift(text(&v)?, "%DAYS", 0, true);
        }
        if matches!(
            k,
            "%DAYS" | "%MONTHS" | "%YEARS" | "%HOURS" | "%MINUTES" | "%SECONDS" | "%MSECONDS"
        ) {
            let base = self.eval(&args[0])?;
            let n = number(self.eval(&args[1])?)?;
            if !n.is_integer() {
                return Err("expected integral duration".into());
            }
            let n = i64::try_from(n.to_integer()).map_err(|_| "duration overflow")?;
            let n = if matches!(args[2], Expr::Lit(Value::Flag(true))) {
                -i128::from(n)
            } else {
                i128::from(n)
            };
            return calendar::shift(text(&base)?, k, n, false);
        }
        if k.starts_with("%TLOOKUP") {
            let Expr::Var(table) = &args[1] else {
                return Err("expected table".into());
            };
            let n = self.tables.get(table).ok_or("expected table")?.1;
            let alt = if let Some(other) = args.get(2) {
                let Expr::Var(name) = other else {
                    return Err("expected alternate table".into());
                };
                if self.tables.get(name).is_none_or(|(_, m)| *m != n) {
                    return Err("invalid alternate table".into());
                }
                Some(name)
            } else {
                None
            };
            let index = if k == "%TLOOKUP" {
                self.lookup(&args[..2])?
            } else {
                self.relative_lookup(&k.replacen("%T", "%", 1), &args[..2])?
            };
            let i = count(&index)?;
            if i != 0 {
                self.tables.get_mut(table).unwrap().0 = i;
                if let Some(name) = alt {
                    self.tables.get_mut(name).unwrap().0 = i;
                }
            }
            return Ok(Value::Flag(i != 0));
        }
        if k.starts_with("%LOOKUP") {
            return self.relative_lookup(k, args);
        }
        if k == "%CONCATARR" {
            let sep = self.eval(&args[0])?;
            let sep = text(&sep)?;
            let Expr::Var(name) = &args[1] else {
                return Err("expected array".into());
            };
            let mut result = String::new();
            for i in 1..=65535 {
                let key = format!("{name}({i})");
                if i > 1 && self.slot(&key).is_err() {
                    break;
                }
                self.tick()?;
                let s = text(&self.field(&key)?.1)?.to_owned();
                self.charge(s.len() + sep.len())?;
                if i > 1 {
                    result.push_str(sep)
                }
                result.push_str(&s)
            }
            return Ok(Value::Text(result));
        }
        if k == "%SHTDN" {
            return match self.fixture.context.get("SHTDN").map(String::as_str) {
                Some("1") => Ok(Value::Flag(true)),
                Some("0") => Ok(Value::Flag(false)),
                _ => Err("expected SHTDN context 0 or 1".into()),
            };
        }
        if k == "%EDITC" {
            return self.edit_decimal(args);
        }
        if k == "%STATUS" {
            return self
                .program_status
                .map(integer)
                .ok_or("unmapped program status".into());
        }
        if k == "%PROC" {
            return self
                .frames
                .iter()
                .rev()
                .find(|f| f.locals.is_some())
                .map(|f| Value::Text(f.procedure.clone()))
                .ok_or("expected named procedure".into());
        }
        if matches!(k, "%PARMS" | "%OMITTED" | "%PARMNUM" | "%PASSED") {
            let frame = self
                .frames
                .last()
                .filter(|f| f.locals.is_some())
                .ok_or("expected procedure frame")?;
            let extra = usize::from(
                self.current_module()
                    .calls
                    .hidden
                    .contains(&frame.procedure),
            );
            if k == "%PARMS" {
                return Ok(integer(frame.passed + extra));
            }
            let Expr::Var(name) = &args[0] else {
                return Err("expected parameter name".into());
            };
            let &(start, true) = self
                .program
                .routines
                .get(&frame.procedure)
                .ok_or("missing procedure")?
            else {
                return Err("expected procedure".into());
            };
            let Op::Signature(_, params) = &self.program.body[start].op else {
                return Err("expected parameter list".into());
            };
            let index = params
                .iter()
                .position(|p| p.name == *name)
                .ok_or("unknown parameter")?;
            return Ok(if k == "%PARMNUM" {
                integer(index + 1 + extra)
            } else {
                Value::Flag(if k == "%OMITTED" {
                    frame.omitted.contains(&index)
                } else {
                    index < frame.passed && !frame.omitted.contains(&index)
                })
            });
        }
        if args.is_empty() {
            let date = self.fixture.date.as_deref().ok_or("missing date")?;
            let (y, m, d) = functions::components(date)?;
            return Ok(integer(match k {
                "%UDATE" | "%*DATE" => self.date_number(y, m, d, k == "%UDATE"),
                "%UDAY" | "%*DAY" => d,
                "%UMONTH" | "%*MONTH" => m,
                "%UYEAR" => y % 100,
                "%*YEAR" => y,
                _ => return Err("invalid date special word".into()),
            } as usize));
        }
        if matches!(k, "%HIVAL" | "%LOVAL" | "%OPEN") {
            let Expr::Var(name) = &args[0] else {
                return Err("expected field or file".into());
            };
            if k == "%OPEN" {
                if self.db.files.contains_key(name) {
                    return Ok(Value::Flag(!self.db.closed.contains(name)));
                }
                return Err("unknown disk file".into());
            }
            let ty = self.slot(name)?.0.clone();
            return self.for_target(&ty, &Expr::Fill(k.replace('%', "*")));
        }
        if matches!(k, "%MINARR" | "%MAXARR" | "%XFOOT") {
            return self.aggregate(k, args);
        }
        if matches!(k, "%LEN" | "%DECPOS")
            && matches!(args[0], Expr::Binary(..))
            && let Some(p) = self.arithmetic_precision(&args[0], 0)?
        {
            let limit = match self.current_module().first("DECPREC") {
                Some("63") => 63,
                Some("31") => 31,
                _ => 30,
            }
            .max(p.minimum);
            let value = if k == "%LEN" {
                p.digits.min(limit)
            } else {
                p.scale.min(limit.saturating_sub(p.digits - p.scale))
            };
            return Ok(integer(value as usize));
        }
        if matches!(k, "%LEN" | "%DECPOS")
            && let Expr::Var(name) = &args[0]
        {
            match self.slot(name)?.0 {
                Kind::BinaryDecimal(p, s) | Kind::Decimal(p, s) | Kind::Packed(p, s) => {
                    return Ok(integer(if k == "%LEN" { p } else { s } as usize));
                }
                Kind::Unsigned(p) => return Ok(integer(if k == "%LEN" { p as usize } else { 0 })),
                Kind::Int20 => return Ok(integer(if k == "%LEN" { 20 } else { 0 })),
                Kind::Int | Kind::Int3 => {
                    return Ok(integer(if k == "%DECPOS" {
                        0
                    } else if self.slot(name)?.0 == Kind::Int {
                        10
                    } else {
                        3
                    }));
                }
                _ => (),
            }
        }
        let values = args.iter().map(|e| self.eval(e)).collect::<Res<Vec<_>>>()?;
        let v = &values[0];
        match k {
            "%SQRT" => {
                let n = number(v.clone())?;
                if n.is_negative() {
                    return Err("negative square root".into());
                }
                let scale = pow(63);
                let raw = (n * &scale * &scale).to_integer().sqrt();
                Ok(Value::Num(Number::new(raw, scale)))
            }
            "%ABS" => Ok(Value::Num(number(v.clone())?.abs())),
            "%DECH" => {
                let (p, s) = (count(&values[1])? as u32, count(&values[2])? as u32);
                let n = number(v.clone())?;
                Kind::Decimal(p, s).cast(Value::Num((n * pow(s)).round() / pow(s)))
            }
            "%INT" | "%INTH" | "%UNS" | "%UNSH" => {
                let n = number(v.clone())?;
                let i = if k.ends_with('H') {
                    n.round()
                } else {
                    n.trunc()
                }
                .to_integer();
                if (k.starts_with("%UNS") && u32::try_from(&i).is_err())
                    || (k.starts_with("%INT") && i32::try_from(&i).is_err())
                {
                    return Err("integer overflow".into());
                }
                Ok(Value::Num(Number::from_integer(i)))
            }
            "%MAX" | "%MIN" => {
                let mut best = v;
                for x in &values[1..] {
                    if better(k, x, best)? {
                        best = x
                    }
                }
                Ok(best.clone())
            }
            "%DECPOS" => Err("expected numeric field".into()),
            "%LEN" if matches!(v, Value::Wide(..)) => {
                Ok(integer(v.render().encode_utf16().count()))
            }
            "%CHARCOUNT" if matches!(v, Value::Wide(..)) => Ok(integer(v.render().chars().count())),
            "%CHARCOUNT" => Ok(integer(text(v)?.chars().count())),
            "%LEN" => Ok(integer(v.bytes()?.len())),
            "%BITAND" | "%BITOR" | "%BITXOR" | "%BITNOT" => {
                let mut a = v.bytes()?;
                self.charge(a.len())?;
                if k == "%BITNOT" {
                    for x in &mut a {
                        *x = !*x
                    }
                } else {
                    let b = values[1].bytes()?;
                    if a.len() != b.len() {
                        return Err("expected equal byte lengths".into());
                    }
                    for (x, y) in a.iter_mut().zip(b) {
                        *x = match k {
                            "%BITAND" => *x & y,
                            "%BITOR" => *x | y,
                            _ => *x ^ y,
                        }
                    }
                }
                Ok(Value::image(a))
            }
            _ => self.string_function(k, &values),
        }
    }
    fn aggregate(&mut self, k: &str, args: &[Expr]) -> Res<Value> {
        let Expr::Var(name) = &args[0] else {
            return Err("expected array".into());
        };
        let start = if args.len() > 1 {
            positive(self.eval(&args[1])?)?
        } else {
            1
        };
        let end = if args.len() > 2 {
            start
                .checked_add(positive(self.eval(&args[2])?)? - 1)
                .ok_or("array bounds")?
        } else {
            65535
        };
        if start > 65535 || end > 65535 {
            return Err("array bounds".into());
        }
        let mut best = self.field(&format!("{name}({start})"))?.1.clone();
        let mut idx = start;
        let kind = if self.sequence(name) == Some(true) {
            match k {
                "%MINARR" => "%MAXARR",
                "%MAXARR" => "%MINARR",
                _ => k,
            }
        } else {
            k
        };
        if k == "%XFOOT" {
            number(best.clone())?;
        }
        for i in start + 1..=end {
            self.tick()?;
            let key = format!("{name}({i})");
            if args.len() < 3 && self.slot(&key).is_err() {
                break;
            }
            let val = self.field(&key)?.1.clone();
            if k == "%XFOOT" {
                best = binary("+", best, val)?
            } else if better(kind, &val, &best)? {
                best = val;
                idx = i
            }
        }
        Ok(if k == "%XFOOT" { best } else { integer(idx) })
    }
    fn string_function(&mut self, k: &str, v: &[Value]) -> Res<Value> {
        let a = text(&v[0])?;
        self.charge(a.len())?;
        match k {
            "%CONCAT" => {
                let mut result = String::new();
                for (i, val) in v[1..].iter().enumerate() {
                    let part = text(val)?;
                    self.charge(part.len() + a.len())?;
                    if i > 0 {
                        result.push_str(a)
                    }
                    result.push_str(part)
                }
                Ok(Value::Text(result))
            }
            "%LEFT" | "%RIGHT" => {
                let n = count(&v[1])?.min(a.len());
                Ok(Value::Text(
                    if k == "%LEFT" {
                        &a[..n]
                    } else {
                        &a[a.len() - n..]
                    }
                    .into(),
                ))
            }
            "%UPPER" | "%LOWER" => {
                let mut s = a.to_owned();
                let r = window(&v[1..], s.len(), None)?;
                if k == "%UPPER" {
                    s[r].make_ascii_uppercase()
                } else {
                    s[r].make_ascii_lowercase()
                }
                Ok(Value::Text(s))
            }
            "%TRIML" | "%CHECKR" => {
                let (s, set) = if k == "%TRIML" {
                    (a, v.get(1).map(text).transpose()?.unwrap_or(" "))
                } else {
                    (text(&v[1])?, a)
                };
                let mut table = [false; 256];
                for b in set.bytes() {
                    table[b as usize] = true
                }
                if k == "%TRIML" {
                    return Ok(Value::Text(
                        s.trim_start_matches(|c: char| table[c as usize]).into(),
                    ));
                }
                let end = v
                    .get(2)
                    .cloned()
                    .map(positive)
                    .transpose()?
                    .unwrap_or(s.len());
                let prefix = s.get(..end).ok_or("invalid reverse start")?;
                Ok(integer(
                    prefix
                        .bytes()
                        .rposition(|b| !table[b as usize])
                        .map_or(0, |i| i + 1),
                ))
            }
            "%SCAN" | "%SCANR" => {
                let s = text(&v[1])?;
                let r = window(&v[2..], s.len(), None)?;
                if a.is_empty() {
                    return Ok(integer(0));
                }
                let part = &s[r.clone()];
                let pos = if k == "%SCAN" {
                    part.find(a)
                } else {
                    part.rfind(a)
                };
                Ok(integer(pos.map_or(0, |i| r.start + i + 1)))
            }
            "%REPLACE" | "%SCANRPL" => {
                let scan = k == "%SCANRPL";
                let repl = if scan { text(&v[1])? } else { a };
                let i = if scan { 2 } else { 1 };
                let s = text(&v[i])?;
                let r = window(&v[i + 1..], s.len(), (!scan).then_some(a.len()))?;
                let part = &s[r.clone()];
                if scan && a.is_empty() {
                    return Err("empty search".into());
                }
                let hits = if scan { part.matches(a).count() } else { 1 };
                let size = hits
                    .checked_mul(repl.len())
                    .and_then(|n| n.checked_add(s.len()))
                    .filter(|n| *n <= 8388608)
                    .ok_or("storage limit")?;
                self.charge(size)?;
                let mut out = String::with_capacity(size);
                out.push_str(&s[..r.start]);
                if scan {
                    out.push_str(&part.replace(a, repl))
                } else {
                    out.push_str(repl)
                }
                out.push_str(&s[r.end..]);
                Ok(Value::Text(out))
            }
            _ => Err(format!("unsupported function {k}")),
        }
    }
}

impl Machine<'_> {
    fn sequence(&self, name: &str) -> Option<bool> {
        if let Some(frame) = self.frames.last()
            && frame
                .locals
                .as_ref()
                .is_some_and(|l| l.contains_key(&format!("{name}(1)")))
        {
            return frame.sequences.get(name).copied();
        }
        self.sequences.get(name).copied()
    }
    pub(super) fn sort_array(&mut self, name: &str) -> Res<()> {
        let desc = self.sequence(name).unwrap_or(false);
        let mut values = vec![];
        for i in 1..=65535 {
            let key = format!("{name}({i})");
            if i > 1 && self.slot(&key).is_err() {
                break;
            }
            self.tick()?;
            let val = self.field(&key)?.1.clone().promote();
            self.charge(match &val {
                Value::Text(s) if s.is_ascii() => s.len() + 64,
                Value::Num(_) => 64,
                _ => return Err("SORTA requires a numeric or ASCII array".into()),
            })?;
            values.push(val)
        }
        let cost = values.len() * values.len().ilog2() as usize;
        self.remaining = self.remaining.checked_sub(cost).ok_or("step limit")?;
        values.sort_by(|a, b| {
            let order = match (a, b) {
                (Value::Num(x), Value::Num(y)) => x.cmp(y),
                (Value::Text(x), Value::Text(y)) => {
                    x.trim_end_matches(' ').cmp(y.trim_end_matches(' '))
                }
                _ => std::cmp::Ordering::Equal,
            };
            if desc { order.reverse() } else { order }
        });
        for (i, v) in values.into_iter().enumerate() {
            self.assign(&format!("{name}({})", i + 1), v)?
        }
        Ok(())
    }
    fn relative_lookup(&mut self, k: &str, args: &[Expr]) -> Res<Value> {
        let target = self.eval(&args[0])?;
        let Expr::Var(name) = &args[1] else {
            return Err("expected array".into());
        };
        let desc = self.sequence(name);
        if k != "%LOOKUPNE" && desc.is_none() {
            return Err("ordered lookup requires ASCEND or DESCEND".into());
        }
        let first = if let Some(e) = args.get(2) {
            positive(self.eval(e)?)?
        } else {
            1
        };
        let end = if let Some(e) = args.get(3) {
            first
                .checked_add(positive(self.eval(e)?)? - 1)
                .ok_or("array bounds")?
        } else {
            65535
        };
        if first > 65535
            || end > 65535
            || (args.len() == 4 && self.slot(&format!("{name}({end})")).is_err())
        {
            return Err("array bounds".into());
        }
        let mut result = 0;
        let mut prev = None;
        let greater = matches!(k, "%LOOKUPGE" | "%LOOKUPGT");
        let inclusive = matches!(k, "%LOOKUPGE" | "%LOOKUPLE");
        for i in first..=end {
            self.tick()?;
            let key = format!("{name}({i})");
            if i > first && self.slot(&key).is_err() {
                break;
            }
            let val = self.field(&key)?.1.clone();
            let eq = matches!(binary("=", val.clone(), target.clone())?, Value::Flag(true));
            if k == "%LOOKUPNE" {
                if !eq {
                    return Ok(integer(i));
                }
                continue;
            }
            let descending = desc.unwrap();
            if let Some(last) = prev
                && matches!(
                    binary(if descending { "<" } else { ">" }, last, val.clone())?,
                    Value::Flag(true)
                )
            {
                return Err("array out of sequence".into());
            }
            prev = Some(val.clone());
            if inclusive && eq {
                return Ok(integer(i));
            }
            if matches!(
                binary(if greater { ">" } else { "<" }, val, target.clone())?,
                Value::Flag(true)
            ) {
                result = i;
                if descending != greater {
                    return Ok(integer(i));
                }
            }
        }
        Ok(integer(result))
    }
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct EditOptions {
    pub decimal: Option<(char, bool)>,
    pub currency: Option<char>,
}
impl Machine<'_> {
    /// Literal edit words for fixed-precision decimal fields.
    fn edit_word(&self, args: &[Expr]) -> Res<Value> {
        let [Expr::Var(key), Expr::Lit(Value::Text(mask))] = args else {
            return Err("expected field and literal edit word".into());
        };
        let (kind, value) = self.field(key)?;
        let (Kind::Packed(precision, scale) | Kind::Decimal(precision, scale)) = kind else {
            return Err("expected packed or zoned edit field".into());
        };
        let (body, sign) = if let Some(b) = mask.strip_suffix("CR") {
            (b, "CR")
        } else if let Some(b) = mask.strip_suffix('-') {
            (b, "-")
        } else {
            (mask.as_str(), "")
        };
        if !body.bytes().all(|c| b" 0*.,&/".contains(&c)) {
            return Err("unsupported edit word character".into());
        }
        let stop = body.find(['0', '*']);
        let count = body.bytes().filter(|&ch| ch == b' ').count() + usize::from(stop.is_some());
        if count < *precision as usize {
            return Err("edit word has too few digit positions".into());
        }
        let n = (number(value.clone())? * pow(*scale)).to_integer();
        let digits = format!("{:0count$}", n.abs());
        let mut digits = digits.chars();
        let fill = if stop.is_some_and(|i| body.as_bytes()[i] == b'*') {
            '*'
        } else {
            ' '
        };
        let mut significant = false;
        let mut out = String::with_capacity(mask.len());
        for (i, c) in body.char_indices() {
            if c == ' ' || stop == Some(i) {
                let d = digits.next().ok_or("missing edit digit")?;
                significant |= d != '0';
                out.push(if significant { d } else { fill });
                significant |= stop == Some(i);
            } else if c == '&' {
                out.push(' ')
            } else {
                out.push(if significant { c } else { fill })
            }
        }
        if n.is_negative() {
            out.push_str(sign)
        } else {
            out.push_str(&" ".repeat(sign.len()))
        }
        Ok(Value::Text(out))
    }
    fn edit_decimal(&mut self, args: &[Expr]) -> Res<Value> {
        let [
            Expr::Var(field),
            Expr::Lit(Value::Text(code)),
            Expr::Lit(Value::Flag(currency)),
        ] = args
        else {
            return Err("expected declared decimal field for %EDITC".into());
        };
        let (ty, value) = self.field(field)?;
        let (Kind::Decimal(p, s) | Kind::Packed(p, s)) = ty else {
            return Err("expected packed or zoned field".into());
        };
        let (p, s) = (*p as usize, *s as usize);
        let n = number(value.clone())?;
        let raw = (n * pow(s as u32)).to_integer();
        let neg = raw.is_negative();
        let digits = format!("{:0>p$}", raw.magnitude());
        if !*currency {
            match code.as_str() {
                "Y" if !neg && s == 0 && matches!(p, 6 | 8) => {
                    let split = if p == 8 && self.current_module().first("DATEDIT") == Some("*YMD")
                    {
                        4
                    } else {
                        2
                    };
                    let first = &digits[..split];
                    let first = first.trim_start_matches('0');
                    let first = if first.is_empty() { "0" } else { first };
                    return Ok(Value::Text(format!(
                        "{first:>split$}/{}/{}",
                        &digits[split..split + 2],
                        &digits[split + 2..]
                    )));
                }
                "X" if !neg => return Ok(Value::Text(digits)),
                "Z" => {
                    return Ok(Value::Text(format!(
                        "{:>p$}",
                        digits.trim_start_matches('0')
                    )));
                }
                _ => (),
            }
        }
        let (family, style) = ["1234", "ABCD", "JKLM", "NOPQ"]
            .iter()
            .enumerate()
            .find_map(|(family, codes)| codes.find(code).map(|style| (family, style)))
            .ok_or("unsupported edit code or sign")?;
        let (decimal, zero) = self.program.edit.decimal.unwrap_or(('.', false));
        let group = if decimal == '.' { ',' } else { '.' };
        let whole = p - s;
        let grouping = style < 2;
        let width = p
            + usize::from(s > 0)
            + if grouping {
                whole.saturating_sub(1) / 3
            } else {
                0
            }
            + [0, 2, 1, 1][family]
            + usize::from(*currency);
        if style % 2 == 1 && digits.bytes().all(|b| b == b'0') {
            return Ok(Value::Text(" ".repeat(width)));
        }
        let mut result = String::new();
        if family == 3 && neg {
            result.push('-')
        }
        if *currency {
            result.push(self.program.edit.currency.unwrap_or('$'))
        }
        let major = digits[..whole].trim_start_matches('0');
        if major.is_empty() && (s == 0 || zero && whole > 0) {
            result.push('0')
        }
        for (i, c) in major.chars().enumerate() {
            if grouping && i > 0 && (major.len() - i).is_multiple_of(3) {
                result.push(group)
            }
            result.push(c);
        }
        if s > 0 {
            result.push(decimal);
            result.push_str(&digits[whole..]);
        }
        match family {
            1 => result.push_str(if neg { "CR" } else { "  " }),
            2 => result.push(if neg { '-' } else { ' ' }),
            _ => (),
        }
        Ok(Value::Text(format!("{result:>width$}")))
    }
}

// Arithmetic metadata only. Querying a type must not execute either operand.
struct Precision {
    digits: u32,
    scale: u32,
    integer: bool,
    minimum: u32,
}
impl Machine<'_> {
    fn arithmetic_precision(&self, e: &Expr, depth: u8) -> Res<Option<Precision>> {
        if depth >= 96 {
            return Err("precision expression depth limit".into());
        }
        let module = self.current_module();
        let ints = if module.first("INTPREC") == Some("20") {
            20
        } else {
            10
        };
        if let Expr::Var(k) = e {
            let (digits, scale, integer) = match self.slot(k)?.0 {
                Kind::Int | Kind::Int3 => (ints, 0, true),
                Kind::Int20 => (20, 0, true),
                Kind::Unsigned(p) => (ints.max(p), 0, true),
                Kind::Packed(p, s) | Kind::Decimal(p, s) | Kind::BinaryDecimal(p, s) => {
                    (p, s, false)
                }
                _ => return Ok(None),
            };
            return Ok(Some(Precision {
                digits,
                scale,
                integer,
                minimum: match digits {
                    0..=30 => 30,
                    31 => 31,
                    _ => 63,
                },
            }));
        }
        let Expr::Binary(op, l, r) = e else {
            return Ok(None);
        };
        if !matches!(op.as_str(), "+" | "-" | "*" | "/")
            || op == "/" && module.first("FLTDIV") == Some("*YES")
        {
            return Ok(None);
        }
        let (Some(a), Some(b)) = (
            self.arithmetic_precision(l, depth + 1)?,
            self.arithmetic_precision(r, depth + 1)?,
        ) else {
            return Ok(None);
        };
        let minimum = a.minimum.max(b.minimum);
        if a.integer && b.integer && op != "/" {
            return Ok(Some(Precision {
                digits: a.digits.max(b.digits),
                scale: 0,
                integer: true,
                minimum,
            }));
        }
        let (x, y) = (a.digits - a.scale, b.digits - b.scale);
        let (whole, scale) = match op.as_str() {
            "+" | "-" => (x.max(y) + 1, a.scale.max(b.scale)),
            "*" => (x + y, a.scale + b.scale),
            _ => (x + b.scale, 63),
        };
        let limit = 63;
        let scale = scale.min(limit - whole.min(limit));
        Ok(Some(Precision {
            digits: whole.min(limit) + scale,
            scale,
            integer: false,
            minimum,
        }))
    }
}
