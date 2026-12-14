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
pub(super) fn subdt(s: &str, unit: &str) -> Res<Value> {
    if !s.is_ascii() || s.len() != 10 || &s[4..5] != "-" || &s[7..8] != "-" {
        return Err("invalid ISO date".into());
    }
    let num = |x: &str| x.parse::<u32>().map_err(|_| "invalid ISO date");
    let (y, m, d) = (num(&s[..4])?, num(&s[5..7])?, num(&s[8..])?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    if y == 0 || d == 0 || d > days {
        return Err("invalid ISO date".into());
    }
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
    pub(super) fn apply(&mut self, k: &str, args: &[Expr]) -> Res<Value> {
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
            self.by_ref(&name, args, Some(&params))?;
            return Ok(Value::Unit);
        }
        let name = if let Some((_, ptr, _)) = prototype {
            let Value::Proc(name) = &self.field(ptr)?.1 else {
                return Err("expected procedure pointer".into());
            };
            name.clone()
        } else {
            k.to_owned()
        };
        let p = self.program;
        let Some(&(start, true)) = p.routines.get(&name) else {
            return Err(format!("unknown function {name}"));
        };
        let Op::Signature(ret, params) = &p.body[start].op else {
            return Err("missing interface".into());
        };
        if args.len() != params.len() {
            return Err("wrong argument count".into());
        }
        if self.frames.len() >= 8 {
            return Err("function depth limit".into());
        }
        if let Some((ty, _, formal)) = prototype
            && (ty != ret
                || formal.len() != params.len()
                || formal
                    .iter()
                    .zip(params)
                    .any(|(x, y)| x.kind != y.kind || x.mode != y.mode))
        {
            return Err("incompatible prototype".into());
        }
        let depth = self.frames.len();
        let mut frame = Frame {
            resume: p.body.len(),
            locals: Some(Map::new()),
            ..Frame::default()
        };
        for (param, arg) in params.iter().zip(args) {
            let Parameter {
                name,
                kind: ty,
                mode,
            } = param;
            let locals = frame.locals.as_mut().unwrap();
            if locals.contains_key(name) || frame.aliases.contains_key(name) {
                return Err("duplicate parameter".into());
            }
            if *mode == Mode::Ref || matches!(ty, Kind::Record(_)) {
                if *mode == Mode::Value {
                    return Err("record VALUE unsupported".into());
                }
                frame
                    .aliases
                    .insert(name.clone(), self.reference(arg, param)?);
            } else {
                if *mode == Mode::Const {
                    frame.constants.push(name.clone())
                }
                let value = ty.cast(self.eval(arg)?)?;
                self.charge(if let Kind::Char(w) | Kind::VarChar(w) = ty {
                    *w
                } else {
                    64
                })?;
                locals.insert(name.clone(), (ty.clone(), value));
            }
        }
        self.frames.push(frame);
        let res = self.function_body(start + 1, depth + 1);
        self.frames.truncate(depth);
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
                Op::Return | Op::End(_) if self.frames.len() == depth => {
                    return Ok(Value::Unit);
                }
                _ => self.step(p, pc),
            };
            pc = match result {
                Ok(n) => n,
                Err(e) => p.handler(pc, &e).ok_or(e)?,
            }
        }
        Err("missing return value".into())
    }
}
