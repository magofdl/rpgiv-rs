//! Indexed fields, built-ins and local function calls share the caller's budgets.
use super::*;
pub(super) fn positive(v: Value) -> Res<usize> {
    if let Value::Num(n) = v.promote()
        && n.is_integer()
        && let Ok(i) = usize::try_from(n.to_integer())
        && i > 0
    {
        return Ok(i);
    }
    Err("expected positive integer".into())
}
pub(super) const SUBSTRING_BOUNDS: &str = "RNX0100: substring bounds";
pub(super) const INVALID_DATE: &str = "RNX0112: invalid ISO date";
pub(super) fn numeric_iso(v: Value) -> Res<Value> {
    let Value::Num(n) = v.promote() else {
        return Err("expected numeric %DATE input".into());
    };
    if !n.is_integer() {
        return Err(INVALID_DATE.into());
    }
    let digits = format!("{:08}", n.to_integer());
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID_DATE.into());
    }
    let iso = format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..]);
    components(&iso)?;
    Ok(Value::Text(iso))
}
pub(super) fn diff_years(a: Value, b: Value) -> Res<Value> {
    let (Value::Text(a), Value::Text(b)) = (a, b) else {
        return Err("expected ISO dates for %DIFF".into());
    };
    let (a, b) = (components(&a)?, components(&b)?);
    let (later, earlier, sign) = if a >= b { (a, b, 1) } else { (b, a, -1) };
    let years = later.0 - earlier.0 - u32::from((later.1, later.2) < (earlier.1, earlier.2));
    Ok(Value::Num(Number::from_integer(
        (sign * years as i32).into(),
    )))
}
pub(super) fn components(s: &str) -> Res<(u32, u32, u32)> {
    if !s.is_ascii() || s.len() != 10 || &s[4..5] != "-" || &s[7..8] != "-" {
        return Err(INVALID_DATE.into());
    }
    let num = |x: &str| {
        x.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| x.parse::<u32>().ok())
            .flatten()
            .ok_or(INVALID_DATE)
    };
    let (y, m, d) = (num(&s[..4])?, num(&s[5..7])?, num(&s[8..])?);
    let days = month_days(y, m);
    if y == 0 || d == 0 || d > days {
        return Err(INVALID_DATE.into());
    }
    Ok((y, m, d))
}
pub(super) fn subdt(s: &str, unit: &str) -> Res<Value> {
    let time = match s.len() {
        26 => {
            components(s.get(..10).ok_or(INVALID_DATE)?)?;
            Some(calendar::clock(&s[10..])?)
        }
        8 if s.is_ascii()
            && matches!(s.as_bytes()[2], b'.' | b':')
            && s.as_bytes()[2] == s.as_bytes()[5] =>
        {
            Some(calendar::clock(&format!(
                "-{}.000000",
                s.replace(':', ".")
            ))?)
        }
        _ => None,
    };
    if let Some(us) = time {
        let value = match unit {
            "*HOURS" => Some(us / 3_600_000_000),
            "*MINUTES" => Some(us / 60_000_000 % 60),
            "*SECONDS" => Some(us / 1_000_000 % 60),
            "*MSECONDS" if s.len() == 26 => Some(us % 1_000_000),
            _ => None,
        };
        if let Some(n) = value {
            return Ok(Value::Num(Number::from_integer(n.into())));
        }
    }
    let (y, m, d) = components(if s.len() == 26 { &s[..10] } else { s })?;
    Ok(Value::Num(Number::from_integer(
        match unit {
            "*DAYS" => d,
            "*MONTHS" => m,
            "*YEARS" => y,
            _ => return Err("unsupported date component".into()),
        }
        .into(),
    )))
}
impl Machine<'_> {
    pub(super) fn tick(&mut self) -> Res<()> {
        self.remaining = self.remaining.checked_sub(1).ok_or("step limit")?;
        Ok(())
    }
    pub(super) fn declare(&mut self, k: String, t: &Kind, v: Value) -> Res<()> {
        if indicator(&k) && self.frames.is_empty()
            || self
                .frames
                .last()
                .is_some_and(|f| f.aliases.contains_key(&k))
        {
            return Err(format!("duplicate {k}"));
        }
        self.charge(match t {
            Kind::Wide(w) => w.size() * 2,
            Kind::Char(w) | Kind::VarChar(w) => *w,
            _ => 64,
        })?;
        let scope = self
            .frames
            .last_mut()
            .and_then(|f| f.locals.as_mut())
            .unwrap_or(&mut self.vars);
        if scope.insert(k.clone(), (t.clone(), v)).is_some() {
            return Err(format!("duplicate {k}"));
        }
        Ok(())
    }
    pub(super) fn check(&mut self, args: &[Expr]) -> Res<Value> {
        let (Value::Text(set), Value::Text(text)) = (self.eval(&args[0])?, self.eval(&args[1])?)
        else {
            return Err("expected text".into());
        };
        let start = if args.len() == 3 {
            positive(self.eval(&args[2])?)?
        } else {
            1
        };
        let mut valid = [false; 256];
        for b in set.bytes() {
            valid[b as usize] = true;
        }
        let pos = text
            .bytes()
            .enumerate()
            .skip(start - 1)
            .find(|(_, b)| !valid[*b as usize])
            .map_or(0, |(i, _)| i + 1);
        Ok(Value::Num(Number::from_integer(pos.into())))
    }
    pub(super) fn element(&mut self, k: &str, index: &Expr) -> Res<String> {
        let i = positive(self.eval(index)?).map_err(|_| "array index out of bounds")?;
        let key = format!("{k}({i})");
        self.field(&key).map_err(|_| "array index out of bounds")?;
        Ok(key)
    }
    pub(super) fn validate_signature(
        &self,
        name: &str,
        ty: &Kind,
        formal: &[Parameter],
    ) -> Res<()> {
        let Some(&(start, true)) = self.program.routines.get(name) else {
            return Err(format!("unresolved procedure {name}"));
        };
        let (ret, params) = match &self.program.body[start].op {
            Op::Signature(ret, params) => (ret, params.as_slice()),
            _ => (&Kind::Void, &[][..]),
        };
        if ty != ret
            || formal.len() != params.len()
            || formal
                .iter()
                .zip(params)
                .any(|(x, y)| x.kind != y.kind || x.mode != y.mode)
        {
            return Err(format!("incompatible prototype {name}"));
        }
        Ok(())
    }
    pub(super) fn private_symbol(&self, k: &str) -> Option<String> {
        let unit = self.frames.last()?.unit;
        if unit == 0 {
            return None;
        }
        let name = format!("#{unit}:{k}");
        self.program.owners.contains_key(&name).then_some(name)
    }
    pub(super) fn address(&self, k: &str) -> Res<Value> {
        let proto = self
            .frames
            .last()
            .and_then(|f| f.prototypes.get(k))
            .or_else(|| self.prototypes.get(k));
        let private = self.private_symbol(k);
        let symbol = match proto {
            Some((_, ptr, _)) if ptr.starts_with("SYM:") => &ptr[4..],
            Some((_, ptr, _)) => {
                let Value::Proc(name) = &self.field(ptr)?.1 else {
                    return Err("expected procedure pointer".into());
                };
                name
            }
            None => private.as_deref().unwrap_or(k),
        };
        if let Some((ty, _, params)) = proto {
            self.validate_signature(symbol, ty, params)?
        }
        if !self
            .program
            .routines
            .get(symbol)
            .is_some_and(|(_, proc)| *proc)
        {
            return Err(format!("unresolved procedure {symbol}"));
        }
        Ok(Value::Proc(symbol.into()))
    }
    pub(super) fn apply(&mut self, k: &str, args: &[Expr]) -> Res<Value> {
        if k == "%THIS" {
            return self
                .frames
                .last()
                .and_then(|frame| frame.receiver.clone())
                .ok_or_else(|| "%THIS requires an instance method".into());
        }
        let resolved = self.overload_target(k, args)?;
        let k = resolved.as_deref().unwrap_or(k);
        if k.starts_with('%') {
            return self.builtin_scalar(k, args);
        }
        if self.field(&format!("{k}(1)")).is_ok() {
            let [index] = args else {
                return Err("expected one index".into());
            };
            let key = self.element(k, index)?;
            return Ok(self.field(&key)?.1.clone());
        }
        let prototype = self
            .frames
            .last()
            .and_then(|f| f.prototypes.get(k))
            .or_else(|| self.prototypes.get(k));
        if let Some((_, ptr, params)) = prototype
            && let Some(name) = ptr.strip_prefix("PGM:")
        {
            let name = name.to_owned();
            let params = params.clone();
            self.by_ref(&name, args, Some(&params), &Kind::Void)?;
            return Ok(Value::Unit);
        }
        let mut receiver = None;
        let name = if let Some((_, ptr, _)) = prototype
            && let Some(java) = ptr.strip_prefix("JAVA:")
        {
            let (class, method) = java.split_once(':').ok_or("invalid method")?;
            let symbol = method.to_ascii_uppercase();
            if !self.program.exports.contains(&symbol) {
                return Err("Java callback requires EXPORT".into());
            }
            let id = self
                .fixture
                .context
                .get(ptr)
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or("missing Java receiver")?;
            self.permit("CALL", ptr)?;
            receiver = Some(Value::Object(class.into(), id.clone()));
            symbol
        } else if let Some((_, ptr, _)) = prototype
            && let Some(symbol) = ptr.strip_prefix("SYM:")
        {
            symbol.to_owned()
        } else if let Some((_, ptr, _)) = prototype {
            let Value::Proc(name) = &self.field(ptr)?.1 else {
                return Err("expected procedure pointer".into());
            };
            name.clone()
        } else {
            self.private_symbol(k).unwrap_or_else(|| k.to_owned())
        };
        let p = self.program;
        let Some(&(start, true)) = p.routines.get(&name) else {
            if let Some((ret, target, params)) = prototype
                && target.starts_with("SYM:")
                && let Some(target) = self.current_module().bound_call(&name, self.fixture)
            {
                self.permit("CALL", &name)?;
                let (ret, params) = (ret.clone(), params.clone());
                return self.by_ref(&target, args, Some(&params), &ret);
            }
            return Err(format!("unknown function {name}"));
        };
        let (ret, params, offset) = match &p.body[start].op {
            Op::Signature(ret, params) => (ret, params.as_slice(), 1),
            _ => (&Kind::Void, &[][..], 0),
        };
        if args.len() > params.len() || params[args.len()..].iter().any(|p| !p.mode.nopass()) {
            return Err("wrong argument count".into());
        }
        if self.frames.len() >= 16 {
            return Err("function depth limit".into());
        }
        if let Some((ty, _, formal)) = prototype {
            self.validate_signature(&name, ty, formal)?
        }
        if self.current_module().calls.descriptors.contains(k) {
            for (i, p) in params.iter().take(args.len()).enumerate() {
                if (p.mode.reference() || p.mode.constant())
                    && matches!(
                        p.kind,
                        Kind::Char(_)
                            | Kind::VarChar(_)
                            | Kind::Wide(Wide {
                                encoding: Encoding::Graphic,
                                ..
                            })
                    )
                {
                    let len = match p.kind {
                        Kind::Char(n) | Kind::VarChar(n) => n,
                        Kind::Wide(w) => 2 * w.capacity,
                        _ => unreachable!(),
                    };
                    self.charge(80 + k.len())?;
                    self.report.effects.push(Effect::Descriptor {
                        procedure: k.into(),
                        parameter: i
                            + 1
                            + usize::from(self.current_module().calls.returns.contains(k)),
                        bytes: len,
                    })
                }
            }
        }
        let caller = self.frames.last().map_or(0, |f| f.unit);
        let implicit = p.shared.signatures.get(&caller).and_then(|s| s.get(&name));
        let mut bad_result = false;
        if let Some((ty, _, formal)) = implicit {
            let owner = p.owners.get(&name).copied().unwrap_or(0);
            if caller != owner && !p.exports.contains(&name) {
                return Err(format!("procedure requires EXPORT: {name}"));
            }
            if formal.len() != params.len()
                || !ty.same_value_type(ret)
                || formal
                    .iter()
                    .zip(params)
                    .any(|(a, b)| a.mode != b.mode || !a.kind.same_value_type(&b.kind))
            {
                return Err(format!("incompatible prototype {name}"));
            }
            bad_result = ty != ret;
        }
        let depth = self.frames.len();
        let mut frame = Frame {
            receiver,
            procedure: name.clone(),
            passed: args.len(),
            unit: p.owners.get(&name).copied().unwrap_or(0),
            resume: p.body.len(),
            locals: Some(Map::new()),
            ..Frame::default()
        };
        let mut strings = Vec::new();
        for (index, param) in params.iter().enumerate() {
            let Parameter {
                name,
                kind: ty,
                mode,
            } = param;
            let locals = frame.locals.as_mut().unwrap();
            if locals.contains_key(name) || frame.aliases.contains_key(name) {
                return Err("duplicate parameter".into());
            }
            let Some(arg) = args.get(index) else {
                locals.insert(name.clone(), (Kind::Void, Value::Unit));
                continue;
            };
            if matches!(arg,Expr::Fill(s) if s=="*OMIT") {
                if !matches!(mode, Mode::Optional { omit: true, .. }) {
                    return Err(format!("*OMIT not permitted for {name}"));
                }
                frame.omitted.insert(index);
                locals.insert(name.clone(), (Kind::Void, Value::Unit));
                continue;
            }
            if let Some((_, _, formal)) = implicit
                && formal[index].kind != *ty
            {
                let actual = self.eval(arg)?;
                formal[index].kind.cast(actual)?;
                frame.invalid_decimal.insert(name.clone());
                locals.insert(name.clone(), (ty.clone(), ty.init()));
                continue;
            }
            if let Mode::File(template) = mode {
                let Expr::Var(source) = arg else {
                    return Err("LIKEFILE requires a file".into());
                };
                let actual = self.disk_name(source);
                if !self.db.files.contains_key(actual)||!p.body.iter().any(|s|matches!(&s.op,Op::QualifiedFile(spec) if spec.name==actual&&spec.template.as_ref()==Some(template))){return Err("incompatible file argument".into())}
                if frame.files.insert(name.clone(), actual.into()).is_some() {
                    return Err("duplicate file argument".into());
                }
                continue;
            }
            self.check_exact(param, arg)?;
            if mode.reference() || matches!(ty, Kind::Record(_)) {
                if *mode == Mode::Value {
                    let Expr::Var(src) = arg else {
                        return Err("record VALUE requires field".into());
                    };
                    if !self.compatible_fields(&self.field(src)?.0, ty) {
                        return Err("incompatible VALUE record".into());
                    }
                    self.copy_argument(src, name, locals)?;
                    continue;
                }
                let target = self.reference(arg, param)?;
                if matches!(mode, Mode::NullRef(_)) {
                    let Expr::Var(src) = arg else {
                        return Err("expected field".into());
                    };
                    self.null_flag(src, None)?;
                    frame.null_refs.insert(name.clone());
                }
                frame.aliases.insert(name.clone(), target);
            } else {
                if mode.constant() {
                    frame.constants.push(name.clone())
                }
                let actual = self.eval(arg)?;
                let value = if let Mode::CString { convert, trim } = mode {
                    match actual {
                        Value::Heap(_) => actual,
                        Value::Proc(ref name) if name.is_empty() => Value::Heap(0),
                        _ => {
                            let bytes = match &actual {
                                Value::Text(_) | Value::Bytes(_) => actual.bytes()?,
                                Value::Small(_) | Value::Num(_) if *convert => {
                                    actual.render().into_bytes()
                                }
                                _ => return Err("expected string or pointer".into()),
                            };
                            let part = if *trim { trim_blanks(&bytes) } else { &bytes };
                            self.charge(2 * part.len() + 66)?;
                            strings.push((name.clone(), part.to_vec()));
                            Value::Heap(0)
                        }
                    }
                } else {
                    param.input(actual)?
                };
                self.charge(if let Kind::Char(w) | Kind::VarChar(w) = ty {
                    *w
                } else {
                    64
                })?;
                locals.insert(name.clone(), (ty.clone(), value));
            }
        }
        let mut temporary = Vec::new();
        for (name, bytes) in strings {
            let id = self.heap.temporary(bytes);
            temporary.push(id);
            frame.locals.as_mut().unwrap().get_mut(&name).unwrap().1 = Value::Heap(id);
        }
        let _guard = p.procedure_lock(&name, &self.frames)?;
        if matches!(
            p.modules[frame.unit].first("ENBPFRCOL"),
            Some("*FULL" | "*ENTRYEXIT")
        ) {
            self.profile.procedures += 1;
        }
        self.frames.push(frame);
        let mut res = self.function_body(start + offset, depth + 1);
        if let Some(&exit) = p.exits.get(&start) {
            self.frames.truncate(depth + 1);
            let cleanup = (|| {
                if let Op::OnExit(Some(flag)) = &p.body[exit].op {
                    if self.field(flag)?.0 != Kind::Ind {
                        return Err("ON-EXIT status requires IND".into());
                    }
                    self.assign(flag, Value::Flag(res.is_err()))?;
                }
                self.function_body(exit + 1, depth + 1)
            })();
            if let Err(e) = cleanup {
                res = Err(e)
            }
        }
        self.frames.truncate(depth);
        for id in temporary {
            self.heap.discard(id)
        }
        if bad_result && res.is_ok() {
            return Err(format!("MCH1202 Decimal data error receiving {name}"));
        }
        match (ret, res?) {
            (Kind::Void, Value::Unit) => Ok(Value::Unit),
            (Kind::Void, _) => Err("unexpected return value".into()),
            (_, Value::Unit) => Err("missing return value".into()),
            (_, v) => ret.cast(v),
        }
    }
    fn function_body(&mut self, mut pc: usize, depth: usize) -> Res<Value> {
        let p = self.program;
        while let Some(stmt) = p.body.get(pc) {
            self.tick()?;
            let result = match &stmt.op {
                Op::Result(e) if self.frames.len() == depth => match self.eval(e) {
                    Ok(v) => return Ok(v),
                    Err(e) => Err(e),
                },
                Op::Return | Op::End(_) | Op::OnExit(_) if self.frames.len() == depth => {
                    return Ok(Value::Unit);
                }
                _ => self.step(p, pc),
            };
            pc = match result {
                Ok(n) => n,
                Err(e) => {
                    if let Some(next) = self.catch(pc, &e) {
                        self.report.line = None;
                        next
                    } else {
                        if e.starts_with("MCH1202 ") {
                            self.report.line.get_or_insert(stmt.line);
                        }
                        return Err(e);
                    }
                }
            }
        }
        Err("missing return value".into())
    }
}

impl Machine<'_> {
    pub(super) fn xlate(&mut self, args: &[Expr]) -> Res<Value> {
        let (Value::Text(from), Value::Text(to), Value::Text(text)) = (
            self.eval(&args[0])?,
            self.eval(&args[1])?,
            self.eval(&args[2])?,
        ) else {
            return Err("%XLATE requires text".into());
        };
        if !from.is_ascii() || !to.is_ascii() || !text.is_ascii() || from.len() != to.len() {
            return Err("%XLATE requires equal ASCII alphabets".into());
        }
        let start = if let Some(e) = args.get(3) {
            positive(self.eval(e)?)? - 1
        } else {
            0
        };
        if start > text.len() {
            return Err("%XLATE start out of bounds".into());
        }
        let mut map = [None; 128];
        for (x, y) in from.bytes().zip(to.bytes()) {
            map[x as usize].get_or_insert(y);
        }
        Ok(Value::Text(text.bytes().enumerate().map(|(i,c)|if i<start{c}else{map[c as usize].unwrap_or(c)}as char).collect()))
    }
}

pub(super) fn month_days(y: u32, m: u32) -> u32 {
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    match m {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    }
}
